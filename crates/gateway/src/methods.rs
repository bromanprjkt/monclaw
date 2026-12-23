//! Metode gateway TS v4 di luar inti chat/sesi dasar (protocol.rs):
//! node registry + invoke queue, device pairing + token, exec approvals,
//! talk/tts, config tulis, agents, sessions lanjutan, cron, channels,
//! presence, dan bacaan nyata lain (usage/models/tools/skills/logs).
//!
//! Semua keadaan persisten lewat [`crate::registry::Registry`]
//! (`<state>/gateway-registry.json`), kecuali:
//! - cron: `<state>/cron.json` format crate extensions (larik
//!   {id,expr,prompt,enabled,last_run}) supaya CLI/daemon yang sama
//!   membaca tugas yang dibuat dari UI;
//! - config: berkas config gateway (`ctx.config_path`);
//! - sesi/agen: berkas sesi + workspace agen seperti sebelumnya.
//!
//! TTS (tts.convert/tts.speak/talk.speak) jalan lewat PembuatMedia
//! crate tools (OpenAI Audio Speech, kunci dari env); tanpa kunci
//! menjawab UNAVAILABLE jujur. Yang jujur belum bisa: channels.start
//! (daemon kanal proses terpisah).

use crate::protocol::{
    baris_sesi, daftar_sesi, frame_event, hash_fnv, id_sesi_ke_kunci, id_unik,
    kunci_ke_id_sesi, payload_config_get, pesan_ke_json, pisah_model,
    sekarang_ms, KonteksProtokol, SesiProtokol, AGEN_BAWAAN,
};
use crate::registry::{
    base64url, larik, seksi_larik, seksi_objek, sha256_hex, token_acak,
};
use monclaw_agent::Agen;
use monclaw_tools::{base64_enkode, PembuatMedia};
use monclaw_core::{buang_nilai_sensitif, Config, Peran, Pesan, Sesi};
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug)]
pub struct Galat {
    pub kode: &'static str,
    pub pesan: String,
}

pub type HasilMetode = Result<Value, Galat>;

pub(crate) fn galat(pesan: impl Into<String>) -> Galat {
    Galat { kode: "INVALID_REQUEST", pesan: pesan.into() }
}
pub(crate) fn tidak_tersedia(pesan: impl Into<String>) -> Galat {
    Galat { kode: "UNAVAILABLE", pesan: pesan.into() }
}

pub(crate) fn str_param<'a>(params: &'a Value, kunci: &str) -> Option<&'a str> {
    params.get(kunci).and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty())
}
pub(crate) fn wajib_str(params: &Value, kunci: &str, metode: &str) -> Result<String, Galat> {
    str_param(params, kunci).map(String::from)
        .ok_or_else(|| galat(format!("{metode}: {kunci} wajib ada")))
}
pub(crate) fn daftar_str(v: Option<&Value>) -> Vec<String> {
    v.and_then(|x| x.as_array())
        .map(|a| a.iter().filter_map(|s| s.as_str()).map(String::from).collect())
        .unwrap_or_default()
}

// ---------- perangkat / pairing ----------

/// Salinan perangkat terpairing tanpa hash token (untuk UI/operator).
pub fn redaksi_perangkat(perangkat: &Value) -> Value {
    let mut salin = perangkat.clone();
    if let Some(tokens) = salin.get_mut("tokens").and_then(|t| t.as_object_mut()) {
        for (_, token) in tokens.iter_mut() {
            if let Some(obj) = token.as_object_mut() {
                obj.remove("tokenHash");
            }
        }
    }
    salin
}

pub fn cari_perangkat<'a>(dok: &'a Value, device_id: &str) -> Option<&'a Value> {
    larik(dok, "pairedDevices").iter()
        .find(|d| d.get("deviceId").and_then(|v| v.as_str()) == Some(device_id))
}

/// Verifikasi token perangkat untuk satu peran. Mengembalikan scopes
/// token bila sah (hash cocok, belum dicabut).
pub fn verifikasi_token_perangkat(dok: &Value, device_id: &str, role: &str,
                                  token: &str) -> Option<Vec<String>> {
    let perangkat = cari_perangkat(dok, device_id)?;
    let entri = perangkat.get("tokens")?.get(role)?;
    if entri.get("revokedAtMs").is_some() { return None; }
    let hash = entri.get("tokenHash")?.as_str()?;
    if hash != sha256_hex(token.as_bytes()) { return None; }
    Some(daftar_str(entri.get("scopes")))
}

/// Terbitkan token baru untuk perangkat+peran; token mentah hanya
/// dikembalikan sekali ke pemanggil (hash yang disimpan).
fn terbitkan_token(dok: &mut Value, device_id: &str, role: &str,
                   scopes: &[String]) -> Option<String> {
    let token = token_acak();
    let sekarang = sekarang_ms();
    let perangkat = seksi_larik(dok, "pairedDevices").iter_mut()
        .find(|d| d.get("deviceId").and_then(|v| v.as_str()) == Some(device_id))?;
    let obj = perangkat.as_object_mut()?;
    let tokens = obj.entry("tokens".to_string()).or_insert_with(|| json!({}));
    if !tokens.is_object() { *tokens = json!({}); }
    let lama = tokens.get(role).cloned().unwrap_or_else(|| json!({}));
    tokens.as_object_mut()?.insert(role.to_string(), json!({
        "role": role,
        "scopes": scopes,
        "tokenHash": sha256_hex(token.as_bytes()),
        "createdAtMs": lama.get("createdAtMs").cloned().unwrap_or_else(|| json!(sekarang)),
        "rotatedAtMs": sekarang,
    }));
    Some(token)
}

/// Pasangkan perangkat (atau segarkan yang sudah ada) dan terbitkan
/// token untuk perannya. Mengembalikan (perangkat teredaksi, token).
pub fn pasangkan_perangkat(dok: &mut Value, info: &Value, role: &str,
                           scopes: &[String], via: &str) -> (Value, String) {
    let sekarang = sekarang_ms();
    let device_id = info.get("deviceId").and_then(|v| v.as_str())
        .unwrap_or_default().to_string();
    let mut perangkat = json!({
        "deviceId": device_id,
        "role": role,
        "roles": [role],
        "scopes": scopes,
        "approvedScopes": scopes,
        "approvedVia": via,
        "createdAtMs": sekarang,
        "approvedAtMs": sekarang,
        "lastSeenAtMs": sekarang,
        "tokens": {},
    });
    for kunci in ["publicKey", "displayName", "platform", "deviceFamily",
                  "clientId", "clientMode", "operatorLabel"] {
        if let Some(v) = info.get(kunci).filter(|v| !v.is_null()) {
            perangkat[kunci] = v.clone();
        }
    }
    let daftar = seksi_larik(dok, "pairedDevices");
    match daftar.iter_mut()
        .find(|d| d.get("deviceId").and_then(|v| v.as_str()) == Some(&device_id)) {
        Some(lama) => {
            // Pertahankan createdAtMs + token peran lain.
            if let Some(dibuat) = lama.get("createdAtMs").cloned() {
                perangkat["createdAtMs"] = dibuat;
            }
            if let Some(tokens) = lama.get("tokens").cloned() {
                perangkat["tokens"] = tokens;
            }
            if let Some(label) = lama.get("operatorLabel").cloned() {
                if perangkat.get("operatorLabel").is_none() {
                    perangkat["operatorLabel"] = label;
                }
            }
            *lama = perangkat;
        }
        None => daftar.push(perangkat),
    }
    // Permintaan pending perangkat ini selesai.
    seksi_larik(dok, "pendingDevices")
        .retain(|p| p.get("deviceId").and_then(|v| v.as_str()) != Some(&device_id));
    let token = terbitkan_token(dok, &device_id, role, scopes)
        .unwrap_or_default();
    let teredaksi = cari_perangkat(dok, &device_id)
        .map(redaksi_perangkat).unwrap_or_else(|| json!({"deviceId": device_id}));
    (teredaksi, token)
}

/// Buat/segarkan permintaan pairing pending; kembalikan requestId.
/// Kode pairing 8 karakter ikut dibuat untuk device.pair.code.
pub fn minta_pairing(dok: &mut Value, info: &Value, role: &str,
                     scopes: &[String]) -> String {
    let sekarang = sekarang_ms();
    let device_id = info.get("deviceId").and_then(|v| v.as_str())
        .unwrap_or_default().to_string();
    if let Some(ada) = larik(dok, "pendingDevices").iter()
        .find(|p| p.get("deviceId").and_then(|v| v.as_str()) == Some(&device_id)
            && p.get("role").and_then(|v| v.as_str()) == Some(role)) {
        return ada.get("requestId").and_then(|v| v.as_str())
            .unwrap_or_default().to_string();
    }
    let request_id = id_unik("pair");
    let mut permintaan = json!({
        "requestId": request_id,
        "deviceId": device_id,
        "role": role,
        "roles": [role],
        "scopes": scopes,
        "ts": sekarang,
    });
    for kunci in ["publicKey", "displayName", "platform", "deviceFamily",
                  "clientId", "clientMode", "remoteIp"] {
        if let Some(v) = info.get(kunci).filter(|v| !v.is_null()) {
            permintaan[kunci] = v.clone();
        }
    }
    if permintaan.get("publicKey").is_none() {
        permintaan["publicKey"] = json!(format!("tanpa-kunci-{device_id}"));
    }
    seksi_larik(dok, "pendingDevices").push(permintaan);
    let kode: String = token_acak().chars().take(8)
        .map(|c| c.to_ascii_uppercase()).collect();
    seksi_larik(dok, "pairCodes").push(json!({
        "code": kode,
        "requestId": request_id,
        "deviceId": device_id,
        "status": "pending",
        "createdAtMs": sekarang,
        "expiresAtMs": sekarang + 10 * 60 * 1000,
    }));
    request_id
}

// ---------- node ----------

/// Catat/segarkan permukaan node (dipanggil saat node connect/approve).
pub fn catat_node(dok: &mut Value, node_id: &str, info: &Value, terhubung: bool) {
    let sekarang = sekarang_ms();
    let nodes = seksi_objek(dok, "nodes");
    let entri = nodes.entry(node_id.to_string()).or_insert_with(|| json!({
        "nodeId": node_id, "createdAtMs": sekarang, "approvedAtMs": sekarang,
        "caps": [], "commands": [], "permissions": {},
    }));
    if !entri.is_object() { *entri = json!({"nodeId": node_id}); }
    for kunci in ["displayName", "platform", "deviceFamily", "version",
                  "clientId", "modelIdentifier", "caps", "commands",
                  "permissions", "hostStats", "pluginTools", "skills"] {
        if let Some(v) = info.get(kunci).filter(|v| !v.is_null()) {
            entri[kunci] = v.clone();
        }
    }
    if terhubung {
        entri["lastConnectedAtMs"] = json!(sekarang);
        entri["lastSeenAtMs"] = json!(sekarang);
    }
}

/// Bentuk node untuk node.list/describe (gabungan registry + pairing).
/// `terhubung` dihitung pemanggil SEBELUM mengunci registry
/// (tampilan ini dipanggil dari dalam `registry.baca`).
fn tampilan_node(node_id: &str, dok: &Value, terhubung: bool) -> Value {
    let tersimpan = dok.get("nodes").and_then(|n| n.get(node_id))
        .cloned().unwrap_or_else(|| json!({}));
    let perangkat = cari_perangkat(dok, node_id);
    let mut node = json!({
        "nodeId": node_id,
        "connected": terhubung,
        "paired": perangkat.is_some(),
        "caps": tersimpan.get("caps").cloned().unwrap_or_else(|| json!([])),
        "commands": tersimpan.get("commands").cloned().unwrap_or_else(|| json!([])),
        "permissions": tersimpan.get("permissions").cloned().unwrap_or_else(|| json!({})),
    });
    for kunci in ["displayName", "platform", "deviceFamily", "version",
                  "clientId", "modelIdentifier", "createdAtMs", "approvedAtMs",
                  "lastConnectedAtMs", "lastDisconnectedAtMs", "lastSeenAtMs",
                  "hostStats", "pluginTools", "skills"] {
        if let Some(v) = tersimpan.get(kunci).filter(|v| !v.is_null()) {
            node[kunci] = v.clone();
        } else if let Some(v) = perangkat.and_then(|p| p.get(kunci))
            .filter(|v| !v.is_null()) {
            node[kunci] = v.clone();
        }
    }
    if node.get("displayName").is_none() {
        if let Some(label) = perangkat.and_then(|p| p.get("operatorLabel")) {
            node["displayName"] = label.clone();
        }
    }
    node
}

fn semua_node_ids(dok: &Value) -> Vec<String> {
    let mut ids: Vec<String> = dok.get("nodes").and_then(|n| n.as_object())
        .map(|o| o.keys().cloned().collect()).unwrap_or_default();
    for p in larik(dok, "pairedDevices") {
        let role_node = p.get("role").and_then(|v| v.as_str()) == Some("node")
            || daftar_str(p.get("roles")).iter().any(|r| r == "node");
        if role_node {
            if let Some(id) = p.get("deviceId").and_then(|v| v.as_str()) {
                if !ids.iter().any(|x| x == id) { ids.push(id.to_string()); }
            }
        }
    }
    ids.sort();
    ids
}

fn node_dikenal(dok: &Value, node_id: &str) -> bool {
    semua_node_ids(dok).iter().any(|id| id == node_id)
}

// ---------- dispatch ----------

/// Tangani metode di modul ini; None = bukan urusan modul ini
/// (protocol.rs yang memutuskan, termasuk "unknown method").
pub fn tangani(metode: &str, params: &Value, ctx: &KonteksProtokol,
               sesi: &mut SesiProtokol) -> Option<HasilMetode> {
    Some(match metode {
        // node registry + invoke queue
        "node.list" => node_list(ctx),
        "node.describe" => node_describe(params, ctx),
        "node.rename" => node_rename(params, ctx),
        "node.pair.list" => pair_list(ctx, true),
        "node.pair.approve" => pair_approve(params, ctx, true),
        "node.pair.reject" => pair_reject(params, ctx, true),
        "node.pair.remove" => pair_remove(params, ctx, true),
        "node.invoke" => node_invoke(params, ctx),
        "node.invoke.result" => node_invoke_result(params, ctx, sesi),
        "node.invoke.progress" => node_invoke_progress(params, ctx, sesi),
        "node.event" => node_event(params, ctx, sesi),
        "node.pending.enqueue" => pending_enqueue(params, ctx),
        "node.pending.pull" => pending_ambil(params, ctx, sesi, false),
        "node.pending.drain" => pending_ambil(params, ctx, sesi, true),
        "node.pending.ack" => pending_ack(params, ctx, sesi),
        "node.pluginTools.update" => node_surface_update(params, ctx, sesi, "pluginTools", "tools"),
        "node.skills.update" => node_surface_update(params, ctx, sesi, "skills", "skills"),
        // device pairing + token
        "device.pair.list" => pair_list(ctx, false),
        "device.pair.approve" => pair_approve(params, ctx, false),
        "device.pair.reject" => pair_reject(params, ctx, false),
        "device.pair.remove" => pair_remove(params, ctx, false),
        "device.pair.rename" => device_rename(params, ctx),
        "device.token.rotate" => device_token_rotate(params, ctx),
        "device.token.revoke" => device_token_revoke(params, ctx),
        "device.pair.setupCode" => device_setup_code(params, ctx),
        "device.pair.setupStatus" => device_setup_status(params, ctx),
        "device.pair.code" => device_pair_code(params, ctx),
        // exec approvals
        "exec.approvals.get" => exec_approvals_get(ctx, None),
        "exec.approvals.set" => exec_approvals_set(params, ctx, None),
        "exec.approvals.node.get" => match wajib_str(params, "nodeId", metode) {
            Ok(id) => exec_approvals_get(ctx, Some(&id)),
            Err(e) => Err(e),
        },
        "exec.approvals.node.set" => match wajib_str(params, "nodeId", metode) {
            Ok(id) => exec_approvals_set(params, ctx, Some(&id)),
            Err(e) => Err(e),
        },
        "exec.approval.list" => approval_list(ctx),
        "exec.approval.get" => approval_get(params, ctx),
        "exec.approval.request" => approval_request(params, ctx),
        "exec.approval.resolve" => approval_resolve(params, ctx),
        "exec.approval.waitDecision" => approval_wait(params, ctx),
        "exec.approval.grants.list" => Ok(json!({
            "grants": ctx.registry.baca(|dok| larik(dok, "grants").to_vec()),
        })),
        "exec.approval.grants.revoke" => grants_revoke(params, ctx),
        // config tulis + skema
        "config.set" => config_tulis(params, ctx, false),
        "config.patch" | "config.apply" => config_tulis(params, ctx, true),
        "config.schema.lookup" => config_schema_lookup(params),
        "config.openFile" => Ok(json!({
            "ok": true, "path": ctx.config_path.display().to_string(),
            "opened": false,
        })),
        // agents
        "agents.list" => agents_list(ctx),
        "agents.create" => agents_create(params, ctx),
        "agents.update" => agents_update(params, ctx),
        "agents.delete" => agents_delete(params, ctx),
        "agents.files.list" => agents_files_list(params, ctx),
        "agents.files.get" => agents_files_get(params, ctx),
        "agents.files.set" => agents_files_set(params, ctx),
        "agent.identity.get" => agent_identity(params, ctx),
        // sessions lanjutan + chat metadata
        "sessions.get" | "sessions.describe" => sessions_get(params, ctx),
        "sessions.resolve" => sessions_resolve(params, ctx),
        "sessions.preview" => sessions_preview(params, ctx),
        "sessions.patch" => sessions_patch(params, ctx),
        "sessions.send" => sessions_send(params, ctx, sesi),
        "sessions.compact" => sessions_compact(params, ctx),
        "sessions.cleanup" => sessions_cleanup(params, ctx),
        "sessions.search" => sessions_search(params, ctx),
        "sessions.usage" => sessions_usage(ctx),
        "sessions.usage.timeseries" => sessions_usage_timeseries(ctx),
        "sessions.usage.logs" => sessions_usage_logs(ctx),
        "sessions.groups.list" => Ok(json!({
            "groups": ctx.registry.baca(|dok| larik(dok, "sessionGroups").to_vec()),
        })),
        "sessions.groups.put" | "sessions.groups.create" => groups_put(params, ctx),
        "sessions.groups.delete" => groups_delete(params, ctx),
        "sessions.groups.rename" | "sessions.groups.update" => groups_rename(params, ctx),
        "chat.metadata" => chat_metadata(params, ctx),
        "chat.message.get" => chat_message_get(params, ctx),
        "chat.inject" => chat_inject(params, ctx),
        // cron
        "cron.list" => cron_list(params, ctx, false),
        "cron.listSuspended" => cron_list(params, ctx, true),
        "cron.status" => cron_status(ctx),
        "cron.get" => cron_get(params, ctx),
        "cron.add" => cron_add(params, ctx),
        "cron.update" => cron_update(params, ctx),
        "cron.remove" => cron_remove(params, ctx),
        "cron.run" => cron_run(params, ctx),
        "cron.runs" | "cron.history" => cron_runs(params, ctx),
        // channels
        "channels.status" => channels_status(ctx),
        "channels.start" => channels_ubah(params, ctx, "start"),
        "channels.stop" => channels_ubah(params, ctx, "stop"),
        "channels.logout" => channels_ubah(params, ctx, "logout"),
        "channels.pairing.list" => Ok(json!({
            "pending": ctx.registry.baca(|dok| larik(dok, "channelPairing").to_vec()),
        })),
        "channels.pairing.approve" => channels_pairing_putus(params, ctx, true),
        "channels.pairing.dismiss" => channels_pairing_putus(params, ctx, false),
        // talk / tts
        "talk.catalog" => talk_catalog(ctx),
        "talk.config" => talk_config(ctx),
        "talk.mode" => talk_mode(params, ctx),
        "talk.speak" | "tts.convert" | "tts.speak" =>
            tts_bicara(params, ctx, metode),
        "talk.voice.get" => Ok(json!({
            "voice": ctx.registry.baca(|dok| dok.pointer("/talk/voice").cloned()
                .unwrap_or(Value::Null)),
        })),
        "talk.voice.set" => talk_voice_set(params, ctx),
        "tts.status" => tts_status(ctx),
        "tts.providers" => Ok(tts_providers(&PembuatMedia::dari_env())),
        "tts.personas" => Ok(json!({"personas": []})),
        "tts.enable" => tts_ubah(ctx, Some(true), None, None),
        "tts.disable" => tts_ubah(ctx, Some(false), None, None),
        "tts.setProvider" => match str_param(params, "provider") {
            Some(p) if p == "openai" || p == "openai-compatible" =>
                tts_ubah(ctx, None, Some("openai".into()), None),
            Some(p) => Err(galat(format!(
                "tts.setProvider: provider \"{p}\" tidak terdaftar; \
                 yang tersedia: openai"))),
            None => Err(galat("tts.setProvider: provider wajib ada")),
        },
        "tts.setPersona" => tts_ubah(ctx, None, None,
            str_param(params, "persona").map(String::from)),
        // presence
        "system-presence" => Ok(json!(ctx.registry.presence())),
        "presence.query" => Ok(json!({
            "ts": sekarang_ms(),
            "count": ctx.registry.presence().len(),
            "entries": ctx.registry.presence(),
        })),
        "presence.activity" => presence_activity(params, ctx, sesi),
        // bacaan nyata lain
        "usage.status" => usage_status(ctx),
        "usage.cost" => usage_cost(ctx),
        "models.authStatus" => models_auth_status(ctx),
        "tools.catalog" | "tools.effective" => tools_catalog(ctx),
        "skills.status" => skills_status(ctx),
        "logs.tail" => logs_tail(params, ctx),
        "diagnostics.stability" => Ok(json!({
            "ok": true, "ts": sekarang_ms(),
            "uptimeMs": sekarang_ms().saturating_sub(ctx.registry.mulai_ms),
            "connections": ctx.registry.presence().len(),
            "nodesConnected": ctx.registry.node_terhubung_ids().len(),
        })),
        "doctor.memory.status" => doctor_memory(ctx),
        _ => return None,
    })
}

// ---------- node: list/describe/rename/invoke/pending ----------

fn node_list(ctx: &KonteksProtokol) -> HasilMetode {
    let terhubung = ctx.registry.node_terhubung_ids();
    let nodes = ctx.registry.baca(|dok| {
        semua_node_ids(dok).iter()
            .map(|id| tampilan_node(id, dok, terhubung.contains(id)))
            .collect::<Vec<_>>()
    });
    let mut hasil = json!({"ts": sekarang_ms(), "nodes": nodes});
    if let Some(aktif) = terhubung.first() {
        hasil["activeNodeId"] = json!(aktif);
        if let Some(daftar) = hasil["nodes"].as_array_mut() {
            for n in daftar.iter_mut() {
                if n.get("nodeId").and_then(|v| v.as_str()) == Some(aktif.as_str()) {
                    n["active"] = json!(true);
                }
            }
        }
    }
    Ok(hasil)
}

fn node_describe(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let node_id = wajib_str(params, "nodeId", "node.describe")?;
    let terhubung = ctx.registry.node_terhubung(&node_id);
    ctx.registry.baca(|dok| {
        if !node_dikenal(dok, &node_id) {
            return Err(galat("unknown nodeId"));
        }
        let mut node = tampilan_node(&node_id, dok, terhubung);
        node["ts"] = json!(sekarang_ms());
        Ok(node)
    })
}

fn node_rename(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let node_id = wajib_str(params, "nodeId", "node.rename")?;
    let nama = wajib_str(params, "displayName", "node.rename")?;
    let ada = ctx.registry.ubah(|dok| {
        if !node_dikenal(dok, &node_id) { return false; }
        catat_node(dok, &node_id, &json!({"displayName": nama}), false);
        if let Some(p) = seksi_larik(dok, "pairedDevices").iter_mut()
            .find(|d| d.get("deviceId").and_then(|v| v.as_str()) == Some(&node_id)) {
            p["displayName"] = json!(nama);
        }
        true
    });
    if !ada { return Err(galat("unknown nodeId")); }
    Ok(json!({"nodeId": node_id, "displayName": nama}))
}

/// node.invoke: node online -> kirim event node.invoke.request lalu
/// tunggu node.invoke.result sampai timeoutMs (bawaan 30 dtk, maks
/// 120 dtk); node dikenal tapi offline -> antre (status "queued"),
/// dikirim saat node connect lagi. idempotencyKey yang sama tidak
/// menjalankan perintah dua kali.
fn node_invoke(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let node_id = wajib_str(params, "nodeId", "node.invoke")?;
    let command = wajib_str(params, "command", "node.invoke")?;
    let idempotency = wajib_str(params, "idempotencyKey", "node.invoke")?;
    let timeout_ms = params.get("timeoutMs").and_then(|v| v.as_u64())
        .unwrap_or(30_000).min(120_000);
    let sekarang = sekarang_ms();
    let (invoke_id, sudah_ada) = ctx.registry.ubah(|dok| {
        if !node_dikenal(dok, &node_id) {
            return (String::new(), false);
        }
        if let Some(lama) = larik(dok, "invokes").iter().find(|i|
            i.get("idempotencyKey").and_then(|v| v.as_str()) == Some(&idempotency)
            && i.get("nodeId").and_then(|v| v.as_str()) == Some(&node_id)) {
            return (lama.get("id").and_then(|v| v.as_str())
                .unwrap_or_default().to_string(), true);
        }
        let id = id_unik("invoke");
        seksi_larik(dok, "invokes").push(json!({
            "id": id, "nodeId": node_id, "command": command,
            "params": params.get("params").cloned().unwrap_or(Value::Null),
            "timeoutMs": timeout_ms, "idempotencyKey": idempotency,
            "status": "queued", "createdAtMs": sekarang,
            "progress": [],
        }));
        (id, false)
    });
    if invoke_id.is_empty() {
        return Err(galat(format!("unknown nodeId: {node_id}")));
    }
    if !sudah_ada {
        kirim_invoke_ke_node(ctx, &invoke_id);
    }
    let hasil = ctx.registry.tunggu(Duration::from_millis(timeout_ms), |dok| {
        larik(dok, "invokes").iter()
            .find(|i| i.get("id").and_then(|v| v.as_str()) == Some(&invoke_id))
            .filter(|i| matches!(i.get("status").and_then(|v| v.as_str()),
                Some("done") | Some("error")))
            .cloned()
    });
    match hasil {
        Some(selesai) => Ok(json!({
            "ok": selesai.get("status").and_then(|v| v.as_str()) == Some("done"),
            "id": invoke_id, "nodeId": node_id, "command": command,
            "status": selesai.get("status").cloned().unwrap_or(Value::Null),
            "payload": selesai.get("payload").cloned().unwrap_or(Value::Null),
            "error": selesai.get("error").cloned().unwrap_or(Value::Null),
        })),
        None => {
            let status = ctx.registry.baca(|dok| larik(dok, "invokes").iter()
                .find(|i| i.get("id").and_then(|v| v.as_str()) == Some(&invoke_id))
                .and_then(|i| i.get("status").and_then(|v| v.as_str()).map(String::from))
                .unwrap_or_else(|| "queued".into()));
            Ok(json!({
                "ok": false, "id": invoke_id, "nodeId": node_id,
                "command": command, "status": status,
                "queued": status == "queued",
                "error": if status == "queued" {
                    json!({"code": "NODE_OFFLINE",
                           "message": "node offline; invoke diantrekan"})
                } else {
                    json!({"code": "TIMEOUT",
                           "message": "node.invoke timeout menunggu hasil"})
                },
            }))
        }
    }
}

/// Kirim satu invoke antre ke node bila online; tandai "sent".
/// Dipakai node.invoke dan flush saat node connect (protocol.rs).
pub fn kirim_invoke_ke_node(ctx: &KonteksProtokol, invoke_id: &str) -> bool {
    let invoke = ctx.registry.baca(|dok| larik(dok, "invokes").iter()
        .find(|i| i.get("id").and_then(|v| v.as_str()) == Some(invoke_id))
        .cloned());
    let Some(invoke) = invoke else { return false };
    let node_id = invoke.get("nodeId").and_then(|v| v.as_str())
        .unwrap_or_default().to_string();
    let mut payload = json!({
        "id": invoke_id, "nodeId": node_id,
        "command": invoke.get("command").cloned().unwrap_or(Value::Null),
        "timeoutMs": invoke.get("timeoutMs").cloned().unwrap_or(Value::Null),
        "idempotencyKey": invoke.get("idempotencyKey").cloned().unwrap_or(Value::Null),
    });
    let params = invoke.get("params").cloned().unwrap_or(Value::Null);
    if !params.is_null() {
        payload["paramsJSON"] = json!(params.to_string());
    }
    if !ctx.registry.kirim_ke_node(&node_id,
        frame_event("node.invoke.request", payload, None)) {
        return false;
    }
    ctx.registry.ubah(|dok| {
        if let Some(i) = seksi_larik(dok, "invokes").iter_mut()
            .find(|i| i.get("id").and_then(|v| v.as_str()) == Some(invoke_id)) {
            if i.get("status").and_then(|v| v.as_str()) == Some("queued") {
                i["status"] = json!("sent");
                i["sentAtMs"] = json!(sekarang_ms());
            }
        }
    });
    true
}

/// Flush semua invoke antre milik node (setelah node connect).
pub fn flush_invoke_node(ctx: &KonteksProtokol, node_id: &str) {
    let ids: Vec<String> = ctx.registry.baca(|dok| larik(dok, "invokes").iter()
        .filter(|i| i.get("nodeId").and_then(|v| v.as_str()) == Some(node_id)
            && i.get("status").and_then(|v| v.as_str()) == Some("queued"))
        .filter_map(|i| i.get("id").and_then(|v| v.as_str()).map(String::from))
        .collect());
    for id in ids { kirim_invoke_ke_node(ctx, &id); }
}

fn node_id_sesi(sesi: &SesiProtokol, params: &Value) -> Result<String, Galat> {
    if let Some(id) = &sesi.device_id { return Ok(id.clone()); }
    wajib_str(params, "nodeId", "node")
}

fn node_invoke_result(params: &Value, ctx: &KonteksProtokol,
                      sesi: &SesiProtokol) -> HasilMetode {
    let id = wajib_str(params, "id", "node.invoke.result")?;
    let node_id = node_id_sesi(sesi, params)?;
    let ok = params.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let payload = params.get("payload").cloned()
        .or_else(|| params.get("payloadJSON").and_then(|v| v.as_str())
            .and_then(|s| serde_json::from_str(s).ok()))
        .unwrap_or(Value::Null);
    let ada = ctx.registry.ubah(|dok| {
        let Some(invoke) = seksi_larik(dok, "invokes").iter_mut().find(|i|
            i.get("id").and_then(|v| v.as_str()) == Some(&id)
            && i.get("nodeId").and_then(|v| v.as_str()) == Some(&node_id))
        else { return false };
        invoke["status"] = json!(if ok { "done" } else { "error" });
        invoke["payload"] = payload;
        invoke["error"] = params.get("error").cloned().unwrap_or(Value::Null);
        invoke["completedAtMs"] = json!(sekarang_ms());
        true
    });
    if !ada { return Err(galat(format!("unknown invoke id: {id}"))); }
    Ok(json!({"ok": true, "id": id}))
}

fn node_invoke_progress(params: &Value, ctx: &KonteksProtokol,
                        sesi: &SesiProtokol) -> HasilMetode {
    let id = wajib_str(params, "invokeId", "node.invoke.progress")?;
    let node_id = node_id_sesi(sesi, params)?;
    let chunk = params.get("chunk").and_then(|v| v.as_str()).unwrap_or("");
    let seq = params.get("seq").and_then(|v| v.as_u64()).unwrap_or(0);
    ctx.registry.ubah(|dok| {
        if let Some(invoke) = seksi_larik(dok, "invokes").iter_mut().find(|i|
            i.get("id").and_then(|v| v.as_str()) == Some(&id)) {
            if let Some(progres) = invoke.get_mut("progress")
                .and_then(|p| p.as_array_mut()) {
                progres.push(json!({"seq": seq, "chunk": chunk, "ts": sekarang_ms()}));
            }
        }
    });
    ctx.registry.siarkan_operator(frame_event("node.invoke.progress", json!({
        "invokeId": id, "nodeId": node_id, "seq": seq, "chunk": chunk,
    }), None));
    Ok(json!({"ok": true}))
}

fn node_event(params: &Value, ctx: &KonteksProtokol,
              sesi: &SesiProtokol) -> HasilMetode {
    let event = wajib_str(params, "event", "node.event")?;
    let payload = params.get("payload").cloned()
        .or_else(|| params.get("payloadJSON").and_then(|v| v.as_str())
            .and_then(|s| serde_json::from_str(s).ok()))
        .unwrap_or_else(|| json!({}));
    let mut handled = false;
    if let Some(node_id) = sesi.device_id.clone() {
        match event.as_str() {
            "node.presence.alive" | "presence.alive" => {
                let mut info = payload.clone();
                info["lastSeenAtMs"] = json!(sekarang_ms());
                ctx.registry.ubah(|dok| catat_node(dok, &node_id, &info, true));
                handled = true;
            }
            "node.host.stats" | "host.stats" => {
                ctx.registry.ubah(|dok| catat_node(dok, &node_id,
                    &json!({"hostStats": payload}), true));
                handled = true;
            }
            _ => {}
        }
    }
    ctx.registry.siarkan_operator(frame_event("node.event", json!({
        "event": event, "payload": payload,
        "nodeId": sesi.device_id, "ts": sekarang_ms(),
    }), None));
    let mut hasil = json!({"ok": true, "event": event, "handled": handled});
    if !handled {
        hasil["reason"] = json!("event diteruskan ke operator, tidak ditangani gateway");
    }
    Ok(hasil)
}

fn pending_enqueue(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let node_id = wajib_str(params, "nodeId", "node.pending.enqueue")?;
    let tipe = wajib_str(params, "type", "node.pending.enqueue")?;
    if !matches!(tipe.as_str(), "status.request" | "location.request") {
        return Err(galat(format!(
            "node.pending.enqueue: type tidak dikenal: {tipe}")));
    }
    let sekarang = sekarang_ms();
    let hasil = ctx.registry.ubah(|dok| {
        if !node_dikenal(dok, &node_id) { return None; }
        let antrean = seksi_objek(dok, "pendingWork");
        let entri = antrean.entry(node_id.clone())
            .or_insert_with(|| json!({"revision": 0, "items": []}));
        let revision = entri.get("revision").and_then(|v| v.as_u64()).unwrap_or(0) + 1;
        entri["revision"] = json!(revision);
        let item = json!({
            "id": id_unik("pending"),
            "type": tipe,
            "priority": str_param(params, "priority").unwrap_or("normal"),
            "createdAtMs": sekarang,
            "expiresAtMs": params.get("expiresInMs").and_then(|v| v.as_u64())
                .map(|ms| json!(sekarang + ms)).unwrap_or(Value::Null),
        });
        if let Some(items) = entri.get_mut("items").and_then(|i| i.as_array_mut()) {
            items.push(item.clone());
        }
        Some((revision, item))
    });
    let Some((revision, item)) = hasil else {
        return Err(galat(format!("unknown nodeId: {node_id}")));
    };
    let wake = params.get("wake").and_then(|v| v.as_bool()).unwrap_or(false)
        && ctx.registry.kirim_ke_node(&node_id, frame_event("node.pending",
            json!({"nodeId": node_id, "revision": revision}), None));
    Ok(json!({
        "nodeId": node_id, "revision": revision,
        "queued": item, "wakeTriggered": wake,
    }))
}

fn pending_ambil(params: &Value, ctx: &KonteksProtokol,
                 sesi: &SesiProtokol, drain: bool) -> HasilMetode {
    let node_id = node_id_sesi(sesi, params)?;
    let maks = params.get("maxItems").and_then(|v| v.as_u64())
        .unwrap_or(10).clamp(1, 10) as usize;
    let sekarang = sekarang_ms();
    let (revision, items, has_more) = ctx.registry.ubah(|dok| {
        let antrean = seksi_objek(dok, "pendingWork");
        let entri = antrean.entry(node_id.clone())
            .or_insert_with(|| json!({"revision": 0, "items": []}));
        // Buang yang kedaluwarsa.
        if let Some(items) = entri.get_mut("items").and_then(|i| i.as_array_mut()) {
            items.retain(|item| item.get("expiresAtMs").and_then(|v| v.as_u64())
                .map(|exp| exp > sekarang).unwrap_or(true));
        }
        let semua: Vec<Value> = entri.get("items").and_then(|i| i.as_array())
            .cloned().unwrap_or_default();
        let diambil: Vec<Value> = semua.iter().take(maks).cloned().collect();
        let has_more = semua.len() > diambil.len();
        if drain {
            let sisa: Vec<Value> = semua.iter().skip(maks).cloned().collect();
            entri["items"] = json!(sisa);
            let revision = entri.get("revision").and_then(|v| v.as_u64())
                .unwrap_or(0) + 1;
            entri["revision"] = json!(revision);
        }
        let revision = entri.get("revision").and_then(|v| v.as_u64()).unwrap_or(0);
        (revision, diambil, has_more)
    });
    Ok(json!({
        "nodeId": node_id, "revision": revision,
        "items": items, "hasMore": has_more,
    }))
}

fn pending_ack(params: &Value, ctx: &KonteksProtokol,
               sesi: &SesiProtokol) -> HasilMetode {
    let node_id = node_id_sesi(sesi, params)?;
    let ids = daftar_str(params.get("ids"));
    if ids.is_empty() {
        return Err(galat("node.pending.ack: ids wajib ada"));
    }
    let (revision, acked) = ctx.registry.ubah(|dok| {
        let antrean = seksi_objek(dok, "pendingWork");
        let entri = antrean.entry(node_id.clone())
            .or_insert_with(|| json!({"revision": 0, "items": []}));
        let sebelum = entri.get("items").and_then(|i| i.as_array())
            .map(|a| a.len()).unwrap_or(0);
        if let Some(items) = entri.get_mut("items").and_then(|i| i.as_array_mut()) {
            items.retain(|item| !ids.iter().any(|id|
                item.get("id").and_then(|v| v.as_str()) == Some(id.as_str())));
        }
        let sesudah = entri.get("items").and_then(|i| i.as_array())
            .map(|a| a.len()).unwrap_or(0);
        let revision = entri.get("revision").and_then(|v| v.as_u64()).unwrap_or(0) + 1;
        entri["revision"] = json!(revision);
        (revision, sebelum - sesudah)
    });
    Ok(json!({"ok": true, "nodeId": node_id, "revision": revision, "acked": acked}))
}

fn node_surface_update(params: &Value, ctx: &KonteksProtokol,
                       sesi: &SesiProtokol, kunci: &str,
                       kunci_params: &str) -> HasilMetode {
    let node_id = node_id_sesi(sesi, params)?;
    let nilai = params.get(kunci_params).cloned().unwrap_or_else(|| json!([]));
    if !nilai.is_array() {
        return Err(galat(format!("node.{kunci}.update: {kunci_params} harus larik")));
    }
    ctx.registry.ubah(|dok| {
        catat_node(dok, &node_id, &json!({kunci: nilai.clone()}), true);
    });
    Ok(json!({"nodeId": node_id, kunci_params: nilai}))
}

// ---------- pairing operator ----------

fn pair_list(ctx: &KonteksProtokol, hanya_node: bool) -> HasilMetode {
    let terhubung = ctx.registry.node_terhubung_ids();
    Ok(ctx.registry.baca(|dok| {
        let pending: Vec<Value> = larik(dok, "pendingDevices").iter()
            .filter(|p| !hanya_node
                || p.get("role").and_then(|v| v.as_str()) == Some("node"))
            .map(|p| {
                let mut salin = p.clone();
                if hanya_node {
                    if let Some(id) = salin.get("deviceId").cloned() {
                        salin["nodeId"] = id;
                    }
                }
                salin
            }).collect();
        let paired: Vec<Value> = if hanya_node {
            semua_node_ids(dok).iter()
                .map(|id| tampilan_node(id, dok, terhubung.contains(id)))
                .collect()
        } else {
            larik(dok, "pairedDevices").iter()
                .map(redaksi_perangkat).collect()
        };
        json!({"pending": pending, "paired": paired})
    }))
}

fn pair_approve(params: &Value, ctx: &KonteksProtokol,
                hanya_node: bool) -> HasilMetode {
    let request_id = wajib_str(params, "requestId", "pair.approve")?;
    let hasil = ctx.registry.ubah(|dok| {
        let permintaan = larik(dok, "pendingDevices").iter()
            .find(|p| p.get("requestId").and_then(|v| v.as_str())
                == Some(&request_id)).cloned()?;
        let role = permintaan.get("role").and_then(|v| v.as_str())
            .unwrap_or("operator").to_string();
        if hanya_node && role != "node" { return None; }
        let scopes = daftar_str(permintaan.get("scopes"));
        let (perangkat, _token) =
            pasangkan_perangkat(dok, &permintaan, &role, &scopes, "owner");
        if role == "node" {
            if let Some(id) = perangkat.get("deviceId").and_then(|v| v.as_str()) {
                let info = permintaan.clone();
                catat_node(dok, id, &info, false);
            }
        }
        if let Some(kode) = seksi_larik(dok, "pairCodes").iter_mut()
            .find(|k| k.get("requestId").and_then(|v| v.as_str())
                == Some(&request_id)) {
            kode["status"] = json!("approved");
        }
        Some((permintaan, perangkat))
    });
    let Some((permintaan, perangkat)) = hasil else {
        return Err(galat("unknown requestId"));
    };
    let device_id = perangkat.get("deviceId").and_then(|v| v.as_str())
        .unwrap_or_default().to_string();
    ctx.registry.siarkan_operator(frame_event("device.pair.resolved", json!({
        "requestId": request_id, "deviceId": device_id,
        "decision": "approved", "ts": sekarang_ms(),
    }), None));
    if hanya_node {
        let terhubung = ctx.registry.node_terhubung(&device_id);
        let node = ctx.registry.baca(|dok|
            tampilan_node(&device_id, dok, terhubung));
        Ok(json!({"requestId": request_id, "node": node}))
    } else {
        let _ = permintaan;
        Ok(json!({"requestId": request_id, "device": perangkat}))
    }
}

fn pair_reject(params: &Value, ctx: &KonteksProtokol,
               hanya_node: bool) -> HasilMetode {
    let request_id = wajib_str(params, "requestId", "pair.reject")?;
    let device_id = ctx.registry.ubah(|dok| {
        let permintaan = larik(dok, "pendingDevices").iter()
            .find(|p| p.get("requestId").and_then(|v| v.as_str())
                == Some(&request_id)).cloned()?;
        if hanya_node
            && permintaan.get("role").and_then(|v| v.as_str()) != Some("node") {
            return None;
        }
        seksi_larik(dok, "pendingDevices").retain(|p|
            p.get("requestId").and_then(|v| v.as_str()) != Some(&request_id));
        if let Some(kode) = seksi_larik(dok, "pairCodes").iter_mut()
            .find(|k| k.get("requestId").and_then(|v| v.as_str())
                == Some(&request_id)) {
            kode["status"] = json!("rejected");
        }
        permintaan.get("deviceId").and_then(|v| v.as_str()).map(String::from)
    });
    let Some(device_id) = device_id else {
        return Err(galat("unknown requestId"));
    };
    ctx.registry.siarkan_operator(frame_event("device.pair.resolved", json!({
        "requestId": request_id, "deviceId": device_id,
        "decision": "rejected", "ts": sekarang_ms(),
    }), None));
    Ok(json!({
        "requestId": request_id, "deviceId": device_id,
        "nodeId": device_id, "rejected": true,
    }))
}

fn pair_remove(params: &Value, ctx: &KonteksProtokol,
               hanya_node: bool) -> HasilMetode {
    let kunci = if hanya_node { "nodeId" } else { "deviceId" };
    let device_id = wajib_str(params, kunci, "pair.remove")?;
    let ada = ctx.registry.ubah(|dok| {
        let sebelum = larik(dok, "pairedDevices").len();
        seksi_larik(dok, "pairedDevices").retain(|d|
            d.get("deviceId").and_then(|v| v.as_str()) != Some(&device_id));
        if hanya_node {
            seksi_objek(dok, "nodes").remove(&device_id);
            seksi_objek(dok, "pendingWork").remove(&device_id);
        }
        larik(dok, "pairedDevices").len() != sebelum
            || (hanya_node && node_dikenal(dok, &device_id))
    });
    if !ada && !hanya_node {
        return Err(galat("unknown deviceId"));
    }
    if hanya_node {
        Ok(json!({"nodeId": device_id, "removed": true}))
    } else {
        Ok(json!({"deviceId": device_id, "removed": true}))
    }
}

fn device_rename(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let device_id = wajib_str(params, "deviceId", "device.pair.rename")?;
    let label = wajib_str(params, "label", "device.pair.rename")?;
    if label.chars().count() > 64 {
        return Err(galat("device.pair.rename: label maks 64 karakter"));
    }
    let ada = ctx.registry.ubah(|dok| {
        match seksi_larik(dok, "pairedDevices").iter_mut()
            .find(|d| d.get("deviceId").and_then(|v| v.as_str()) == Some(&device_id)) {
            Some(p) => { p["operatorLabel"] = json!(label); true }
            None => false,
        }
    });
    if !ada { return Err(galat("unknown deviceId")); }
    Ok(json!({"deviceId": device_id, "label": label}))
}

fn device_token_rotate(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let device_id = wajib_str(params, "deviceId", "device.token.rotate")?;
    let role = wajib_str(params, "role", "device.token.rotate")?;
    let hasil = ctx.registry.ubah(|dok| {
        let perangkat = cari_perangkat(dok, &device_id)?.clone();
        let scopes = {
            let diminta = daftar_str(params.get("scopes"));
            if !diminta.is_empty() { diminta }
            else {
                let lama = perangkat.pointer(&format!("/tokens/{role}/scopes"));
                let dari_token = daftar_str(lama);
                if !dari_token.is_empty() { dari_token }
                else { daftar_str(perangkat.get("scopes")) }
            }
        };
        let token = terbitkan_token(dok, &device_id, &role, &scopes)?;
        Some((token, scopes))
    });
    let Some((token, scopes)) = hasil else {
        return Err(galat("unknown deviceId"));
    };
    Ok(json!({
        "deviceId": device_id, "role": role, "token": token,
        "scopes": scopes, "rotatedAtMs": sekarang_ms(),
        "tokenDelivery": "in-band",
    }))
}

fn device_token_revoke(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let device_id = wajib_str(params, "deviceId", "device.token.revoke")?;
    let role = wajib_str(params, "role", "device.token.revoke")?;
    let ada = ctx.registry.ubah(|dok| {
        let Some(perangkat) = seksi_larik(dok, "pairedDevices").iter_mut()
            .find(|d| d.get("deviceId").and_then(|v| v.as_str()) == Some(&device_id))
        else { return false };
        if let Some(token) = perangkat.pointer_mut(&format!("/tokens/{role}")) {
            if let Some(obj) = token.as_object_mut() {
                obj.remove("tokenHash");
                obj.insert("revokedAtMs".into(), json!(sekarang_ms()));
            }
            true
        } else { false }
    });
    if !ada { return Err(galat("unknown deviceId/role")); }
    Ok(json!({"deviceId": device_id, "role": role, "revoked": true}))
}

fn device_setup_code(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let config = ctx.registry.config.lock()
        .unwrap_or_else(|e| e.into_inner()).clone();
    let gateway_url = str_param(params, "publicUrl").map(String::from)
        .unwrap_or_else(|| format!("ws://{}:{}", config.gateway.host,
                                   config.gateway.port));
    let profil = str_param(params, "bootstrapProfile").unwrap_or("limited");
    let access = match profil {
        "node" | "voice-node" => "node",
        _ => "limited",
    };
    let setup_id = id_unik("setup");
    let bootstrap = token_acak();
    let expires = sekarang_ms() + 10 * 60 * 1000;
    ctx.registry.ubah(|dok| {
        seksi_larik(dok, "setupCodes").push(json!({
            "setupId": setup_id,
            "bootstrapTokenHash": sha256_hex(bootstrap.as_bytes()),
            "profile": profil, "access": access,
            "expiresAtMs": expires, "createdAtMs": sekarang_ms(),
        }));
    });
    let payload = json!({
        "url": gateway_url, "bootstrapToken": bootstrap,
        "expiresAtMs": expires,
    });
    let setup_code = base64url(payload.to_string().as_bytes());
    Ok(json!({
        "setupId": setup_id,
        "setupCode": setup_code,
        "gatewayUrl": gateway_url,
        "auth": if ctx.token.is_some() { "token" } else { "trusted-proxy" },
        "urlSource": if params.get("publicUrl").is_some() { "publicUrl" } else { "gateway.bind" },
        "access": access,
        "expiresAtMs": expires,
        "command": format!("monclaw node run --host {} --port {}",
                           config.gateway.host, config.gateway.port),
    }))
}

fn device_setup_status(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let setup_id = wajib_str(params, "setupId", "device.pair.setupStatus")?;
    Ok(ctx.registry.baca(|dok| {
        match larik(dok, "setupCodes").iter()
            .find(|s| s.get("setupId").and_then(|v| v.as_str()) == Some(&setup_id))
            .and_then(|s| s.get("completion").cloned()) {
            Some(completion) => json!({"completion": completion}),
            None => json!({}),
        }
    }))
}

fn device_pair_code(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let kode = wajib_str(params, "code", "device.pair.code")?
        .to_ascii_uppercase();
    let decision = str_param(params, "decision").map(String::from);
    let entri = ctx.registry.baca(|dok| larik(dok, "pairCodes").iter()
        .find(|k| k.get("code").and_then(|v| v.as_str()) == Some(&kode))
        .cloned());
    let Some(entri) = entri else {
        return Err(galat("unknown pairing code"));
    };
    if entri.get("expiresAtMs").and_then(|v| v.as_u64())
        .map(|exp| exp <= sekarang_ms()).unwrap_or(false)
        && entri.get("status").and_then(|v| v.as_str()) == Some("pending") {
        return Err(galat("pairing code expired"));
    }
    let request_id = entri.get("requestId").and_then(|v| v.as_str())
        .unwrap_or_default().to_string();
    if let Some(putusan) = &decision {
        let p = json!({"requestId": request_id});
        match putusan.as_str() {
            "approve" => { pair_approve(&p, ctx, false)?; }
            "reject" => { pair_reject(&p, ctx, false)?; }
            lain => return Err(galat(format!(
                "device.pair.code: decision tidak dikenal: {lain}"))),
        }
    }
    let segar = ctx.registry.baca(|dok| larik(dok, "pairCodes").iter()
        .find(|k| k.get("code").and_then(|v| v.as_str()) == Some(&kode))
        .cloned()).unwrap_or(entri);
    Ok(json!({
        "status": segar.get("status").cloned().unwrap_or_else(|| json!("pending")),
        "requestId": request_id,
        "code": kode,
        "deviceId": segar.get("deviceId").cloned().unwrap_or(Value::Null),
        "createdAtMs": segar.get("createdAtMs").cloned().unwrap_or(Value::Null),
        "expiresAtMs": segar.get("expiresAtMs").cloned().unwrap_or(Value::Null),
    }))
}

// ---------- exec approvals ----------

fn berkas_approvals(ctx: &KonteksProtokol, node_id: Option<&str>)
    -> (PathBuf, Value, bool) {
    let (jalur, file, ada) = ctx.registry.baca(|dok| {
        match node_id {
            None => (ctx.state_dir.join("exec-approvals.json"),
                     dok.get("execApprovals").cloned()
                         .unwrap_or_else(|| json!({"version": 1, "defaults": {}, "agents": {}})),
                     dok.get("execApprovals").is_some()),
            Some(id) => (ctx.state_dir.join(format!("exec-approvals-{id}.json")),
                          dok.pointer(&format!("/execApprovalsNode/{id}")).cloned()
                              .unwrap_or_else(|| json!({"version": 1, "defaults": {}, "agents": {}})),
                          dok.pointer(&format!("/execApprovalsNode/{id}")).is_some()),
        }
    });
    (jalur, file, ada)
}

fn exec_approvals_get(ctx: &KonteksProtokol, node_id: Option<&str>) -> HasilMetode {
    let (jalur, file, _ada) = berkas_approvals(ctx, node_id);
    Ok(json!({
        "path": jalur.display().to_string(),
        "exists": jalur.is_file(),
        "hash": hash_fnv(&file.to_string()),
        "file": file,
    }))
}

fn exec_approvals_set(params: &Value, ctx: &KonteksProtokol,
                      node_id: Option<&str>) -> HasilMetode {
    let file = params.get("file").cloned().unwrap_or_else(|| json!({
        "version": 1,
        "defaults": params.get("defaults").cloned().unwrap_or_else(|| json!({})),
        "agents": params.get("agents").cloned().unwrap_or_else(|| json!({})),
    }));
    if !file.is_object() {
        return Err(galat("exec.approvals.set: file harus objek"));
    }
    if let Some(base) = str_param(params, "baseHash") {
        let (_, sekarang_file, _) = berkas_approvals(ctx, node_id);
        if hash_fnv(&sekarang_file.to_string()) != base {
            return Err(galat("exec.approvals.set: baseHash tidak cocok (file berubah)"));
        }
    }
    ctx.registry.ubah(|dok| match node_id {
        None => { dok["execApprovals"] = file.clone(); }
        Some(id) => {
            seksi_objek(dok, "execApprovalsNode")
                .insert(id.to_string(), file.clone());
        }
    });
    // Cermin ke berkas approvals sebenarnya (0600) supaya perkakas
    // lain yang membaca exec-approvals.json melihat nilai yang sama.
    let (jalur, _, _) = berkas_approvals(ctx, node_id);
    if let Some(induk) = jalur.parent() {
        let _ = std::fs::create_dir_all(induk);
    }
    if let Ok(teks) = serde_json::to_string_pretty(&file) {
        let _ = monclaw_core::tulis_aman(&jalur, &(teks + "\n"));
    }
    exec_approvals_get(ctx, node_id)
}

fn tampilan_approval(a: &Value) -> Value { a.clone() }

fn approval_list(ctx: &KonteksProtokol) -> HasilMetode {
    let sekarang = sekarang_ms();
    let approvals: Vec<Value> = ctx.registry.baca(|dok|
        larik(dok, "approvals").iter()
            .filter(|a| a.get("status").and_then(|v| v.as_str()) == Some("pending")
                && a.get("expiresAtMs").and_then(|v| v.as_u64())
                    .map(|exp| exp > sekarang).unwrap_or(true))
            .map(tampilan_approval).collect());
    Ok(json!({"approvals": approvals}))
}

fn approval_get(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let id = wajib_str(params, "id", "exec.approval.get")?;
    ctx.registry.baca(|dok| larik(dok, "approvals").iter()
        .find(|a| a.get("id").and_then(|v| v.as_str()) == Some(&id))
        .map(|a| json!({"approval": tampilan_approval(a)}))
        .ok_or_else(|| galat(format!("unknown approval id: {id}"))))
}

fn approval_request(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let request = params.get("request").cloned().unwrap_or_else(|| params.clone());
    let command = request.get("command").and_then(|v| v.as_str())
        .filter(|s| !s.is_empty()).map(String::from)
        .ok_or_else(|| galat("exec.approval.request: command wajib ada"))?;
    let sekarang = sekarang_ms();
    let timeout_ms = params.get("timeoutMs").and_then(|v| v.as_u64())
        .or_else(|| request.get("timeoutMs").and_then(|v| v.as_u64()))
        .unwrap_or(5 * 60 * 1000);
    let approval = ctx.registry.ubah(|dok| {
        // Grant allow-always yang cocok menyelesaikan seketika.
        let grant_cocok = larik(dok, "grants").iter().any(|g|
            g.get("command").and_then(|v| v.as_str()) == Some(&command));
        let id = str_param(params, "id").map(String::from)
            .unwrap_or_else(|| id_unik("approval"));
        let mut approval = json!({
            "id": id,
            "kind": "exec",
            "request": request,
            "command": command,
            "status": if grant_cocok { "approved" } else { "pending" },
            "createdAtMs": sekarang,
            "expiresAtMs": sekarang + timeout_ms,
        });
        if grant_cocok {
            approval["decision"] = json!("allow-always");
            approval["resolvedAtMs"] = json!(sekarang);
        }
        seksi_larik(dok, "approvals").push(approval.clone());
        approval
    });
    if approval.get("status").and_then(|v| v.as_str()) == Some("pending") {
        ctx.registry.siarkan_operator(frame_event("exec.approval.requested",
            approval.clone(), None));
    }
    Ok(json!({
        "id": approval.get("id").cloned().unwrap_or(Value::Null),
        "status": approval.get("status").cloned().unwrap_or(Value::Null),
        "approval": approval,
    }))
}

fn approval_resolve(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let id = wajib_str(params, "id", "exec.approval.resolve")?;
    let decision = wajib_str(params, "decision", "exec.approval.resolve")?;
    if !matches!(decision.as_str(), "allow-once" | "allow-always" | "deny") {
        return Err(galat(format!(
            "exec.approval.resolve: decision tidak dikenal: {decision}")));
    }
    let hasil = ctx.registry.ubah(|dok| {
        let approval = seksi_larik(dok, "approvals").iter_mut()
            .find(|a| a.get("id").and_then(|v| v.as_str()) == Some(&id))?;
        if approval.get("status").and_then(|v| v.as_str()) != Some("pending") {
            return Some((false, approval.clone()));
        }
        let status = if decision == "deny" { "denied" } else { "approved" };
        approval["status"] = json!(status);
        approval["decision"] = json!(decision);
        approval["resolvedAtMs"] = json!(sekarang_ms());
        let salin = approval.clone();
        if decision == "allow-always" {
            let command = salin.get("command").cloned().unwrap_or(Value::Null);
            if !larik(dok, "grants").iter().any(|g|
                g.get("command") == Some(&command)) {
                seksi_larik(dok, "grants").push(json!({
                    "id": id_unik("grant"),
                    "command": command,
                    "agentId": salin.pointer("/request/agentId").cloned()
                        .unwrap_or(Value::Null),
                    "createdAtMs": sekarang_ms(),
                }));
            }
        }
        Some((true, salin))
    });
    let Some((berubah, approval)) = hasil else {
        return Err(galat(format!("unknown approval id: {id}")));
    };
    if berubah {
        ctx.registry.siarkan_operator(frame_event("exec.approval.resolved",
            approval.clone(), None));
    }
    Ok(json!({
        "ok": true, "id": id,
        "decision": approval.get("decision").cloned().unwrap_or(Value::Null),
        "status": approval.get("status").cloned().unwrap_or(Value::Null),
    }))
}

fn approval_wait(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let id = wajib_str(params, "id", "exec.approval.waitDecision")?;
    let timeout_ms = params.get("timeoutMs").and_then(|v| v.as_u64())
        .unwrap_or(0).min(120_000);
    let ada = ctx.registry.baca(|dok| larik(dok, "approvals").iter()
        .any(|a| a.get("id").and_then(|v| v.as_str()) == Some(&id)));
    if !ada {
        return Err(galat(format!("unknown approval id: {id}")));
    }
    let hasil = ctx.registry.tunggu(Duration::from_millis(timeout_ms), |dok| {
        larik(dok, "approvals").iter()
            .find(|a| a.get("id").and_then(|v| v.as_str()) == Some(&id))
            .filter(|a| a.get("status").and_then(|v| v.as_str()) != Some("pending"))
            .cloned()
    });
    match hasil {
        Some(a) => Ok(json!({
            "id": id,
            "decision": a.get("decision").cloned().unwrap_or(Value::Null),
            "status": a.get("status").cloned().unwrap_or(Value::Null),
        })),
        None => Ok(json!({"id": id, "decision": null, "status": "pending"})),
    }
}

fn grants_revoke(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let id = str_param(params, "id").or_else(|| str_param(params, "grantId"))
        .map(String::from)
        .ok_or_else(|| galat("exec.approval.grants.revoke: id wajib ada"))?;
    let ada = ctx.registry.ubah(|dok| {
        let sebelum = larik(dok, "grants").len();
        seksi_larik(dok, "grants").retain(|g|
            g.get("id").and_then(|v| v.as_str()) != Some(&id));
        larik(dok, "grants").len() != sebelum
    });
    if !ada { return Err(galat(format!("unknown grant id: {id}"))); }
    Ok(json!({"ok": true, "id": id, "revoked": true}))
}

// ---------- config ----------

fn gabung_dalam(dst: &mut Value, src: &Value) {
    match (dst, src) {
        (Value::Object(d), Value::Object(s)) => {
            for (k, v) in s {
                match d.get_mut(k) {
                    Some(ada) => gabung_dalam(ada, v),
                    None => { d.insert(k.clone(), v.clone()); }
                }
            }
        }
        (d, s) => { *d = s.clone(); }
    }
}

/// config.set (ganti penuh) / config.patch|apply (gabung dalam).
/// Params TS: {raw: "<json>", baseHash}; bentuk {config:{...}} /
/// {patch:{...}} juga diterima. Ditulis ke berkas config + config
/// bersama registry; putaran agen berikutnya memakai config baru
/// karena Agen dibuat per putaran dari ctx.config... (snapshot koneksi
/// lama tetap sampai reconnect — dicatat di laporan).
fn config_tulis(params: &Value, ctx: &KonteksProtokol,
                patch: bool) -> HasilMetode {
    let masukan: Value = if let Some(raw) = params.get("raw").and_then(|v| v.as_str()) {
        serde_json::from_str(raw)
            .map_err(|e| galat(format!("config: raw bukan JSON valid: {e}")))?
    } else if let Some(obj) = params.get("config").or_else(|| params.get("patch")) {
        obj.clone()
    } else {
        return Err(galat("config: raw/config/patch wajib ada"));
    };
    if !masukan.is_object() {
        return Err(galat("config: nilai harus objek JSON"));
    }
    if let Some(base) = str_param(params, "baseHash") {
        let sekarang = payload_config_get(ctx);
        if sekarang.get("hash").and_then(|v| v.as_str()) != Some(base) {
            return Err(galat("config: baseHash tidak cocok (config berubah)"));
        }
    }
    let mut config = ctx.registry.config.lock()
        .unwrap_or_else(|e| e.into_inner()).clone();
    let mut nilai = serde_json::to_value(&config).unwrap_or_else(|_| json!({}));
    if patch {
        gabung_dalam(&mut nilai, &masukan);
    } else {
        nilai = masukan;
    }
    config = serde_json::from_value(nilai)
        .map_err(|e| galat(format!("config tidak valid: {e}")))?;
    config.simpan_ke(&ctx.config_path)
        .map_err(|e| tidak_tersedia(format!("config gagal ditulis: {e}")))?;
    *ctx.registry.config.lock().unwrap_or_else(|e| e.into_inner()) = config;
    let mut hasil = payload_config_get(ctx);
    hasil["ok"] = json!(true);
    if patch {
        hasil["restartScheduled"] = json!(false);
    }
    Ok(hasil)
}

pub fn skema_config() -> Value {
    json!({
        "type": "object",
        "properties": {
            "agents": {"type": "object", "properties": {
                "model": {"type": "string"},
                "workspace": {"type": ["string", "null"]},
                "max_iterations": {"type": "integer", "minimum": 1},
                "fallback_models": {"type": "array", "items": {"type": "string"}},
            }},
            "models": {"type": "object", "properties": {
                "providers": {"type": "object", "additionalProperties": {
                    "type": "object", "properties": {
                        "base_url": {"type": ["string", "null"]},
                        "api_key_env": {"type": ["string", "null"]},
                        "models": {"type": "array", "items": {"type": "string"}},
                    }}},
            }},
            "gateway": {"type": "object", "properties": {
                "port": {"type": "integer", "minimum": 0, "maximum": 65535},
                "host": {"type": "string"},
                "token_env": {"type": ["string", "null"]},
                "ui_dir": {"type": ["string", "null"]},
            }},
            "tools": {"type": "object", "properties": {
                "exec_enabled": {"type": "boolean"},
                "exec_timeout_secs": {"type": "integer", "minimum": 1},
            }},
            "mcp_servers": {"type": "object"},
        },
    })
}

fn config_schema_lookup(params: &Value) -> HasilMetode {
    let jalur = str_param(params, "path").unwrap_or("");
    let mut skema = skema_config();
    if !jalur.is_empty() {
        for bagian in jalur.split('.') {
            let berikut = skema.pointer(&format!("/properties/{bagian}"))
                .cloned().unwrap_or(Value::Null);
            if berikut.is_null() {
                return Ok(json!({"path": jalur, "schema": null, "found": false}));
            }
            skema = berikut;
        }
    }
    Ok(json!({"path": jalur, "schema": skema, "found": true}))
}

// ---------- agents ----------

pub(crate) fn workspace_utama(ctx: &KonteksProtokol) -> PathBuf {
    let config = ctx.registry.config.lock()
        .unwrap_or_else(|e| e.into_inner()).clone();
    config.agents.workspace.map(PathBuf::from)
        .unwrap_or_else(|| ctx.state_dir.join("workspace"))
}

pub(crate) fn daftar_agen(ctx: &KonteksProtokol) -> Vec<Value> {
    let config = ctx.registry.config.lock()
        .unwrap_or_else(|e| e.into_inner()).clone();
    let mut agen = vec![json!({
        "id": AGEN_BAWAAN,
        "name": "MonClaw",
        "identity": {"name": "MonClaw"},
        "workspace": workspace_utama(ctx).display().to_string(),
        "model": {"primary": config.agents.model,
                  "fallbacks": config.agents.fallback_models},
        "isDefault": true,
    })];
    for ekstra in ctx.registry.baca(|dok| larik(dok, "agents").to_vec()) {
        agen.push(ekstra);
    }
    agen
}

fn agents_list(ctx: &KonteksProtokol) -> HasilMetode {
    Ok(json!({
        "defaultId": AGEN_BAWAAN,
        "mainKey": "main",
        "scope": "per-sender",
        "agents": daftar_agen(ctx),
    }))
}

pub(crate) fn slug(nama: &str) -> String {
    let s: String = nama.to_ascii_lowercase().chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() { "agen".into() } else { s }
}

fn agents_create(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let nama = wajib_str(params, "name", "agents.create")?;
    let config = ctx.registry.config.lock()
        .unwrap_or_else(|e| e.into_inner()).clone();
    let hasil = ctx.registry.ubah(|dok| {
        let dasar = slug(&nama);
        let mut id = dasar.clone();
        let mut n = 2;
        while id == AGEN_BAWAAN || larik(dok, "agents").iter()
            .any(|a| a.get("id").and_then(|v| v.as_str()) == Some(&id)) {
            id = format!("{dasar}-{n}");
            n += 1;
        }
        let workspace = str_param(params, "workspace").map(String::from)
            .unwrap_or_else(|| ctx.state_dir.join("agents").join(&id)
                .join("workspace").display().to_string());
        let agen = json!({
            "id": id,
            "name": nama,
            "identity": {"name": nama},
            "workspace": workspace,
            "model": {"primary": str_param(params, "model")
                .unwrap_or(&config.agents.model), "fallbacks": []},
            "createdAtMs": sekarang_ms(),
        });
        seksi_larik(dok, "agents").push(agen.clone());
        agen
    });
    if let Some(ws) = hasil.get("workspace").and_then(|v| v.as_str()) {
        let _ = std::fs::create_dir_all(ws);
    }
    Ok(json!({
        "ok": true,
        "agentId": hasil.get("id").cloned().unwrap_or(Value::Null),
        "agent": hasil,
    }))
}

fn agents_update(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let agent_id = wajib_str(params, "agentId", "agents.update")?;
    if agent_id == AGEN_BAWAAN {
        // Agen utama = config; nama/model diubah lewat config.
        let mut config = ctx.registry.config.lock()
            .unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(model) = str_param(params, "model") {
            config.agents.model = model.to_string();
        }
        if let Some(ws) = str_param(params, "workspace") {
            config.agents.workspace = Some(ws.to_string());
        }
        config.simpan_ke(&ctx.config_path).map_err(galat)?;
        *ctx.registry.config.lock().unwrap_or_else(|e| e.into_inner()) = config;
        return Ok(json!({"ok": true, "agentId": agent_id,
                         "agent": daftar_agen(ctx)[0].clone()}));
    }
    let hasil = ctx.registry.ubah(|dok| {
        let agen = seksi_larik(dok, "agents").iter_mut()
            .find(|a| a.get("id").and_then(|v| v.as_str()) == Some(&agent_id))?;
        if let Some(nama) = str_param(params, "name") {
            agen["name"] = json!(nama);
            agen["identity"] = json!({"name": nama});
        }
        if let Some(model) = str_param(params, "model") {
            agen["model"] = json!({"primary": model, "fallbacks": []});
        }
        if let Some(ws) = str_param(params, "workspace") {
            agen["workspace"] = json!(ws);
        }
        Some(agen.clone())
    });
    match hasil {
        Some(agen) => Ok(json!({"ok": true, "agentId": agent_id, "agent": agen})),
        None => Err(galat(format!("unknown agentId: {agent_id}"))),
    }
}

fn agents_delete(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let agent_id = wajib_str(params, "agentId", "agents.delete")?;
    if agent_id == AGEN_BAWAAN {
        return Err(galat("agents.delete: agen utama tidak bisa dihapus"));
    }
    let ada = ctx.registry.ubah(|dok| {
        let sebelum = larik(dok, "agents").len();
        seksi_larik(dok, "agents").retain(|a|
            a.get("id").and_then(|v| v.as_str()) != Some(&agent_id));
        larik(dok, "agents").len() != sebelum
    });
    if !ada { return Err(galat(format!("unknown agentId: {agent_id}"))); }
    // Berkas workspace sengaja tidak dihapus (data pengguna).
    Ok(json!({"ok": true, "agentId": agent_id, "deleted": true}))
}

pub(crate) fn workspace_agen(params: &Value, ctx: &KonteksProtokol)
    -> Result<(String, PathBuf), Galat> {
    let agent_id = str_param(params, "agentId").unwrap_or(AGEN_BAWAAN).to_string();
    let agen = daftar_agen(ctx).into_iter()
        .find(|a| a.get("id").and_then(|v| v.as_str()) == Some(&agent_id))
        .ok_or_else(|| galat(format!("unknown agentId: {agent_id}")))?;
    let ws = agen.get("workspace").and_then(|v| v.as_str())
        .map(PathBuf::from).unwrap_or_else(|| workspace_utama(ctx));
    Ok((agent_id, ws))
}

const BERKAS_BOOTSTRAP: &[&str] = &[
    "AGENTS.md", "SOUL.md", "IDENTITY.md", "USER.md", "BOOTSTRAP.md",
    "MEMORY.md", "HEARTBEAT.md", "TOOLS.md",
];

fn agents_files_list(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let (agent_id, ws) = workspace_agen(params, ctx)?;
    let mut berkas: Vec<Value> = Vec::new();
    let mut terlihat: Vec<String> = Vec::new();
    if let Ok(entri) = std::fs::read_dir(&ws) {
        for e in entri.flatten() {
            if !e.path().is_file() { continue; }
            let nama = e.file_name().to_string_lossy().to_string();
            let meta = e.metadata().ok();
            berkas.push(json!({
                "name": nama,
                "path": e.path().display().to_string(),
                "missing": false,
                "size": meta.as_ref().map(|m| m.len()),
                "updatedAtMs": meta.and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_millis() as u64),
            }));
            terlihat.push(nama);
        }
    }
    for nama in BERKAS_BOOTSTRAP {
        if !terlihat.iter().any(|n| n == nama) {
            berkas.push(json!({
                "name": nama, "path": ws.join(nama).display().to_string(),
                "missing": true,
            }));
        }
    }
    berkas.sort_by(|a, b| a.get("name").and_then(|v| v.as_str())
        .cmp(&b.get("name").and_then(|v| v.as_str())));
    Ok(json!({
        "agentId": agent_id,
        "workspace": ws.display().to_string(),
        "files": berkas,
    }))
}

fn nama_berkas_aman(params: &Value, metode: &str) -> Result<String, Galat> {
    let nama = wajib_str(params, "name", metode)?;
    if nama.contains('/') || nama.contains('\\') || nama.contains("..") {
        return Err(galat(format!("{metode}: name tidak valid")));
    }
    Ok(nama)
}

fn agents_files_get(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let (agent_id, ws) = workspace_agen(params, ctx)?;
    let nama = nama_berkas_aman(params, "agents.files.get")?;
    let jalur = ws.join(&nama);
    let isi = std::fs::read_to_string(&jalur).ok();
    Ok(json!({
        "ok": true, "agentId": agent_id, "name": nama,
        "path": jalur.display().to_string(),
        "exists": isi.is_some(), "missing": isi.is_none(),
        "content": isi.unwrap_or_default(),
    }))
}

fn agents_files_set(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let (agent_id, ws) = workspace_agen(params, ctx)?;
    let nama = nama_berkas_aman(params, "agents.files.set")?;
    let isi = params.get("content").and_then(|v| v.as_str())
        .ok_or_else(|| galat("agents.files.set: content wajib ada"))?;
    std::fs::create_dir_all(&ws).map_err(|e| galat(e.to_string()))?;
    let jalur = ws.join(&nama);
    std::fs::write(&jalur, isi).map_err(|e| galat(e.to_string()))?;
    Ok(json!({
        "ok": true, "agentId": agent_id, "name": nama,
        "path": jalur.display().to_string(), "size": isi.len(),
    }))
}

fn agent_identity(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let agent_id = str_param(params, "agentId").unwrap_or(AGEN_BAWAAN);
    let agen = daftar_agen(ctx).into_iter()
        .find(|a| a.get("id").and_then(|v| v.as_str()) == Some(agent_id))
        .ok_or_else(|| galat(format!("unknown agentId: {agent_id}")))?;
    Ok(json!({
        "agentId": agent_id,
        "name": agen.get("name").cloned().unwrap_or_else(|| json!("MonClaw")),
        "identity": agen.get("identity").cloned()
            .unwrap_or_else(|| json!({"name": "MonClaw"})),
    }))
}

// ---------- sessions lanjutan ----------

pub(crate) fn kunci_param(params: &Value, metode: &str) -> Result<String, Galat> {
    str_param(params, "key").or_else(|| str_param(params, "sessionKey"))
        .map(String::from)
        .ok_or_else(|| galat(format!("{metode}: key wajib ada")))
}

fn baris_dengan_meta(ctx: &KonteksProtokol, kunci: &str) -> Option<Value> {
    let id = kunci_ke_id_sesi(kunci);
    let config = ctx.registry.config.lock()
        .unwrap_or_else(|e| e.into_inner()).clone();
    let info = daftar_sesi(&ctx.state_dir).into_iter().find(|s| s.id == id)?;
    let mut baris = baris_sesi(&info, &config);
    if let Some(meta) = ctx.registry.baca(|dok|
        dok.pointer(&format!("/sessionMeta/{}", id_sesi_ke_kunci(&id))).cloned()) {
        if let (Some(dst), Some(src)) = (baris.as_object_mut(), meta.as_object()) {
            for (k, v) in src { dst.insert(k.clone(), v.clone()); }
        }
    }
    Some(baris)
}

fn sessions_get(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let kunci = kunci_param(params, "sessions.get")?;
    baris_dengan_meta(ctx, &kunci)
        .ok_or_else(|| galat(format!("unknown session key: {kunci}")))
}

fn sessions_resolve(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let kunci = kunci_param(params, "sessions.resolve")?;
    let id = kunci_ke_id_sesi(&kunci);
    Ok(json!({
        "ok": true,
        "key": id_sesi_ke_kunci(&id),
        "sessionId": id,
        "agentId": AGEN_BAWAAN,
        "exists": Sesi::jalur(&ctx.state_dir, &id).is_file() || id == "utama",
    }))
}

fn sessions_preview(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let kunci = kunci_param(params, "sessions.preview")?;
    let id = kunci_ke_id_sesi(&kunci);
    let sesi = Sesi::muat(&ctx.state_dir, &id);
    let batas = params.get("limit").and_then(|v| v.as_u64())
        .unwrap_or(10) as usize;
    let mut pesan = pesan_ke_json(&sesi);
    if pesan.len() > batas { pesan.drain(..pesan.len() - batas); }
    Ok(json!({
        "key": id_sesi_ke_kunci(&id), "sessionId": id,
        "items": pesan.clone(), "messages": pesan,
    }))
}

fn sessions_patch(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let kunci = kunci_param(params, "sessions.patch")?;
    let id = kunci_ke_id_sesi(&kunci);
    let kunci_penuh = id_sesi_ke_kunci(&id);
    ctx.registry.ubah(|dok| {
        let meta = seksi_objek(dok, "sessionMeta");
        let entri = meta.entry(kunci_penuh.clone())
            .or_insert_with(|| json!({}));
        for bidang in ["label", "model", "modelProvider", "thinkingLevel",
                       "verboseLevel", "reasoningLevel", "elevatedLevel",
                       "groupId", "pinned"] {
            if let Some(v) = params.get(bidang) {
                entri[bidang] = v.clone();
            }
        }
        entri["updatedAt"] = json!(sekarang_ms());
    });
    // Pastikan berkas sesi ada supaya barisnya muncul di list.
    let sesi = Sesi::muat(&ctx.state_dir, &id);
    let _ = sesi.simpan(&ctx.state_dir);
    ctx.registry.siarkan_operator(frame_event("sessions.changed", json!({
        "sessionKey": kunci_penuh, "reason": "patch", "ts": sekarang_ms(),
    }), None));
    let mut baris = baris_dengan_meta(ctx, &kunci_penuh)
        .unwrap_or_else(|| json!({"key": kunci_penuh}));
    baris["ok"] = json!(true);
    Ok(baris)
}

fn sessions_send(params: &Value, ctx: &KonteksProtokol,
                 sesi: &mut SesiProtokol) -> HasilMetode {
    let kunci = kunci_param(params, "sessions.send")?;
    let pesan = wajib_str(params, "message", "sessions.send")?;
    let run_id = str_param(params, "idempotencyKey").map(String::from)
        .unwrap_or_else(|| id_unik("run"));
    sesi.mulai_chat(ctx, &kunci, &pesan, &run_id);
    Ok(json!({
        "ok": true, "key": kunci, "runId": run_id, "status": "started",
    }))
}

fn sessions_compact(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let kunci = kunci_param(params, "sessions.compact")?;
    let id = kunci_ke_id_sesi(&kunci);
    let maks = params.get("maxMessages").and_then(|v| v.as_u64())
        .unwrap_or(20).max(2) as usize;
    let mut sesi = Sesi::muat(&ctx.state_dir, &id);
    let sebelum = sesi.messages.len();
    let sistem: Vec<Pesan> = sesi.messages.iter()
        .filter(|m| m.role == Peran::System).cloned().collect();
    let mut sisanya: Vec<Pesan> = sesi.messages.iter()
        .filter(|m| m.role != Peran::System).cloned().collect();
    if sisanya.len() > maks {
        sisanya.drain(..sisanya.len() - maks);
    }
    sesi.messages = [sistem, sisanya].concat();
    let sesudah = sesi.messages.len();
    sesi.simpan(&ctx.state_dir).map_err(galat)?;
    Ok(json!({
        "ok": true, "key": id_sesi_ke_kunci(&id),
        "compacted": sebelum.saturating_sub(sesudah),
        "before": sebelum, "after": sesudah,
    }))
}

fn sessions_cleanup(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let maks_umur_ms = params.get("maxAgeMs").and_then(|v| v.as_u64())
        .or_else(|| params.get("olderThanMs").and_then(|v| v.as_u64()))
        .unwrap_or(30 * 24 * 3600 * 1000);
    let sekarang = sekarang_ms();
    let mut terhapus: Vec<String> = Vec::new();
    for info in daftar_sesi(&ctx.state_dir) {
        if info.id == "utama" { continue; }
        let kosong = info.sesi.messages.iter()
            .all(|m| m.role == Peran::System);
        if kosong && sekarang.saturating_sub(info.diubah_ms) > maks_umur_ms
            && std::fs::remove_file(Sesi::jalur(&ctx.state_dir, &info.id)).is_ok() {
            terhapus.push(id_sesi_ke_kunci(&info.id));
        }
    }
    Ok(json!({"ok": true, "deleted": terhapus, "count": terhapus.len()}))
}

fn sessions_search(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let kueri = wajib_str(params, "query", "sessions.search")?
        .to_ascii_lowercase();
    let batas = params.get("limit").and_then(|v| v.as_u64())
        .unwrap_or(20) as usize;
    let mut hasil: Vec<Value> = Vec::new();
    for info in daftar_sesi(&ctx.state_dir) {
        for pesan in &info.sesi.messages {
            if pesan.role == Peran::System { continue; }
            if pesan.content.to_ascii_lowercase().contains(&kueri) {
                hasil.push(json!({
                    "key": id_sesi_ke_kunci(&info.id),
                    "sessionId": info.id,
                    "role": match pesan.role {
                        Peran::User => "user",
                        Peran::Assistant => "assistant",
                        _ => "toolResult",
                    },
                    "snippet": pesan.content.chars().take(200).collect::<String>(),
                    "updatedAt": info.diubah_ms,
                }));
                if hasil.len() >= batas { break; }
            }
        }
        if hasil.len() >= batas { break; }
    }
    Ok(json!({"results": hasil, "count": hasil.len()}))
}

/// Perkiraan token kasar dari panjang teks (gateway Rust belum mencatat
/// usage provider per putaran) — missingCostEntries menandai itu.
fn perkiraan_token(sesi: &Sesi) -> (u64, u64) {
    let mut masuk = 0u64;
    let mut keluar = 0u64;
    for m in &sesi.messages {
        let token = (m.content.chars().count() as u64) / 4;
        match m.role {
            Peran::User | Peran::System | Peran::Tool => masuk += token,
            Peran::Assistant => keluar += token,
        }
    }
    (masuk, keluar)
}

fn sessions_usage(ctx: &KonteksProtokol) -> HasilMetode {
    let daftar = daftar_sesi(&ctx.state_dir);
    let (mut total_in, mut total_out, mut total_pesan, mut total_tool) =
        (0u64, 0u64, 0u64, 0u64);
    let sessions: Vec<Value> = daftar.iter().map(|info| {
        let (masuk, keluar) = perkiraan_token(&info.sesi);
        total_in += masuk;
        total_out += keluar;
        total_pesan += info.sesi.messages.iter()
            .filter(|m| m.role != Peran::System).count() as u64;
        total_tool += info.sesi.messages.iter()
            .map(|m| m.tool_calls.len() as u64).sum::<u64>();
        json!({
            "key": id_sesi_ke_kunci(&info.id),
            "sessionId": info.id,
            "updatedAt": info.diubah_ms,
            "usage": {
                "input": masuk, "output": keluar,
                "totalTokens": masuk + keluar, "totalCost": 0,
            },
        })
    }).collect();
    Ok(json!({
        "updatedAt": sekarang_ms(),
        "startDate": null, "endDate": null,
        "sessions": sessions,
        "totals": {
            "input": total_in, "output": total_out,
            "cacheRead": 0, "cacheWrite": 0,
            "totalTokens": total_in + total_out, "totalCost": 0,
            "inputCost": 0, "outputCost": 0,
            "cacheReadCost": 0, "cacheWriteCost": 0,
            "missingCostEntries": total_pesan,
        },
        "aggregates": {
            "messages": {"total": total_pesan},
            "tools": {"totalCalls": total_tool},
        },
    }))
}

fn sessions_usage_timeseries(ctx: &KonteksProtokol) -> HasilMetode {
    // Satu titik per hari (UTC) dari updatedAt sesi.
    let mut per_hari: std::collections::BTreeMap<u64, (u64, u64)> =
        std::collections::BTreeMap::new();
    for info in daftar_sesi(&ctx.state_dir) {
        let hari = info.diubah_ms / 86_400_000 * 86_400_000;
        let (masuk, keluar) = perkiraan_token(&info.sesi);
        let entri = per_hari.entry(hari).or_insert((0, 0));
        entri.0 += masuk;
        entri.1 += keluar;
    }
    let points: Vec<Value> = per_hari.into_iter().map(|(ts, (i, o))| json!({
        "ts": ts, "input": i, "output": o, "totalTokens": i + o,
        "totalCost": 0,
    })).collect();
    Ok(json!({"updatedAt": sekarang_ms(), "points": points}))
}

fn sessions_usage_logs(ctx: &KonteksProtokol) -> HasilMetode {
    let entries: Vec<Value> = daftar_sesi(&ctx.state_dir).iter().map(|info| {
        let (masuk, keluar) = perkiraan_token(&info.sesi);
        json!({
            "ts": info.diubah_ms,
            "key": id_sesi_ke_kunci(&info.id),
            "sessionId": info.id,
            "input": masuk, "output": keluar,
            "totalTokens": masuk + keluar, "totalCost": 0,
        })
    }).collect();
    Ok(json!({"updatedAt": sekarang_ms(), "entries": entries}))
}

fn groups_put(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let nama = wajib_str(params, "name", "sessions.groups.put")?;
    let grup = ctx.registry.ubah(|dok| {
        let id = str_param(params, "id").map(String::from)
            .unwrap_or_else(|| slug(&nama));
        let mut grup = json!({
            "id": id, "name": nama,
            "sessionKeys": daftar_str(params.get("sessionKeys")),
            "updatedAtMs": sekarang_ms(),
        });
        let daftar = seksi_larik(dok, "sessionGroups");
        match daftar.iter_mut()
            .find(|g| g.get("id").and_then(|v| v.as_str()) == Some(&id)) {
            Some(lama) => {
                if grup.get("sessionKeys").and_then(|v| v.as_array())
                    .map(|a| a.is_empty()).unwrap_or(true) {
                    grup["sessionKeys"] = lama.get("sessionKeys").cloned()
                        .unwrap_or_else(|| json!([]));
                }
                *lama = grup.clone();
            }
            None => daftar.push(grup.clone()),
        }
        grup
    });
    Ok(json!({"ok": true, "group": grup}))
}

fn groups_delete(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let id = wajib_str(params, "id", "sessions.groups.delete")?;
    let ada = ctx.registry.ubah(|dok| {
        let sebelum = larik(dok, "sessionGroups").len();
        seksi_larik(dok, "sessionGroups").retain(|g|
            g.get("id").and_then(|v| v.as_str()) != Some(&id));
        larik(dok, "sessionGroups").len() != sebelum
    });
    if !ada { return Err(galat(format!("unknown group id: {id}"))); }
    Ok(json!({"ok": true, "id": id, "deleted": true}))
}

fn groups_rename(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let id = wajib_str(params, "id", "sessions.groups.rename")?;
    let nama = wajib_str(params, "name", "sessions.groups.rename")?;
    let hasil = ctx.registry.ubah(|dok| {
        let grup = seksi_larik(dok, "sessionGroups").iter_mut()
            .find(|g| g.get("id").and_then(|v| v.as_str()) == Some(&id))?;
        grup["name"] = json!(nama);
        if let Some(keys) = params.get("sessionKeys") {
            grup["sessionKeys"] = keys.clone();
        }
        grup["updatedAtMs"] = json!(sekarang_ms());
        Some(grup.clone())
    });
    match hasil {
        Some(grup) => Ok(json!({"ok": true, "group": grup})),
        None => Err(galat(format!("unknown group id: {id}"))),
    }
}

fn chat_metadata(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let kunci = kunci_param(params, "chat.metadata")?;
    let id = kunci_ke_id_sesi(&kunci);
    let sesi = Sesi::muat(&ctx.state_dir, &id);
    let config = ctx.registry.config.lock()
        .unwrap_or_else(|e| e.into_inner()).clone();
    let (provider, model) = pisah_model(&config.agents.model);
    Ok(json!({
        "sessionKey": id_sesi_ke_kunci(&id),
        "sessionId": id,
        "agentId": AGEN_BAWAAN,
        "model": model, "modelProvider": provider,
        "messageCount": sesi.messages.iter()
            .filter(|m| m.role != Peran::System).count(),
        "hasActiveRun": false,
        "defaults": {"model": model, "modelProvider": provider},
    }))
}

fn chat_message_get(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let kunci = kunci_param(params, "chat.message.get")?;
    let id = kunci_ke_id_sesi(&kunci);
    let sesi = Sesi::muat(&ctx.state_dir, &id);
    let pesan = pesan_ke_json(&sesi);
    let indeks = params.get("index").and_then(|v| v.as_u64())
        .map(|i| i as usize)
        .or_else(|| str_param(params, "messageId")
            .and_then(|m| m.parse::<usize>().ok()));
    match indeks.and_then(|i| pesan.get(i).cloned()) {
        Some(p) => Ok(json!({
            "sessionKey": id_sesi_ke_kunci(&id), "message": p,
        })),
        None => Err(galat("chat.message.get: pesan tidak ditemukan")),
    }
}

fn chat_inject(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let kunci = kunci_param(params, "chat.inject")?;
    let teks = wajib_str(params, "message", "chat.inject")?;
    let id = kunci_ke_id_sesi(&kunci);
    let mut sesi = Sesi::muat(&ctx.state_dir, &id);
    sesi.messages.push(match str_param(params, "role") {
        Some("user") => Pesan::pengguna(teks),
        _ => Pesan::asisten(teks),
    });
    sesi.simpan(&ctx.state_dir).map_err(galat)?;
    ctx.registry.siarkan_operator(frame_event("sessions.changed", json!({
        "sessionKey": id_sesi_ke_kunci(&id), "reason": "inject",
        "ts": sekarang_ms(),
    }), None));
    Ok(json!({"ok": true, "sessionKey": id_sesi_ke_kunci(&id)}))
}

// ---------- cron (berkas extensions: <state>/cron.json) ----------

#[derive(Clone)]
struct TugasCron {
    id: String,
    expr: String,
    prompt: String,
    enabled: bool,
    last_run: Option<u64>,
}

fn muat_cron(ctx: &KonteksProtokol) -> Vec<TugasCron> {
    let jalur = ctx.state_dir.join("cron.json");
    let Ok(teks) = std::fs::read_to_string(&jalur) else { return Vec::new() };
    let Ok(nilai) = serde_json::from_str::<Value>(&teks) else { return Vec::new() };
    let larik = if nilai.is_array() { nilai }
        else { nilai.get("tugas").or_else(|| nilai.get("jobs"))
            .cloned().unwrap_or_else(|| json!([])) };
    larik.as_array().map(|a| a.iter().filter_map(|t| Some(TugasCron {
        id: t.get("id")?.as_str()?.to_string(),
        expr: t.get("expr")?.as_str()?.to_string(),
        prompt: t.get("prompt")?.as_str()?.to_string(),
        enabled: t.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true),
        last_run: t.get("last_run").and_then(|v| v.as_u64()),
    })).collect()).unwrap_or_default()
}

fn simpan_cron(ctx: &KonteksProtokol, tugas: &[TugasCron]) -> Result<(), Galat> {
    std::fs::create_dir_all(&ctx.state_dir).map_err(|e| galat(e.to_string()))?;
    let nilai: Vec<Value> = tugas.iter().map(|t| {
        let mut v = json!({
            "id": t.id, "expr": t.expr, "prompt": t.prompt,
            "enabled": t.enabled,
        });
        if let Some(last) = t.last_run { v["last_run"] = json!(last); }
        v
    }).collect();
    monclaw_core::tulis_aman(&ctx.state_dir.join("cron.json"),
        &(serde_json::to_string_pretty(&nilai).map_err(|e| galat(e.to_string()))? + "\n"))
        .map_err(galat)
}

/// Urai satu bidang cron ("*", "*/5", "1,15", "1-5") jadi himpunan nilai.
fn bidang_cron(bidang: &str, min: u64, maks: u64) -> Option<Vec<u64>> {
    let mut hasil = Vec::new();
    for bagian in bidang.split(',') {
        let (rentang, langkah) = match bagian.split_once('/') {
            Some((r, s)) => (r, s.parse::<u64>().ok().filter(|n| *n > 0)?),
            None => (bagian, 1),
        };
        let (awal, akhir) = if rentang == "*" {
            (min, maks)
        } else if let Some((a, b)) = rentang.split_once('-') {
            (a.parse().ok()?, b.parse().ok()?)
        } else {
            let v: u64 = rentang.parse().ok()?;
            (v, v)
        };
        if awal < min || akhir > maks || awal > akhir { return None; }
        let mut v = awal;
        while v <= akhir {
            hasil.push(v);
            v += langkah;
        }
    }
    hasil.sort_unstable();
    hasil.dedup();
    Some(hasil)
}

/// Kejadian cron berikutnya (unix detik, UTC) setelah `dari`.
/// Hari minggu 0 dan 7 sama-sama Minggu; aturan dom/dow OR seperti cron.
fn cron_berikutnya(expr: &str, dari_detik: u64) -> Option<u64> {
    let bidang: Vec<&str> = expr.split_whitespace().collect();
    if bidang.len() != 5 { return None; }
    let menit = bidang_cron(bidang[0], 0, 59)?;
    let jam = bidang_cron(bidang[1], 0, 23)?;
    let tanggal = bidang_cron(bidang[2], 1, 31)?;
    let bulan = bidang_cron(bidang[3], 1, 12)?;
    let mut hari = bidang_cron(bidang[4], 0, 7)?;
    if hari.contains(&7) && !hari.contains(&0) { hari.push(0); }
    let dom_bebas = bidang[2] == "*";
    let dow_bebas = bidang[4] == "*";
    // Pindai per menit sampai 366 hari.
    let mut t = (dari_detik / 60 + 1) * 60;
    let batas = dari_detik + 366 * 86_400;
    while t <= batas {
        let hari_ke = t / 86_400;
        let (tahun, bln, tgl) = sipil_dari_hari(hari_ke as i64);
        let _ = tahun;
        let dow = (hari_ke + 4) % 7; // 1970-01-01 Kamis
        let cocok_tanggal = tanggal.contains(&tgl);
        let cocok_hari = hari.contains(&dow);
        let cocok_hari_ini = match (dom_bebas, dow_bebas) {
            (true, true) => true,
            (true, false) => cocok_hari,
            (false, true) => cocok_tanggal,
            (false, false) => cocok_tanggal || cocok_hari,
        };
        if bulan.contains(&bln) && cocok_hari_ini
            && jam.contains(&((t % 86_400) / 3600))
            && menit.contains(&((t % 3600) / 60)) {
            return Some(t);
        }
        t += 60;
    }
    None
}

/// Hari sejak epoch -> (tahun, bulan, tanggal) (algoritma Hinnant).
fn sipil_dari_hari(z: i64) -> (i64, u64, u64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn tampilan_cron(t: &TugasCron) -> Value {
    let sekarang_detik = sekarang_ms() / 1000;
    json!({
        "id": t.id,
        "name": t.id,
        "enabled": t.enabled,
        "schedule": {"kind": "cron", "expr": t.expr, "tz": "UTC"},
        "sessionTarget": "isolated",
        "wakeMode": "now",
        "payload": {"kind": "agentTurn", "message": t.prompt},
        "state": {
            "nextRunAtMs": if t.enabled {
                cron_berikutnya(&t.expr, sekarang_detik)
                    .map(|s| json!(s * 1000)).unwrap_or(Value::Null)
            } else { Value::Null },
            "lastRunAtMs": t.last_run.map(|s| json!(s * 1000))
                .unwrap_or(Value::Null),
        },
    })
}

fn cron_list(params: &Value, ctx: &KonteksProtokol,
             hanya_nonaktif: bool) -> HasilMetode {
    let semua = muat_cron(ctx);
    let tampil = params.get("includeDisabled").and_then(|v| v.as_bool())
        .unwrap_or(true);
    let jobs: Vec<Value> = semua.iter()
        .filter(|t| if hanya_nonaktif { !t.enabled }
                     else { tampil || t.enabled })
        .map(tampilan_cron).collect();
    Ok(json!({"jobs": jobs, "total": jobs.len(), "hasMore": false}))
}

fn cron_status(ctx: &KonteksProtokol) -> HasilMetode {
    let semua = muat_cron(ctx);
    let sekarang_detik = sekarang_ms() / 1000;
    let berikut = semua.iter().filter(|t| t.enabled)
        .filter_map(|t| cron_berikutnya(&t.expr, sekarang_detik))
        .min();
    Ok(json!({
        "enabled": true,
        "triggersEnabled": true,
        "jobs": semua.len(),
        "nextWakeAtMs": berikut.map(|s| json!(s * 1000)).unwrap_or(Value::Null),
    }))
}

fn cron_id_param(params: &Value, metode: &str) -> Result<String, Galat> {
    str_param(params, "id").or_else(|| str_param(params, "jobId"))
        .map(String::from)
        .ok_or_else(|| galat(format!("{metode}: id wajib ada")))
}

fn cron_get(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let id = cron_id_param(params, "cron.get")?;
    muat_cron(ctx).iter().find(|t| t.id == id)
        .map(|t| json!({"job": tampilan_cron(t)}))
        .ok_or_else(|| galat(format!("unknown cron job id: {id}")))
}

/// Baca expr+prompt dari bentuk TS {schedule:{expr},payload:{message}}
/// maupun bentuk sederhana {expr,prompt}.
fn cron_dari_params(params: &Value, dasar: Option<&TugasCron>)
    -> Result<(String, String, String, bool), Galat> {
    let expr = params.pointer("/schedule/expr").and_then(|v| v.as_str())
        .or_else(|| str_param(params, "expr"))
        .map(String::from)
        .or_else(|| dasar.map(|d| d.expr.clone()))
        .ok_or_else(|| galat("cron: schedule.expr wajib ada"))?;
    if cron_berikutnya(&expr, sekarang_ms() / 1000).is_none()
        && bidang_cron(expr.split_whitespace().next().unwrap_or(""), 0, 59).is_none() {
        return Err(galat(format!("cron: ekspresi tidak valid: {expr}")));
    }
    if expr.split_whitespace().count() != 5 {
        return Err(galat(format!("cron: ekspresi harus 5 bidang: {expr}")));
    }
    let prompt = params.pointer("/payload/message").and_then(|v| v.as_str())
        .or_else(|| str_param(params, "prompt"))
        .or_else(|| str_param(params, "message"))
        .map(String::from)
        .or_else(|| dasar.map(|d| d.prompt.clone()))
        .ok_or_else(|| galat("cron: payload.message wajib ada"))?;
    let nama = str_param(params, "name").map(String::from)
        .or_else(|| dasar.map(|d| d.id.clone()))
        .unwrap_or_else(|| id_unik("cron"));
    let enabled = params.get("enabled").and_then(|v| v.as_bool())
        .or_else(|| dasar.map(|d| d.enabled)).unwrap_or(true);
    Ok((slug(&nama), expr, prompt, enabled))
}

fn cron_add(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let (id, expr, prompt, enabled) = cron_dari_params(params, None)?;
    let mut semua = muat_cron(ctx);
    if semua.iter().any(|t| t.id == id) {
        return Err(galat(format!("cron.add: id sudah ada: {id}")));
    }
    let tugas = TugasCron { id, expr, prompt, enabled, last_run: None };
    semua.push(tugas.clone());
    simpan_cron(ctx, &semua)?;
    Ok(json!({"ok": true, "job": tampilan_cron(&tugas)}))
}

fn cron_update(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let id = cron_id_param(params, "cron.update")?;
    let mut semua = muat_cron(ctx);
    let Some(pos) = semua.iter().position(|t| t.id == id) else {
        return Err(galat(format!("unknown cron job id: {id}")));
    };
    // Patch bisa bersarang di params.patch (bentuk TS).
    let sumber = params.get("patch").cloned().unwrap_or_else(|| params.clone());
    let (_, expr, prompt, enabled) =
        cron_dari_params(&sumber, Some(&semua[pos].clone()))?;
    semua[pos].expr = expr;
    semua[pos].prompt = prompt;
    semua[pos].enabled = enabled;
    let tugas = semua[pos].clone();
    simpan_cron(ctx, &semua)?;
    Ok(json!({"ok": true, "job": tampilan_cron(&tugas)}))
}

fn cron_remove(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let id = cron_id_param(params, "cron.remove")?;
    let mut semua = muat_cron(ctx);
    let sebelum = semua.len();
    semua.retain(|t| t.id != id);
    if semua.len() == sebelum {
        return Err(galat(format!("unknown cron job id: {id}")));
    }
    simpan_cron(ctx, &semua)?;
    Ok(json!({"ok": true, "id": id, "removed": true}))
}

/// Jalankan tugas sekarang di thread latar (putaran agen nyata),
/// catat ke cronRuns + last_run. Balasan segera {ok,ran,runId}.
pub(crate) fn cron_run(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let id = cron_id_param(params, "cron.run")?;
    let tugas = muat_cron(ctx).into_iter().find(|t| t.id == id)
        .ok_or_else(|| galat(format!("unknown cron job id: {id}")))?;
    let run_id = id_unik("cronrun");
    let mulai = sekarang_ms();
    ctx.registry.ubah(|dok| seksi_larik(dok, "cronRuns").push(json!({
        "id": run_id, "jobId": id, "status": "running",
        "startedAtMs": mulai, "trigger": "manual",
    })));
    let ctx2 = ctx.clone();
    let run_id2 = run_id.clone();
    std::thread::spawn(move || {
        let hasil = (|| -> Result<String, String> {
            let _penjaga = ctx2.kunci_agen.lock()
                .unwrap_or_else(|e| e.into_inner());
            let config = ctx2.registry.config.lock()
                .unwrap_or_else(|e| e.into_inner()).clone();
            let agen = Agen::dari_config(&config, &ctx2.state_dir)?;
            let mut sesi = Sesi::muat(&ctx2.state_dir,
                &format!("cron-{}", tugas.id));
            let h = agen.putaran(&mut sesi, &tugas.prompt)?;
            sesi.simpan(&ctx2.state_dir)?;
            Ok(h.jawaban)
        })();
        let mut semua = muat_cron(&ctx2);
        if let Some(t) = semua.iter_mut().find(|t| t.id == tugas.id) {
            t.last_run = Some(sekarang_ms() / 1000);
            let _ = simpan_cron(&ctx2, &semua);
        }
        ctx2.registry.ubah(|dok| {
            if let Some(run) = seksi_larik(dok, "cronRuns").iter_mut()
                .find(|r| r.get("id").and_then(|v| v.as_str()) == Some(&run_id2)) {
                run["finishedAtMs"] = json!(sekarang_ms());
                match &hasil {
                    Ok(jawaban) => {
                        run["status"] = json!("ok");
                        run["summary"] = json!(
                            jawaban.chars().take(500).collect::<String>());
                    }
                    Err(e) => {
                        run["status"] = json!("error");
                        run["error"] = json!(e);
                    }
                }
            }
        });
        ctx2.registry.siarkan_operator(frame_event("cron", json!({
            "jobId": tugas.id, "runId": run_id2,
            "status": if hasil.is_ok() { "ok" } else { "error" },
            "ts": sekarang_ms(),
        }), None));
    });
    Ok(json!({"ok": true, "ran": true, "runId": run_id, "jobId": id}))
}

fn cron_runs(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let job_id = str_param(params, "jobId").or_else(|| str_param(params, "id"))
        .map(String::from);
    let batas = params.get("limit").and_then(|v| v.as_u64())
        .unwrap_or(50) as usize;
    let mut runs: Vec<Value> = ctx.registry.baca(|dok|
        larik(dok, "cronRuns").iter()
            .filter(|r| job_id.as_deref().map(|id|
                r.get("jobId").and_then(|v| v.as_str()) == Some(id))
                .unwrap_or(true))
            .cloned().collect());
    runs.reverse();
    runs.truncate(batas);
    Ok(json!({"runs": runs, "entries": runs}))
}

// ---------- channels ----------

const KANAL: &[(&str, &str, &[&str])] = &[
    ("telegram", "Telegram", &["TELEGRAM_BOT_TOKEN"]),
    ("discord", "Discord", &["DISCORD_BOT_TOKEN"]),
    ("whatsapp", "WhatsApp", &["WHATSAPP_TOKEN", "WHATSAPP_PHONE_NUMBER_ID"]),
    ("slack", "Slack", &["SLACK_BOT_TOKEN"]),
    ("signal", "Signal", &["SIGNAL_NUMBER"]),
    ("matrix", "Matrix", &["MATRIX_ACCESS_TOKEN"]),
    ("irc", "IRC", &["IRC_HOST", "IRC_NICK"]),
    ("webhook", "Webhook", &["WEBHOOK_URL"]),
];

fn kanal_terkonfigurasi(ctx: &KonteksProtokol, id: &str, env: &[&str]) -> bool {
    if env.iter().all(|nama| std::env::var(nama)
        .map(|v| !v.trim().is_empty()).unwrap_or(false)) {
        return true;
    }
    let config = ctx.registry.config.lock()
        .unwrap_or_else(|e| e.into_inner()).clone();
    config.lain.get("channels")
        .and_then(|c| c.get(id)).is_some()
}

fn channels_status(ctx: &KonteksProtokol) -> HasilMetode {
    let keadaan = ctx.registry.baca(|dok|
        dok.get("channels").cloned().unwrap_or_else(|| json!({})));
    let mut channels = Map::new();
    let mut accounts = Map::new();
    let mut labels = Map::new();
    let mut order: Vec<Value> = Vec::new();
    let mut defaults = Map::new();
    for (id, label, env) in KANAL {
        let terkonfigurasi = kanal_terkonfigurasi(ctx, id, env);
        let state = keadaan.get(id).cloned().unwrap_or_else(|| json!({}));
        let enabled = state.get("enabled").and_then(|v| v.as_bool())
            .unwrap_or(terkonfigurasi);
        // Gateway tidak meng-host daemon kanal (proses CLI terpisah),
        // jadi running selalu false di sini — jujur, bukan pura-pura.
        let akun = json!({
            "accountId": "default",
            "configured": terkonfigurasi,
            "enabled": enabled,
            "running": false,
            "connected": false,
            "lastStartAt": state.get("lastStartAt").cloned().unwrap_or(Value::Null),
            "lastStopAt": state.get("lastStopAt").cloned().unwrap_or(Value::Null),
            "lastError": state.get("lastError").cloned().unwrap_or(Value::Null),
        });
        channels.insert(id.to_string(), json!({
            "configured": terkonfigurasi, "enabled": enabled,
            "running": false, "connected": false,
        }));
        accounts.insert(id.to_string(), json!([akun]));
        labels.insert(id.to_string(), json!(label));
        defaults.insert(id.to_string(), json!("default"));
        order.push(json!(id));
    }
    Ok(json!({
        "ts": sekarang_ms(),
        "channelOrder": order,
        "channelLabels": labels,
        "channels": channels,
        "channelAccounts": accounts,
        "channelDefaultAccountId": defaults,
    }))
}

fn channels_ubah(params: &Value, ctx: &KonteksProtokol,
                 aksi: &str) -> HasilMetode {
    let channel = wajib_str(params, "channel", "channels")?;
    let Some((id, _, env)) = KANAL.iter().find(|(id, _, _)| *id == channel)
    else {
        return Err(galat(format!("unknown channel: {channel}")));
    };
    if aksi == "start" && !kanal_terkonfigurasi(ctx, id, env) {
        return Err(tidak_tersedia(format!(
            "kanal {id} belum terkonfigurasi (env {} belum diisi)",
            env.join("+"))));
    }
    ctx.registry.ubah(|dok| {
        let channels = seksi_objek(dok, "channels");
        let entri = channels.entry(id.to_string())
            .or_insert_with(|| json!({}));
        match aksi {
            "start" => {
                entri["enabled"] = json!(true);
                entri["lastStartAt"] = json!(sekarang_ms());
            }
            "stop" => {
                entri["enabled"] = json!(false);
                entri["lastStopAt"] = json!(sekarang_ms());
            }
            _ => { // logout
                entri["enabled"] = json!(false);
                entri["loggedOutAt"] = json!(sekarang_ms());
            }
        }
    });
    Ok(json!({
        "ok": true, "channel": id,
        "enabled": aksi == "start",
        "running": false,
        "note": "daemon kanal berjalan sebagai proses terpisah (monclaw channels daemon); gateway hanya mencatat keadaan yang diminta",
    }))
}

fn channels_pairing_putus(params: &Value, ctx: &KonteksProtokol,
                          setuju: bool) -> HasilMetode {
    let channel = wajib_str(params, "channel", "channels.pairing")?;
    let kode = str_param(params, "code").map(String::from);
    let hasil = ctx.registry.ubah(|dok| {
        let permintaan = larik(dok, "channelPairing").iter().find(|p|
            p.get("channel").and_then(|v| v.as_str()) == Some(&channel)
            && kode.as_deref().map(|k|
                p.get("code").and_then(|v| v.as_str()) == Some(k)).unwrap_or(true))
            .cloned()?;
        seksi_larik(dok, "channelPairing").retain(|p|
            p.get("id") != permintaan.get("id"));
        if setuju {
            if let Some(pengirim) = permintaan.get("senderId")
                .and_then(|v| v.as_str()) {
                let allowlist = seksi_objek(dok, "channelAllowlist");
                let daftar = allowlist.entry(channel.clone())
                    .or_insert_with(|| json!([]));
                if let Some(a) = daftar.as_array_mut() {
                    if !a.iter().any(|v| v.as_str() == Some(pengirim)) {
                        a.push(json!(pengirim));
                    }
                }
            }
        }
        Some(permintaan)
    });
    match hasil {
        Some(p) => Ok(json!({
            "ok": true, "channel": channel,
            "approved": setuju, "request": p,
        })),
        None => Err(galat("channels.pairing: permintaan tidak ditemukan")),
    }
}

// ---------- talk / tts / presence / bacaan lain ----------

fn talk_config(ctx: &KonteksProtokol) -> HasilMetode {
    let config = ctx.registry.config.lock()
        .unwrap_or_else(|e| e.into_inner()).clone();
    let dari_config = config.lain.get("talk").cloned().unwrap_or_else(|| json!({}));
    let dari_registry = ctx.registry.baca(|dok|
        dok.get("talk").cloned().unwrap_or_else(|| json!({})));
    let mut talk = dari_config;
    gabung_dalam(&mut talk, &dari_registry);
    Ok(json!({
        "config": {
            "talk": talk,
            "session": {"mainKey": "main"},
        },
    }))
}

fn talk_catalog(ctx: &KonteksProtokol) -> HasilMetode {
    let config = ctx.registry.config.lock()
        .unwrap_or_else(|e| e.into_inner()).clone();
    let provider_config = config.lain.get("talk").and_then(|t| t.get("provider"))
        .and_then(|v| v.as_str()).map(String::from);
    let pembuat = PembuatMedia::dari_env();
    let tersedia = pembuat.tersedia();
    let mut providers = vec![json!({
        "id": "openai", "label": "OpenAI",
        "configured": tersedia, "available": tersedia,
    })];
    if let Some(p) = &provider_config {
        if p != "openai" {
            // Provider dari config yang tidak punya implementasi di sini:
            // tampil apa adanya, tidak diklaim bisa dipakai.
            providers.push(json!({
                "id": p, "configured": true, "available": false,
            }));
        }
    }
    Ok(json!({
        "providers": providers,
        "defaultProvider": provider_config
            .or_else(|| tersedia.then(|| "openai".to_string())),
        "available": tersedia,
    }))
}

fn talk_mode(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    if let Some(enabled) = params.get("enabled").and_then(|v| v.as_bool()) {
        ctx.registry.ubah(|dok| {
            seksi_objek(dok, "talk").insert("modeEnabled".into(), json!(enabled));
        });
    }
    let enabled = ctx.registry.baca(|dok|
        dok.pointer("/talk/modeEnabled").and_then(|v| v.as_bool())
            .unwrap_or(false));
    Ok(json!({"ok": true, "enabled": enabled}))
}

fn talk_voice_set(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let voice = params.get("voice").cloned()
        .ok_or_else(|| galat("talk.voice.set: voice wajib ada"))?;
    ctx.registry.ubah(|dok| {
        seksi_objek(dok, "talk").insert("voice".into(), voice.clone());
    });
    Ok(json!({"ok": true, "voice": voice}))
}

fn tts_status(ctx: &KonteksProtokol) -> HasilMetode {
    let tts = ctx.registry.baca(|dok|
        dok.get("tts").cloned().unwrap_or_else(|| json!({})));
    // available jujur dari keberadaan kunci env (MONCLAW_MEDIA_API_KEY /
    // OPENAI_API_KEY) atau endpoint lokal kompatibel-OpenAI; nilai kunci
    // tidak pernah ikut keluar.
    let tersedia = PembuatMedia::dari_env().tersedia();
    let provider = tts.get("provider").cloned()
        .filter(|v| !v.is_null())
        .unwrap_or_else(|| if tersedia { json!("openai") } else { Value::Null });
    Ok(json!({
        "enabled": tts.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false),
        "provider": provider,
        "persona": tts.get("persona").cloned().unwrap_or(Value::Null),
        "available": tersedia,
        "configured": tersedia,
    }))
}

/// Daftar provider TTS yang benar-benar terimplementasi (satu: OpenAI
/// Audio Speech lewat PembuatMedia). `configured`/`available` mengikuti
/// keberadaan kunci env, bukan klaim statis.
fn tts_providers(pembuat: &PembuatMedia) -> Value {
    let tersedia = pembuat.tersedia();
    json!({
        "providers": [{
            "id": "openai",
            "label": "OpenAI",
            "configured": tersedia,
            "available": tersedia,
            "models": ["tts-1", "tts-1-hd"],
            "voices": ["alloy", "echo", "fable", "onyx", "nova", "shimmer"],
            "formats": ["mp3", "wav", "opus", "aac", "flac", "pcm"],
        }],
        "defaultProvider": if tersedia { json!("openai") } else { Value::Null },
        "available": tersedia,
    })
}

fn mime_audio(format: &str) -> &'static str {
    match format {
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "opus" => "audio/opus",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        _ => "application/octet-stream",
    }
}

/// tts.convert / tts.speak / talk.speak: sintesis lewat PembuatMedia
/// (POST /audio/speech), audio dikembalikan base64 + format. Tanpa kunci
/// env -> UNAVAILABLE dengan petunjuk set env, bukan sukses palsu.
fn tts_bicara(params: &Value, ctx: &KonteksProtokol, metode: &str)
    -> HasilMetode
{
    // Provider terpilih di registry (tts.setProvider) yang bukan openai
    // tidak punya implementasi: jujur UNAVAILABLE bila params tidak
    // menyebut provider sendiri.
    if str_param(params, "provider").is_none() {
        let terpilih = ctx.registry.baca(|dok|
            dok.pointer("/tts/provider").and_then(|v| v.as_str())
                .map(String::from));
        if let Some(p) = terpilih {
            if p != "openai" {
                return Err(tidak_tersedia(format!(
                    "{metode}: provider TTS \"{p}\" tidak terimplementasi                      di gateway Rust; yang tersedia: openai")));
            }
        }
    }
    // Suara bawaan talk (talk.voice.set) dipakai talk.speak bila params
    // tidak menyebut voice/voiceId.
    let suara_bawaan = if metode == "talk.speak" {
        ctx.registry.baca(|dok|
            dok.pointer("/talk/voice").and_then(|v| v.as_str())
                .map(String::from))
    } else {
        None
    };
    tts_bicara_dengan(&PembuatMedia::dari_env(), params, metode,
                      suara_bawaan.as_deref())
}

/// Inti tts_bicara dengan pembuat suntikan (uji server tiruan).
fn tts_bicara_dengan(pembuat: &PembuatMedia, params: &Value, metode: &str,
                     suara_bawaan: Option<&str>) -> HasilMetode {
    let teks = str_param(params, "text")
        .or_else(|| str_param(params, "input"))
        .ok_or_else(|| galat(format!("{metode}: text wajib ada")))?;
    if let Some(p) = str_param(params, "provider") {
        if p != "openai" && p != "openai-compatible" {
            return Err(galat(format!(
                "{metode}: provider \"{p}\" tidak terdaftar; \
                 yang tersedia: openai")));
        }
    }
    let format_mentah = str_param(params, "outputFormat")
        .or_else(|| str_param(params, "format"))
        .or_else(|| str_param(params, "responseFormat"))
        .unwrap_or("mp3")
        .to_ascii_lowercase();
    let format = match format_mentah.as_str() {
        "mp3" | "audio/mpeg" => "mp3",
        "wav" | "audio/wav" | "audio/x-wav" => "wav",
        "opus" | "ogg" | "audio/opus" | "audio/ogg" => "opus",
        "aac" | "audio/aac" => "aac",
        "flac" | "audio/flac" => "flac",
        "pcm" => "pcm",
        lain => return Err(galat(format!(
            "{metode}: format \"{lain}\" tidak didukung; \
             gunakan mp3, wav, opus, aac, flac, atau pcm"))),
    };
    let model = str_param(params, "modelId")
        .or_else(|| str_param(params, "model"))
        .unwrap_or("tts-1");
    let suara = str_param(params, "voiceId")
        .or_else(|| str_param(params, "voice"))
        .or(suara_bawaan)
        .unwrap_or("alloy");
    if !pembuat.tersedia() {
        return Err(tidak_tersedia(format!(
            "{metode}: TTS belum tersedia, API key belum diatur. \
             Set OPENAI_API_KEY (atau MONCLAW_MEDIA_API_KEY), \
             atau MONCLAW_MEDIA_BASE_URL ke server lokal \
             kompatibel-OpenAI.")));
    }
    let byte = pembuat.buat_suara(teks, model, suara, format)
        .map_err(tidak_tersedia)?;
    Ok(json!({
        "ok": true,
        "audioBase64": base64_enkode(&byte),
        "provider": "openai",
        "outputFormat": format,
        "format": format,
        "mimeType": mime_audio(format),
        "fileExtension": format,
        "voiceCompatible": format == "opus",
        "bytes": byte.len(),
        "model": model,
        "voice": suara,
    }))
}

fn tts_ubah(ctx: &KonteksProtokol, enabled: Option<bool>,
            provider: Option<String>, persona: Option<String>) -> HasilMetode {
    ctx.registry.ubah(|dok| {
        let tts = seksi_objek(dok, "tts");
        if let Some(e) = enabled { tts.insert("enabled".into(), json!(e)); }
        if let Some(p) = provider { tts.insert("provider".into(), json!(p)); }
        if let Some(p) = persona { tts.insert("persona".into(), json!(p)); }
    });
    let mut hasil = tts_status(ctx)?;
    hasil["ok"] = json!(true);
    Ok(hasil)
}

fn presence_activity(params: &Value, ctx: &KonteksProtokol,
                     sesi: &SesiProtokol) -> HasilMetode {
    let aktivitas = if params.get("action").and_then(|v| v.as_str()) == Some("clear") {
        None
    } else {
        Some(json!({
            "idleSeconds": params.get("idleSeconds").cloned().unwrap_or(json!(0)),
            "source": params.get("source").cloned().unwrap_or_else(|| json!("app")),
            "ts": sekarang_ms(),
        }))
    };
    let ada = ctx.registry.set_aktivitas(&sesi.conn_id, aktivitas);
    ctx.registry.siarkan_operator(frame_event("presence", json!({
        "entries": ctx.registry.presence(), "ts": sekarang_ms(),
    }), None));
    Ok(json!({"ok": ada}))
}

fn usage_status(ctx: &KonteksProtokol) -> HasilMetode {
    let config = ctx.registry.config.lock()
        .unwrap_or_else(|e| e.into_inner()).clone();
    let (provider, _) = pisah_model(&config.agents.model);
    let pcfg = config.provider(&provider);
    let terkonfigurasi = pcfg.api_key_env.as_ref()
        .map(|env| std::env::var(env).map(|v| !v.trim().is_empty())
            .unwrap_or(false))
        .unwrap_or(true);
    Ok(json!({
        "updatedAt": sekarang_ms(),
        "providers": [{
            "provider": provider,
            "configured": terkonfigurasi,
            "windows": [],
        }],
    }))
}

fn usage_cost(ctx: &KonteksProtokol) -> HasilMetode {
    let usage = sessions_usage(ctx)?;
    Ok(json!({
        "updatedAt": sekarang_ms(),
        "totals": usage.get("totals").cloned().unwrap_or(Value::Null),
        "sessions": usage.get("sessions").cloned().unwrap_or_else(|| json!([])),
    }))
}

fn models_auth_status(ctx: &KonteksProtokol) -> HasilMetode {
    let config = ctx.registry.config.lock()
        .unwrap_or_else(|e| e.into_inner()).clone();
    let mut nama: Vec<String> = vec![pisah_model(&config.agents.model).0];
    for cadangan in &config.agents.fallback_models {
        let p = pisah_model(cadangan).0;
        if !nama.contains(&p) { nama.push(p); }
    }
    for p in config.models.providers.keys() {
        if !nama.contains(p) { nama.push(p.clone()); }
    }
    let providers: Vec<Value> = nama.iter().map(|p| {
        let pcfg = config.provider(p);
        let terkonfigurasi = pcfg.api_key_env.as_ref()
            .map(|env| std::env::var(env).map(|v| !v.trim().is_empty())
                .unwrap_or(false))
            .unwrap_or(true);
        json!({
            "provider": p,
            "configured": terkonfigurasi,
            "authMode": if pcfg.api_key_env.is_some() { "api-key" } else { "none" },
            "models": pcfg.models,
        })
    }).collect();
    Ok(json!({"providers": providers}))
}

/// Katalog tool agen: cermin langsung registri bawaan agen (tool inti
/// + ekstensi native `web_search`/`github_search`/`github_read`),
/// bukan daftar statis yang bisa drift. Tool plugin/MCP per-config
/// tidak di sini. `exec` disembunyikan bila dimatikan di config.
fn tools_catalog(ctx: &KonteksProtokol) -> HasilMetode {
    let config = ctx.registry.config.lock()
        .unwrap_or_else(|e| e.into_inner()).clone();
    let daftar: Vec<Value> = monclaw_agent::registri_tool_bawaan()
        .definisi_mentah()
        .into_iter()
        .filter(|(nama, _, _)| config.tools.exec_enabled || nama != "exec")
        .map(|(nama, deskripsi, skema)| {
            let sumber = if matches!(nama.as_str(),
                "web_search" | "github_search" | "github_read") {
                "extensions"
            } else {
                "core"
            };
            json!({
                "name": nama, "description": deskripsi, "source": sumber,
                "enabled": true, "parameters": skema,
            })
        })
        .collect();
    Ok(json!({"tools": daftar, "agentId": AGEN_BAWAAN}))
}

fn skills_status(ctx: &KonteksProtokol) -> HasilMetode {
    let workspace = workspace_utama(ctx);
    let managed = ctx.state_dir.join("skills");
    let mut skills: Vec<Value> = Vec::new();
    for (akar, sumber) in [(&workspace.join("skills"), "workspace"),
                           (&managed, "managed")] {
        if let Ok(entri) = std::fs::read_dir(akar) {
            for e in entri.flatten() {
                let skill_md = e.path().join("SKILL.md");
                if !skill_md.is_file() { continue; }
                let isi = std::fs::read_to_string(&skill_md).unwrap_or_default();
                let nama = isi.lines()
                    .find_map(|b| b.strip_prefix("name:"))
                    .map(|s| s.trim().trim_matches('"').to_string())
                    .unwrap_or_else(|| e.file_name().to_string_lossy().to_string());
                let deskripsi = isi.lines()
                    .find_map(|b| b.strip_prefix("description:"))
                    .map(|s| s.trim().trim_matches('"').to_string())
                    .unwrap_or_default();
                if skills.iter().any(|s| s.get("name").and_then(|v| v.as_str())
                    == Some(&nama)) { continue; }
                skills.push(json!({
                    "name": nama, "description": deskripsi,
                    "source": sumber, "enabled": true,
                    "path": skill_md.display().to_string(),
                }));
            }
        }
    }
    skills.sort_by(|a, b| a.get("name").and_then(|v| v.as_str())
        .cmp(&b.get("name").and_then(|v| v.as_str())));
    Ok(json!({
        "workspaceDir": workspace.display().to_string(),
        "managedSkillsDir": managed.display().to_string(),
        "skills": skills,
    }))
}

fn logs_tail(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let jalur = ctx.state_dir.join("logs/gateway.log");
    let isi = std::fs::read_to_string(&jalur).unwrap_or_default();
    let batas = params.get("limit").and_then(|v| v.as_u64())
        .unwrap_or(200) as usize;
    let semua: Vec<&str> = isi.lines().collect();
    let mulai = semua.len().saturating_sub(batas);
    Ok(json!({
        "file": jalur.display().to_string(),
        "cursor": isi.len(),
        "size": isi.len(),
        "lines": semua[mulai..].to_vec(),
    }))
}

fn doctor_memory(ctx: &KonteksProtokol) -> HasilMetode {
    let jalur = ctx.state_dir.join("memory.jsonl");
    let isi = std::fs::read_to_string(&jalur).unwrap_or_default();
    Ok(json!({
        "ok": true,
        "path": jalur.display().to_string(),
        "exists": jalur.is_file(),
        "entries": isi.lines().filter(|b| !b.trim().is_empty()).count(),
        "size": isi.len(),
    }))
}

// Dipakai protocol.rs untuk payload config.get dari config bersama.
pub fn config_bersama(ctx: &KonteksProtokol) -> Config {
    ctx.registry.config.lock()
        .unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn redaksi_config(config: &Config) -> Value {
    buang_nilai_sensitif(
        &serde_json::to_value(config).unwrap_or_else(|_| json!({})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::PengirimFrame;
    use std::sync::{Arc, Mutex};

    fn konteks(token: Option<&str>) -> (KonteksProtokol, PathBuf) {
        let state = std::env::temp_dir().join(format!(
            "monclaw-methods-test-{}-{}", std::process::id(), id_unik("t")));
        std::fs::create_dir_all(&state).unwrap();
        let mut config = Config::default();
        config.agents.model = "mock/mock".into();
        let mut ctx = KonteksProtokol::baru(config, state.clone(),
            token.map(String::from), Arc::new(Mutex::new(())));
        ctx.config_path = state.join("monclaw.json");
        (ctx, state)
    }

    fn penampung() -> (PengirimFrame, Arc<Mutex<Vec<Value>>>) {
        let frames = Arc::new(Mutex::new(Vec::new()));
        let salin = Arc::clone(&frames);
        (Arc::new(move |f| salin.lock().unwrap().push(f)), frames)
    }

    fn connect_operator(ctx: &KonteksProtokol, auth: Value)
        -> (SesiProtokol, Arc<Mutex<Vec<Value>>>) {
        let (pengirim, frames) = penampung();
        let mut sesi = SesiProtokol::baru(pengirim);
        let frame = json!({
            "type": "req", "id": "c1", "method": "connect",
            "params": {"minProtocol": 4, "maxProtocol": 4,
                "client": {"id": "monclaw-control-ui", "version": "1",
                           "platform": "web", "mode": "ui"},
                "role": "operator",
                "scopes": ["operator.admin", "operator.read",
                           "operator.write", "operator.pairing",
                           "operator.approvals", "operator.cron",
                           "operator.talk"],
                "auth": auth},
        }).to_string();
        sesi.tangani_teks(&frame, ctx);
        assert!(sesi.sudah_terhubung(), "{:?}", frames.lock().unwrap());
        (sesi, frames)
    }

    fn connect_node(ctx: &KonteksProtokol, auth: Value)
        -> (SesiProtokol, Arc<Mutex<Vec<Value>>>, crate::protocol::Aksi,
            String) {
        let (pengirim, frames) = penampung();
        let mut sesi = SesiProtokol::baru(pengirim);
        let nonce = sesi.frame_challenge()["payload"]["nonce"]
            .as_str().unwrap().to_string();
        let token = auth.get("token").and_then(|v| v.as_str())
            .or_else(|| auth.get("deviceToken").and_then(|v| v.as_str()))
            .or_else(|| auth.get("bootstrapToken")
                .and_then(|v| v.as_str()))
            .map(String::from);
        // Identitas perangkat Ed25519 nyata (seed uji tetap).
        let (node_id, device) = crate::ed25519::uji::perangkat(
            &[7u8; 32], "node-host", "node", "node", &[],
            token.as_deref(), &nonce, Some("linux"), None);
        let frame = json!({
            "type": "req", "id": "n1", "method": "connect",
            "params": {"minProtocol": 4, "maxProtocol": 4,
                "client": {"id": "node-host", "version": "1",
                           "platform": "linux", "mode": "node",
                           "displayName": "Node Uji"},
                "role": "node", "caps": ["system"],
                "commands": ["system.run"],
                "device": device,
                "auth": auth},
        }).to_string();
        let aksi = sesi.tangani_teks(&frame, ctx);
        (sesi, frames, aksi, node_id)
    }

    fn panggil(sesi: &mut SesiProtokol, ctx: &KonteksProtokol,
               frames: &Arc<Mutex<Vec<Value>>>, id: &str, metode: &str,
               params: Value) -> Value {
        sesi.tangani_teks(&json!({
            "type": "req", "id": id, "method": metode, "params": params,
        }).to_string(), ctx);
        frames.lock().unwrap().iter().rev()
            .find(|f| f["type"] == "res" && f["id"] == id)
            .cloned().unwrap_or_else(|| panic!("res {id} {metode} tidak ada"))
    }

    #[test]
    fn pairing_node_invoke_dan_antrean() {
        let (ctx, state) = konteks(Some("token-gw"));
        let (mut op, op_frames) =
            connect_operator(&ctx, json!({"token": "token-gw"}));
        // Node tak dikenal tanpa token gateway -> pairing required.
        let (_node, node_frames, aksi, node_id) = connect_node(&ctx, json!({}));
        assert!(matches!(aksi, crate::protocol::Aksi::Tutup(1008, _)));
        let tolak = &node_frames.lock().unwrap()[0];
        assert_eq!(tolak["error"]["details"]["code"], "PAIRING_REQUIRED");
        let request_id = tolak["error"]["details"]["requestId"]
            .as_str().unwrap().to_string();
        // Operator melihat pending lalu menyetujui.
        let daftar = panggil(&mut op, &ctx, &op_frames, "p1",
            "device.pair.list", json!({}));
        assert_eq!(daftar["payload"]["pending"].as_array().unwrap().len(), 1);
        let pair_code = ctx.registry.baca(|dok|
            crate::registry::larik(dok, "pairCodes")[0]["code"]
                .as_str().unwrap().to_string());
        let setuju = panggil(&mut op, &ctx, &op_frames, "p2",
            "node.pair.approve", json!({"requestId": request_id}));
        let kode_status = panggil(&mut op, &ctx, &op_frames, "p3",
            "device.pair.code", json!({"code": pair_code}));
        assert_eq!(kode_status["payload"]["status"], "approved");
        assert_eq!(setuju["payload"]["node"]["nodeId"], node_id.as_str());
        // Node reconnect: terpairing -> hello + deviceToken.
        let (mut node, node_frames, _, node_id) = connect_node(&ctx, json!({}));
        assert!(node.sudah_terhubung());
        let hello = node_frames.lock().unwrap()[0]["payload"].clone();
        assert_eq!(hello["auth"]["role"], "node");
        let device_token = hello["auth"]["deviceToken"].as_str()
            .unwrap().to_string();
        assert_eq!(device_token.len(), 64);
        // node.list/describe/rename nyata.
        let daftar = panggil(&mut op, &ctx, &op_frames, "n-list",
            "node.list", json!({}));
        assert_eq!(daftar["payload"]["nodes"][0]["connected"], true);
        assert_eq!(daftar["payload"]["nodes"][0]["commands"][0], "system.run");
        assert_eq!(daftar["payload"]["activeNodeId"], node_id.as_str());
        let ubah = panggil(&mut op, &ctx, &op_frames, "n-rename",
            "node.rename", json!({"nodeId": node_id.clone(),
                                  "displayName": "Node Baru"}));
        assert_eq!(ubah["payload"]["displayName"], "Node Baru");
        // Pending work: enqueue operator, pull+ack node.
        let antre = panggil(&mut op, &ctx, &op_frames, "pw1",
            "node.pending.enqueue",
            json!({"nodeId": node_id.clone(), "type": "status.request"}));
        let pending_id = antre["payload"]["queued"]["id"]
            .as_str().unwrap().to_string();
        let tarik = panggil(&mut node, &ctx, &node_frames, "pw2",
            "node.pending.pull", json!({}));
        assert_eq!(tarik["payload"]["items"][0]["id"], pending_id);
        let ack = panggil(&mut node, &ctx, &node_frames, "pw3",
            "node.pending.ack", json!({"ids": [pending_id]}));
        assert_eq!(ack["payload"]["acked"], 1);
        // Invoke online: operator menunggu di thread, node menjawab.
        let ctx2 = ctx.clone();
        let (pengirim2, frames2) = penampung();
        let mut op2 = SesiProtokol::baru(pengirim2);
        let frame_connect = json!({
            "type": "req", "id": "c2", "method": "connect",
            "params": {"minProtocol": 4, "maxProtocol": 4,
                "client": {"id": "ui2", "version": "1", "platform": "web",
                           "mode": "ui"},
                "role": "operator", "scopes": ["operator.admin"],
                "auth": {"token": "token-gw"}},
        }).to_string();
        op2.tangani_teks(&frame_connect, &ctx2);
        let node_id_thread = node_id.clone();
        let pegangan = std::thread::spawn(move || {
            op2.tangani_teks(&json!({
                "type": "req", "id": "inv1", "method": "node.invoke",
                "params": {"nodeId": node_id_thread, "command": "system.run",
                           "params": {"cmd": "echo halo"},
                           "timeoutMs": 5000, "idempotencyKey": "k1"},
            }).to_string(), &ctx2);
            frames2.lock().unwrap().iter().rev()
                .find(|f| f["id"] == "inv1").cloned().unwrap()
        });
        // Tunggu event invoke sampai ke node, lalu jawab.
        let batas = std::time::Instant::now() + Duration::from_secs(5);
        let invoke_id = loop {
            let frames = node_frames.lock().unwrap();
            if let Some(ev) = frames.iter().find(|f|
                f["event"] == "node.invoke.request") {
                break ev["payload"]["id"].as_str().unwrap().to_string();
            }
            drop(frames);
            assert!(std::time::Instant::now() < batas);
            std::thread::sleep(Duration::from_millis(10));
        };
        panggil(&mut node, &ctx, &node_frames, "inv-res",
            "node.invoke.result",
            json!({"id": invoke_id, "nodeId": node_id.clone(), "ok": true,
                   "payload": {"stdout": "halo"}}));
        let hasil = pegangan.join().unwrap();
        assert_eq!(hasil["payload"]["ok"], true, "{hasil}");
        assert_eq!(hasil["payload"]["payload"]["stdout"], "halo");
        // Idempotency: kunci sama -> hasil lama, tanpa kirim ulang.
        let ulang = panggil(&mut op, &ctx, &op_frames, "inv2",
            "node.invoke",
            json!({"nodeId": node_id.clone(), "command": "system.run",
                   "timeoutMs": 100, "idempotencyKey": "k1"}));
        assert_eq!(ulang["payload"]["payload"]["stdout"], "halo");
        // Token rotate/revoke + remove.
        let rotasi = panggil(&mut op, &ctx, &op_frames, "t1",
            "device.token.rotate",
            json!({"deviceId": node_id.clone(), "role": "node"}));
        assert_eq!(rotasi["payload"]["token"].as_str().unwrap().len(), 64);
        let cabut = panggil(&mut op, &ctx, &op_frames, "t2",
            "device.token.revoke",
            json!({"deviceId": node_id.clone(), "role": "node"}));
        assert_eq!(cabut["payload"]["revoked"], true);
        // Presence memuat operator + node.
        let presence = panggil(&mut op, &ctx, &op_frames, "pr1",
            "presence.query", json!({}));
        assert!(presence["payload"]["count"].as_u64().unwrap() >= 2);
        node.putus(&ctx);
        let daftar = panggil(&mut op, &ctx, &op_frames, "n-list2",
            "node.list", json!({}));
        assert_eq!(daftar["payload"]["nodes"][0]["connected"], false);
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn invoke_antre_saat_node_offline_lalu_flush() {
        let (ctx, state) = konteks(None);
        let (mut op, op_frames) = connect_operator(&ctx, json!({}));
        let (node, _nf, _, node_id) = connect_node(&ctx, json!({}));
        assert!(node.sudah_terhubung());
        node.putus(&ctx);
        let antre = panggil(&mut op, &ctx, &op_frames, "i1", "node.invoke",
            json!({"nodeId": node_id.clone(), "command": "system.run",
                   "timeoutMs": 50, "idempotencyKey": "offline-1"}));
        assert_eq!(antre["payload"]["status"], "queued");
        assert_eq!(antre["payload"]["queued"], true);
        // Node connect lagi -> invoke antre terkirim sebagai event.
        let (mut node, node_frames, _, node_id) = connect_node(&ctx, json!({}));
        let ev = node_frames.lock().unwrap().iter()
            .find(|f| f["event"] == "node.invoke.request").cloned()
            .expect("flush invoke antre");
        let invoke_id = ev["payload"]["id"].as_str().unwrap().to_string();
        panggil(&mut node, &ctx, &node_frames, "r1", "node.invoke.result",
            json!({"id": invoke_id, "nodeId": node_id.clone(), "ok": true,
                   "payload": {"ok": true}}));
        let ulang = panggil(&mut op, &ctx, &op_frames, "i2", "node.invoke",
            json!({"nodeId": node_id.clone(), "command": "system.run",
                   "timeoutMs": 50, "idempotencyKey": "offline-1"}));
        assert_eq!(ulang["payload"]["status"], "done");
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn exec_approvals_dan_grants() {
        let (ctx, state) = konteks(None);
        let (mut op, frames) = connect_operator(&ctx, json!({}));
        let minta = panggil(&mut op, &ctx, &frames, "a1",
            "exec.approval.request",
            json!({"command": "rm -rf /tmp/x", "cwd": "/tmp"}));
        let id = minta["payload"]["id"].as_str().unwrap().to_string();
        assert_eq!(minta["payload"]["status"], "pending");
        let daftar = panggil(&mut op, &ctx, &frames, "a2",
            "exec.approval.list", json!({}));
        assert_eq!(daftar["payload"]["approvals"].as_array().unwrap().len(), 1);
        // waitDecision di thread, resolve allow-always dari operator.
        let ctx2 = ctx.clone();
        let (pengirim2, frames2) = penampung();
        let mut op2 = SesiProtokol::baru(pengirim2);
        op2.tangani_teks(&json!({
            "type": "req", "id": "c", "method": "connect",
            "params": {"minProtocol": 4, "maxProtocol": 4,
                "client": {"id": "ui", "version": "1", "platform": "web",
                           "mode": "ui"},
                "scopes": ["operator.admin"]},
        }).to_string(), &ctx2);
        let id2 = id.clone();
        let pegangan = std::thread::spawn(move || {
            op2.tangani_teks(&json!({
                "type": "req", "id": "w", "method": "exec.approval.waitDecision",
                "params": {"id": id2, "timeoutMs": 5000},
            }).to_string(), &ctx2);
            frames2.lock().unwrap().iter().rev()
                .find(|f| f["id"] == "w").cloned().unwrap()
        });
        std::thread::sleep(Duration::from_millis(50));
        let putus = panggil(&mut op, &ctx, &frames, "a3",
            "exec.approval.resolve",
            json!({"id": id, "decision": "allow-always"}));
        assert_eq!(putus["payload"]["status"], "approved");
        let tunggu = pegangan.join().unwrap();
        assert_eq!(tunggu["payload"]["decision"], "allow-always");
        // Grant membuat permintaan sama langsung disetujui.
        let lagi = panggil(&mut op, &ctx, &frames, "a4",
            "exec.approval.request", json!({"command": "rm -rf /tmp/x"}));
        assert_eq!(lagi["payload"]["status"], "approved");
        let grants = panggil(&mut op, &ctx, &frames, "a5",
            "exec.approval.grants.list", json!({}));
        let grant_id = grants["payload"]["grants"][0]["id"]
            .as_str().unwrap().to_string();
        panggil(&mut op, &ctx, &frames, "a6",
            "exec.approval.grants.revoke", json!({"id": grant_id}));
        // Berkas approvals get/set + node.
        let berkas = panggil(&mut op, &ctx, &frames, "a7",
            "exec.approvals.get", json!({}));
        assert_eq!(berkas["payload"]["file"]["version"], 1);
        let simpan = panggil(&mut op, &ctx, &frames, "a8",
            "exec.approvals.set",
            json!({"file": {"version": 1,
                            "defaults": {"security": "allowlist"},
                            "agents": {}}}));
        assert_eq!(simpan["payload"]["file"]["defaults"]["security"],
                   "allowlist");
        let node_berkas = panggil(&mut op, &ctx, &frames, "a9",
            "exec.approvals.node.get", json!({"nodeId": "node-uji"}));
        assert_eq!(node_berkas["payload"]["exists"], false);
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn cron_config_agents_sessions_channels_talk() {
        let (ctx, state) = konteks(None);
        let (mut op, frames) = connect_operator(&ctx, json!({}));
        // Cron: add/list/get/update/run/remove (berkas extensions).
        let tambah = panggil(&mut op, &ctx, &frames, "cr1", "cron.add",
            json!({"name": "pagi", "schedule": {"kind": "cron",
                   "expr": "0 7 * * *"},
                   "payload": {"kind": "agentTurn",
                               "message": "halo cron"}}));
        assert_eq!(tambah["payload"]["job"]["id"], "pagi", "{tambah}");
        assert!(tambah["payload"]["job"]["state"]["nextRunAtMs"]
            .as_u64().is_some());
        let daftar = panggil(&mut op, &ctx, &frames, "cr2", "cron.list",
            json!({}));
        assert_eq!(daftar["payload"]["total"], 1);
        let status = panggil(&mut op, &ctx, &frames, "cr3", "cron.status",
            json!({}));
        assert_eq!(status["payload"]["jobs"], 1);
        assert!(status["payload"]["nextWakeAtMs"].as_u64().is_some());
        let jalan = panggil(&mut op, &ctx, &frames, "cr4", "cron.run",
            json!({"id": "pagi"}));
        assert_eq!(jalan["payload"]["ran"], true);
        let batas = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let runs = panggil(&mut op, &ctx, &frames, "cr5", "cron.runs",
                json!({"jobId": "pagi"}));
            if runs["payload"]["runs"][0]["status"] == "ok" { break; }
            assert!(std::time::Instant::now() < batas, "{runs}");
            std::thread::sleep(Duration::from_millis(30));
        }
        // Berkas cron.json format extensions terbaca kembali.
        let isi = std::fs::read_to_string(state.join("cron.json")).unwrap();
        assert!(isi.contains("\"expr\": \"0 7 * * *\""), "{isi}");
        assert!(isi.contains("last_run"), "{isi}");
        panggil(&mut op, &ctx, &frames, "cr6", "cron.remove",
            json!({"id": "pagi"}));
        let daftar = panggil(&mut op, &ctx, &frames, "cr7", "cron.list",
            json!({}));
        assert_eq!(daftar["payload"]["total"], 0);
        // Config patch/get/schema/set tidak valid.
        let patch = panggil(&mut op, &ctx, &frames, "cf1", "config.patch",
            json!({"patch": {"agents": {"max_iterations": 7}}}));
        assert_eq!(patch["payload"]["config"]["agents"]["max_iterations"], 7);
        assert!(state.join("monclaw.json").is_file());
        let lookup = panggil(&mut op, &ctx, &frames, "cf2",
            "config.schema.lookup", json!({"path": "gateway.port"}));
        assert_eq!(lookup["payload"]["found"], true);
        let rusak = panggil(&mut op, &ctx, &frames, "cf3", "config.set",
            json!({"raw": "{bukan json"}));
        assert_eq!(rusak["ok"], false);
        // Agents create/files/update/delete.
        let buat = panggil(&mut op, &ctx, &frames, "ag1", "agents.create",
            json!({"name": "Peneliti"}));
        assert_eq!(buat["payload"]["agentId"], "peneliti");
        panggil(&mut op, &ctx, &frames, "ag2", "agents.files.set",
            json!({"agentId": "peneliti", "name": "AGENTS.md",
                   "content": "# Peneliti\n"}));
        let berkas = panggil(&mut op, &ctx, &frames, "ag3",
            "agents.files.get",
            json!({"agentId": "peneliti", "name": "AGENTS.md"}));
        assert_eq!(berkas["payload"]["content"], "# Peneliti\n");
        let daftar = panggil(&mut op, &ctx, &frames, "ag4", "agents.list",
            json!({}));
        assert_eq!(daftar["payload"]["agents"].as_array().unwrap().len(), 2);
        panggil(&mut op, &ctx, &frames, "ag5", "agents.delete",
            json!({"agentId": "peneliti"}));
        // Sessions: inject/patch/get/search/compact/groups/usage.
        panggil(&mut op, &ctx, &frames, "s1", "chat.inject",
            json!({"sessionKey": "agent:main:main",
                   "message": "catatan penting sekali"}));
        let cari = panggil(&mut op, &ctx, &frames, "s2", "sessions.search",
            json!({"query": "penting"}));
        assert_eq!(cari["payload"]["count"], 1);
        let patch = panggil(&mut op, &ctx, &frames, "s3", "sessions.patch",
            json!({"key": "agent:main:main", "label": "Utama"}));
        assert_eq!(patch["payload"]["label"], "Utama");
        let grup = panggil(&mut op, &ctx, &frames, "s4",
            "sessions.groups.put",
            json!({"name": "Kerja", "sessionKeys": ["agent:main:main"]}));
        assert_eq!(grup["payload"]["group"]["id"], "kerja");
        let usage = panggil(&mut op, &ctx, &frames, "s5", "sessions.usage",
            json!({}));
        assert!(usage["payload"]["totals"]["totalTokens"].as_u64().unwrap() > 0);
        // Channels + talk/tts + bacaan lain.
        let kanal = panggil(&mut op, &ctx, &frames, "ch1",
            "channels.status", json!({}));
        assert_eq!(kanal["payload"]["channelOrder"].as_array().unwrap().len(), 8);
        let berhenti = panggil(&mut op, &ctx, &frames, "ch2",
            "channels.stop", json!({"channel": "telegram"}));
        assert_eq!(berhenti["payload"]["ok"], true);
        assert_eq!(berhenti["payload"]["running"], false);
        let talk = panggil(&mut op, &ctx, &frames, "tk1", "talk.config",
            json!({}));
        assert_eq!(talk["payload"]["config"]["session"]["mainKey"], "main");
        panggil(&mut op, &ctx, &frames, "tk2", "talk.mode",
            json!({"enabled": true}));
        let mode = panggil(&mut op, &ctx, &frames, "tk3", "talk.mode",
            json!({}));
        assert_eq!(mode["payload"]["enabled"], true);
        // talk.speak: tanpa kunci env jujur UNAVAILABLE; dengan kunci
        // jangan panggil API sungguhan dari uji (sukses dibuktikan uji
        // server tiruan tts_bicara_server_tiruan_dan_tanpa_kunci).
        let kunci_env = ["MONCLAW_MEDIA_API_KEY", "OPENAI_API_KEY"].iter()
            .any(|k| std::env::var(k).map(|v| !v.trim().is_empty())
                .unwrap_or(false));
        let base_lokal = ["MONCLAW_MEDIA_BASE_URL", "OPENAI_BASE_URL"].iter()
            .filter_map(|k| std::env::var(k).ok())
            .any(|v| v.contains("://127.0.0.1") || v.contains("://localhost"));
        let tts_tersedia = kunci_env || base_lokal;
        if !tts_tersedia {
            let bicara = panggil(&mut op, &ctx, &frames, "tk4", "talk.speak",
                json!({"text": "halo"}));
            assert_eq!(bicara["ok"], false);
            assert_eq!(bicara["error"]["code"], "UNAVAILABLE");
            assert!(bicara["error"]["message"].as_str().unwrap()
                .contains("OPENAI_API_KEY"), "{bicara}");
        }
        let providers = panggil(&mut op, &ctx, &frames, "tk4b",
            "tts.providers", json!({}));
        assert_eq!(providers["payload"]["providers"][0]["id"], "openai");
        assert_eq!(providers["payload"]["providers"][0]["available"],
                   tts_tersedia);
        assert_eq!(providers["payload"]["available"], tts_tersedia);
        let tools = panggil(&mut op, &ctx, &frames, "tl1", "tools.catalog",
            json!({}));
        assert!(tools["payload"]["tools"].as_array().unwrap().len() >= 6);
        let auth = panggil(&mut op, &ctx, &frames, "tl2",
            "models.authStatus", json!({}));
        assert_eq!(auth["payload"]["providers"][0]["provider"], "mock");
        panggil(&mut op, &ctx, &frames, "tk5", "talk.voice.set",
            json!({"voice": "suara-uji"}));
        let suara = panggil(&mut op, &ctx, &frames, "tk6",
            "talk.voice.get", json!({}));
        assert_eq!(suara["payload"]["voice"], "suara-uji");
        let tts = panggil(&mut op, &ctx, &frames, "tk7", "tts.enable",
            json!({}));
        assert_eq!(tts["payload"]["enabled"], true);
        assert_eq!(tts["payload"]["available"], tts_tersedia);
        // sessions.send mengalirkan event chat final seperti chat.send.
        let kirim = panggil(&mut op, &ctx, &frames, "s6", "sessions.send",
            json!({"key": "agent:main:main", "message": "halo sesi",
                   "idempotencyKey": "run-sesi-1"}));
        assert_eq!(kirim["payload"]["status"], "started");
        let batas = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            let ada = frames.lock().unwrap().iter().any(|f|
                f["event"] == "chat"
                && f["payload"]["runId"] == "run-sesi-1"
                && f["payload"]["state"] == "final");
            if ada { break; }
            assert!(std::time::Instant::now() < batas);
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn setup_code_bootstrap_dan_pair_code() {
        let (ctx, state) = konteks(Some("token-gw"));
        let (mut op, frames) =
            connect_operator(&ctx, json!({"token": "token-gw"}));
        let kode = panggil(&mut op, &ctx, &frames, "sc1",
            "device.pair.setupCode", json!({"bootstrapProfile": "node"}));
        let setup_code = kode["payload"]["setupCode"].as_str().unwrap();
        // setupCode = base64url JSON {url, bootstrapToken, expiresAtMs}.
        let mut b64 = setup_code.replace('-', "+").replace('_', "/");
        while b64.len() % 4 != 0 { b64.push('='); }
        let mentah = {
            // Dekode base64 sederhana untuk tes.
            const T: &[u8] =
                b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut out = Vec::new();
            let bersih: Vec<u8> = b64.bytes().filter(|b| *b != b'=').collect();
            for potong in bersih.chunks(4) {
                let nilai: Vec<u32> = potong.iter().map(|b|
                    T.iter().position(|t| t == b).unwrap() as u32).collect();
                let n = nilai.len();
                let gabung = nilai.iter().fold(0u32, |a, v| (a << 6) | v)
                    << (6 * (4 - n));
                out.push((gabung >> 16) as u8);
                if n > 2 { out.push((gabung >> 8) as u8); }
                if n > 3 { out.push(gabung as u8); }
            }
            String::from_utf8(out).unwrap()
        };
        let payload: Value = serde_json::from_str(&mentah).unwrap();
        let bootstrap = payload["bootstrapToken"].as_str().unwrap();
        let (node, node_frames, _, node_id) =
            connect_node(&ctx, json!({"bootstrapToken": bootstrap}));
        assert!(node.sudah_terhubung(), "{:?}", node_frames.lock().unwrap());
        let status = panggil(&mut op, &ctx, &frames, "sc2",
            "device.pair.setupStatus",
            json!({"setupId": kode["payload"]["setupId"]}));
        assert_eq!(status["payload"]["completion"]["deviceId"], node_id.as_str());
        let _ = std::fs::remove_dir_all(&state);
    }


    #[test]
    fn tts_bicara_server_tiruan_dan_tanpa_kunci() {
        use std::io::{BufRead, BufReader, Read, Write};
        use std::net::TcpListener;
        // Server TTS tiruan: tiga permintaan POST /v1/audio/speech
        // (tts.convert, tts.speak, talk.speak).
        let pendengar = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = pendengar.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel::<(String, Value)>();
        std::thread::spawn(move || {
          for _ in 0..3 {
            let (stream, _) = pendengar.accept().unwrap();
            let mut baca = BufReader::new(stream.try_clone().unwrap());
            let mut tulis = stream;
            let mut baris_pertama = String::new();
            baca.read_line(&mut baris_pertama).unwrap();
            let jalur = baris_pertama.split_whitespace().nth(1)
                .unwrap_or("").to_string();
            let mut panjang = 0usize;
            loop {
                let mut baris = String::new();
                if baca.read_line(&mut baris).unwrap_or(0) == 0
                    || baris == "\r\n" { break; }
                if let Some((k, v)) = baris.split_once(':') {
                    if k.trim().eq_ignore_ascii_case("content-length") {
                        panjang = v.trim().parse().unwrap_or(0);
                    }
                }
            }
            let mut badan = vec![0u8; panjang];
            baca.read_exact(&mut badan).unwrap();
            let _ = tx.send((jalur,
                serde_json::from_slice(&badan).unwrap_or(Value::Null)));
            let audio = b"ID3-audio-gateway";
            let kepala = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: audio/mpeg\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n",
                audio.len());
            let _ = tulis.write_all(kepala.as_bytes());
            let _ = tulis.write_all(audio);
          }
        });
        let pembuat = PembuatMedia::baru(
            format!("http://127.0.0.1:{port}/v1"),
            Some("kunci-tts-uji".into()));
        for metode in ["tts.convert", "tts.speak", "talk.speak"] {
            let hasil = tts_bicara_dengan(&pembuat,
                &json!({"text": "halo dunia", "voiceId": "nova",
                        "outputFormat": "mp3"}),
                metode, None).unwrap();
            assert_eq!(hasil["provider"], "openai");
            assert_eq!(hasil["format"], "mp3");
            assert_eq!(hasil["outputFormat"], "mp3");
            assert_eq!(hasil["mimeType"], "audio/mpeg");
            assert_eq!(hasil["audioBase64"],
                       base64_enkode(b"ID3-audio-gateway"));
            assert!(!hasil.to_string().contains("kunci-tts-uji"),
                    "kunci bocor ke respons: {hasil}");
        }
        for _ in 0..3 {
            let (jalur, badan) =
                rx.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(jalur, "/v1/audio/speech");
            assert_eq!(badan["input"], "halo dunia");
            assert_eq!(badan["voice"], "nova");
            assert_eq!(badan["response_format"], "mp3");
        }

        // providers/status jujur: dengan kunci available, tanpa tidak,
        // dan nilai kunci tidak pernah muncul.
        let dengan = tts_providers(&pembuat);
        assert_eq!(dengan["providers"][0]["available"], true);
        assert_eq!(dengan["defaultProvider"], "openai");
        assert!(!dengan.to_string().contains("kunci-tts-uji"));

        // Tanpa kunci + endpoint publik: UNAVAILABLE jujur, sebelum jaringan.
        let tanpa = PembuatMedia::baru("https://api.openai.com/v1", None);
        for metode in ["tts.convert", "tts.speak", "talk.speak"] {
            let galat = tts_bicara_dengan(&tanpa,
                &json!({"text": "halo"}), metode, None).unwrap_err();
            assert_eq!(galat.kode, "UNAVAILABLE", "{metode}");
            assert!(galat.pesan.contains("OPENAI_API_KEY"),
                    "{metode}: {}", galat.pesan);
        }
        let tanpa_providers = tts_providers(&tanpa);
        assert_eq!(tanpa_providers["providers"][0]["id"], "openai");
        assert_eq!(tanpa_providers["providers"][0]["available"], false);
        assert_eq!(tanpa_providers["providers"][0]["configured"], false);
        assert_eq!(tanpa_providers["available"], false);
        assert!(tanpa_providers["defaultProvider"].is_null());

        // Validasi params: text kosong, provider asing, format asing.
        assert_eq!(tts_bicara_dengan(&pembuat, &json!({}),
            "tts.convert", None).unwrap_err().kode, "INVALID_REQUEST");
        assert_eq!(tts_bicara_dengan(&pembuat,
            &json!({"text": "halo", "provider": "elevenlabs"}),
            "tts.convert", None).unwrap_err().kode, "INVALID_REQUEST");
        assert_eq!(tts_bicara_dengan(&pembuat,
            &json!({"text": "halo", "outputFormat": "ogg-vorbis-aneh"}),
            "tts.speak", None).unwrap_err().kode, "INVALID_REQUEST");
    }

    #[test]
    fn cron_berikutnya_benar() {
        // 2026-01-05 08:15 UTC Senin = 1767600900.
        let senin = 1_767_600_900u64;
        // Tiap hari 07:00 -> besok 07:00.
        assert_eq!(cron_berikutnya("0 7 * * *", senin),
                   Some(senin - 3600 - 900 + 86_400));
        // Senin 09:00 -> hari ini 09:00.
        assert_eq!(cron_berikutnya("0 9 * * 1", senin),
                   Some(senin + 2700));
        // */15 -> 08:30.
        assert_eq!(cron_berikutnya("*/15 * * * *", senin),
                   Some(senin + 900));
        assert_eq!(cron_berikutnya("bukan cron", senin), None);
        assert_eq!(cron_berikutnya("61 * * * *", senin), None);
    }
}

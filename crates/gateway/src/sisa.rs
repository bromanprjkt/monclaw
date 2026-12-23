//! Metode gateway inti TS yang tersisa (di luar methods.rs/lanjut.rs):
//! sesi lanjutan + sharing, skills library/proposals/curator, templates,
//! talk client/session, terminal, worktrees, environments, projects,
//! portal, push, update, monclaw setup/id, dan bacaan kecil lain.
//!
//! Acuan nama+scope: src/gateway/methods/core-descriptors{,.appended}.ts
//! di repo TS (598 metode inti). Keadaan nyata: berkas sesi/workspace,
//! git worktree lokal, proses terminal lokal, dan registry JSON gateway.
//! Yang butuh layanan jauh/GUI/OAuth/provider suara (GitHub, push web,
//! desktop/computer, web login, update jaringan, secret store mentah)
//! menjawab UNAVAILABLE jujur — tidak ada sukses palsu, tidak ada rahasia
//! yang diterima/disimpan mentah oleh modul ini.

use crate::methods::{
    config_bersama, galat, slug, str_param, tidak_tersedia, wajib_str,
    workspace_utama, HasilMetode,
};
use crate::protocol::{
    baris_sesi, daftar_sesi, frame_event, id_sesi_ke_kunci, id_unik,
    kunci_ke_id_sesi, pesan_ke_json, sekarang_ms, KonteksProtokol,
    SesiProtokol, AGEN_BAWAAN, KUNCI_SESI_UTAMA,
};
use crate::registry::{larik, seksi_larik, seksi_objek, sha256_hex, token_acak};
use monclaw_agent::Agen;
use monclaw_core::{Peran, Pesan, Sesi};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// Semua metode yang ditangani modul ini (315 nama inti TS).
pub const METODE_SISA: &[&str] = &[
    "monclaw.chat",
    "monclaw.chat.history",
    "monclaw.changes.list",
    "monclaw.approval.list",
    "monclaw.setup.detect",
    "monclaw.setup.activate",
    "monclaw.setup.activate.start",
    "monclaw.setup.auth.start",
    "monclaw.setup.prepare.start",
    "talk.client.create",
    "talk.client.transcript",
    "talk.client.close",
    "talk.client.toolCall",
    "talk.client.steer",
    "talk.session.create",
    "talk.session.appendAudio",
    "talk.session.cancelOutput",
    "talk.session.acknowledgeMark",
    "talk.session.submitToolResult",
    "talk.session.steer",
    "talk.session.close",
    "tools.invoke",
    "environments.list",
    "environments.status",
    "worktrees.list",
    "worktrees.branches",
    "worktrees.create",
    "worktrees.remove",
    "worktrees.restore",
    "worktrees.gc",
    "sessions.files.download",
    "sessions.files.set",
    "sessions.files.reveal",
    "artifacts.list",
    "artifacts.get",
    "artifacts.download",
    "skills.library.list",
    "skills.library.read",
    "skills.library.save",
    "skills.library.mutate",
    "skills.library.activate",
    "skills.library.import",
    "skills.library.upload",
    "skills.securityVerdicts",
    "skills.skillCard",
    "skills.bins",
    "skills.upload.begin",
    "skills.upload.chunk",
    "skills.upload.commit",
    "skills.install",
    "skills.update",
    "skills.curator.status",
    "skills.curator.pin",
    "skills.curator.unpin",
    "skills.curator.restore",
    "skills.proposals.list",
    "skills.proposals.inspect",
    "skills.proposals.historyStatus",
    "skills.proposals.historyScan",
    "skills.proposals.create",
    "skills.proposals.update",
    "skills.proposals.revise",
    "skills.proposals.requestRevision",
    "skills.proposals.apply",
    "skills.proposals.reject",
    "skills.proposals.quarantine",
    "update.status",
    "update.run",
    "secrets.reload",
    "secrets.resolve",
    "sessions.viewers.set",
    "sessions.branches.list",
    "sessions.branches.switch",
    "sessions.rewind",
    "sessions.fork",
    "sessions.goal.update",
    "sessions.goal.clear",
    "sessions.pluginPatch",
    "sessions.groups.defaults",
    "set-heartbeats",
    "node.pluginSurface.refresh",
    "node.runnerInventory.update",
    "gateway.restart.request",
    "system-event",
    "message.action",
    "conversations.send",
    "conversations.turn",
    "conversations.turn.cancel",
    "send",
    "agent",
    "agent.wait",
    "terminal.open",
    "terminal.input",
    "terminal.resize",
    "terminal.close",
    "assistant.media.get",
    "poll",
    "sessions.steer",
    "push.test",
    "attach.grant",
    "attach.revoke",
    "push.web.vapidPublicKey",
    "push.web.subscribe",
    "push.web.unsubscribe",
    "push.web.test",
    "push.web.preferences.get",
    "push.web.preferences.set",
    "nativeHook.invoke",
    "web.login.start",
    "web.login.wait",
    "terminal.attach",
    "terminal.list",
    "controlUi.githubPreview",
    "controlUi.sessionPullRequests.subscribe",
    "controlUi.sessionPreview",
    "gateway.suspend.prepare",
    "gateway.suspend.resume",
    "chat.toolTitles",
    "sessions.diff",
    "monclaw.setup.verify",
    "environments.create",
    "environments.destroy",
    "sessions.catalog.list",
    "sessions.catalog.read",
    "terminal.upload",
    "sessions.catalog.continue",
    "sessions.catalog.archive",
    "approval.get",
    "approval.resolve",
    "sessions.dispatch",
    "sessions.reclaim",
    "models.probe",
    "migrations.memory.plan",
    "migrations.memory.apply",
    "ui.command",
    "approval.history",
    "plugin.surface.refresh",
    "conversations.list",
    "session.discussion.info",
    "session.discussion.open",
    "sessions.observer.visibility",
    "session.visibility.set",
    "session.members.list",
    "session.members.add",
    "session.members.remove",
    "session.suggestions.add",
    "session.suggestions.list",
    "session.suggestions.resolve",
    "session.reactions.set",
    "session.reactions.list",
    "session.typing",
    "sessions.companion.ask",
    "sessions.companion.state",
    "sessions.companion.reset",
    "skills.proposals.events.list",
    "skills.proposals.evaluate",
    "sessions.patchMany",
    "update.hold",
    "sessions.catalog.startTerminal",
    "worker.desktop.observe",
    "projects.list",
    "projects.register",
    "projects.remove",
    "worker.desktop.launch",
    "secrets.store.list",
    "secrets.store.set",
    "secrets.store.delete",
    "projects.add",
    "projects.searchRemote",
    "desktop.observe",
    "desktop.launch",
    "device.scopes.requestUpgrade",
    "device.scopes.waitUpgrade",
    "portal.list",
    "portal.open",
    "portal.close",
    "sessions.move",
    "sessions.assignOwner",
    "tools.github.status",
    "tools.github.configure",
    "tools.github.authorize.start",
    "tools.github.authorize.poll",
    "tools.github.authorize.cancel",
    "sessions.github.publish",
    "factory.githubPublication.redeem",
    "session.members.listEvidence",
    "sessions.github.options",
    "sessions.github.status",
    "sessions.github.confirm",
    "sessions.title.prepare",
    "models.authOrderSet",
    "canvas.document.view",
    "update.runs.get",
    "update.runs.list",
    "gateway.suspend.handoff",
    "update.report",
    "session.publicShare.set",
    "environments.prepare",
    "models.authRefresh",
    "models.authLogin",
    "models.authSetApiKey",
    "sessions.storage.status",
    "sessions.storage.run",
    "canvas.document.preview",
    "computer.status",
    "computer.invoke",
    "sessions.activitySummary.ensure",
    "controlUi.sessionPullRequests.checks",
    "diagnostics.cpuProfile",
    "talk.voice.complete",
    "diagnostics.heapProfile",
    "desktop.release",
    "mcp.authLogin",
    "environments.session.status",
    "environments.session.create",
    "environments.session.destroy",
    "environments.session.exec",
    "sessions.setInvolvement",
    "transcripts.summarize",
    "controlUi.linkPreview",
    "controlUi.githubDetail",
    "webSearch.status",
    "webSearch.test",
    "sessions.providerReview.continue",
    "portal.session.list",
    "portal.session.open",
    "portal.session.close",
    "gateway.stop.request",
    "diagnostics.heapSnapshot",
    "sessions.catalog.import",
    "mcp.app.onboard",
    "mcp.app.discover",
    "mcp.app.launch",
    "mcp.app.mention",
    "mcp.app.formResource",
    "mcp.app.writeResource",
    "mcp.app.subscribeResource",
    "mcp.app.unsubscribeResource",
    "mcp.app.openFile",
    "sessions.files.assets",
    "templates.catalog.search",
    "templates.catalog.detail",
    "templates.catalog.preview",
    "templates.drafts.create",
    "templates.drafts.read",
    "templates.drafts.save",
    "templates.drafts.review",
    "templates.drafts.signIn",
    "templates.drafts.publish",
    "templates.add.plan",
    "templates.add.apply",
    "worktrees.recoverFile",
    "worktrees.recoverRemoval",
    "worktrees.retireSnapshot",
    "sessions.processes.list",
    "sessions.processes.stop",
    "secrets.store.import",
    "secrets.store.allowedHosts",
    "debugProxy.capture",
    "monclaw.setup.auto",
    "environments.adoptSuggestedProfile",
    "ui.command.result",
    "projects.checkoutOptions",
    "chat.predict",
    "tools.github.read",
    "tools.github.search",
    "monclaw.setup.runtime.start",
    "sessions.github.action",
    "update.handoffSentinel",
    "agents.avatar.generate",
    "exec.approvals.native.commit",
    "chat.pendingInputs.dismiss",
    "update.recovery.cleanup",
    "cron.bind",
    "talk.client.say",
    "sessions.github.readiness",
    "sessions.files.preview",
    "sessions.files.preview.release",
    "sessions.catalog.resolve",
    "monclawId.status",
    "monclawId.people",
    "monclawId.authority",
    "monclawId.account",
    "monclawId.membership",
    "monclawId.enrollment.pending",
    "monclawId.enrollment.approve",
    "monclawId.formerPeople",
    "monclawId.reset",
    "chat.steerNow",
    "toolUsage.status",
    "toolUsage.import",
    "toolUsage.reset",
    "sessions.steerTarget",
    "sessions.steerActive",
    "monclaw.setup.options",
    "projects.moveSessionOptions",
    "projects.moveSession",
    "projects.rename",
    "sessions.catalog.route",
    "session.members.setAccess",
    "chat.pendingInputs.own",
    "models.authProfileRename",
    "templates.add.status",
    "worktrees.sessionOwners",
    "chat.videoUpload",
    "talk.dictation.recovery",
    "sessions.trajectoryArchive.status",
    "sessions.trajectoryArchive.ack",
    "monclaw.setup.welcome",
    "monclaw.setup.welcome.start",
    "templates.scripts.list",
    "templates.scripts.review",
    "templates.scripts.enable",
    "session.members.revokeToolGrant",
    "cron.reauthorize",
];

// ---------- helper umum ----------

fn p_str<'a>(params: &'a Value, kunci: &[&str]) -> Option<&'a str> {
    kunci.iter().find_map(|k| str_param(params, k))
}
fn wajib_any(params: &Value, kunci: &[&str], metode: &str)
    -> Result<String, crate::methods::Galat> {
    p_str(params, kunci).map(String::from)
        .ok_or_else(|| galat(format!("{metode}: {} wajib ada", kunci[0])))
}
fn kunci_sesi(params: &Value, metode: &str)
    -> Result<String, crate::methods::Galat> {
    let k = wajib_any(params, &["key", "sessionKey", "sessionId"], metode)?;
    Ok(id_sesi_ke_kunci(&kunci_ke_id_sesi(&k)))
}
fn kunci_sesi_atau_utama(params: &Value) -> String {
    p_str(params, &["key", "sessionKey", "sessionId"])
        .map(|k| id_sesi_ke_kunci(&kunci_ke_id_sesi(k)))
        .unwrap_or_else(|| KUNCI_SESI_UTAMA.into())
}
fn tidak_ada(metode: &str, alasan: &str) -> HasilMetode {
    Err(tidak_tersedia(format!("{metode}: {alasan}")))
}
fn aman_rel(jalur: &str) -> Option<PathBuf> {
    let p = Path::new(jalur);
    if jalur.is_empty() || p.is_absolute() { return None; }
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::Normal(x) => out.push(x),
            std::path::Component::CurDir => {}
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() { None } else { Some(out) }
}
fn di_workspace(ctx: &KonteksProtokol, jalur: &str, metode: &str)
    -> Result<PathBuf, crate::methods::Galat> {
    let rel = aman_rel(jalur).ok_or_else(|| galat(format!(
        "{metode}: path harus relatif di dalam workspace")))?;
    Ok(workspace_utama(ctx).join(rel))
}
fn b64_encode(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for potong in data.chunks(3) {
        let n = potong.len();
        let b = [potong[0], *potong.get(1).unwrap_or(&0),
                 *potong.get(2).unwrap_or(&0)];
        out.push(T[(b[0] >> 2) as usize] as char);
        out.push(T[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if n > 1 { T[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char } else { '=' });
        out.push(if n > 2 { T[(b[2] & 63) as usize] as char } else { '=' });
    }
    out
}
fn b64_decode(teks: &str) -> Option<Vec<u8>> {
    let bersih: String = teks.chars().filter(|c| !c.is_whitespace()).collect();
    let bersih = bersih.trim_end_matches('=');
    if bersih.len() > 16 * 1024 * 1024 { return None; }
    let mut hasil = Vec::with_capacity(bersih.len() * 3 / 4 + 3);
    let (mut ak, mut bit) = (0u32, 0u32);
    for c in bersih.bytes() {
        let nilai = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32;
        ak = (ak << 6) | nilai;
        bit += 6;
        if bit >= 8 { bit -= 8; hasil.push((ak >> bit) as u8); }
    }
    Some(hasil)
}
fn meta_sesi(ctx: &KonteksProtokol, kunci: &str) -> Value {
    ctx.registry.baca(|dok| dok.pointer(&format!("/sessionMeta/{kunci}"))
        .cloned().unwrap_or_else(|| json!({})))
}
fn patch_meta(ctx: &KonteksProtokol, kunci: &str, patch: &Value) -> Value {
    ctx.registry.ubah(|dok| {
        let meta = seksi_objek(dok, "sessionMeta");
        let entri = meta.entry(kunci.to_string()).or_insert_with(|| json!({}));
        if let (Some(dst), Some(src)) = (entri.as_object_mut(), patch.as_object()) {
            for (k, v) in src { dst.insert(k.clone(), v.clone()); }
        }
        entri["updatedAt"] = json!(sekarang_ms());
        entri.clone()
    })
}
fn baris(ctx: &KonteksProtokol, kunci: &str) -> Value {
    let id = kunci_ke_id_sesi(kunci);
    let config = config_bersama(ctx);
    let mut b = daftar_sesi(&ctx.state_dir).into_iter().find(|s| s.id == id)
        .map(|info| baris_sesi(&info, &config))
        .unwrap_or_else(|| json!({"key": kunci, "sessionId": id,
                                  "agentId": AGEN_BAWAAN}));
    if let (Some(dst), Some(src)) =
        (b.as_object_mut(), meta_sesi(ctx, kunci).as_object()) {
        for (k, v) in src { dst.insert(k.clone(), v.clone()); }
    }
    b
}
/// Objek registry per kunci (seksi objek -> entri objek, dibuat bila perlu).
fn entri_objek(ctx: &KonteksProtokol, seksi: &str, kunci: &str,
               ubah: impl FnOnce(&mut Value) -> Value) -> Value {
    ctx.registry.ubah(|dok| {
        let s = seksi_objek(dok, seksi);
        let e = s.entry(kunci.to_string()).or_insert_with(|| json!({}));
        if !e.is_object() { *e = json!({}); }
        ubah(e)
    })
}
fn baca_entri(ctx: &KonteksProtokol, seksi: &str, kunci: &str) -> Value {
    ctx.registry.baca(|dok| dok.get(seksi).and_then(|s| s.get(kunci))
        .cloned().unwrap_or_else(|| json!({})))
}
fn cari_larik(ctx: &KonteksProtokol, seksi: &str, bidang: &str, id: &str)
    -> Option<Value> {
    ctx.registry.baca(|dok| larik(dok, seksi).iter()
        .find(|e| e.get(bidang).and_then(|v| v.as_str()) == Some(id))
        .cloned())
}

fn larik_dalam<'a>(e: &'a mut Value, kunci: &str) -> &'a mut Vec<Value> {
    if e.get(kunci).map(|v| !v.is_array()).unwrap_or(true) {
        e[kunci] = json!([]);
    }
    e[kunci].as_array_mut().expect("larik")
}
fn audit(ctx: &KonteksProtokol, aksi: &str) {
    ctx.registry.ubah(|dok| {
        let log = seksi_larik(dok, "auditLog");
        log.push(json!({"id": id_unik("audit"), "ts": sekarang_ms(),
                        "action": aksi, "detail": {}}));
        if log.len() > 500 { let b = log.len() - 500; log.drain(..b); }
    });
}
fn jalankan_perintah(cwd: &Path, argv: &[String], timeout_ms: u64)
    -> Result<(i32, String, String), crate::methods::Galat> {
    if argv.is_empty() { return Err(galat("command wajib ada")); }
    let mut anak = Command::new(&argv[0]).args(&argv[1..]).current_dir(cwd)
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().map_err(|e| galat(format!("gagal menjalankan {}: {e}", argv[0])))?;
    let mut out_pipe = anak.stdout.take();
    let mut err_pipe = anak.stderr.take();
    let t_out = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(p) = out_pipe.as_mut() { let _ = p.read_to_string(&mut s); }
        s
    });
    let t_err = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(p) = err_pipe.as_mut() { let _ = p.read_to_string(&mut s); }
        s
    });
    let batas = std::time::Instant::now()
        + Duration::from_millis(timeout_ms.clamp(100, 120_000));
    let status = loop {
        match anak.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {
                if std::time::Instant::now() > batas {
                    let _ = anak.kill();
                    let _ = anak.wait();
                    return Err(tidak_tersedia(format!(
                        "perintah melewati timeout {timeout_ms}ms dan dihentikan")));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(galat(e.to_string())),
        }
    };
    let potong = |s: String| s.chars().take(100_000).collect::<String>();
    Ok((status.code().unwrap_or(-1),
        potong(t_out.join().unwrap_or_default()),
        potong(t_err.join().unwrap_or_default())))
}
fn argv_param(params: &Value) -> Vec<String> {
    if let Some(a) = params.get("command").and_then(|v| v.as_array()) {
        return a.iter().filter_map(|x| x.as_str().map(String::from)).collect();
    }
    if let Some(s) = p_str(params, &["command", "cmd", "shell"]) {
        return vec!["/bin/sh".into(), "-c".into(), s.to_string()];
    }
    vec![]
}
/// Satu putaran agen sinkron (agent/conversations/monclaw.chat/companion).
fn putaran_sinkron(ctx: &KonteksProtokol, kunci: &str, pesan: &str)
    -> Result<Value, crate::methods::Galat> {
    let run_id = id_unik("run");
    let id = kunci_ke_id_sesi(kunci);
    let hasil = {
        let _penjaga = ctx.kunci_agen.lock().unwrap_or_else(|e| e.into_inner());
        let agen = Agen::dari_config(&config_bersama(ctx), &ctx.state_dir)
            .map_err(galat)?;
        let mut sesi = Sesi::muat(&ctx.state_dir, &id);
        let h = agen.putaran(&mut sesi, pesan).map_err(galat)?;
        sesi.simpan(&ctx.state_dir).map_err(galat)?;
        h
    };
    let run = json!({
        "runId": run_id, "sessionKey": kunci, "status": "completed",
        "reply": hasil.jawaban, "iterations": hasil.iterasi,
        "tools": hasil.tool_dipakai, "completedAtMs": sekarang_ms(),
    });
    ctx.registry.ubah(|dok| {
        let runs = seksi_larik(dok, "agentRuns");
        runs.push(run.clone());
        if runs.len() > 200 { let b = runs.len() - 200; runs.drain(..b); }
    });
    ctx.registry.siarkan_operator(frame_event("sessions.changed",
        json!({"sessionKey": kunci, "reason": "chat", "ts": sekarang_ms()}),
        None));
    Ok(run)
}

// ---------- sesi lanjutan + sharing ----------

fn sharing(ctx: &KonteksProtokol, kunci: &str) -> Value {
    let mut s = baca_entri(ctx, "sessionSharing", kunci);
    if s.get("visibility").is_none() { s["visibility"] = json!("private"); }
    if s.get("members").is_none() { s["members"] = json!([]); }
    s
}
fn ubah_sharing(ctx: &KonteksProtokol, kunci: &str,
                ubah: impl FnOnce(&mut Value)) -> Value {
    let kunci2 = kunci.to_string();
    entri_objek(ctx, "sessionSharing", kunci, |e| {
        if e.get("visibility").is_none() { e["visibility"] = json!("private"); }
        if e.get("members").is_none() { e["members"] = json!([]); }
        ubah(e);
        e["sessionKey"] = json!(kunci2);
        e["updatedAtMs"] = json!(sekarang_ms());
        e.clone()
    })
}
fn sesi_lanjutan(metode: &str, params: &Value, ctx: &KonteksProtokol,
                 sesi: &mut SesiProtokol) -> Option<HasilMetode> {
    Some(match metode {
        "sessions.viewers.set" => {
            let kunci = match kunci_sesi(params, metode) {
                Ok(k) => k, Err(e) => return Some(Err(e)) };
            let viewers = params.get("viewers").cloned()
                .unwrap_or_else(|| json!([]));
            let s = ubah_sharing(ctx, &kunci, |e| e["viewers"] = viewers);
            Ok(json!({"ok": true, "sessionKey": kunci,
                      "viewers": s["viewers"]}))
        }
        "session.visibility.set" | "session.publicShare.set" => {
            let kunci = match kunci_sesi(params, metode) {
                Ok(k) => k, Err(e) => return Some(Err(e)) };
            let vis = p_str(params, &["visibility", "access"])
                .map(String::from)
                .or_else(|| params.get("public").and_then(|v| v.as_bool())
                    .map(|p| if p { "public".into() } else { "private".into() }))
                .or_else(|| params.get("enabled").and_then(|v| v.as_bool())
                    .map(|p| if p { "public".into() } else { "private".into() }));
            let Some(vis) = vis else {
                return Some(Err(galat(format!("{metode}: visibility wajib ada")))) };
            if !matches!(vis.as_str(), "private" | "members" | "public" | "link") {
                return Some(Err(galat(format!(
                    "{metode}: visibility tidak dikenal: {vis}"))));
            }
            let s = ubah_sharing(ctx, &kunci, |e| {
                e["visibility"] = json!(vis);
                if vis == "link" || vis == "public" {
                    if e.get("shareTokenHash").is_none() {
                        e["shareTokenHash"] = json!(sha256_hex(token_acak().as_bytes()));
                    }
                }
            });
            Ok(json!({"ok": true, "sessionKey": kunci,
                      "visibility": s["visibility"],
                      "publicShare": s["visibility"] == "public"}))
        }
        "session.members.list" | "session.members.listEvidence" => {
            let kunci = match kunci_sesi(params, metode) {
                Ok(k) => k, Err(e) => return Some(Err(e)) };
            let s = sharing(ctx, &kunci);
            Ok(json!({"sessionKey": kunci, "visibility": s["visibility"],
                      "members": s["members"],
                      "evidence": if metode.ends_with("Evidence") {
                          s.get("memberEvidence").cloned()
                              .unwrap_or_else(|| json!([]))
                      } else { Value::Null }}))
        }
        "session.members.add" | "session.members.remove"
        | "session.members.setAccess"
        | "session.members.revokeToolGrant" => {
            let kunci = match kunci_sesi(params, metode) {
                Ok(k) => k, Err(e) => return Some(Err(e)) };
            let member = match wajib_any(params,
                &["memberId", "userId", "profileId", "id", "email"], metode) {
                Ok(m) => m, Err(e) => return Some(Err(e)) };
            let akses = p_str(params, &["access", "role"])
                .unwrap_or("viewer").to_string();
            let s = ubah_sharing(ctx, &kunci, |e| {
                let members = e["members"].as_array_mut().unwrap();
                match metode {
                    "session.members.remove" => members.retain(|m|
                        m.get("memberId").and_then(|v| v.as_str())
                            != Some(&member)),
                    "session.members.setAccess" => {
                        if let Some(m) = members.iter_mut().find(|m|
                            m.get("memberId").and_then(|v| v.as_str())
                                == Some(&member)) {
                            m["access"] = json!(akses);
                        } else {
                            members.push(json!({"memberId": member,
                                                "access": akses}));
                        }
                    }
                    "session.members.revokeToolGrant" => {
                        if let Some(m) = members.iter_mut().find(|m|
                            m.get("memberId").and_then(|v| v.as_str())
                                == Some(&member)) {
                            m["toolGrants"] = json!([]);
                        }
                    }
                    _ => {
                        if !members.iter().any(|m|
                            m.get("memberId").and_then(|v| v.as_str())
                                == Some(&member)) {
                            members.push(json!({
                                "memberId": member, "access": akses,
                                "addedAtMs": sekarang_ms(),
                                "toolGrants": params.get("toolGrants")
                                    .cloned().unwrap_or_else(|| json!([])),
                            }));
                        }
                    }
                }
                larik_dalam(e, "memberEvidence")
                    .push(json!({"action": metode,
                                 "memberId": member.clone(),
                                 "ts": sekarang_ms()}));
            });
            Ok(json!({"ok": true, "sessionKey": kunci,
                      "members": s["members"]}))
        }
        "session.suggestions.add" | "session.suggestions.list"
        | "session.suggestions.resolve" => {
            let kunci = match kunci_sesi(params, metode) {
                Ok(k) => k, Err(e) => return Some(Err(e)) };
            if metode.ends_with("list") {
                let s = sharing(ctx, &kunci);
                return Some(Ok(json!({"sessionKey": kunci,
                    "suggestions": s.get("suggestions").cloned()
                        .unwrap_or_else(|| json!([]))})));
            }
            let s = ubah_sharing(ctx, &kunci, |e| {
                let a = larik_dalam(e, "suggestions");
                if metode.ends_with("add") {
                    a.push(json!({
                        "id": id_unik("suggestion"),
                        "text": p_str(params, &["text", "message", "suggestion"])
                            .unwrap_or_default(),
                        "status": "pending", "createdAtMs": sekarang_ms(),
                    }));
                } else {
                    let id = p_str(params, &["id", "suggestionId"])
                        .unwrap_or_default().to_string();
                    let status = p_str(params, &["status", "decision"])
                        .unwrap_or("resolved").to_string();
                    for item in a.iter_mut() {
                        if item.get("id").and_then(|v| v.as_str()) == Some(&id) {
                            item["status"] = json!(status);
                            item["resolvedAtMs"] = json!(sekarang_ms());
                        }
                    }
                }
            });
            Ok(json!({"ok": true, "sessionKey": kunci,
                      "suggestions": s.get("suggestions").cloned()
                          .unwrap_or_else(|| json!([]))}))
        }
        "session.reactions.set" | "session.reactions.list" => {
            let kunci = match kunci_sesi(params, metode) {
                Ok(k) => k, Err(e) => return Some(Err(e)) };
            if metode.ends_with("list") {
                let s = sharing(ctx, &kunci);
                return Some(Ok(json!({"sessionKey": kunci,
                    "reactions": s.get("reactions").cloned()
                        .unwrap_or_else(|| json!([]))})));
            }
            let emoji = match wajib_any(params, &["emoji", "reaction"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let s = ubah_sharing(ctx, &kunci, |e| {
                larik_dalam(e, "reactions")
                    .push(json!({"emoji": emoji,
                        "messageId": params.get("messageId").cloned()
                            .unwrap_or(Value::Null),
                        "ts": sekarang_ms()}));
            });
            Ok(json!({"ok": true, "sessionKey": kunci,
                      "reactions": s.get("reactions").cloned()
                          .unwrap_or_else(|| json!([]))}))
        }
        "session.typing" => {
            let kunci = match kunci_sesi(params, metode) {
                Ok(k) => k, Err(e) => return Some(Err(e)) };
            let typing = params.get("typing").and_then(|v| v.as_bool())
                .unwrap_or(true);
            ubah_sharing(ctx, &kunci, |e| {
                e["typing"] = json!({"typing": typing,
                                     "ts": sekarang_ms()});
            });
            ctx.registry.siarkan_operator(frame_event("session.typing",
                json!({"sessionKey": kunci, "typing": typing}), None));
            Ok(json!({"ok": true, "sessionKey": kunci, "typing": typing}))
        }
        "session.discussion.info" | "session.discussion.open" => {
            let kunci = match kunci_sesi(params, metode) {
                Ok(k) => k, Err(e) => return Some(Err(e)) };
            let s = if metode.ends_with("open") {
                ubah_sharing(ctx, &kunci, |e| {
                    e["discussion"] = json!({"open": true,
                        "openedAtMs": sekarang_ms(),
                        "topic": params.get("topic").cloned()
                            .unwrap_or(Value::Null)});
                })
            } else { sharing(ctx, &kunci) };
            Ok(json!({"sessionKey": kunci,
                      "discussion": s.get("discussion").cloned()
                          .unwrap_or_else(|| json!({"open": false}))}))
        }
        "sessions.observer.visibility" => {
            let kunci = kunci_sesi_atau_utama(params);
            let s = sharing(ctx, &kunci);
            Ok(json!({"sessionKey": kunci, "visibility": s["visibility"],
                      "observerVisible": s["visibility"] != "private"}))
        }
        "sessions.branches.list" => {
            let kunci = match kunci_sesi(params, metode) {
                Ok(k) => k, Err(e) => return Some(Err(e)) };
            let daftar = ctx.registry.baca(|dok|
                larik(dok, "sessionBranches").iter()
                    .filter(|b| b.get("sessionKey").and_then(|v| v.as_str())
                        == Some(&kunci)).cloned().collect::<Vec<_>>());
            Ok(json!({"sessionKey": kunci, "branches": daftar}))
        }
        "sessions.fork" | "sessions.rewind" => {
            let kunci = match kunci_sesi(params, metode) {
                Ok(k) => k, Err(e) => return Some(Err(e)) };
            let id = kunci_ke_id_sesi(&kunci);
            let mut asal = Sesi::muat(&ctx.state_dir, &id);
            let indeks = params.get("messageIndex")
                .or_else(|| params.get("index"))
                .and_then(|v| v.as_u64()).map(|n| n as usize);
            // Cadangan cabang sebelum mengubah apa pun.
            let cabang_id = id_unik("branch");
            let mut cadangan = asal.clone();
            cadangan.id = cabang_id.clone();
            if let Err(e) = cadangan.simpan(&ctx.state_dir) {
                return Some(Err(galat(e)));
            }
            ctx.registry.ubah(|dok| seksi_larik(dok, "sessionBranches")
                .push(json!({"id": cabang_id, "sessionKey": kunci,
                    "branchSessionId": cabang_id,
                    "messageCount": asal.messages.len(),
                    "createdAtMs": sekarang_ms(),
                    "reason": metode})));
            if metode == "sessions.fork" {
                let baru_id = p_str(params, &["newKey", "targetKey"])
                    .map(|k| kunci_ke_id_sesi(k))
                    .unwrap_or_else(|| id_unik("sesi"));
                let mut baru = asal.clone();
                baru.id = baru_id.clone();
                if let Some(i) = indeks { baru.messages.truncate(i); }
                match baru.simpan(&ctx.state_dir) {
                    Ok(()) => Ok(json!({"ok": true, "key": kunci,
                        "newKey": id_sesi_ke_kunci(&baru_id),
                        "sessionId": baru_id, "branchId": cabang_id,
                        "messageCount": baru.messages.len()})),
                    Err(e) => Err(galat(e)),
                }
            } else {
                let sebelum = asal.messages.len();
                let target = indeks.unwrap_or_else(|| {
                    params.get("keepLast").and_then(|v| v.as_u64())
                        .map(|n| sebelum.saturating_sub(n as usize))
                        .unwrap_or(sebelum.saturating_sub(1))
                }).min(sebelum);
                asal.messages.truncate(target);
                match asal.simpan(&ctx.state_dir) {
                    Ok(()) => Ok(json!({"ok": true, "key": kunci,
                        "branchId": cabang_id, "before": sebelum,
                        "after": asal.messages.len()})),
                    Err(e) => Err(galat(e)),
                }
            }
        }
        "sessions.branches.switch" => {
            let kunci = match kunci_sesi(params, metode) {
                Ok(k) => k, Err(e) => return Some(Err(e)) };
            let branch_id = match wajib_any(params,
                &["branchId", "id"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let cabang = cari_larik(ctx, "sessionBranches", "id", &branch_id);
            let Some(cabang) = cabang else {
                return Some(Err(galat(format!(
                    "unknown branch id: {branch_id}")))) };
            let cabang_sesi_id = cabang.get("branchSessionId")
                .and_then(|v| v.as_str()).unwrap_or(&branch_id).to_string();
            let id = kunci_ke_id_sesi(&kunci);
            let mut sekarang = Sesi::muat(&ctx.state_dir, &id);
            let mut cadangan = sekarang.clone();
            cadangan.id = id_unik("branch");
            let _ = cadangan.simpan(&ctx.state_dir);
            let sumber = Sesi::muat(&ctx.state_dir, &cabang_sesi_id);
            sekarang.messages = sumber.messages;
            match sekarang.simpan(&ctx.state_dir) {
                Ok(()) => {
                    patch_meta(ctx, &kunci,
                        &json!({"activeBranchId": branch_id}));
                    Ok(json!({"ok": true, "key": kunci,
                              "branchId": branch_id,
                              "messageCount": sekarang.messages.len()}))
                }
                Err(e) => Err(galat(e)),
            }
        }
        "sessions.goal.update" | "sessions.goal.clear" => {
            let kunci = match kunci_sesi(params, metode) {
                Ok(k) => k, Err(e) => return Some(Err(e)) };
            let goal = if metode.ends_with("clear") { Value::Null } else {
                match p_str(params, &["goal", "text", "objective"]) {
                    Some(g) => json!({"text": g,
                                      "updatedAtMs": sekarang_ms()}),
                    None => params.get("goal").cloned().unwrap_or(Value::Null),
                }
            };
            patch_meta(ctx, &kunci, &json!({"goal": goal.clone()}));
            Ok(json!({"ok": true, "key": kunci, "goal": goal}))
        }
        "sessions.pluginPatch" => {
            let kunci = match kunci_sesi(params, metode) {
                Ok(k) => k, Err(e) => return Some(Err(e)) };
            let patch = params.get("patch").cloned()
                .unwrap_or_else(|| params.clone());
            let meta = patch_meta(ctx, &kunci, &patch);
            Ok(json!({"ok": true, "key": kunci, "meta": meta,
                      "session": baris(ctx, &kunci)}))
        }
        "sessions.groups.defaults" => {
            if params.get("defaults").is_some() || params.get("groupId").is_some() {
                let nilai = params.get("defaults").cloned()
                    .unwrap_or_else(|| params.clone());
                entri_objek(ctx, "sessionGroupDefaults", "defaults",
                    |e| { *e = nilai.clone(); e.clone() });
            }
            Ok(json!({"ok": true,
                      "defaults": baca_entri(ctx, "sessionGroupDefaults",
                                             "defaults")}))
        }
        "sessions.steer" | "sessions.steerTarget" | "sessions.steerActive" => {
            let kunci = kunci_sesi_atau_utama(params);
            let teks = p_str(params, &["message", "text", "steer"])
                .unwrap_or_default().to_string();
            if teks.is_empty() {
                return Some(Err(galat(format!("{metode}: message wajib ada"))));
            }
            let id = kunci_ke_id_sesi(&kunci);
            let mut s = Sesi::muat(&ctx.state_dir, &id);
            s.messages.push(Pesan::sistem(format!("[steer] {teks}")));
            if let Err(e) = s.simpan(&ctx.state_dir) {
                return Some(Err(galat(e)));
            }
            patch_meta(ctx, &kunci, &json!({"lastSteer": teks,
                "lastSteerAtMs": sekarang_ms(), "steerTarget": metode}));
            // Putaran yang sedang jalan tidak bisa disela dari luar.
            Ok(json!({"ok": true, "key": kunci, "queued": true,
                      "appliedToActiveRun": false}))
        }
        "sessions.companion.ask" | "sessions.companion.state"
        | "sessions.companion.reset" => {
            let kunci = kunci_sesi_atau_utama(params);
            let companion_key = format!("{kunci}:companion");
            match metode {
                "sessions.companion.state" => {
                    let id = kunci_ke_id_sesi(&companion_key);
                    let s = Sesi::muat(&ctx.state_dir, &id);
                    Ok(json!({"sessionKey": kunci,
                        "companionKey": companion_key,
                        "messageCount": s.messages.iter()
                            .filter(|m| m.role != Peran::System).count()}))
                }
                "sessions.companion.reset" => {
                    let id = kunci_ke_id_sesi(&companion_key);
                    match Sesi::baru(&id).simpan(&ctx.state_dir) {
                        Ok(()) => Ok(json!({"ok": true,
                                            "sessionKey": kunci})),
                        Err(e) => Err(galat(e)),
                    }
                }
                _ => {
                    let pesan = match wajib_any(params,
                        &["message", "question", "text"], metode) {
                        Ok(v) => v, Err(e) => return Some(Err(e)) };
                    putaran_sinkron(ctx, &companion_key, &pesan)
                }
            }
        }
        "sessions.diff" => {
            let kunci = match kunci_sesi(params, metode) {
                Ok(k) => k, Err(e) => return Some(Err(e)) };
            let lain = p_str(params, &["otherKey", "compareKey", "branchId"])
                .map(String::from);
            let teks = |k: &str| -> Vec<String> {
                Sesi::muat(&ctx.state_dir, &kunci_ke_id_sesi(k))
                    .messages.iter().filter(|m| m.role != Peran::System)
                    .map(|m| m.content.clone()).collect()
            };
            let a = teks(&kunci);
            let b = lain.as_deref().map(teks).unwrap_or_default();
            let added: Vec<_> = a.iter().filter(|x| !b.contains(x))
                .cloned().collect();
            let removed: Vec<_> = b.iter().filter(|x| !a.contains(x))
                .cloned().collect();
            Ok(json!({"key": kunci, "otherKey": lain,
                      "added": added, "removed": removed,
                      "messageCount": a.len(),
                      "otherMessageCount": b.len()}))
        }
        "sessions.catalog.list" | "sessions.catalog.read"
        | "sessions.catalog.continue" | "sessions.catalog.archive"
        | "sessions.catalog.import" | "sessions.catalog.resolve"
        | "sessions.catalog.route" | "sessions.catalog.startTerminal" => {
            katalog_sesi(metode, params, ctx, sesi)
        }
        "sessions.dispatch" | "sessions.reclaim" | "sessions.move"
        | "sessions.assignOwner" => {
            let kunci = match kunci_sesi(params, metode) {
                Ok(k) => k, Err(e) => return Some(Err(e)) };
            match metode {
                "sessions.move" => {
                    let target = match wajib_any(params,
                        &["targetKey", "newKey", "toKey"], metode) {
                        Ok(v) => id_sesi_ke_kunci(&kunci_ke_id_sesi(&v)),
                        Err(e) => return Some(Err(e)) };
                    let (id, target_id) =
                        (kunci_ke_id_sesi(&kunci), kunci_ke_id_sesi(&target));
                    if Sesi::jalur(&ctx.state_dir, &target_id).is_file()
                        && !params.get("overwrite").and_then(|v| v.as_bool())
                            .unwrap_or(false) {
                        return Some(Err(galat(format!(
                            "sessions.move: target sudah ada: {target}"))));
                    }
                    let mut s = Sesi::muat(&ctx.state_dir, &id);
                    s.id = target_id.clone();
                    if let Err(e) = s.simpan(&ctx.state_dir) {
                        return Some(Err(galat(e)));
                    }
                    if id != "utama" {
                        let _ = std::fs::remove_file(
                            Sesi::jalur(&ctx.state_dir, &id));
                    }
                    let meta = meta_sesi(ctx, &kunci);
                    patch_meta(ctx, &target, &meta);
                    Ok(json!({"ok": true, "key": target,
                              "fromKey": kunci, "sessionId": target_id}))
                }
                "sessions.assignOwner" => {
                    let owner = match wajib_any(params,
                        &["ownerId", "userId", "profileId", "owner"], metode) {
                        Ok(v) => v, Err(e) => return Some(Err(e)) };
                    patch_meta(ctx, &kunci, &json!({"ownerId": owner}));
                    Ok(json!({"ok": true, "key": kunci, "ownerId": owner}))
                }
                "sessions.dispatch" => {
                    let agent = p_str(params, &["agentId", "targetAgentId"])
                        .unwrap_or(AGEN_BAWAAN).to_string();
                    patch_meta(ctx, &kunci, &json!({
                        "dispatchedAgentId": agent,
                        "dispatchStatus": "dispatched",
                        "dispatchedAtMs": sekarang_ms()}));
                    if let Some(pesan) = p_str(params, &["message"]) {
                        let pesan = pesan.to_string();
                        sesi.mulai_chat(ctx, &kunci, &pesan, &id_unik("run"));
                    }
                    Ok(json!({"ok": true, "key": kunci, "agentId": agent,
                              "status": "dispatched"}))
                }
                _ => { // reclaim
                    patch_meta(ctx, &kunci, &json!({
                        "dispatchStatus": "reclaimed",
                        "dispatchedAgentId": Value::Null}));
                    Ok(json!({"ok": true, "key": kunci,
                              "status": "reclaimed"}))
                }
            }
        }
        "sessions.patchMany" => {
            let keys: Vec<String> = params.get("keys")
                .and_then(|v| v.as_array()).map(|a| a.iter()
                    .filter_map(|x| x.as_str().map(|k|
                        id_sesi_ke_kunci(&kunci_ke_id_sesi(k)))).collect())
                .unwrap_or_default();
            if keys.is_empty() {
                return Some(Err(galat("sessions.patchMany: keys wajib ada")));
            }
            let patch = params.get("patch").cloned()
                .unwrap_or_else(|| json!({}));
            for k in &keys { patch_meta(ctx, k, &patch); }
            Ok(json!({"ok": true, "patched": keys.len(), "keys": keys}))
        }
        "sessions.setInvolvement" => {
            let kunci = match kunci_sesi(params, metode) {
                Ok(k) => k, Err(e) => return Some(Err(e)) };
            let nilai = params.get("involvement").cloned()
                .or_else(|| params.get("level").cloned())
                .unwrap_or_else(|| json!("normal"));
            patch_meta(ctx, &kunci, &json!({"involvement": nilai.clone()}));
            Ok(json!({"ok": true, "key": kunci, "involvement": nilai}))
        }
        "sessions.title.prepare" => {
            let kunci = kunci_sesi_atau_utama(params);
            let id = kunci_ke_id_sesi(&kunci);
            let s = Sesi::muat(&ctx.state_dir, &id);
            let judul = s.messages.iter().find(|m| m.role == Peran::User)
                .map(|m| m.content.split_whitespace().take(8)
                    .collect::<Vec<_>>().join(" "))
                .filter(|j| !j.is_empty())
                .unwrap_or_else(|| "Sesi baru".into());
            if params.get("apply").and_then(|v| v.as_bool()).unwrap_or(false) {
                patch_meta(ctx, &kunci, &json!({"label": judul.clone(),
                                                "title": judul.clone()}));
            }
            Ok(json!({"ok": true, "key": kunci, "title": judul,
                      "prepared": true}))
        }
        "sessions.activitySummary.ensure" => {
            let kunci = kunci_sesi_atau_utama(params);
            let id = kunci_ke_id_sesi(&kunci);
            let s = Sesi::muat(&ctx.state_dir, &id);
            let nyata: Vec<_> = s.messages.iter()
                .filter(|m| m.role != Peran::System).collect();
            let ringkasan = json!({
                "messageCount": nyata.len(),
                "toolCalls": nyata.iter().map(|m| m.tool_calls.len())
                    .sum::<usize>(),
                "lastMessage": nyata.last().map(|m|
                    m.content.chars().take(160).collect::<String>()),
                "generatedAtMs": sekarang_ms(),
                "method": "extractive",
            });
            patch_meta(ctx, &kunci,
                       &json!({"activitySummary": ringkasan.clone()}));
            Ok(json!({"ok": true, "key": kunci, "summary": ringkasan}))
        }
        "sessions.providerReview.continue" => {
            let kunci = kunci_sesi_atau_utama(params);
            let pesan = p_str(params, &["message", "prompt"])
                .unwrap_or("Tinjau ulang jawaban terakhir dan lanjutkan.")
                .to_string();
            let run_id = id_unik("run");
            sesi.mulai_chat(ctx, &kunci, &pesan, &run_id);
            Ok(json!({"ok": true, "key": kunci, "runId": run_id,
                      "status": "started"}))
        }
        "sessions.processes.list" => Ok(json!({
            "processes": daftar_terminal().into_iter()
                .map(|t| json!({"id": t["id"], "pid": t["pid"],
                                "cwd": t["cwd"],
                                "sessionKey": t["sessionKey"]}))
                .collect::<Vec<_>>(),
        })),
        "sessions.processes.stop" => {
            let id = match wajib_any(params, &["id", "processId",
                                               "terminalId"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            Ok(json!({"ok": true, "id": id,
                      "stopped": tutup_terminal(&id)}))
        }
        "sessions.storage.status" | "sessions.storage.run" => {
            let dir = ctx.state_dir.join("sessions");
            let (mut berkas, mut byte) = (0u64, 0u64);
            let mut dibersihkan = 0u64;
            if let Ok(entri) = std::fs::read_dir(&dir) {
                for e in entri.flatten() {
                    berkas += 1;
                    byte += e.metadata().map(|m| m.len()).unwrap_or(0);
                    if metode.ends_with("run")
                        && e.path().extension().and_then(|x| x.to_str())
                            == Some("tmp")
                        && std::fs::remove_file(e.path()).is_ok() {
                        dibersihkan += 1;
                    }
                }
            }
            Ok(json!({"ok": true, "path": dir.display().to_string(),
                      "files": berkas, "bytes": byte,
                      "sessions": daftar_sesi(&ctx.state_dir).len(),
                      "cleanedTmpFiles": dibersihkan}))
        }
        "sessions.trajectoryArchive.status"
        | "sessions.trajectoryArchive.ack" => {
            if metode.ends_with("ack") {
                entri_objek(ctx, "trajectoryArchive", "state", |e| {
                    e["acknowledgedAtMs"] = json!(sekarang_ms());
                    e["acknowledged"] = json!(true);
                    e.clone()
                });
            }
            Ok(json!({"ok": true,
                      "archive": baca_entri(ctx, "trajectoryArchive",
                                            "state")}))
        }
        "sessions.github.options" | "sessions.github.status"
        | "sessions.github.readiness" => Ok(json!({
            "ok": true, "connected": false, "ready": false,
            "options": [],
            "reason": "gateway Rust tidak terhubung ke GitHub",
        })),
        "sessions.github.publish" | "sessions.github.confirm"
        | "sessions.github.action" => tidak_ada(metode,
            "publikasi GitHub butuh auth GitHub yang tidak ada di gateway Rust"),
        "sessions.files.download" | "sessions.files.set"
        | "sessions.files.reveal" | "sessions.files.assets"
        | "sessions.files.preview" | "sessions.files.preview.release" =>
            berkas_sesi(metode, params, ctx),
        _ => return None,
    })
}

fn katalog_sesi(metode: &str, params: &Value, ctx: &KonteksProtokol,
                sesi: &mut SesiProtokol) -> HasilMetode {
    match metode {
        "sessions.catalog.list" => {
            let config = config_bersama(ctx);
            let mut daftar: Vec<Value> = daftar_sesi(&ctx.state_dir)
                .iter().map(|info| {
                    let mut b = baris_sesi(info, &config);
                    let meta = meta_sesi(ctx,
                        &id_sesi_ke_kunci(&info.id));
                    b["archived"] = meta.get("archived").cloned()
                        .unwrap_or_else(|| json!(false));
                    b
                }).collect();
            if let Some(q) = p_str(params, &["query"]) {
                let q = q.to_ascii_lowercase();
                daftar.retain(|b| b.to_string().to_ascii_lowercase()
                    .contains(&q));
            }
            Ok(json!({"sessions": daftar, "count": daftar.len(),
                      "catalog": daftar}))
        }
        "sessions.catalog.read" | "sessions.catalog.resolve"
        | "sessions.catalog.route" => {
            let kunci = kunci_sesi(params, metode)?;
            let id = kunci_ke_id_sesi(&kunci);
            let s = Sesi::muat(&ctx.state_dir, &id);
            Ok(json!({"ok": true, "key": kunci, "sessionId": id,
                      "agentId": AGEN_BAWAAN,
                      "exists": Sesi::jalur(&ctx.state_dir, &id).is_file()
                          || id == "utama",
                      "session": baris(ctx, &kunci),
                      "messages": pesan_ke_json(&s)}))
        }
        "sessions.catalog.continue" => {
            let kunci = kunci_sesi(params, metode)?;
            let pesan = wajib_any(params, &["message", "text"], metode)?;
            let run_id = id_unik("run");
            sesi.mulai_chat(ctx, &kunci, &pesan, &run_id);
            Ok(json!({"ok": true, "key": kunci, "runId": run_id,
                      "status": "started"}))
        }
        "sessions.catalog.archive" => {
            let kunci = kunci_sesi(params, metode)?;
            let archived = params.get("archived").and_then(|v| v.as_bool())
                .unwrap_or(true);
            patch_meta(ctx, &kunci, &json!({"archived": archived}));
            Ok(json!({"ok": true, "key": kunci, "archived": archived}))
        }
        "sessions.catalog.import" => {
            let pesan_json = params.get("messages")
                .and_then(|v| v.as_array()).cloned().unwrap_or_default();
            if pesan_json.is_empty() {
                return Err(galat(
                    "sessions.catalog.import: messages wajib ada"));
            }
            let id = p_str(params, &["key", "sessionKey"])
                .map(|k| kunci_ke_id_sesi(k))
                .unwrap_or_else(|| id_unik("sesi"));
            let mut s = Sesi::baru(&id);
            for m in &pesan_json {
                let teks = m.get("content").and_then(|v| v.as_str())
                    .or_else(|| m.get("text").and_then(|v| v.as_str()))
                    .unwrap_or_default().to_string();
                s.messages.push(
                    match m.get("role").and_then(|v| v.as_str()) {
                        Some("assistant") => Pesan::asisten(teks),
                        Some("system") => Pesan::sistem(teks),
                        _ => Pesan::pengguna(teks),
                    });
            }
            s.simpan(&ctx.state_dir).map_err(galat)?;
            Ok(json!({"ok": true, "key": id_sesi_ke_kunci(&id),
                      "sessionId": id, "imported": pesan_json.len()}))
        }
        _ => { // startTerminal
            let kunci = kunci_sesi_atau_utama(params);
            let t = buka_terminal(ctx, params, Some(&kunci))?;
            Ok(json!({"ok": true, "key": kunci, "terminal": t}))
        }
    }
}

fn berkas_sesi(metode: &str, params: &Value, ctx: &KonteksProtokol)
    -> HasilMetode {
    let workspace = workspace_utama(ctx);
    match metode {
        "sessions.files.assets" => {
            let mut assets = Vec::new();
            let mut tumpukan = vec![(workspace.clone(), 0usize)];
            while let Some((dir, dalam)) = tumpukan.pop() {
                if dalam > 2 { continue; }
                if let Ok(entri) = std::fs::read_dir(&dir) {
                    for e in entri.flatten() {
                        let p = e.path();
                        if p.is_dir() {
                            if e.file_name() != ".git" {
                                tumpukan.push((p, dalam + 1));
                            }
                        } else if matches!(p.extension()
                            .and_then(|x| x.to_str()).unwrap_or(""),
                            "png" | "jpg" | "jpeg" | "gif" | "webp"
                            | "svg" | "mp4" | "mp3" | "wav" | "pdf") {
                            assets.push(json!({
                                "path": p.strip_prefix(&workspace)
                                    .unwrap_or(&p).display().to_string(),
                                "size": e.metadata().map(|m| m.len()).ok(),
                            }));
                        }
                    }
                }
            }
            Ok(json!({"workspace": workspace.display().to_string(),
                      "assets": assets}))
        }
        "sessions.files.reveal" => tidak_ada(metode,
            "membuka file manager GUI tidak tersedia di gateway Rust"),
        "sessions.files.preview.release" => {
            let id = wajib_any(params, &["id", "previewId", "path"],
                               metode)?;
            let ada = ctx.registry.ubah(|dok| {
                let sebelum = larik(dok, "filePreviews").len();
                seksi_larik(dok, "filePreviews").retain(|p|
                    p.get("id").and_then(|v| v.as_str()) != Some(&id));
                larik(dok, "filePreviews").len() != sebelum
            });
            Ok(json!({"ok": true, "id": id, "released": ada}))
        }
        _ => {
            let nama = wajib_any(params, &["path", "name"], metode)?;
            let jalur = di_workspace(ctx, &nama, metode)?;
            match metode {
                "sessions.files.set" => {
                    if let Some(induk) = jalur.parent() {
                        std::fs::create_dir_all(induk)
                            .map_err(|e| galat(e.to_string()))?;
                    }
                    let byte = if let Some(b64) =
                        p_str(params, &["contentBase64", "base64"]) {
                        b64_decode(b64).ok_or_else(|| galat(
                            "sessions.files.set: base64 tidak valid"))?
                    } else {
                        params.get("content").and_then(|v| v.as_str())
                            .ok_or_else(|| galat(
                                "sessions.files.set: content wajib ada"))?
                            .as_bytes().to_vec()
                    };
                    std::fs::write(&jalur, &byte)
                        .map_err(|e| galat(e.to_string()))?;
                    Ok(json!({"ok": true, "path": nama,
                              "size": byte.len()}))
                }
                "sessions.files.download" => {
                    let byte = std::fs::read(&jalur).map_err(|_| galat(
                        format!("sessions.files.download: tidak ditemukan: {nama}")))?;
                    if byte.len() > 8 * 1024 * 1024 {
                        return tidak_ada(metode,
                            "berkas lebih dari 8 MiB tidak dikirim lewat gateway");
                    }
                    Ok(json!({"path": nama, "size": byte.len(),
                              "contentBase64": b64_encode(&byte)}))
                }
                _ => { // preview
                    let isi = std::fs::read_to_string(&jalur)
                        .unwrap_or_default();
                    let id = id_unik("preview");
                    ctx.registry.ubah(|dok| seksi_larik(dok, "filePreviews")
                        .push(json!({"id": id, "path": nama,
                                     "createdAtMs": sekarang_ms()})));
                    Ok(json!({"id": id, "previewId": id, "path": nama,
                        "exists": jalur.is_file(),
                        "size": std::fs::metadata(&jalur)
                            .map(|m| m.len()).ok(),
                        "content": isi.chars().take(20_000)
                            .collect::<String>()}))
                }
            }
        }
    }
}

// ---------- skills library / proposals / curator ----------

struct SkillDisk {
    nama: String,
    deskripsi: String,
    kategori: String,
    dir: PathBuf,
    sumber: &'static str,
    isi: String,
}
fn frontmatter(isi: &str, kunci: &str) -> Option<String> {
    isi.lines().find_map(|b| b.strip_prefix(&format!("{kunci}:")))
        .map(|s| s.trim().trim_matches('"').trim_matches('\'').to_string())
        .filter(|s| !s.is_empty())
}
fn temukan_skill(ctx: &KonteksProtokol) -> Vec<SkillDisk> {
    let workspace = workspace_utama(ctx);
    let mut hasil: Vec<SkillDisk> = Vec::new();
    for (akar, sumber) in [(workspace.join("skills"), "workspace"),
                           (ctx.state_dir.join("skills"), "managed")] {
        if let Ok(entri) = std::fs::read_dir(&akar) {
            for e in entri.flatten() {
                let jalur = e.path().join("SKILL.md");
                let Ok(isi) = std::fs::read_to_string(&jalur) else { continue };
                let nama = frontmatter(&isi, "name").unwrap_or_else(||
                    e.file_name().to_string_lossy().to_string());
                if hasil.iter().any(|s| s.nama == nama) { continue; }
                hasil.push(SkillDisk {
                    deskripsi: frontmatter(&isi, "description")
                        .unwrap_or_default(),
                    kategori: frontmatter(&isi, "category")
                        .unwrap_or_else(|| "umum".into()),
                    nama, dir: e.path(), sumber, isi,
                });
            }
        }
    }
    hasil.sort_by(|a, b| a.nama.cmp(&b.nama));
    hasil
}
fn skill_json(ctx: &KonteksProtokol, s: &SkillDisk, dengan_isi: bool) -> Value {
    let nonaktif = ctx.registry.baca(|dok|
        larik(dok, "skillsDisabled").iter()
            .any(|x| x.as_str() == Some(&s.nama)));
    let pinned = ctx.registry.baca(|dok|
        larik(dok, "skillsPinned").iter()
            .any(|x| x.as_str() == Some(&s.nama)));
    let mut v = json!({
        "name": s.nama, "description": s.deskripsi,
        "category": s.kategori, "source": s.sumber,
        "path": s.dir.join("SKILL.md").display().to_string(),
        "dir": s.dir.display().to_string(),
        "enabled": !nonaktif, "pinned": pinned,
    });
    if dengan_isi { v["content"] = json!(s.isi); }
    v
}
fn tulis_skill(ctx: &KonteksProtokol, nama: &str, isi: &str)
    -> Result<PathBuf, crate::methods::Galat> {
    let dir = ctx.state_dir.join("skills").join(slug(nama));
    std::fs::create_dir_all(&dir).map_err(|e| galat(e.to_string()))?;
    let jalur = dir.join("SKILL.md");
    std::fs::write(&jalur, isi).map_err(|e| galat(e.to_string()))?;
    Ok(jalur)
}
fn isi_skill_param(params: &Value, metode: &str)
    -> Result<(String, String), crate::methods::Galat> {
    let nama = wajib_any(params, &["name", "skillName", "id"], metode)?;
    let isi = if let Some(c) = params.get("content").and_then(|v| v.as_str()) {
        c.to_string()
    } else if let Some(b64) = p_str(params, &["contentBase64", "base64"]) {
        String::from_utf8(b64_decode(b64).ok_or_else(||
            galat(format!("{metode}: base64 tidak valid")))?)
            .map_err(|_| galat(format!("{metode}: isi bukan UTF-8")))?
    } else {
        let deskripsi = p_str(params, &["description"]).unwrap_or_default();
        format!("---\nname: {nama}\ndescription: {deskripsi}\n---\n\n{}\n",
                p_str(params, &["body", "instructions"]).unwrap_or_default())
    };
    Ok((nama, isi))
}
fn salin_skill_dari(ctx: &KonteksProtokol, sumber: &Path, metode: &str)
    -> HasilMetode {
    let skill_md = if sumber.is_dir() { sumber.join("SKILL.md") }
        else { sumber.to_path_buf() };
    let isi = std::fs::read_to_string(&skill_md).map_err(|_| galat(
        format!("{metode}: SKILL.md tidak ditemukan di {}",
                sumber.display())))?;
    let nama = frontmatter(&isi, "name").unwrap_or_else(||
        sumber.file_name().map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "skill".into()));
    let jalur = tulis_skill(ctx, &nama, &isi)?;
    Ok(json!({"ok": true, "name": nama,
              "path": jalur.display().to_string(), "installed": true}))
}
fn skills_lanjutan(metode: &str, params: &Value, ctx: &KonteksProtokol)
    -> Option<HasilMetode> {
    Some(match metode {
        "skills.library.list" => Ok(json!({
            "skills": temukan_skill(ctx).iter()
                .map(|s| skill_json(ctx, s, false)).collect::<Vec<_>>(),
            "managedSkillsDir": ctx.state_dir.join("skills")
                .display().to_string(),
        })),
        "skills.library.read" | "skills.skillCard" => {
            let nama = match wajib_any(params, &["name", "skillName", "id"],
                                       metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            match temukan_skill(ctx).into_iter().find(|s| s.nama == nama) {
                Some(s) => Ok(json!({"skill": skill_json(ctx, &s, true),
                                     "card": skill_json(ctx, &s, false)})),
                None => Err(galat(format!("unknown skill: {nama}"))),
            }
        }
        "skills.library.save" | "skills.library.upload" => {
            match isi_skill_param(params, metode) {
                Ok((nama, isi)) => match tulis_skill(ctx, &nama, &isi) {
                    Ok(jalur) => Ok(json!({"ok": true, "name": nama,
                        "path": jalur.display().to_string(),
                        "size": isi.len()})),
                    Err(e) => Err(e),
                },
                Err(e) => Err(e),
            }
        }
        "skills.library.mutate" => {
            let nama = match wajib_any(params, &["name", "skillName"],
                                       metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let aksi = p_str(params, &["action", "op"])
                .unwrap_or("update").to_string();
            match aksi.as_str() {
                "delete" | "remove" => {
                    let ada = temukan_skill(ctx).into_iter()
                        .find(|s| s.nama == nama);
                    match ada {
                        Some(s) if s.sumber == "managed" => {
                            // Pindah ke trash, bukan hapus permanen.
                            let trash = ctx.state_dir.join("skills-trash")
                                .join(format!("{}-{}", slug(&nama),
                                              sekarang_ms()));
                            let _ = std::fs::create_dir_all(
                                trash.parent().unwrap());
                            match std::fs::rename(&s.dir, &trash) {
                                Ok(()) => Ok(json!({"ok": true,
                                    "name": nama, "deleted": true,
                                    "trashPath": trash.display()
                                        .to_string()})),
                                Err(e) => Err(galat(e.to_string())),
                            }
                        }
                        Some(_) => Err(galat(
                            "skills.library.mutate: skill workspace tidak dihapus gateway")),
                        None => Err(galat(format!("unknown skill: {nama}"))),
                    }
                }
                "enable" | "disable" => {
                    let nonaktif = aksi == "disable";
                    ctx.registry.ubah(|dok| {
                        let daftar = seksi_larik(dok, "skillsDisabled");
                        daftar.retain(|x| x.as_str() != Some(&nama));
                        if nonaktif { daftar.push(json!(nama)); }
                    });
                    Ok(json!({"ok": true, "name": nama,
                              "enabled": !nonaktif}))
                }
                "rename" => {
                    let baru = match wajib_any(params,
                        &["newName", "to"], metode) {
                        Ok(v) => v, Err(e) => return Some(Err(e)) };
                    match temukan_skill(ctx).into_iter()
                        .find(|s| s.nama == nama) {
                        Some(s) => {
                            let isi = s.isi.replacen(
                                &format!("name: {nama}"),
                                &format!("name: {baru}"), 1);
                            match tulis_skill(ctx, &baru, &isi) {
                                Ok(jalur) => Ok(json!({"ok": true,
                                    "name": baru,
                                    "path": jalur.display().to_string()})),
                                Err(e) => Err(e),
                            }
                        }
                        None => Err(galat(format!("unknown skill: {nama}"))),
                    }
                }
                _ => match isi_skill_param(params, metode) {
                    Ok((n, isi)) => match tulis_skill(ctx, &n, &isi) {
                        Ok(jalur) => Ok(json!({"ok": true, "name": n,
                            "path": jalur.display().to_string()})),
                        Err(e) => Err(e),
                    },
                    Err(e) => Err(e),
                },
            }
        }
        "skills.library.activate" => {
            let nama = match wajib_any(params, &["name", "skillName"],
                                       metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            match temukan_skill(ctx).into_iter().find(|s| s.nama == nama) {
                Some(s) => {
                    ctx.registry.ubah(|dok| {
                        seksi_larik(dok, "skillsDisabled")
                            .retain(|x| x.as_str() != Some(&nama));
                        seksi_objek(dok, "skillsActive")
                            .insert(nama.clone(), json!(sekarang_ms()));
                    });
                    Ok(json!({"ok": true, "name": nama, "enabled": true,
                              "skill": skill_json(ctx, &s, false)}))
                }
                None => Err(galat(format!("unknown skill: {nama}"))),
            }
        }
        "skills.library.import" | "skills.install" | "skills.update" => {
            let sumber = p_str(params,
                &["source", "path", "url", "sourcePath", "name"])
                .map(String::from);
            match sumber {
                Some(s) if s.starts_with("http://")
                    || s.starts_with("https://") => tidak_ada(metode,
                    "install skill dari jaringan/registry jauh tidak tersedia di gateway Rust; beri path lokal"),
                Some(s) => {
                    let jalur = if Path::new(&s).is_absolute() {
                        PathBuf::from(&s)
                    } else { workspace_utama(ctx).join(&s) };
                    if jalur.exists() {
                        salin_skill_dari(ctx, &jalur, metode)
                    } else if metode == "skills.update" {
                        tidak_ada(metode,
                            "update skill butuh sumber lokal yang ada; registry jauh tidak tersedia")
                    } else {
                        Err(galat(format!(
                            "{metode}: sumber lokal tidak ditemukan: {s}")))
                    }
                }
                None => Err(galat(format!("{metode}: source/path wajib ada"))),
            }
        }
        "skills.securityVerdicts" => {
            let pola = ["curl", "wget", "rm -rf", "eval(", "base64 -d",
                        "chmod 777", "| sh", "| bash"];
            let verdicts: Vec<Value> = temukan_skill(ctx).iter().map(|s| {
                let rendah = s.isi.to_ascii_lowercase();
                let temuan: Vec<&str> = pola.iter().cloned()
                    .filter(|p| rendah.contains(p)).collect();
                json!({"name": s.nama,
                       "verdict": if temuan.is_empty() { "ok" }
                                  else { "review" },
                       "findings": temuan})
            }).collect();
            Ok(json!({"verdicts": verdicts}))
        }
        "skills.bins" => {
            let mut bins: Vec<String> = params.get("bins")
                .and_then(|v| v.as_array()).map(|a| a.iter()
                    .filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default();
            if bins.is_empty() {
                for s in temukan_skill(ctx) {
                    if let Some(b) = frontmatter(&s.isi, "bins") {
                        for nama in b.trim_matches(['[', ']']).split(',') {
                            let nama = nama.trim().trim_matches('"')
                                .to_string();
                            if !nama.is_empty() && !bins.contains(&nama) {
                                bins.push(nama);
                            }
                        }
                    }
                }
            }
            let path_env = std::env::var("PATH").unwrap_or_default();
            let hasil: Vec<Value> = bins.iter().map(|b| {
                let ditemukan = path_env.split(':')
                    .map(|d| Path::new(d).join(b))
                    .find(|p| p.is_file());
                json!({"name": b, "available": ditemukan.is_some(),
                       "path": ditemukan.map(|p| p.display().to_string())})
            }).collect();
            Ok(json!({"bins": hasil}))
        }
        "skills.upload.begin" | "skills.upload.chunk"
        | "skills.upload.commit" => {
            let upload_id = p_str(params, &["uploadId", "id"])
                .map(String::from).unwrap_or_else(|| id_unik("upload"));
            match metode {
                "skills.upload.begin" => {
                    entri_objek(ctx, "skillUploads", &upload_id, |e| {
                        *e = json!({"id": upload_id,
                            "name": params.get("name").cloned()
                                .unwrap_or(Value::Null),
                            "chunks": [], "createdAtMs": sekarang_ms()});
                        e.clone()
                    });
                    Ok(json!({"ok": true, "uploadId": upload_id}))
                }
                "skills.upload.chunk" => {
                    let chunk = match wajib_any(params,
                        &["chunk", "data", "contentBase64"], metode) {
                        Ok(v) => v, Err(e) => return Some(Err(e)) };
                    let ada = baca_entri(ctx, "skillUploads", &upload_id)
                        .get("id").is_some();
                    if !ada {
                        return Some(Err(galat(format!(
                            "unknown uploadId: {upload_id}"))));
                    }
                    let n = entri_objek(ctx, "skillUploads", &upload_id,
                        |e| {
                            if let Some(a) = e["chunks"].as_array_mut() {
                                a.push(json!(chunk));
                                json!(a.len())
                            } else { json!(0) }
                        });
                    Ok(json!({"ok": true, "uploadId": upload_id,
                              "chunks": n}))
                }
                _ => {
                    let entri = baca_entri(ctx, "skillUploads", &upload_id);
                    let chunks: Vec<String> = entri.get("chunks")
                        .and_then(|v| v.as_array()).map(|a| a.iter()
                            .filter_map(|x| x.as_str().map(String::from))
                            .collect()).unwrap_or_default();
                    if chunks.is_empty() {
                        return Some(Err(galat(
                            "skills.upload.commit: belum ada chunk")));
                    }
                    let gabung = chunks.concat();
                    let isi = match b64_decode(&gabung)
                        .and_then(|b| String::from_utf8(b).ok()) {
                        Some(i) => i,
                        None => gabung,
                    };
                    let nama = p_str(params, &["name", "skillName"])
                        .map(String::from)
                        .or_else(|| entri.get("name")
                            .and_then(|v| v.as_str()).map(String::from))
                        .or_else(|| frontmatter(&isi, "name"))
                        .unwrap_or_else(|| "skill-unggahan".into());
                    match tulis_skill(ctx, &nama, &isi) {
                        Ok(jalur) => Ok(json!({"ok": true, "name": nama,
                            "uploadId": upload_id,
                            "path": jalur.display().to_string()})),
                        Err(e) => Err(e),
                    }
                }
            }
        }
        "skills.curator.status" | "skills.curator.pin"
        | "skills.curator.unpin" | "skills.curator.restore" => {
            if metode == "skills.curator.status" {
                let skills = temukan_skill(ctx);
                return Some(Ok(json!({
                    "total": skills.len(),
                    "pinned": ctx.registry.baca(|dok|
                        larik(dok, "skillsPinned").to_vec()),
                    "disabled": ctx.registry.baca(|dok|
                        larik(dok, "skillsDisabled").to_vec()),
                    "skills": skills.iter()
                        .map(|s| skill_json(ctx, s, false))
                        .collect::<Vec<_>>(),
                })));
            }
            let nama = match wajib_any(params, &["name", "skillName"],
                                       metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            if metode == "skills.curator.restore" {
                let trash = ctx.state_dir.join("skills-trash");
                let mut kandidat: Vec<PathBuf> = std::fs::read_dir(&trash)
                    .map(|e| e.flatten().map(|x| x.path())
                        .filter(|p| p.file_name()
                            .map(|n| n.to_string_lossy()
                                .starts_with(&slug(&nama)))
                            .unwrap_or(false)).collect())
                    .unwrap_or_default();
                kandidat.sort();
                match kandidat.pop() {
                    Some(dari) => {
                        let ke = ctx.state_dir.join("skills")
                            .join(slug(&nama));
                        if ke.exists() {
                            return Some(Err(galat(format!(
                                "skills.curator.restore: skill sudah ada: {nama}"))));
                        }
                        match std::fs::rename(&dari, &ke) {
                            Ok(()) => Ok(json!({"ok": true, "name": nama,
                                                "restored": true})),
                            Err(e) => Err(galat(e.to_string())),
                        }
                    }
                    None => Err(galat(format!(
                        "skills.curator.restore: tidak ada di trash: {nama}"))),
                }
            } else {
                let pin = metode.ends_with("pin")
                    && !metode.ends_with("unpin");
                ctx.registry.ubah(|dok| {
                    let daftar = seksi_larik(dok, "skillsPinned");
                    daftar.retain(|x| x.as_str() != Some(&nama));
                    if pin { daftar.push(json!(nama)); }
                });
                Ok(json!({"ok": true, "name": nama, "pinned": pin}))
            }
        }
        _ if metode.starts_with("skills.proposals.") =>
            proposals_skill(metode, params, ctx),
        _ => return None,
    })
}

fn proposals_skill(metode: &str, params: &Value, ctx: &KonteksProtokol)
    -> HasilMetode {
    let id_param = p_str(params, &["id", "proposalId"]).map(String::from);
    match metode {
        "skills.proposals.list" => Ok(json!({
            "proposals": ctx.registry.baca(|dok|
                larik(dok, "skillProposals").to_vec()),
        })),
        "skills.proposals.historyStatus" => Ok(json!({
            "ok": true,
            "proposals": ctx.registry.baca(|dok|
                larik(dok, "skillProposals").len()),
            "skills": temukan_skill(ctx).len(),
            "lastScanAtMs": baca_entri(ctx, "skillProposalsMeta", "state")
                .get("lastScanAtMs").cloned().unwrap_or(Value::Null),
        })),
        "skills.proposals.historyScan" => {
            let skills = temukan_skill(ctx);
            entri_objek(ctx, "skillProposalsMeta", "state", |e| {
                e["lastScanAtMs"] = json!(sekarang_ms());
                e.clone()
            });
            Ok(json!({"ok": true, "scanned": skills.len(),
                      "skills": skills.iter().map(|s| s.nama.clone())
                          .collect::<Vec<_>>()}))
        }
        "skills.proposals.create" => {
            let (nama, isi) = isi_skill_param(params, metode)?;
            let proposal = json!({
                "id": id_unik("proposal"), "name": nama, "content": isi,
                "status": "pending", "createdAtMs": sekarang_ms(),
                "events": [{"action": "created", "ts": sekarang_ms()}],
            });
            ctx.registry.ubah(|dok| seksi_larik(dok, "skillProposals")
                .push(proposal.clone()));
            Ok(json!({"ok": true, "proposal": proposal}))
        }
        "skills.proposals.inspect" | "skills.proposals.events.list"
        | "skills.proposals.evaluate" => {
            let id = id_param.ok_or_else(||
                galat(format!("{metode}: id wajib ada")))?;
            let proposal = cari_larik(ctx, "skillProposals", "id", &id)
                .ok_or_else(|| galat(format!("unknown proposal id: {id}")))?;
            if metode.ends_with("events.list") {
                return Ok(json!({"id": id,
                    "events": proposal.get("events").cloned()
                        .unwrap_or_else(|| json!([]))}));
            }
            if metode.ends_with("evaluate") {
                let isi = proposal.get("content")
                    .and_then(|v| v.as_str()).unwrap_or_default();
                let checks = json!({
                    "hasName": frontmatter(isi, "name").is_some(),
                    "hasDescription":
                        frontmatter(isi, "description").is_some(),
                    "length": isi.len(),
                    "suspicious": (["curl", "rm -rf", "eval("].iter()
                        .any(|p| isi.to_ascii_lowercase().contains(p))),
                });
                return Ok(json!({"id": id, "checks": checks,
                    "verdict": if checks["suspicious"] == true {
                        "review" } else { "ok" }}));
            }
            Ok(json!({"proposal": proposal}))
        }
        _ => {
            // update/revise/requestRevision/apply/reject/quarantine
            let id = id_param.ok_or_else(||
                galat(format!("{metode}: id wajib ada")))?;
            let status_baru = match metode {
                "skills.proposals.apply" => "applied",
                "skills.proposals.reject" => "rejected",
                "skills.proposals.quarantine" => "quarantined",
                "skills.proposals.requestRevision" => "revision-requested",
                _ => "pending",
            };
            let hasil = ctx.registry.ubah(|dok| {
                let p = seksi_larik(dok, "skillProposals").iter_mut()
                    .find(|x| x.get("id").and_then(|v| v.as_str())
                        == Some(&id))?;
                if let Some(c) = params.get("content") {
                    p["content"] = c.clone();
                }
                if let Some(n) = p_str(params, &["note", "feedback"]) {
                    p["note"] = json!(n);
                }
                p["status"] = json!(status_baru);
                p["updatedAtMs"] = json!(sekarang_ms());
                if let Some(a) = p["events"].as_array_mut() {
                    a.push(json!({"action": metode,
                                  "ts": sekarang_ms()}));
                }
                Some(p.clone())
            });
            let Some(proposal) = hasil else {
                return Err(galat(format!("unknown proposal id: {id}")));
            };
            if metode == "skills.proposals.apply" {
                let nama = proposal.get("name").and_then(|v| v.as_str())
                    .unwrap_or("skill").to_string();
                let isi = proposal.get("content").and_then(|v| v.as_str())
                    .unwrap_or_default().to_string();
                let jalur = tulis_skill(ctx, &nama, &isi)?;
                return Ok(json!({"ok": true, "proposal": proposal,
                    "path": jalur.display().to_string()}));
            }
            Ok(json!({"ok": true, "proposal": proposal}))
        }
    }
}

// ---------- templates ----------

fn temukan_template(ctx: &KonteksProtokol) -> Vec<Value> {
    let workspace = workspace_utama(ctx);
    let mut hasil = Vec::new();
    for akar in [workspace.join("templates"),
                 ctx.state_dir.join("templates")] {
        if let Ok(entri) = std::fs::read_dir(&akar) {
            for e in entri.flatten() {
                let dir = e.path();
                if !dir.is_dir() { continue; }
                let manifest = std::fs::read_to_string(
                    dir.join("template.json")).ok()
                    .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                    .unwrap_or_else(|| json!({}));
                let id = manifest.get("id").and_then(|v| v.as_str())
                    .map(String::from)
                    .unwrap_or_else(|| e.file_name()
                        .to_string_lossy().to_string());
                if hasil.iter().any(|t: &Value|
                    t.get("id").and_then(|v| v.as_str()) == Some(&id)) {
                    continue;
                }
                let mut t = manifest;
                t["id"] = json!(id);
                if t.get("name").is_none() { t["name"] = json!(id); }
                t["path"] = json!(dir.display().to_string());
                hasil.push(t);
            }
        }
    }
    hasil
}
fn templates(metode: &str, params: &Value, ctx: &KonteksProtokol)
    -> Option<HasilMetode> {
    Some(match metode {
        "templates.catalog.search" => {
            let q = p_str(params, &["query"]).unwrap_or_default()
                .to_ascii_lowercase();
            let daftar: Vec<Value> = temukan_template(ctx).into_iter()
                .filter(|t| q.is_empty()
                    || t.to_string().to_ascii_lowercase().contains(&q))
                .collect();
            Ok(json!({"templates": daftar, "count": daftar.len(),
                      "source": "local"}))
        }
        "templates.catalog.detail" | "templates.catalog.preview" => {
            let id = match wajib_any(params, &["id", "templateId", "name"],
                                     metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            match temukan_template(ctx).into_iter()
                .find(|t| t.get("id").and_then(|v| v.as_str()) == Some(&id)) {
                Some(t) => {
                    let dir = PathBuf::from(t["path"].as_str()
                        .unwrap_or_default());
                    let berkas: Vec<String> = std::fs::read_dir(&dir)
                        .map(|e| e.flatten()
                            .map(|x| x.file_name()
                                .to_string_lossy().to_string()).collect())
                        .unwrap_or_default();
                    let readme = std::fs::read_to_string(dir.join("README.md"))
                        .unwrap_or_default();
                    Ok(json!({"template": t, "files": berkas,
                        "preview": readme.chars().take(5000)
                            .collect::<String>()}))
                }
                None => Err(galat(format!("unknown template id: {id}"))),
            }
        }
        "templates.drafts.create" | "templates.drafts.read"
        | "templates.drafts.save" | "templates.drafts.review" => {
            match metode {
                "templates.drafts.create" => {
                    let draft = json!({
                        "id": id_unik("draft"),
                        "name": p_str(params, &["name"])
                            .unwrap_or("Draft template"),
                        "content": params.get("content").cloned()
                            .unwrap_or_else(|| json!({})),
                        "status": "draft",
                        "createdAtMs": sekarang_ms(),
                    });
                    ctx.registry.ubah(|dok|
                        seksi_larik(dok, "templateDrafts")
                            .push(draft.clone()));
                    Ok(json!({"ok": true, "draft": draft}))
                }
                "templates.drafts.read" => {
                    let id = match wajib_any(params, &["id", "draftId"],
                                             metode) {
                        Ok(v) => v, Err(e) => return Some(Err(e)) };
                    match cari_larik(ctx, "templateDrafts", "id", &id) {
                        Some(d) => Ok(json!({"draft": d})),
                        None => Err(galat(format!("unknown draft id: {id}"))),
                    }
                }
                _ => {
                    let id = match wajib_any(params, &["id", "draftId"],
                                             metode) {
                        Ok(v) => v, Err(e) => return Some(Err(e)) };
                    let hasil = ctx.registry.ubah(|dok| {
                        let d = seksi_larik(dok, "templateDrafts")
                            .iter_mut().find(|x|
                                x.get("id").and_then(|v| v.as_str())
                                    == Some(&id))?;
                        if metode.ends_with("save") {
                            if let Some(c) = params.get("content") {
                                d["content"] = c.clone();
                            }
                            if let Some(n) = p_str(params, &["name"]) {
                                d["name"] = json!(n);
                            }
                        } else {
                            d["status"] = json!("reviewed");
                            d["review"] = json!({
                                "hasName": d.get("name")
                                    .and_then(|v| v.as_str())
                                    .map(|n| !n.is_empty())
                                    .unwrap_or(false),
                                "reviewedAtMs": sekarang_ms(),
                            });
                        }
                        d["updatedAtMs"] = json!(sekarang_ms());
                        Some(d.clone())
                    });
                    match hasil {
                        Some(d) => Ok(json!({"ok": true, "draft": d})),
                        None => Err(galat(format!("unknown draft id: {id}"))),
                    }
                }
            }
        }
        "templates.drafts.signIn" | "templates.drafts.publish" =>
            tidak_ada(metode,
                "publikasi template ke katalog jauh butuh akun yang tidak ada di gateway Rust"),
        "templates.add.plan" | "templates.add.apply"
        | "templates.add.status" => {
            if metode.ends_with("status") {
                return Some(Ok(json!({"ok": true,
                    "applied": ctx.registry.baca(|dok|
                        larik(dok, "templatesApplied").to_vec())})));
            }
            let id = match wajib_any(params, &["id", "templateId", "name"],
                                     metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let template = temukan_template(ctx).into_iter()
                .find(|t| t.get("id").and_then(|v| v.as_str()) == Some(&id));
            let Some(template) = template else {
                return Some(Err(galat(format!(
                    "unknown template id: {id}")))) };
            let sumber = PathBuf::from(template["path"].as_str()
                .unwrap_or_default());
            let target_rel = p_str(params, &["target", "targetPath"])
                .unwrap_or(&id).to_string();
            let target = match di_workspace(ctx, &target_rel, metode) {
                Ok(t) => t, Err(e) => return Some(Err(e)) };
            let berkas: Vec<String> = std::fs::read_dir(&sumber)
                .map(|e| e.flatten().filter(|x| x.path().is_file())
                    .map(|x| x.file_name().to_string_lossy().to_string())
                    .collect()).unwrap_or_default();
            if metode.ends_with("plan") {
                return Some(Ok(json!({"ok": true, "templateId": id,
                    "target": target.display().to_string(),
                    "files": berkas,
                    "targetExists": target.exists()})));
            }
            if target.exists()
                && !params.get("force").and_then(|v| v.as_bool())
                    .unwrap_or(false) {
                return Some(Err(galat(format!(
                    "templates.add.apply: target sudah ada: {}",
                    target.display()))));
            }
            let mut disalin = Vec::new();
            for nama in &berkas {
                if nama == "template.json" { continue; }
                let _ = std::fs::create_dir_all(&target);
                if std::fs::copy(sumber.join(nama), target.join(nama))
                    .is_ok() {
                    disalin.push(nama.clone());
                }
            }
            ctx.registry.ubah(|dok| seksi_larik(dok, "templatesApplied")
                .push(json!({"templateId": id,
                    "target": target.display().to_string(),
                    "appliedAtMs": sekarang_ms()})));
            Ok(json!({"ok": true, "templateId": id,
                      "target": target.display().to_string(),
                      "files": disalin}))
        }
        "templates.scripts.list" | "templates.scripts.review"
        | "templates.scripts.enable" => {
            let mut scripts = Vec::new();
            for t in temukan_template(ctx) {
                let dir = PathBuf::from(t["path"].as_str()
                    .unwrap_or_default()).join("scripts");
                if let Ok(entri) = std::fs::read_dir(&dir) {
                    for e in entri.flatten() {
                        if e.path().is_file() {
                            scripts.push(json!({
                                "templateId": t["id"],
                                "name": e.file_name()
                                    .to_string_lossy(),
                                "path": e.path().display().to_string(),
                            }));
                        }
                    }
                }
            }
            if metode.ends_with("list") {
                return Some(Ok(json!({"scripts": scripts})));
            }
            let nama = match wajib_any(params, &["name", "script", "path"],
                                       metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let ditemukan = scripts.iter().find(|s|
                s.get("name").and_then(|v| v.as_str()) == Some(&nama)
                || s.get("path").and_then(|v| v.as_str()) == Some(&nama))
                .cloned();
            match ditemukan {
                Some(s) => {
                    if metode.ends_with("enable") {
                        let enabled = params.get("enabled")
                            .and_then(|v| v.as_bool()).unwrap_or(true);
                        entri_objek(ctx, "templateScripts", &nama, |e| {
                            e["enabled"] = json!(enabled);
                            e.clone()
                        });
                        Ok(json!({"ok": true, "script": s,
                                  "enabled": enabled}))
                    } else {
                        let isi = std::fs::read_to_string(
                            s["path"].as_str().unwrap_or_default())
                            .unwrap_or_default();
                        Ok(json!({"script": s,
                            "content": isi.chars().take(20_000)
                                .collect::<String>(),
                            "suspicious": (["curl", "rm -rf"].iter()
                                .any(|p| isi.to_ascii_lowercase()
                                    .contains(p)))}))
                    }
                }
                None => Err(galat(format!("unknown template script: {nama}"))),
            }
        }
        _ => return None,
    })
}

// ---------- talk client/session ----------

fn talk(metode: &str, params: &Value, ctx: &KonteksProtokol,
        sesi: &mut SesiProtokol) -> Option<HasilMetode> {
    Some(match metode {
        "talk.client.create" | "talk.session.create" => {
            let id = id_unik("talk");
            let kunci = kunci_sesi_atau_utama(params);
            let entri = json!({
                "id": id, "talkSessionId": id, "sessionKey": kunci,
                "status": "open", "transcript": [], "audioBytes": 0,
                "createdAtMs": sekarang_ms(),
                "realtime": false,
            });
            ctx.registry.ubah(|dok| seksi_larik(dok, "talkSessions")
                .push(entri.clone()));
            Ok(json!({"ok": true, "id": id, "talkSessionId": id,
                      "sessionKey": kunci, "status": "open",
                      "realtime": false}))
        }
        "talk.client.transcript" | "talk.client.close"
        | "talk.client.toolCall" | "talk.client.steer"
        | "talk.session.appendAudio" | "talk.session.cancelOutput"
        | "talk.session.acknowledgeMark"
        | "talk.session.submitToolResult" | "talk.session.steer"
        | "talk.session.close" => {
            let id = match wajib_any(params,
                &["id", "talkSessionId", "clientId", "sessionId"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let hasil = ctx.registry.ubah(|dok| {
                let e = seksi_larik(dok, "talkSessions").iter_mut()
                    .find(|x| x.get("id").and_then(|v| v.as_str())
                        == Some(&id))?;
                match metode {
                    "talk.client.transcript" => {
                        if let Some(t) = p_str(params,
                            &["text", "transcript", "message"]) {
                            if let Some(a) = e["transcript"].as_array_mut() {
                                a.push(json!({"role": "user", "text": t,
                                              "ts": sekarang_ms()}));
                            }
                        }
                    }
                    "talk.client.close" | "talk.session.close" => {
                        e["status"] = json!("closed");
                        e["closedAtMs"] = json!(sekarang_ms());
                    }
                    "talk.session.appendAudio" => {
                        let n = p_str(params, &["audioBase64", "audio",
                                               "data"])
                            .and_then(b64_decode).map(|b| b.len())
                            .unwrap_or(0) as u64;
                        e["audioBytes"] = json!(e["audioBytes"]
                            .as_u64().unwrap_or(0) + n);
                        e["lastAudioAtMs"] = json!(sekarang_ms());
                    }
                    "talk.session.cancelOutput" => {
                        e["outputCancelledAtMs"] = json!(sekarang_ms());
                    }
                    "talk.session.acknowledgeMark" => {
                        e["acknowledgedMark"] = params.get("mark")
                            .cloned().unwrap_or(Value::Null);
                    }
                    "talk.client.toolCall" => {
                        e["lastToolCall"] = params.clone();
                    }
                    "talk.session.submitToolResult" => {
                        e["lastToolResult"] = params.get("result")
                            .cloned().unwrap_or_else(|| params.clone());
                    }
                    _ => { // steer
                        e["lastSteer"] = json!(p_str(params,
                            &["message", "text", "steer"])
                            .unwrap_or_default());
                    }
                }
                Some(e.clone())
            });
            match hasil {
                Some(e) => {
                    if metode.ends_with("steer") {
                        if let Some(kunci) = e.get("sessionKey")
                            .and_then(|v| v.as_str()) {
                            let id_sesi = kunci_ke_id_sesi(kunci);
                            let mut s = Sesi::muat(&ctx.state_dir, &id_sesi);
                            s.messages.push(Pesan::sistem(format!(
                                "[talk steer] {}",
                                p_str(params, &["message", "text"])
                                    .unwrap_or_default())));
                            let _ = s.simpan(&ctx.state_dir);
                        }
                    }
                    let _ = sesi;
                    Ok(json!({"ok": true, "id": id,
                              "status": e["status"],
                              "transcript": e["transcript"],
                              "audioBytes": e["audioBytes"]}))
                }
                None => Err(galat(format!("unknown talk session id: {id}"))),
            }
        }
        "talk.client.say" | "talk.voice.complete" => tidak_ada(metode,
            "provider suara realtime tidak tersedia di gateway Rust"),
        "talk.dictation.recovery" => {
            let id = p_str(params, &["id", "talkSessionId"])
                .map(String::from);
            let entri = id.as_deref().and_then(|i|
                cari_larik(ctx, "talkSessions", "id", i));
            match entri {
                Some(e) => Ok(json!({"ok": true, "recovered": true,
                                     "transcript": e["transcript"]})),
                None => Ok(json!({"ok": true, "recovered": false,
                                  "transcript": []})),
            }
        }
        _ => return None,
    })
}

// ---------- terminal lokal (proses nyata, tanpa PTY) ----------

struct Terminal {
    anak: Child,
    stdin: Option<ChildStdin>,
    keluaran: Arc<Mutex<String>>,
    cwd: String,
    session_key: Option<String>,
    cols: u64,
    rows: u64,
    mulai_ms: u64,
}
fn terminal_map() -> &'static Mutex<HashMap<String, Terminal>> {
    static MAP: OnceLock<Mutex<HashMap<String, Terminal>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}
fn buka_terminal(ctx: &KonteksProtokol, params: &Value,
                 session_key: Option<&str>) -> HasilMetode {
    let cwd = match p_str(params, &["cwd", "workingDirectory"]) {
        Some(c) => {
            let p = if Path::new(c).is_absolute() { PathBuf::from(c) }
                else { workspace_utama(ctx).join(c) };
            if !p.is_dir() {
                return Err(galat(format!("terminal: cwd tidak ada: {c}")));
            }
            p
        }
        None => {
            let ws = workspace_utama(ctx);
            let _ = std::fs::create_dir_all(&ws);
            ws
        }
    };
    let shell = p_str(params, &["shell"]).unwrap_or("/bin/sh").to_string();
    let mut anak = Command::new(&shell).current_dir(&cwd)
        .stdin(Stdio::piped()).stdout(Stdio::piped())
        .stderr(Stdio::piped()).spawn()
        .map_err(|e| galat(format!("terminal: gagal spawn {shell}: {e}")))?;
    let pid = anak.id();
    let stdin = anak.stdin.take();
    let keluaran = Arc::new(Mutex::new(String::new()));
    for pipa in [anak.stdout.take().map(|p| Box::new(p)
                    as Box<dyn Read + Send>),
                 anak.stderr.take().map(|p| Box::new(p)
                    as Box<dyn Read + Send>)] {
        if let Some(mut pipa) = pipa {
            let keluaran = Arc::clone(&keluaran);
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match pipa.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let teks = String::from_utf8_lossy(&buf[..n])
                                .to_string();
                            if let Ok(mut k) = keluaran.lock() {
                                k.push_str(&teks);
                                if k.len() > 262_144 {
                                    let buang = k.len() - 262_144;
                                    k.drain(..buang);
                                }
                            }
                        }
                    }
                }
            });
        }
    }
    let id = id_unik("terminal");
    let info = json!({"id": id, "terminalId": id, "pid": pid,
        "cwd": cwd.display().to_string(), "shell": shell, "pty": false,
        "sessionKey": session_key, "status": "open"});
    terminal_map().lock().unwrap_or_else(|e| e.into_inner()).insert(
        id.clone(), Terminal {
            anak, stdin, keluaran,
            cwd: cwd.display().to_string(),
            session_key: session_key.map(String::from),
            cols: params.get("cols").and_then(|v| v.as_u64()).unwrap_or(80),
            rows: params.get("rows").and_then(|v| v.as_u64()).unwrap_or(24),
            mulai_ms: sekarang_ms(),
        });
    Ok(info)
}
fn daftar_terminal() -> Vec<Value> {
    let mut map = terminal_map().lock().unwrap_or_else(|e| e.into_inner());
    map.iter_mut().map(|(id, t)| {
        let hidup = t.anak.try_wait().map(|s| s.is_none()).unwrap_or(false);
        json!({"id": id, "terminalId": id, "pid": t.anak.id(),
               "cwd": t.cwd, "sessionKey": t.session_key,
               "cols": t.cols, "rows": t.rows, "pty": false,
               "status": if hidup { "open" } else { "exited" },
               "startedAtMs": t.mulai_ms,
               "output": t.keluaran.lock()
                   .map(|k| k.chars().rev().take(4000)
                       .collect::<String>().chars().rev()
                       .collect::<String>()).unwrap_or_default()})
    }).collect()
}
fn tutup_terminal(id: &str) -> bool {
    let mut map = terminal_map().lock().unwrap_or_else(|e| e.into_inner());
    match map.remove(id) {
        Some(mut t) => { let _ = t.anak.kill(); let _ = t.anak.wait(); true }
        None => false,
    }
}
fn terminal(metode: &str, params: &Value, ctx: &KonteksProtokol)
    -> Option<HasilMetode> {
    Some(match metode {
        "terminal.open" => {
            let kunci = p_str(params, &["sessionKey", "key"])
                .map(|k| id_sesi_ke_kunci(&kunci_ke_id_sesi(k)));
            match buka_terminal(ctx, params, kunci.as_deref()) {
                Ok(t) => Ok(json!({"ok": true, "terminal": t,
                                   "id": t["id"], "terminalId": t["id"]})),
                Err(e) => Err(e),
            }
        }
        "terminal.list" => Ok(json!({"terminals": daftar_terminal()})),
        "terminal.attach" => {
            let id = match wajib_any(params, &["id", "terminalId"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            match daftar_terminal().into_iter()
                .find(|t| t["id"] == json!(id)) {
                Some(t) => Ok(json!({"ok": true, "terminal": t,
                                     "output": t["output"]})),
                None => Err(galat(format!("unknown terminal id: {id}"))),
            }
        }
        "terminal.input" => {
            let id = match wajib_any(params, &["id", "terminalId"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let data = p_str(params, &["data", "input", "text"])
                .unwrap_or_default().to_string();
            let mut map = terminal_map().lock()
                .unwrap_or_else(|e| e.into_inner());
            match map.get_mut(&id) {
                Some(t) => {
                    let hasil = match t.stdin.as_mut() {
                        Some(stdin) => stdin.write_all(data.as_bytes())
                            .and_then(|()| stdin.flush())
                            .map_err(|e| galat(e.to_string())),
                        None => Err(galat("terminal: stdin tertutup")),
                    };
                    drop(map);
                    match hasil {
                        Ok(()) => {
                            std::thread::sleep(Duration::from_millis(60));
                            let output = daftar_terminal().into_iter()
                                .find(|x| x["id"] == json!(id))
                                .map(|x| x["output"].clone())
                                .unwrap_or(Value::Null);
                            Ok(json!({"ok": true, "id": id,
                                      "output": output}))
                        }
                        Err(e) => Err(e),
                    }
                }
                None => Err(galat(format!("unknown terminal id: {id}"))),
            }
        }
        "terminal.resize" => {
            let id = match wajib_any(params, &["id", "terminalId"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let mut map = terminal_map().lock()
                .unwrap_or_else(|e| e.into_inner());
            match map.get_mut(&id) {
                Some(t) => {
                    t.cols = params.get("cols").and_then(|v| v.as_u64())
                        .unwrap_or(t.cols);
                    t.rows = params.get("rows").and_then(|v| v.as_u64())
                        .unwrap_or(t.rows);
                    Ok(json!({"ok": true, "id": id, "cols": t.cols,
                              "rows": t.rows, "pty": false}))
                }
                None => Err(galat(format!("unknown terminal id: {id}"))),
            }
        }
        "terminal.close" => {
            let id = match wajib_any(params, &["id", "terminalId"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            Ok(json!({"ok": true, "id": id,
                      "closed": tutup_terminal(&id)}))
        }
        "terminal.upload" => {
            let nama = match wajib_any(params, &["name", "fileName",
                                                 "path"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let b64 = match wajib_any(params,
                &["contentBase64", "data", "base64"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let byte = match b64_decode(&b64) {
                Some(b) => b,
                None => return Some(Err(galat(
                    "terminal.upload: base64 tidak valid"))),
            };
            let dasar = p_str(params, &["id", "terminalId"])
                .and_then(|id| daftar_terminal().into_iter()
                    .find(|t| t["id"] == json!(id))
                    .and_then(|t| t["cwd"].as_str().map(PathBuf::from)))
                .unwrap_or_else(|| workspace_utama(ctx));
            let rel = match aman_rel(&nama) {
                Some(r) => r,
                None => return Some(Err(galat(
                    "terminal.upload: name harus relatif"))),
            };
            let jalur = dasar.join(rel);
            if let Some(induk) = jalur.parent() {
                let _ = std::fs::create_dir_all(induk);
            }
            match std::fs::write(&jalur, &byte) {
                Ok(()) => Ok(json!({"ok": true,
                    "path": jalur.display().to_string(),
                    "size": byte.len()})),
                Err(e) => Err(galat(e.to_string())),
            }
        }
        _ => return None,
    })
}

// ---------- environments / desktop / computer ----------

fn environments(metode: &str, params: &Value, ctx: &KonteksProtokol)
    -> Option<HasilMetode> {
    let lokal = json!({"id": "local", "name": "Local",
        "kind": "local", "status": "ready",
        "workspace": workspace_utama(ctx).display().to_string()});
    Some(match metode {
        "environments.list" => {
            let mut daftar = vec![lokal];
            daftar.extend(ctx.registry.baca(|dok|
                larik(dok, "environments").to_vec()));
            Ok(json!({"environments": daftar}))
        }
        "environments.status" => Ok(json!({"ok": true,
            "environment": lokal, "desktopAvailable": false,
            "computerAvailable": false})),
        "environments.create" | "environments.prepare" => {
            let nama = p_str(params, &["name", "id"])
                .unwrap_or("environment").to_string();
            let id = slug(&nama);
            let dir = ctx.state_dir.join("environments").join(&id);
            if let Err(e) = std::fs::create_dir_all(&dir) {
                return Some(Err(galat(e.to_string())));
            }
            let env = json!({"id": id, "name": nama, "kind": "local-dir",
                "status": "ready", "path": dir.display().to_string(),
                "createdAtMs": sekarang_ms()});
            ctx.registry.ubah(|dok| {
                let daftar = seksi_larik(dok, "environments");
                daftar.retain(|e| e.get("id").and_then(|v| v.as_str())
                    != Some(&id));
                daftar.push(env.clone());
            });
            Ok(json!({"ok": true, "environment": env}))
        }
        "environments.destroy" => {
            let id = match wajib_any(params, &["id", "environmentId"],
                                     metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            if id == "local" {
                return Some(Err(galat(
                    "environments.destroy: environment local tidak bisa dihancurkan")));
            }
            let dir = ctx.state_dir.join("environments").join(slug(&id));
            let terhapus = dir.is_dir()
                && std::fs::remove_dir_all(&dir).is_ok();
            ctx.registry.ubah(|dok| seksi_larik(dok, "environments")
                .retain(|e| e.get("id").and_then(|v| v.as_str())
                    != Some(&id)));
            Ok(json!({"ok": true, "id": id, "destroyed": terhapus}))
        }
        "environments.adoptSuggestedProfile" => {
            let profil = params.get("profile").cloned()
                .unwrap_or_else(|| params.clone());
            entri_objek(ctx, "environmentProfile", "suggested", |e| {
                *e = profil.clone(); e.clone()
            });
            Ok(json!({"ok": true, "profile": profil}))
        }
        "environments.session.create" | "environments.session.status"
        | "environments.session.destroy" | "environments.session.exec" => {
            match metode {
                "environments.session.create" => {
                    let id = id_unik("env-session");
                    let env_id = p_str(params, &["environmentId", "id"])
                        .unwrap_or("local").to_string();
                    let entri = json!({"id": id, "environmentId": env_id,
                        "status": "open", "createdAtMs": sekarang_ms()});
                    ctx.registry.ubah(|dok|
                        seksi_larik(dok, "environmentSessions")
                            .push(entri.clone()));
                    Ok(json!({"ok": true, "session": entri, "id": id}))
                }
                "environments.session.status" => Ok(json!({
                    "sessions": ctx.registry.baca(|dok|
                        larik(dok, "environmentSessions").to_vec()),
                })),
                "environments.session.destroy" => {
                    let id = match wajib_any(params,
                        &["id", "sessionId"], metode) {
                        Ok(v) => v, Err(e) => return Some(Err(e)) };
                    let ada = ctx.registry.ubah(|dok| {
                        let sebelum =
                            larik(dok, "environmentSessions").len();
                        seksi_larik(dok, "environmentSessions").retain(|e|
                            e.get("id").and_then(|v| v.as_str())
                                != Some(&id));
                        larik(dok, "environmentSessions").len() != sebelum
                    });
                    Ok(json!({"ok": true, "id": id, "destroyed": ada}))
                }
                _ => {
                    let argv = argv_param(params);
                    if argv.is_empty() {
                        return Some(Err(galat(
                            "environments.session.exec: command wajib ada")));
                    }
                    if !config_bersama(ctx).tools.exec_enabled {
                        return Some(tidak_ada(metode,
                            "exec nonaktif di config tools.exec_enabled"));
                    }
                    let cwd = workspace_utama(ctx);
                    let _ = std::fs::create_dir_all(&cwd);
                    let timeout = params.get("timeoutMs")
                        .and_then(|v| v.as_u64()).unwrap_or(30_000);
                    match jalankan_perintah(&cwd, &argv, timeout) {
                        Ok((kode, stdout, stderr)) => Ok(json!({
                            "ok": kode == 0, "exitCode": kode,
                            "stdout": stdout, "stderr": stderr})),
                        Err(e) => Err(e),
                    }
                }
            }
        }
        "desktop.observe" | "desktop.launch" | "desktop.release"
        | "worker.desktop.observe" | "worker.desktop.launch"
        | "computer.invoke" => tidak_ada(metode,
            "otomasi desktop/GUI tidak tersedia di gateway Rust"),
        "computer.status" => Ok(json!({"ok": true, "available": false,
            "reason": "otomasi desktop/GUI tidak tersedia di gateway Rust"})),
        _ => return None,
    })
}

// ---------- worktrees (git lokal nyata) ----------

fn repo_git(ctx: &KonteksProtokol, params: &Value) -> PathBuf {
    match p_str(params, &["repoPath", "repo", "path", "cwd"]) {
        Some(p) if Path::new(p).is_absolute() => PathBuf::from(p),
        Some(p) => workspace_utama(ctx).join(p),
        None => workspace_utama(ctx),
    }
}
fn git(ctx: &KonteksProtokol, repo: &Path, args: &[&str]) -> HasilMetode {
    let _ = ctx;
    let argv: Vec<String> = std::iter::once("git".to_string())
        .chain(args.iter().map(|s| s.to_string())).collect();
    match jalankan_perintah(repo, &argv, 30_000) {
        Ok((0, stdout, _)) => Ok(json!({"stdout": stdout})),
        Ok((kode, stdout, stderr)) => Err(galat(format!(
            "git {} gagal ({kode}): {}{}", args.join(" "), stdout, stderr)
            .trim().to_string())),
        Err(e) => Err(e),
    }
}
fn worktrees(metode: &str, params: &Value, ctx: &KonteksProtokol)
    -> Option<HasilMetode> {
    let repo = repo_git(ctx, params);
    Some(match metode {
        "worktrees.list" => {
            match git(ctx, &repo, &["worktree", "list", "--porcelain"]) {
                Ok(v) => {
                    let teks = v["stdout"].as_str().unwrap_or_default();
                    let mut daftar = Vec::new();
                    let mut kini = Map::new();
                    for baris in teks.lines().chain([""]) {
                        if baris.is_empty() {
                            if !kini.is_empty() {
                                daftar.push(Value::Object(kini.clone()));
                                kini.clear();
                            }
                        } else if let Some((k, val)) = baris.split_once(' ') {
                            let kunci = match k {
                                "worktree" => "path",
                                "HEAD" => "head",
                                "branch" => "branch",
                                lain => lain,
                            };
                            kini.insert(kunci.into(), json!(val));
                        } else {
                            kini.insert(baris.into(), json!(true));
                        }
                    }
                    Ok(json!({"worktrees": daftar,
                              "repo": repo.display().to_string()}))
                }
                Err(e) => Err(e),
            }
        }
        "worktrees.branches" => {
            match git(ctx, &repo, &["branch", "--format=%(refname:short)"]) {
                Ok(v) => Ok(json!({"branches": v["stdout"]
                    .as_str().unwrap_or_default().lines()
                    .map(|b| json!({"name": b})).collect::<Vec<_>>()})),
                Err(e) => Err(e),
            }
        }
        "worktrees.create" => {
            let nama = p_str(params, &["name", "branch", "id"])
                .unwrap_or("worktree").to_string();
            let branch = p_str(params, &["branch"])
                .unwrap_or(&nama).to_string();
            let dir = ctx.state_dir.join("worktrees").join(slug(&nama));
            if dir.exists() {
                return Some(Err(galat(format!(
                    "worktrees.create: sudah ada: {}", dir.display()))));
            }
            let _ = std::fs::create_dir_all(dir.parent().unwrap());
            let dir_s = dir.display().to_string();
            let base = p_str(params, &["base", "baseRef", "from"])
                .unwrap_or("HEAD").to_string();
            // Branch baru bila belum ada, kalau sudah ada pakai apa adanya.
            let ada_branch = git(ctx, &repo,
                &["rev-parse", "--verify", &format!("refs/heads/{branch}")])
                .is_ok();
            let hasil = if ada_branch {
                git(ctx, &repo, &["worktree", "add", &dir_s, &branch])
            } else {
                git(ctx, &repo,
                    &["worktree", "add", "-b", &branch, &dir_s, &base])
            };
            match hasil {
                Ok(_) => {
                    ctx.registry.ubah(|dok| seksi_larik(dok, "worktrees")
                        .push(json!({"id": slug(&nama), "name": nama,
                            "branch": branch, "path": dir_s,
                            "repo": repo.display().to_string(),
                            "createdAtMs": sekarang_ms()})));
                    Ok(json!({"ok": true, "id": slug(&nama),
                              "branch": branch, "path": dir_s}))
                }
                Err(e) => Err(e),
            }
        }
        "worktrees.remove" => {
            let target = match wajib_any(params,
                &["path", "id", "name", "worktreePath"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let dir = if Path::new(&target).is_absolute() {
                PathBuf::from(&target)
            } else {
                ctx.state_dir.join("worktrees").join(slug(&target))
            };
            // Hanya worktree buatan gateway (di bawah state/worktrees).
            if !dir.starts_with(ctx.state_dir.join("worktrees")) {
                return Some(Err(galat(
                    "worktrees.remove: hanya worktree di state gateway yang boleh dihapus")));
            }
            let dir_s = dir.display().to_string();
            let paksa = params.get("force").and_then(|v| v.as_bool())
                .unwrap_or(false);
            let mut args = vec!["worktree", "remove"];
            if paksa { args.push("--force"); }
            args.push(&dir_s);
            match git(ctx, &repo, &args) {
                Ok(_) => {
                    ctx.registry.ubah(|dok| {
                        seksi_larik(dok, "worktreeSnapshots").push(json!({
                            "id": id_unik("snapshot"), "path": dir_s,
                            "removedAtMs": sekarang_ms()}));
                        seksi_larik(dok, "worktrees").retain(|w|
                            w.get("path").and_then(|v| v.as_str())
                                != Some(&dir_s));
                    });
                    Ok(json!({"ok": true, "path": dir_s,
                              "removed": true}))
                }
                Err(e) => Err(e),
            }
        }
        "worktrees.gc" => match git(ctx, &repo, &["worktree", "prune"]) {
            Ok(_) => Ok(json!({"ok": true, "pruned": true})),
            Err(e) => Err(e),
        },
        "worktrees.restore" | "worktrees.recoverRemoval" => {
            // Pulihkan dari branch tercatat di registry bila ada.
            let nama = p_str(params, &["name", "id", "branch"])
                .unwrap_or("worktree").to_string();
            let tercatat = cari_larik(ctx, "worktrees", "id", &slug(&nama))
                .or_else(|| cari_larik(ctx, "worktrees", "branch", &nama));
            let branch = tercatat.as_ref()
                .and_then(|w| w.get("branch").and_then(|v| v.as_str()))
                .map(String::from).unwrap_or_else(|| nama.clone());
            let dir = ctx.state_dir.join("worktrees").join(slug(&nama));
            if dir.exists() {
                return Some(Ok(json!({"ok": true, "path":
                    dir.display().to_string(), "restored": false,
                    "reason": "sudah ada"})));
            }
            let dir_s = dir.display().to_string();
            match git(ctx, &repo, &["worktree", "add", &dir_s, &branch]) {
                Ok(_) => Ok(json!({"ok": true, "path": dir_s,
                                   "branch": branch, "restored": true})),
                Err(e) => Err(e),
            }
        }
        "worktrees.recoverFile" => {
            let berkas = match wajib_any(params, &["path", "file"],
                                         metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            if aman_rel(&berkas).is_none() {
                return Some(Err(galat(
                    "worktrees.recoverFile: path harus relatif")));
            }
            let rev = p_str(params, &["rev", "ref", "commit"])
                .unwrap_or("HEAD").to_string();
            match git(ctx, &repo, &["show", &format!("{rev}:{berkas}")]) {
                Ok(v) => Ok(json!({"ok": true, "path": berkas,
                                   "content": v["stdout"]})),
                Err(e) => Err(e),
            }
        }
        "worktrees.retireSnapshot" => {
            let id = match wajib_any(params, &["id", "snapshotId"],
                                     metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let ada = ctx.registry.ubah(|dok| {
                let sebelum = larik(dok, "worktreeSnapshots").len();
                seksi_larik(dok, "worktreeSnapshots").retain(|s|
                    s.get("id").and_then(|v| v.as_str()) != Some(&id));
                larik(dok, "worktreeSnapshots").len() != sebelum
            });
            Ok(json!({"ok": true, "id": id, "retired": ada}))
        }
        "worktrees.sessionOwners" => {
            if let (Some(wid), Some(kunci)) = (
                p_str(params, &["worktreeId", "id", "path"]),
                p_str(params, &["sessionKey", "key"])) {
                let (wid, kunci) = (wid.to_string(), kunci.to_string());
                entri_objek(ctx, "worktreeSessionOwners", &wid, |e| {
                    e["sessionKey"] = json!(kunci);
                    e.clone()
                });
            }
            Ok(json!({"owners": ctx.registry.baca(|dok|
                dok.get("worktreeSessionOwners").cloned()
                    .unwrap_or_else(|| json!({})))}))
        }
        _ => return None,
    })
}

// ---------- projects ----------

fn projects(metode: &str, params: &Value, ctx: &KonteksProtokol)
    -> Option<HasilMetode> {
    Some(match metode {
        "projects.list" => Ok(json!({
            "projects": ctx.registry.baca(|dok|
                larik(dok, "projects").to_vec()),
        })),
        "projects.register" | "projects.add" => {
            let nama = match wajib_any(params, &["name", "id"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let id = p_str(params, &["id"]).map(String::from)
                .unwrap_or_else(|| slug(&nama));
            let proyek = json!({"id": id, "name": nama,
                "path": params.get("path").cloned().unwrap_or(Value::Null),
                "createdAtMs": sekarang_ms()});
            ctx.registry.ubah(|dok| {
                let daftar = seksi_larik(dok, "projects");
                daftar.retain(|p| p.get("id").and_then(|v| v.as_str())
                    != Some(&id));
                daftar.push(proyek.clone());
            });
            Ok(json!({"ok": true, "project": proyek}))
        }
        "projects.remove" => {
            let id = match wajib_any(params, &["id", "projectId"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let ada = ctx.registry.ubah(|dok| {
                let sebelum = larik(dok, "projects").len();
                seksi_larik(dok, "projects").retain(|p|
                    p.get("id").and_then(|v| v.as_str()) != Some(&id));
                larik(dok, "projects").len() != sebelum
            });
            Ok(json!({"ok": true, "id": id, "removed": ada}))
        }
        "projects.rename" => {
            let id = match wajib_any(params, &["id", "projectId"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let nama = match wajib_str(params, "name", metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let hasil = ctx.registry.ubah(|dok| {
                let p = seksi_larik(dok, "projects").iter_mut()
                    .find(|x| x.get("id").and_then(|v| v.as_str())
                        == Some(&id))?;
                p["name"] = json!(nama);
                Some(p.clone())
            });
            match hasil {
                Some(p) => Ok(json!({"ok": true, "project": p})),
                None => Err(galat(format!("unknown project id: {id}"))),
            }
        }
        "projects.searchRemote" => tidak_ada(metode,
            "pencarian proyek jauh/GitHub tidak tersedia di gateway Rust"),
        "projects.checkoutOptions" => {
            let id = p_str(params, &["id", "projectId"]).map(String::from);
            let proyek = id.as_deref()
                .and_then(|i| cari_larik(ctx, "projects", "id", i));
            let path = proyek.as_ref()
                .and_then(|p| p.get("path").and_then(|v| v.as_str()))
                .map(PathBuf::from)
                .unwrap_or_else(|| workspace_utama(ctx));
            let branches = git(ctx, &path,
                &["branch", "--format=%(refname:short)"])
                .map(|v| v["stdout"].as_str().unwrap_or_default().lines()
                    .map(|b| json!({"name": b, "kind": "branch"}))
                    .collect::<Vec<_>>())
                .unwrap_or_default();
            Ok(json!({"options": branches, "branches": branches}))
        }
        "projects.moveSessionOptions" => Ok(json!({
            "projects": ctx.registry.baca(|dok|
                larik(dok, "projects").to_vec()),
        })),
        "projects.moveSession" => {
            let kunci = match kunci_sesi(params, metode) {
                Ok(k) => k, Err(e) => return Some(Err(e)) };
            let project_id = match wajib_any(params,
                &["projectId", "id"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            if cari_larik(ctx, "projects", "id", &project_id).is_none() {
                return Some(Err(galat(format!(
                    "unknown project id: {project_id}"))));
            }
            patch_meta(ctx, &kunci, &json!({"projectId": project_id}));
            Ok(json!({"ok": true, "key": kunci,
                      "projectId": project_id}))
        }
        _ => return None,
    })
}

// ---------- agent / conversations / send / tools.invoke ----------

fn agen_dan_kirim(metode: &str, params: &Value, ctx: &KonteksProtokol,
                  sesi: &mut SesiProtokol) -> Option<HasilMetode> {
    Some(match metode {
        "agent" | "conversations.turn" | "conversations.send" => {
            let pesan = match wajib_any(params,
                &["message", "text", "prompt", "input"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let kunci = kunci_sesi_atau_utama(params);
            if params.get("async").and_then(|v| v.as_bool())
                .unwrap_or(false) {
                let run_id = id_unik("run");
                sesi.mulai_chat(ctx, &kunci, &pesan, &run_id);
                Ok(json!({"ok": true, "runId": run_id,
                          "sessionKey": kunci, "status": "started"}))
            } else {
                putaran_sinkron(ctx, &kunci, &pesan)
            }
        }
        "agent.wait" => {
            let run_id = match wajib_any(params, &["runId", "id"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let timeout = params.get("timeoutMs").and_then(|v| v.as_u64())
                .unwrap_or(0).min(30_000);
            let hasil = ctx.registry.tunggu(Duration::from_millis(timeout),
                |dok| larik(dok, "agentRuns").iter()
                    .find(|r| r.get("runId").and_then(|v| v.as_str())
                        == Some(&run_id)).cloned());
            match hasil {
                Some(run) => Ok(run),
                None => Ok(json!({"runId": run_id, "status": "unknown",
                    "reason": "run tidak tercatat (mungkin dari chat.send)"})),
            }
        }
        "conversations.list" => {
            let config = config_bersama(ctx);
            let daftar: Vec<Value> = daftar_sesi(&ctx.state_dir).iter()
                .map(|info| baris_sesi(info, &config)).collect();
            Ok(json!({"conversations": daftar, "count": daftar.len()}))
        }
        "conversations.turn.cancel" => Ok(json!({"ok": true,
            "cancelled": false,
            "reason": "putaran agen sinkron tidak bisa dibatalkan dari luar"})),
        "send" | "message.action" => {
            // Kirim lokal ke sesi; kanal eksternal butuh daemon kanal.
            if let Some(kanal) = p_str(params, &["channel"]) {
                if kanal != "local" && kanal != "webchat" {
                    return Some(tidak_ada(metode, &format!(
                        "kirim ke kanal {kanal} butuh daemon kanal terpisah")));
                }
            }
            let pesan = match wajib_any(params,
                &["message", "text", "body"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let kunci = kunci_sesi_atau_utama(params);
            if metode == "message.action"
                && p_str(params, &["action"]) == Some("react") {
                let s = ubah_sharing(ctx, &kunci, |e| {
                    larik_dalam(e, "reactions")
                        .push(json!({"emoji": p_str(params,
                            &["emoji", "reaction"]).unwrap_or_default(),
                            "ts": sekarang_ms()}));
                });
                return Some(Ok(json!({"ok": true, "sessionKey": kunci,
                    "reactions": s.get("reactions").cloned()
                        .unwrap_or_else(|| json!([]))})));
            }
            let run_id = id_unik("run");
            sesi.mulai_chat(ctx, &kunci, &pesan, &run_id);
            Ok(json!({"ok": true, "runId": run_id, "sessionKey": kunci,
                      "status": "started"}))
        }
        "poll" => {
            let kunci = kunci_sesi_atau_utama(params);
            let pertanyaan = match wajib_any(params,
                &["question", "message", "text"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let poll = json!({"id": id_unik("poll"),
                "sessionKey": kunci, "question": pertanyaan,
                "options": params.get("options").cloned()
                    .unwrap_or_else(|| json!([])),
                "createdAtMs": sekarang_ms()});
            ctx.registry.ubah(|dok| seksi_larik(dok, "polls")
                .push(poll.clone()));
            Ok(json!({"ok": true, "poll": poll}))
        }
        "tools.invoke" => tools_invoke(params, ctx),
        "tools.github.status" | "tools.github.configure"
        | "tools.github.authorize.start" | "tools.github.authorize.poll"
        | "tools.github.authorize.cancel" | "tools.github.read"
        | "tools.github.search" => {
            match metode {
                "tools.github.status" => Ok(json!({"ok": true,
                    "connected": false,
                    "config": baca_entri(ctx, "githubTools", "config")})),
                "tools.github.configure" => {
                    // Hanya konfigurasi non-rahasia (owner/repo).
                    let cfg = json!({
                        "owner": params.get("owner").cloned()
                            .unwrap_or(Value::Null),
                        "repo": params.get("repo").cloned()
                            .unwrap_or(Value::Null),
                    });
                    entri_objek(ctx, "githubTools", "config", |e| {
                        *e = cfg.clone(); e.clone()
                    });
                    Ok(json!({"ok": true, "config": cfg,
                              "connected": false}))
                }
                _ => tidak_ada(metode,
                    "akses GitHub tidak tersedia di gateway Rust"),
            }
        }
        _ => return None,
    })
}

fn tools_invoke(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let nama = wajib_any(params, &["tool", "name", "toolName"],
                         "tools.invoke")?;
    let args = params.get("args").or_else(|| params.get("arguments"))
        .or_else(|| params.get("input")).cloned()
        .unwrap_or_else(|| json!({}));
    let workspace = workspace_utama(ctx);
    let _ = std::fs::create_dir_all(&workspace);
    let hasil: Value = match nama.as_str() {
        "read" => {
            let path = wajib_any(&args, &["path", "file"], "tools.invoke")?;
            let jalur = di_workspace(ctx, &path, "tools.invoke")?;
            json!({"path": path,
                   "content": std::fs::read_to_string(&jalur)
                       .map_err(|e| galat(e.to_string()))?})
        }
        "write" => {
            let path = wajib_any(&args, &["path", "file"], "tools.invoke")?;
            let isi = args.get("content").and_then(|v| v.as_str())
                .ok_or_else(|| galat("tools.invoke: content wajib ada"))?;
            let jalur = di_workspace(ctx, &path, "tools.invoke")?;
            if let Some(induk) = jalur.parent() {
                std::fs::create_dir_all(induk)
                    .map_err(|e| galat(e.to_string()))?;
            }
            std::fs::write(&jalur, isi).map_err(|e| galat(e.to_string()))?;
            json!({"path": path, "size": isi.len()})
        }
        "list" => {
            let path = p_str(&args, &["path", "dir"]).unwrap_or(".");
            let dir = if path == "." { workspace.clone() }
                else { di_workspace(ctx, path, "tools.invoke")? };
            let entri: Vec<Value> = std::fs::read_dir(&dir)
                .map(|e| e.flatten().map(|x| json!({
                    "name": x.file_name().to_string_lossy(),
                    "isDir": x.path().is_dir(),
                    "size": x.metadata().map(|m| m.len()).ok(),
                })).collect()).unwrap_or_default();
            json!({"path": path, "entries": entri})
        }
        "search" => {
            let kueri = wajib_any(&args, &["query", "pattern", "text"],
                                  "tools.invoke")?.to_ascii_lowercase();
            let mut hasil = Vec::new();
            let mut tumpukan = vec![workspace.clone()];
            while let Some(dir) = tumpukan.pop() {
                if hasil.len() >= 50 { break; }
                if let Ok(entri) = std::fs::read_dir(&dir) {
                    for e in entri.flatten() {
                        let p = e.path();
                        if p.is_dir() {
                            if e.file_name() != ".git" {
                                tumpukan.push(p);
                            }
                        } else if let Ok(isi) = std::fs::read_to_string(&p) {
                            for (i, baris) in isi.lines().enumerate() {
                                if baris.to_ascii_lowercase().contains(&kueri) {
                                    hasil.push(json!({
                                        "path": p.strip_prefix(&workspace)
                                            .unwrap_or(&p).display()
                                            .to_string(),
                                        "line": i + 1,
                                        "text": baris.chars().take(200)
                                            .collect::<String>(),
                                    }));
                                    if hasil.len() >= 50 { break; }
                                }
                            }
                        }
                    }
                }
            }
            json!({"query": kueri, "results": hasil})
        }
        "exec" => {
            if !config_bersama(ctx).tools.exec_enabled {
                return tidak_ada("tools.invoke",
                    "exec nonaktif di config tools.exec_enabled");
            }
            let argv = argv_param(&args);
            if argv.is_empty() {
                return Err(galat("tools.invoke: command wajib ada"));
            }
            let timeout = args.get("timeoutMs").and_then(|v| v.as_u64())
                .unwrap_or(30_000);
            let (kode, stdout, stderr) =
                jalankan_perintah(&workspace, &argv, timeout)?;
            json!({"exitCode": kode, "stdout": stdout, "stderr": stderr})
        }
        // edit/apply_patch: delegasi ke tool crate tools yang sama
        // dengan yang dipakai agen (guard unik/traversal/symlink di sana).
        "edit" | "apply_patch" => {
            let registri = monclaw_tools::RegistriTool::bawaan();
            let konteks = monclaw_tools::KonteksTool {
                workspace: workspace.clone(),
                exec_enabled: false,
                exec_timeout_secs: 5,
            };
            let keluar = registri.jalankan(&nama, &args, &konteks);
            if let Some(galat_teks) = keluar.strip_prefix("Error: ") {
                return Err(galat(galat_teks.to_string()));
            }
            json!({"output": keluar})
        }
        "media_info" => {
            let path = wajib_any(&args, &["path", "file"], "tools.invoke")?;
            let jalur = di_workspace(ctx, &path, "tools.invoke")?;
            let meta = std::fs::metadata(&jalur)
                .map_err(|e| galat(e.to_string()))?;
            json!({"path": path, "size": meta.len(),
                   "extension": jalur.extension()
                       .and_then(|x| x.to_str())})
        }
        lain => return tidak_ada("tools.invoke", &format!(
            "tool {lain} tidak dijalankan langsung oleh gateway Rust")),
    };
    Ok(json!({"ok": true, "tool": nama, "result": hasil}))
}

// ---------- chat tambahan ----------

fn chat_tambahan(metode: &str, params: &Value, ctx: &KonteksProtokol,
                 sesi: &mut SesiProtokol) -> Option<HasilMetode> {
    Some(match metode {
        "chat.toolTitles" => {
            let kunci = kunci_sesi_atau_utama(params);
            let s = Sesi::muat(&ctx.state_dir, &kunci_ke_id_sesi(&kunci));
            let titles: Vec<Value> = s.messages.iter()
                .flat_map(|m| m.tool_calls.iter()
                    .map(|tc| json!({"id": tc.id, "name": tc.name,
                                     "title": tc.name})))
                .collect();
            Ok(json!({"sessionKey": kunci, "titles": titles,
                      "toolTitles": titles}))
        }
        "chat.pendingInputs.dismiss" | "chat.pendingInputs.own" => {
            let kunci = kunci_sesi_atau_utama(params);
            if metode.ends_with("dismiss") {
                entri_objek(ctx, "pendingInputs", &kunci, |e| {
                    e["items"] = json!([]);
                    e.clone()
                });
            }
            let entri = baca_entri(ctx, "pendingInputs", &kunci);
            Ok(json!({"ok": true, "sessionKey": kunci,
                      "items": entri.get("items").cloned()
                          .unwrap_or_else(|| json!([])),
                      "total": 0, "hasQueuedInput": false,
                      "queuedCount": 0}))
        }
        "chat.steerNow" => {
            let kunci = kunci_sesi_atau_utama(params);
            let pesan = match wajib_any(params, &["message", "text"],
                                        metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let id = kunci_ke_id_sesi(&kunci);
            let mut s = Sesi::muat(&ctx.state_dir, &id);
            s.messages.push(Pesan::sistem(format!("[steer] {pesan}")));
            if let Err(e) = s.simpan(&ctx.state_dir) {
                return Some(Err(galat(e)));
            }
            let _ = sesi;
            Ok(json!({"ok": true, "sessionKey": kunci, "queued": true,
                      "appliedToActiveRun": false}))
        }
        "chat.predict" => {
            // Prediksi ekstraktif dari pesan pengguna terakhir, bukan model.
            let kunci = kunci_sesi_atau_utama(params);
            let s = Sesi::muat(&ctx.state_dir, &kunci_ke_id_sesi(&kunci));
            let terakhir = s.messages.iter().rev()
                .find(|m| m.role == Peran::User)
                .map(|m| m.content.clone()).unwrap_or_default();
            Ok(json!({"sessionKey": kunci, "predictions": [],
                      "basedOn": terakhir.chars().take(120)
                          .collect::<String>(),
                      "method": "none",
                      "reason": "prediksi model tidak tersedia di gateway Rust"}))
        }
        "chat.videoUpload" => {
            let b64 = match wajib_any(params,
                &["contentBase64", "data", "base64", "video"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let byte = match b64_decode(&b64) {
                Some(b) if !b.is_empty() => b,
                _ => return Some(Err(galat(
                    "chat.videoUpload: base64 tidak valid/kosong"))),
            };
            let nama = p_str(params, &["name", "fileName"])
                .map(|n| slug(n)).unwrap_or_else(|| id_unik("video"));
            let dir = ctx.state_dir.join("uploads");
            let _ = std::fs::create_dir_all(&dir);
            let jalur = dir.join(format!("{nama}.mp4"));
            match std::fs::write(&jalur, &byte) {
                Ok(()) => Ok(json!({"ok": true,
                    "path": jalur.display().to_string(),
                    "size": byte.len()})),
                Err(e) => Err(galat(e.to_string())),
            }
        }
        _ => return None,
    })
}

// ---------- monclaw setup / chat / id ----------

fn status_setup(ctx: &KonteksProtokol) -> Value {
    let config = config_bersama(ctx);
    let workspace = workspace_utama(ctx);
    json!({
        "configured": ctx.config_path.is_file(),
        "configPath": ctx.config_path.display().to_string(),
        "stateDir": ctx.state_dir.display().to_string(),
        "workspace": workspace.display().to_string(),
        "workspaceExists": workspace.is_dir(),
        "model": config.agents.model,
        "gateway": {"host": config.gateway.host,
                    "port": config.gateway.port,
                    "tokenConfigured": ctx.token.is_some()},
        "setup": baca_entri(ctx, "monclawSetup", "state"),
    })
}
fn monclaw(metode: &str, params: &Value, ctx: &KonteksProtokol)
    -> Option<HasilMetode> {
    Some(match metode {
        "monclaw.chat" => {
            let pesan = match wajib_any(params,
                &["message", "text", "prompt"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            putaran_sinkron(ctx, "agent:main:monclaw", &pesan)
        }
        "monclaw.chat.history" => {
            let s = Sesi::muat(&ctx.state_dir,
                               &kunci_ke_id_sesi("agent:main:monclaw"));
            Ok(json!({"messages": pesan_ke_json(&s)}))
        }
        "monclaw.changes.list" => Ok(json!({
            "changes": ctx.registry.baca(|dok|
                larik(dok, "auditLog").to_vec()),
        })),
        "monclaw.approval.list" => Ok(json!({
            "approvals": ctx.registry.baca(|dok|
                larik(dok, "approvals").iter()
                    .filter(|a| a.get("status").and_then(|v| v.as_str())
                        == Some("pending")).cloned().collect::<Vec<_>>()),
        })),
        "monclaw.setup.detect" | "monclaw.setup.verify"
        | "monclaw.setup.options" | "monclaw.setup.welcome" => {
            let mut status = status_setup(ctx);
            if metode.ends_with("options") {
                status["providers"] = json!(["openai", "anthropic",
                    "openrouter", "ollama", "google", "mock"]);
            }
            if metode.ends_with("verify") {
                let config = config_bersama(ctx);
                let (provider, _) = config.agents.model.split_once('/')
                    .map(|(p, m)| (p.to_string(), m.to_string()))
                    .unwrap_or_else(|| ("monclaw".into(),
                                        config.agents.model.clone()));
                let pcfg = config.provider(&provider);
                let kunci_ada = pcfg.api_key_env.as_ref()
                    .map(|env| std::env::var(env)
                        .map(|v| !v.trim().is_empty()).unwrap_or(false))
                    .unwrap_or(true);
                status["checks"] = json!([
                    {"name": "config", "ok": ctx.config_path.is_file()},
                    {"name": "workspace",
                     "ok": workspace_utama(ctx).is_dir()},
                    {"name": "modelAuth", "ok": kunci_ada,
                     "provider": provider},
                ]);
                status["ok"] = json!(kunci_ada);
            }
            Ok(status)
        }
        "monclaw.setup.welcome.start" | "monclaw.setup.prepare.start"
        | "monclaw.setup.runtime.start" | "monclaw.setup.activate.start"
        | "monclaw.setup.activate" | "monclaw.setup.auto" => {
            // Siapkan workspace + config bila belum ada (tanpa rahasia).
            let workspace = workspace_utama(ctx);
            let _ = std::fs::create_dir_all(&workspace);
            let mut config_dibuat = false;
            if !ctx.config_path.is_file() {
                let config = config_bersama(ctx);
                if config.simpan_ke(&ctx.config_path).is_ok() {
                    config_dibuat = true;
                }
            }
            let tahap = metode.rsplit('.').next().unwrap_or("setup")
                .to_string();
            entri_objek(ctx, "monclawSetup", "state", |e| {
                e["stage"] = json!(tahap);
                e["activated"] = json!(metode.contains("activate")
                                       || metode.ends_with("auto"));
                e["updatedAtMs"] = json!(sekarang_ms());
                e.clone()
            });
            audit(ctx, metode);
            let mut status = status_setup(ctx);
            status["ok"] = json!(true);
            status["configCreated"] = json!(config_dibuat);
            status["jobId"] = json!(id_unik("setup"));
            Ok(status)
        }
        "monclaw.setup.auth.start" => tidak_ada(metode,
            "login OAuth interaktif provider tidak tersedia di gateway Rust; set API key lewat variabel lingkungan"),
        _ if metode.starts_with("monclawId.") => monclaw_id(metode, params, ctx),
        _ => return None,
    })
}
fn monclaw_id(metode: &str, params: &Value, ctx: &KonteksProtokol)
    -> HasilMetode {
    let identitas = baca_entri(ctx, "monclawId", "identity");
    match metode {
        "monclawId.status" | "monclawId.account"
        | "monclawId.membership" | "monclawId.authority" => Ok(json!({
            "ok": true,
            "enrolled": identitas.get("enrolled").cloned()
                .unwrap_or_else(|| json!(false)),
            "identity": identitas,
            "authority": "local",
        })),
        "monclawId.people" | "monclawId.formerPeople" => Ok(json!({
            "people": ctx.registry.baca(|dok|
                larik(dok, if metode.ends_with("formerPeople") {
                    "monclawIdFormerPeople" } else { "monclawIdPeople" })
                    .to_vec()),
        })),
        "monclawId.enrollment.pending" => Ok(json!({
            "pending": ctx.registry.baca(|dok|
                larik(dok, "monclawIdEnrollment").iter()
                    .filter(|e| e.get("status").and_then(|v| v.as_str())
                        == Some("pending")).cloned().collect::<Vec<_>>()),
        })),
        "monclawId.enrollment.approve" => {
            let id = wajib_any(params, &["id", "enrollmentId", "personId"],
                               metode)?;
            let hasil = ctx.registry.ubah(|dok| {
                let e = seksi_larik(dok, "monclawIdEnrollment").iter_mut()
                    .find(|x| x.get("id").and_then(|v| v.as_str())
                        == Some(&id))?;
                e["status"] = json!("approved");
                Some(e.clone())
            });
            match hasil {
                Some(e) => Ok(json!({"ok": true, "enrollment": e})),
                None => Err(galat(format!("unknown enrollment id: {id}"))),
            }
        }
        "monclawId.reset" => {
            ctx.registry.ubah(|dok| {
                seksi_objek(dok, "monclawId").clear();
                seksi_larik(dok, "monclawIdEnrollment").clear();
            });
            Ok(json!({"ok": true, "reset": true}))
        }
        _ => tidak_ada(metode, "metode monclawId tidak dikenal"),
    }
}

// ---------- update / secrets / push / attach / web / native hook ----------

fn sistem_lain(metode: &str, params: &Value, ctx: &KonteksProtokol)
    -> Option<HasilMetode> {
    Some(match metode {
        "update.status" => Ok(json!({
            "ok": true, "version": monclaw_core::VERSI,
            "updateAvailable": Value::Null,
            "checked": false,
            "reason": "gateway Rust tidak memeriksa update jaringan",
            "hold": baca_entri(ctx, "updateState", "state")
                .get("hold").cloned().unwrap_or_else(|| json!(false)),
        })),
        "update.run" | "update.handoffSentinel" => tidak_ada(metode,
            "update otomatis jaringan tidak tersedia di gateway Rust; perbarui biner lewat supervisor/paket"),
        "update.hold" => {
            let hold = params.get("hold").and_then(|v| v.as_bool())
                .unwrap_or(true);
            entri_objek(ctx, "updateState", "state", |e| {
                e["hold"] = json!(hold); e.clone()
            });
            Ok(json!({"ok": true, "hold": hold}))
        }
        "update.runs.list" => Ok(json!({
            "runs": ctx.registry.baca(|dok|
                larik(dok, "updateRuns").to_vec()),
        })),
        "update.runs.get" => {
            let id = match wajib_any(params, &["id", "runId"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            match cari_larik(ctx, "updateRuns", "id", &id) {
                Some(r) => Ok(json!({"run": r})),
                None => Err(galat(format!("unknown update run id: {id}"))),
            }
        }
        "update.report" => {
            let laporan = json!({"id": id_unik("update-report"),
                "ts": sekarang_ms(),
                "version": monclaw_core::VERSI,
                "note": params.get("note").cloned().unwrap_or(Value::Null)});
            ctx.registry.ubah(|dok| seksi_larik(dok, "updateRuns")
                .push(laporan.clone()));
            Ok(json!({"ok": true, "report": laporan}))
        }
        "update.recovery.cleanup" => {
            let dir = ctx.state_dir.join("update-recovery");
            let terhapus = dir.is_dir()
                && std::fs::remove_dir_all(&dir).is_ok();
            Ok(json!({"ok": true, "cleaned": terhapus}))
        }
        // Secret store: gateway Rust sengaja tidak menerima/menyimpan
        // rahasia mentah. Daftar kosong itu jujur (memang tidak ada).
        "secrets.store.list" => Ok(json!({"secrets": [], "names": []})),
        "secrets.store.allowedHosts" => Ok(json!({"allowedHosts": []})),
        "secrets.reload" => Ok(json!({"ok": true, "reloaded": false,
            "reason": "gateway Rust membaca rahasia dari variabel lingkungan saat dipakai"})),
        "secrets.resolve" | "secrets.store.set" | "secrets.store.delete"
        | "secrets.store.import" => tidak_ada(metode,
            "secret store mentah tidak tersedia di gateway Rust; gunakan variabel lingkungan"),
        "push.test" | "push.web.test" | "push.web.vapidPublicKey"
        | "push.web.subscribe" | "push.web.unsubscribe" => tidak_ada(metode,
            "layanan push web/APNs tidak tersedia di gateway Rust"),
        "push.web.preferences.get" | "push.web.preferences.set" => {
            if metode.ends_with("set") {
                let prefs = params.get("preferences").cloned()
                    .unwrap_or_else(|| params.clone());
                entri_objek(ctx, "pushPreferences", "web", |e| {
                    *e = prefs.clone(); e.clone()
                });
            }
            Ok(json!({"ok": true,
                      "preferences": baca_entri(ctx, "pushPreferences",
                                                "web")}))
        }
        "attach.grant" => {
            let token = token_acak();
            let id = id_unik("attach");
            ctx.registry.ubah(|dok| seksi_larik(dok, "attachGrants")
                .push(json!({"id": id,
                    "tokenHash": sha256_hex(token.as_bytes()),
                    "sessionKey": params.get("sessionKey").cloned()
                        .unwrap_or(Value::Null),
                    "createdAtMs": sekarang_ms(),
                    "revoked": false})));
            Ok(json!({"ok": true, "id": id, "grantId": id,
                      "token": token}))
        }
        "attach.revoke" => {
            let id = match wajib_any(params, &["id", "grantId"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let ada = ctx.registry.ubah(|dok| {
                match seksi_larik(dok, "attachGrants").iter_mut()
                    .find(|g| g.get("id").and_then(|v| v.as_str())
                        == Some(&id)) {
                    Some(g) => { g["revoked"] = json!(true); true }
                    None => false,
                }
            });
            Ok(json!({"ok": true, "id": id, "revoked": ada}))
        }
        "web.login.start" | "web.login.wait" => tidak_ada(metode,
            "login web interaktif (browser/QR) tidak tersedia di gateway Rust"),
        "nativeHook.invoke" => tidak_ada(metode,
            "native hook relay tidak tersedia di gateway Rust"),
        "gateway.restart.request" | "gateway.stop.request" =>
            tidak_ada(metode,
                "gateway Rust tidak me-restart/menghentikan prosesnya sendiri; gunakan supervisor (systemd/CLI)"),
        "gateway.suspend.prepare" | "gateway.suspend.resume"
        | "gateway.suspend.handoff" => {
            let state = match metode {
                "gateway.suspend.prepare" => "prepared",
                "gateway.suspend.resume" => "running",
                _ => "handed-off",
            };
            entri_objek(ctx, "gatewaySuspend", "state", |e| {
                e["state"] = json!(state);
                e["suspended"] = json!(state != "running");
                e["updatedAtMs"] = json!(sekarang_ms());
                e.clone()
            });
            Ok(json!({"ok": true, "state": state,
                      "suspended": state != "running"}))
        }
        "diagnostics.cpuProfile" | "diagnostics.heapProfile"
        | "diagnostics.heapSnapshot" => tidak_ada(metode,
            "profiling CPU/heap runtime TS tidak tersedia di biner Rust"),
        "debugProxy.capture" => tidak_ada(metode,
            "debug proxy tidak berjalan di gateway Rust"),
        "agents.avatar.generate" => tidak_ada(metode,
            "generasi gambar avatar tidak tersedia di gateway Rust"),
        "factory.githubPublication.redeem" => tidak_ada(metode,
            "publikasi GitHub tidak tersedia di gateway Rust"),
        "set-heartbeats" => {
            let enabled = params.get("enabled").and_then(|v| v.as_bool())
                .unwrap_or(true);
            ctx.registry.ubah(|dok| {
                seksi_objek(dok, "heartbeat")
                    .insert("enabled".into(), json!(enabled));
            });
            Ok(json!({"ok": true, "enabled": enabled}))
        }
        "system-event" => {
            let teks = p_str(params, &["text", "message"])
                .unwrap_or_default().to_string();
            ctx.registry.ubah(|dok| {
                let events = seksi_larik(dok, "systemEvents");
                events.push(json!({"text": teks, "ts": sekarang_ms()}));
                if events.len() > 100 {
                    let b = events.len() - 100;
                    events.drain(..b);
                }
            });
            ctx.registry.siarkan_operator(frame_event("system-event",
                json!({"text": teks, "ts": sekarang_ms()}), None));
            Ok(json!({"ok": true}))
        }
        _ => return None,
    })
}

// ---------- models / webSearch ----------

fn models_lain(metode: &str, params: &Value, ctx: &KonteksProtokol)
    -> Option<HasilMetode> {
    Some(match metode {
        "models.probe" | "models.authRefresh" => {
            let config = config_bersama(ctx);
            let model = p_str(params, &["model"])
                .unwrap_or(&config.agents.model).to_string();
            let (provider, nama_model) = model.split_once('/')
                .map(|(p, m)| (p.to_string(), m.to_string()))
                .unwrap_or_else(|| ("monclaw".into(), model.clone()));
            let pcfg = config.provider(&provider);
            let terkonfigurasi = pcfg.api_key_env.as_ref()
                .map(|env| std::env::var(env)
                    .map(|v| !v.trim().is_empty()).unwrap_or(false))
                .unwrap_or(true);
            Ok(json!({"ok": terkonfigurasi, "provider": provider,
                      "model": nama_model,
                      "configured": terkonfigurasi,
                      "reachable": if provider == "mock" {
                          json!(true) } else { Value::Null },
                      "probedNetwork": false}))
        }
        "models.authLogin" | "models.authSetApiKey" => tidak_ada(metode,
            "login/API key provider tidak diterima gateway Rust; set variabel lingkungan provider"),
        "models.authOrderSet" | "models.authProfileRename" => {
            let mut config = config_bersama(ctx);
            if metode.ends_with("authOrderSet") {
                let urutan = params.get("order").cloned()
                    .or_else(|| params.get("authOrder").cloned())
                    .unwrap_or_else(|| json!([]));
                config.lain.insert("modelAuthOrder".into(), urutan.clone());
                if let Err(e) = config.simpan_ke(&ctx.config_path) {
                    return Some(Err(galat(e)));
                }
                *ctx.registry.config.lock()
                    .unwrap_or_else(|e| e.into_inner()) = config;
                Ok(json!({"ok": true, "order": urutan}))
            } else {
                let lama = match wajib_any(params,
                    &["profileId", "from", "oldName", "id"], metode) {
                    Ok(v) => v, Err(e) => return Some(Err(e)) };
                let baru = match wajib_any(params,
                    &["newName", "to", "name"], metode) {
                    Ok(v) => v, Err(e) => return Some(Err(e)) };
                let mut peta = config.lain.get("modelAuthProfiles")
                    .cloned().unwrap_or_else(|| json!({}));
                peta[&lama] = json!(baru);
                config.lain.insert("modelAuthProfiles".into(), peta);
                if let Err(e) = config.simpan_ke(&ctx.config_path) {
                    return Some(Err(galat(e)));
                }
                *ctx.registry.config.lock()
                    .unwrap_or_else(|e| e.into_inner()) = config;
                Ok(json!({"ok": true, "profileId": lama, "name": baru}))
            }
        }
        "webSearch.status" => {
            let config = config_bersama(ctx);
            let terkonfigurasi = config.lain.get("webSearch").is_some()
                || std::env::var("BRAVE_API_KEY")
                    .map(|v| !v.trim().is_empty()).unwrap_or(false);
            Ok(json!({"ok": true, "configured": terkonfigurasi,
                      "provider": config.lain.get("webSearch")
                          .and_then(|v| v.get("provider")).cloned()
                          .unwrap_or(Value::Null)}))
        }
        "webSearch.test" => tidak_ada(metode,
            "uji web search langsung tidak tersedia di gateway Rust"),
        _ => return None,
    })
}

// ---------- mcp.app tambahan / controlUi / canvas / artifacts ----------

fn mcp_control(metode: &str, params: &Value, ctx: &KonteksProtokol)
    -> Option<HasilMetode> {
    Some(match metode {
        "mcp.authLogin" => tidak_ada(metode,
            "login OAuth MCP interaktif tidak tersedia di gateway Rust"),
        "mcp.app.discover" | "mcp.app.onboard" => {
            let config = config_bersama(ctx);
            let servers: Vec<Value> = config.mcp_servers.keys()
                .map(|nama| json!({"name": nama, "id": nama,
                                   "transport": "stdio"}))
                .collect();
            if metode.ends_with("onboard") {
                entri_objek(ctx, "mcpOnboarding", "state", |e| {
                    e["onboardedAtMs"] = json!(sekarang_ms());
                    e["servers"] = json!(servers.clone());
                    e.clone()
                });
            }
            Ok(json!({"ok": true, "servers": servers,
                      "apps": servers}))
        }
        "mcp.app.subscribeResource" | "mcp.app.unsubscribeResource" => {
            let uri = match wajib_any(params, &["uri", "resourceUri"],
                                      metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let daftar = ctx.registry.ubah(|dok| {
                let s = seksi_larik(dok, "mcpSubscriptions");
                s.retain(|x| x.as_str() != Some(&uri));
                if metode.contains("subscribeResource")
                    && !metode.contains("unsubscribe") {
                    s.push(json!(uri));
                }
                s.clone()
            });
            Ok(json!({"ok": true, "uri": uri,
                      "subscriptions": daftar}))
        }
        "mcp.app.mention" => {
            let kunci = kunci_sesi_atau_utama(params);
            let teks = p_str(params, &["message", "text", "mention"])
                .unwrap_or_default().to_string();
            let id = kunci_ke_id_sesi(&kunci);
            let mut s = Sesi::muat(&ctx.state_dir, &id);
            s.messages.push(Pesan::sistem(format!("[mcp mention] {teks}")));
            match s.simpan(&ctx.state_dir) {
                Ok(()) => Ok(json!({"ok": true, "sessionKey": kunci})),
                Err(e) => Err(galat(e)),
            }
        }
        "mcp.app.launch" | "mcp.app.formResource"
        | "mcp.app.writeResource" | "mcp.app.openFile" => tidak_ada(metode,
            "runtime MCP app interaktif tidak tersedia di gateway Rust"),
        "controlUi.sessionPreview" => {
            let kunci = kunci_sesi_atau_utama(params);
            let s = Sesi::muat(&ctx.state_dir, &kunci_ke_id_sesi(&kunci));
            let mut pesan = pesan_ke_json(&s);
            if pesan.len() > 10 { pesan.drain(..pesan.len() - 10); }
            Ok(json!({"sessionKey": kunci, "session": baris(ctx, &kunci),
                      "messages": pesan}))
        }
        "controlUi.sessionPullRequests.subscribe" => {
            let kunci = kunci_sesi_atau_utama(params);
            patch_meta(ctx, &kunci,
                       &json!({"pullRequestSubscribed": true}));
            Ok(json!({"ok": true, "sessionKey": kunci,
                      "subscribed": true, "pullRequests": []}))
        }
        "controlUi.githubPreview" | "controlUi.githubDetail"
        | "controlUi.sessionPullRequests.checks"
        | "controlUi.linkPreview" => tidak_ada(metode,
            "pratinjau GitHub/tautan jauh tidak tersedia di gateway Rust"),
        "canvas.document.view" | "canvas.document.preview" => {
            let path = match wajib_any(params,
                &["path", "id", "documentId", "name"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let kandidat = [
                workspace_utama(ctx).join("canvas").join(&path),
                workspace_utama(ctx).join(&path),
                ctx.state_dir.join("canvas").join(&path),
            ];
            // Tolak traversal di semua kandidat.
            if aman_rel(&path).is_none() {
                return Some(Err(galat(format!(
                    "{metode}: path harus relatif"))));
            }
            match kandidat.iter().find(|p| p.is_file()) {
                Some(jalur) => {
                    let isi = std::fs::read_to_string(jalur)
                        .unwrap_or_default();
                    Ok(json!({"ok": true, "path": path,
                        "content": isi.chars().take(50_000)
                            .collect::<String>(),
                        "size": isi.len()}))
                }
                None => Err(galat(format!(
                    "{metode}: dokumen canvas tidak ditemukan: {path}"))),
            }
        }
        "artifacts.list" | "artifacts.get" | "artifacts.download"
        | "assistant.media.get" => artifacts(metode, params, ctx),
        _ => return None,
    })
}
fn artifacts(metode: &str, params: &Value, ctx: &KonteksProtokol)
    -> HasilMetode {
    let akar = [ctx.state_dir.join("artifacts"),
                ctx.state_dir.join("uploads"),
                workspace_utama(ctx).join("artifacts")];
    if metode == "artifacts.list" {
        let mut daftar = Vec::new();
        for dir in &akar {
            if let Ok(entri) = std::fs::read_dir(dir) {
                for e in entri.flatten() {
                    if e.path().is_file() {
                        daftar.push(json!({
                            "id": e.file_name().to_string_lossy(),
                            "name": e.file_name().to_string_lossy(),
                            "path": e.path().display().to_string(),
                            "size": e.metadata().map(|m| m.len()).ok(),
                        }));
                    }
                }
            }
        }
        return Ok(json!({"artifacts": daftar, "count": daftar.len()}));
    }
    let id = wajib_any(params, &["id", "name", "path", "artifactId"],
                       metode)?;
    if aman_rel(&id).is_none() {
        return Err(galat(format!("{metode}: id/path harus relatif")));
    }
    let jalur = akar.iter().map(|d| d.join(&id)).find(|p| p.is_file())
        .ok_or_else(|| galat(format!("{metode}: tidak ditemukan: {id}")))?;
    let byte = std::fs::read(&jalur).map_err(|e| galat(e.to_string()))?;
    if byte.len() > 8 * 1024 * 1024 {
        return tidak_ada(metode, "artefak lebih dari 8 MiB tidak dikirim lewat gateway");
    }
    Ok(json!({"id": id, "name": id,
              "path": jalur.display().to_string(),
              "size": byte.len(),
              "contentBase64": b64_encode(&byte),
              "content": String::from_utf8_lossy(&byte)
                  .chars().take(20_000).collect::<String>()}))
}

// ---------- portal / ui / migrations / transcripts / toolUsage / cron ----------

fn lain_lain(metode: &str, params: &Value, ctx: &KonteksProtokol,
             sesi: &mut SesiProtokol) -> Option<HasilMetode> {
    Some(match metode {
        "portal.list" | "portal.open" | "portal.close"
        | "portal.session.list" | "portal.session.open"
        | "portal.session.close" => {
            let seksi = if metode.contains("session") {
                "portalSessions" } else { "portals" };
            match metode.rsplit('.').next().unwrap_or("") {
                "list" => Ok(json!({
                    "portals": ctx.registry.baca(|dok|
                        larik(dok, seksi).to_vec()),
                    "sessions": ctx.registry.baca(|dok|
                        larik(dok, seksi).to_vec()),
                })),
                "open" => {
                    let id = p_str(params, &["id", "portalId", "name"])
                        .map(String::from)
                        .unwrap_or_else(|| id_unik("portal"));
                    let entri = json!({"id": id,
                        "name": p_str(params, &["name"])
                            .unwrap_or(&id),
                        "sessionKey": params.get("sessionKey").cloned()
                            .unwrap_or(Value::Null),
                        "status": "open",
                        "openedAtMs": sekarang_ms()});
                    ctx.registry.ubah(|dok| {
                        let daftar = seksi_larik(dok, seksi);
                        daftar.retain(|p| p.get("id")
                            .and_then(|v| v.as_str()) != Some(&id));
                        daftar.push(entri.clone());
                    });
                    Ok(json!({"ok": true, "portal": entri, "id": id}))
                }
                _ => {
                    let id = match wajib_any(params, &["id", "portalId"],
                                             metode) {
                        Ok(v) => v, Err(e) => return Some(Err(e)) };
                    let ada = ctx.registry.ubah(|dok| {
                        let sebelum = larik(dok, seksi).len();
                        seksi_larik(dok, seksi).retain(|p|
                            p.get("id").and_then(|v| v.as_str())
                                != Some(&id));
                        larik(dok, seksi).len() != sebelum
                    });
                    Ok(json!({"ok": true, "id": id, "closed": ada}))
                }
            }
        }
        "ui.command" => {
            let perintah = match wajib_any(params,
                &["command", "action", "name"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let id = id_unik("ui-command");
            let entri = json!({"id": id, "command": perintah,
                "args": params.get("args").cloned()
                    .unwrap_or_else(|| json!({})),
                "status": "pending", "createdAtMs": sekarang_ms()});
            ctx.registry.ubah(|dok| seksi_larik(dok, "uiCommands")
                .push(entri.clone()));
            ctx.registry.siarkan_operator(frame_event("ui.command",
                entri.clone(), None));
            Ok(json!({"ok": true, "id": id, "command": entri}))
        }
        "ui.command.result" => {
            let id = match wajib_any(params, &["id", "commandId"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            if params.get("result").is_some() {
                ctx.registry.ubah(|dok| {
                    if let Some(e) = seksi_larik(dok, "uiCommands")
                        .iter_mut().find(|x| x.get("id")
                            .and_then(|v| v.as_str()) == Some(&id)) {
                        e["result"] = params["result"].clone();
                        e["status"] = json!("done");
                    }
                });
            }
            match cari_larik(ctx, "uiCommands", "id", &id) {
                Some(e) => Ok(json!({"ok": true, "command": e,
                                     "result": e.get("result").cloned()
                                         .unwrap_or(Value::Null),
                                     "status": e["status"]})),
                None => Err(galat(format!("unknown ui command id: {id}"))),
            }
        }
        "migrations.memory.plan" | "migrations.memory.apply" => {
            let memori = monclaw_core::Memori::baru(&ctx.state_dir);
            let catatan = memori.semua();
            let workspace = workspace_utama(ctx);
            let target = workspace.join("memory").join("imported.md");
            if metode.ends_with("plan") {
                return Some(Ok(json!({"ok": true,
                    "notes": catatan.len(),
                    "source": ctx.state_dir.join("memory.jsonl")
                        .display().to_string(),
                    "target": target.display().to_string(),
                    "targetExists": target.is_file()})));
            }
            let lama = std::fs::read_to_string(&target).unwrap_or_default();
            let mut tambahan = String::new();
            let mut diimpor = 0;
            for c in &catatan {
                let penanda = format!("<!-- monclaw-memory:{} -->", c.id);
                if !lama.contains(&penanda) {
                    tambahan.push_str(&format!("{penanda}\n- {}\n",
                                               c.text));
                    diimpor += 1;
                }
            }
            if let Some(induk) = target.parent() {
                let _ = std::fs::create_dir_all(induk);
            }
            match std::fs::write(&target, format!("{lama}{tambahan}")) {
                Ok(()) => Ok(json!({"ok": true, "imported": diimpor,
                    "target": target.display().to_string()})),
                Err(e) => Err(galat(e.to_string())),
            }
        }
        "transcripts.summarize" => {
            let kunci = kunci_sesi_atau_utama(params);
            let s = Sesi::muat(&ctx.state_dir, &kunci_ke_id_sesi(&kunci));
            let nyata: Vec<_> = s.messages.iter()
                .filter(|m| m.role != Peran::System).collect();
            let ringkasan = nyata.iter().take(3)
                .chain(nyata.iter().rev().take(2))
                .map(|m| m.content.chars().take(160).collect::<String>())
                .collect::<Vec<_>>().join(" … ");
            Ok(json!({"ok": true, "sessionKey": kunci,
                      "messageCount": nyata.len(),
                      "summary": ringkasan, "method": "extractive"}))
        }
        "toolUsage.status" | "toolUsage.import" | "toolUsage.reset" => {
            match metode {
                "toolUsage.reset" => {
                    ctx.registry.ubah(|dok|
                        seksi_larik(dok, "toolUsage").clear());
                    Ok(json!({"ok": true, "reset": true}))
                }
                "toolUsage.import" => {
                    let entri = params.get("entries")
                        .and_then(|v| v.as_array()).cloned()
                        .unwrap_or_default();
                    let n = entri.len();
                    ctx.registry.ubah(|dok| {
                        let daftar = seksi_larik(dok, "toolUsage");
                        for e in entri { daftar.push(e); }
                    });
                    Ok(json!({"ok": true, "imported": n}))
                }
                _ => {
                    let mut hitung: Map<String, Value> = Map::new();
                    for info in daftar_sesi(&ctx.state_dir) {
                        for m in &info.sesi.messages {
                            for tc in &m.tool_calls {
                                let n = hitung.get(&tc.name)
                                    .and_then(|v| v.as_u64()).unwrap_or(0);
                                hitung.insert(tc.name.clone(),
                                              json!(n + 1));
                            }
                        }
                    }
                    Ok(json!({"ok": true, "usage": hitung,
                        "imported": ctx.registry.baca(|dok|
                            larik(dok, "toolUsage").len())}))
                }
            }
        }
        "cron.bind" | "cron.reauthorize" => {
            let id = match wajib_any(params, &["id", "jobId"], metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)) };
            let jalur = ctx.state_dir.join("cron.json");
            let mut tugas: Vec<Value> = std::fs::read_to_string(&jalur)
                .ok().and_then(|t| serde_json::from_str(&t).ok())
                .unwrap_or_default();
            let Some(job) = tugas.iter_mut().find(|j|
                j.get("id").and_then(|v| v.as_str()) == Some(&id)) else {
                return Some(Err(galat(format!("unknown cron job id: {id}"))));
            };
            if metode == "cron.bind" {
                job["binding"] = params.get("binding").cloned()
                    .unwrap_or_else(|| json!({
                        "agentId": params.get("agentId").cloned()
                            .unwrap_or(Value::Null),
                        "sessionKey": params.get("sessionKey").cloned()
                            .unwrap_or(Value::Null),
                    }));
            } else {
                job["authorizedAtMs"] = json!(sekarang_ms());
                job["enabled"] = json!(true);
            }
            let salin = job.clone();
            match monclaw_core::tulis_aman(&jalur,
                &(serde_json::to_string_pretty(&tugas)
                    .unwrap_or_else(|_| "[]".into()) + "\n")) {
                Ok(()) => Ok(json!({"ok": true, "job": salin})),
                Err(e) => Err(galat(e)),
            }
        }
        "approval.get" | "approval.resolve" | "approval.history" => {
            match metode {
                "approval.history" => Ok(json!({
                    "approvals": ctx.registry.baca(|dok|
                        larik(dok, "approvals").to_vec()),
                    "history": ctx.registry.baca(|dok|
                        larik(dok, "approvals").to_vec()),
                })),
                "approval.get" => {
                    let id = match wajib_any(params, &["id", "approvalId"],
                                             metode) {
                        Ok(v) => v, Err(e) => return Some(Err(e)) };
                    match cari_larik(ctx, "approvals", "id", &id) {
                        Some(a) => Ok(json!({"approval": a})),
                        None => Err(galat(format!(
                            "unknown approval id: {id}"))),
                    }
                }
                _ => {
                    let id = match wajib_any(params, &["id", "approvalId"],
                                             metode) {
                        Ok(v) => v, Err(e) => return Some(Err(e)) };
                    let decision = p_str(params, &["decision", "status"])
                        .unwrap_or("deny").to_string();
                    let status = if matches!(decision.as_str(),
                        "approve" | "approved" | "allow-once"
                        | "allow-always") { "approved" } else { "denied" };
                    let hasil = ctx.registry.ubah(|dok| {
                        let a = seksi_larik(dok, "approvals").iter_mut()
                            .find(|x| x.get("id").and_then(|v| v.as_str())
                                == Some(&id))?;
                        a["status"] = json!(status);
                        a["decision"] = json!(decision);
                        a["resolvedAtMs"] = json!(sekarang_ms());
                        Some(a.clone())
                    });
                    match hasil {
                        Some(a) => {
                            ctx.registry.siarkan_operator(frame_event(
                                "exec.approval.resolved", a.clone(), None));
                            Ok(json!({"ok": true, "approval": a,
                                      "status": status}))
                        }
                        None => Err(galat(format!(
                            "unknown approval id: {id}"))),
                    }
                }
            }
        }
        "device.scopes.requestUpgrade" | "device.scopes.waitUpgrade" => {
            if metode.ends_with("requestUpgrade") {
                let id = id_unik("scope-upgrade");
                let entri = json!({"id": id,
                    "deviceId": params.get("deviceId").cloned()
                        .or_else(|| sesi.device_id.clone().map(|d| json!(d)))
                        .unwrap_or(Value::Null),
                    "scopes": params.get("scopes").cloned()
                        .unwrap_or_else(|| json!([])),
                    "status": "pending", "createdAtMs": sekarang_ms()});
                ctx.registry.ubah(|dok| seksi_larik(dok, "scopeUpgrades")
                    .push(entri.clone()));
                return Some(Ok(json!({"ok": true, "id": id,
                                      "request": entri})));
            }
            let id = p_str(params, &["id", "requestId"]).map(String::from);
            let timeout = params.get("timeoutMs").and_then(|v| v.as_u64())
                .unwrap_or(0).min(30_000);
            let hasil = ctx.registry.tunggu(Duration::from_millis(timeout),
                |dok| larik(dok, "scopeUpgrades").iter()
                    .find(|e| id.as_deref().map(|i|
                        e.get("id").and_then(|v| v.as_str()) == Some(i))
                        .unwrap_or(true))
                    .filter(|e| e.get("status").and_then(|v| v.as_str())
                        != Some("pending")).cloned());
            match hasil {
                Some(e) => Ok(json!({"ok": true, "request": e,
                                     "status": e["status"]})),
                None => Ok(json!({"ok": true, "status": "pending"})),
            }
        }
        "node.pluginSurface.refresh" | "node.runnerInventory.update" => {
            let node_id = p_str(params, &["nodeId"])
                .map(String::from).or_else(|| sesi.device_id.clone());
            let Some(node_id) = node_id else {
                return Some(Err(galat(format!(
                    "{metode}: nodeId wajib ada")))) };
            let bidang = if metode.contains("runnerInventory") {
                "runnerInventory" } else { "pluginSurface" };
            let nilai = params.get("inventory")
                .or_else(|| params.get("surface"))
                .or_else(|| params.get("data")).cloned()
                .unwrap_or_else(|| params.clone());
            ctx.registry.ubah(|dok| {
                let nodes = seksi_objek(dok, "nodes");
                let entri = nodes.entry(node_id.clone())
                    .or_insert_with(|| json!({"nodeId": node_id}));
                entri[bidang] = nilai;
                entri["updatedAtMs"] = json!(sekarang_ms());
            });
            Ok(json!({"ok": true, "nodeId": node_id, "refreshed": true}))
        }
        "plugin.surface.refresh" => Ok(json!({"ok": true,
            "surfaces": ctx.registry.baca(|dok|
                dok.get("nodes").and_then(|n| n.as_object())
                    .map(|o| o.values()
                        .filter_map(|n| n.get("pluginSurface").cloned())
                        .collect::<Vec<_>>()).unwrap_or_default())})),
        "exec.approvals.native.commit" => {
            let file = params.get("file").cloned()
                .or_else(|| params.get("approvals").cloned())
                .unwrap_or_else(|| params.clone());
            if !file.is_object() {
                return Some(Err(galat(
                    "exec.approvals.native.commit: file objek wajib ada")));
            }
            ctx.registry.ubah(|dok| {
                seksi_objek(dok, "execApprovals").clear();
                if let (Some(dst), Some(src)) = (
                    dok.get_mut("execApprovals")
                        .and_then(|v| v.as_object_mut()),
                    file.as_object()) {
                    for (k, v) in src { dst.insert(k.clone(), v.clone()); }
                }
            });
            Ok(json!({"ok": true, "committed": true}))
        }
        _ => return None,
    })
}

// ---------- pintu masuk ----------

pub fn tangani(metode: &str, params: &Value, ctx: &KonteksProtokol,
               sesi: &mut SesiProtokol) -> Option<HasilMetode> {
    if let Some(h) = sesi_lanjutan(metode, params, ctx, sesi) {
        return Some(h);
    }
    if let Some(h) = skills_lanjutan(metode, params, ctx) { return Some(h); }
    if let Some(h) = templates(metode, params, ctx) { return Some(h); }
    if let Some(h) = talk(metode, params, ctx, sesi) { return Some(h); }
    if let Some(h) = terminal(metode, params, ctx) { return Some(h); }
    if let Some(h) = environments(metode, params, ctx) { return Some(h); }
    if let Some(h) = worktrees(metode, params, ctx) { return Some(h); }
    if let Some(h) = projects(metode, params, ctx) { return Some(h); }
    if let Some(h) = agen_dan_kirim(metode, params, ctx, sesi) {
        return Some(h);
    }
    if let Some(h) = chat_tambahan(metode, params, ctx, sesi) {
        return Some(h);
    }
    if let Some(h) = monclaw(metode, params, ctx) { return Some(h); }
    if let Some(h) = sistem_lain(metode, params, ctx) { return Some(h); }
    if let Some(h) = models_lain(metode, params, ctx) { return Some(h); }
    if let Some(h) = mcp_control(metode, params, ctx) { return Some(h); }
    lain_lain(metode, params, ctx, sesi)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::PengirimFrame;
    use monclaw_core::Config;
    use std::sync::Mutex as StdMutex;

    fn konteks() -> (KonteksProtokol, PathBuf) {
        let state = std::env::temp_dir().join(format!(
            "monclaw-sisa-test-{}-{}", std::process::id(), id_unik("t")));
        std::fs::create_dir_all(&state).unwrap();
        let mut config = Config::default();
        config.agents.model = "mock/mock".into();
        config.agents.workspace =
            Some(state.join("workspace").display().to_string());
        let mut ctx = KonteksProtokol::baru(config, state.clone(), None,
            Arc::new(StdMutex::new(())));
        ctx.config_path = state.join("monclaw.json");
        (ctx, state)
    }
    fn sesi_baru() -> SesiProtokol {
        let pengirim: PengirimFrame = Arc::new(|_| {});
        SesiProtokol::baru(pengirim)
    }
    fn panggil(ctx: &KonteksProtokol, sesi: &mut SesiProtokol,
               metode: &str, params: Value) -> HasilMetode {
        tangani(metode, &params, ctx, sesi)
            .unwrap_or_else(|| panic!("{metode} tidak ditangani sisa"))
    }

    #[test]
    fn semua_315_metode_sisa_terdaftar_dan_ada_handler() {
        assert_eq!(METODE_SISA.len(), 315);
        let mut unik = std::collections::HashSet::new();
        for m in METODE_SISA {
            assert!(unik.insert(*m), "duplikat {m}");
            assert!(crate::protocol::METODE_DIDUKUNG.contains(m),
                    "{m} belum di METODE_DIDUKUNG");
        }
        // Total teriklankan: 309 lama + 315 sisa.
        assert_eq!(crate::protocol::METODE_DIDUKUNG.len(), 624);
        let (ctx, state) = konteks();
        let mut sesi = sesi_baru();
        for m in METODE_SISA {
            let hasil = tangani(m, &json!({}), &ctx, &mut sesi);
            assert!(hasil.is_some(), "{m} tanpa handler");
        }
        for t in daftar_terminal() {
            tutup_terminal(t["id"].as_str().unwrap());
        }
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn sharing_skills_templates_talk_proyek() {
        let (ctx, state) = konteks();
        let mut sesi = sesi_baru();
        // Sharing: visibility + members + suggestions + reactions.
        let v = panggil(&ctx, &mut sesi, "session.visibility.set",
            json!({"sessionKey": "agent:main:main",
                   "visibility": "members"})).unwrap();
        assert_eq!(v["visibility"], "members");
        panggil(&ctx, &mut sesi, "session.members.add",
            json!({"sessionKey": "agent:main:main", "memberId": "u1",
                   "access": "editor"})).unwrap();
        let daftar = panggil(&ctx, &mut sesi, "session.members.list",
            json!({"sessionKey": "agent:main:main"})).unwrap();
        assert_eq!(daftar["members"][0]["memberId"], "u1");
        panggil(&ctx, &mut sesi, "session.suggestions.add",
            json!({"sessionKey": "agent:main:main",
                   "text": "coba cara lain"})).unwrap();
        let sug = panggil(&ctx, &mut sesi, "session.suggestions.list",
            json!({"sessionKey": "agent:main:main"})).unwrap();
        assert_eq!(sug["suggestions"].as_array().unwrap().len(), 1);
        // Fork + rewind nyata di berkas sesi.
        let mut asal = Sesi::baru("utama");
        asal.messages.push(Pesan::pengguna("satu"));
        asal.messages.push(Pesan::asisten("dua"));
        asal.simpan(&state).unwrap();
        let fork = panggil(&ctx, &mut sesi, "sessions.fork",
            json!({"key": "agent:main:main"})).unwrap();
        assert_eq!(fork["messageCount"], 2);
        let rewind = panggil(&ctx, &mut sesi, "sessions.rewind",
            json!({"key": "agent:main:main", "messageIndex": 1})).unwrap();
        assert_eq!(rewind["after"], 1);
        let branches = panggil(&ctx, &mut sesi, "sessions.branches.list",
            json!({"key": "agent:main:main"})).unwrap();
        assert!(branches["branches"].as_array().unwrap().len() >= 2);
        // Skills library + proposal apply.
        panggil(&ctx, &mut sesi, "skills.library.save",
            json!({"name": "halo",
                   "content": "---\nname: halo\ndescription: sapa\n---\nIsi\n"}))
            .unwrap();
        let skills = panggil(&ctx, &mut sesi, "skills.library.list",
            json!({})).unwrap();
        assert_eq!(skills["skills"][0]["name"], "halo");
        let proposal = panggil(&ctx, &mut sesi, "skills.proposals.create",
            json!({"name": "baru",
                   "content": "---\nname: baru\ndescription: x\n---\nY\n"}))
            .unwrap();
        let pid = proposal["proposal"]["id"].as_str().unwrap().to_string();
        panggil(&ctx, &mut sesi, "skills.proposals.apply",
            json!({"id": pid})).unwrap();
        assert!(state.join("skills/baru/SKILL.md").is_file());
        // Upload chunked.
        let up = panggil(&ctx, &mut sesi, "skills.upload.begin",
            json!({"name": "unggah"})).unwrap();
        let uid = up["uploadId"].as_str().unwrap().to_string();
        let isi = "---\nname: unggah\ndescription: u\n---\nZ\n";
        panggil(&ctx, &mut sesi, "skills.upload.chunk",
            json!({"uploadId": uid, "chunk": b64_encode(isi.as_bytes())}))
            .unwrap();
        panggil(&ctx, &mut sesi, "skills.upload.commit",
            json!({"uploadId": uid})).unwrap();
        assert!(state.join("skills/unggah/SKILL.md").is_file());
        // Templates: katalog lokal + draft.
        let tdir = state.join("workspace/templates/contoh");
        std::fs::create_dir_all(&tdir).unwrap();
        std::fs::write(tdir.join("template.json"),
                       r#"{"id":"contoh","name":"Contoh"}"#).unwrap();
        std::fs::write(tdir.join("README.md"), "halo template").unwrap();
        let katalog = panggil(&ctx, &mut sesi, "templates.catalog.search",
            json!({"query": "contoh"})).unwrap();
        assert_eq!(katalog["count"], 1);
        let draft = panggil(&ctx, &mut sesi, "templates.drafts.create",
            json!({"name": "Draft saya"})).unwrap();
        assert_eq!(draft["draft"]["status"], "draft");
        // Talk session + transcript.
        let talk = panggil(&ctx, &mut sesi, "talk.session.create",
            json!({})).unwrap();
        let tid = talk["id"].as_str().unwrap().to_string();
        panggil(&ctx, &mut sesi, "talk.client.transcript",
            json!({"id": tid, "text": "halo talk"})).unwrap();
        let tutup = panggil(&ctx, &mut sesi, "talk.session.close",
            json!({"id": tid})).unwrap();
        assert_eq!(tutup["status"], "closed");
        assert_eq!(tutup["transcript"][0]["text"], "halo talk");
        // Projects + moveSession.
        panggil(&ctx, &mut sesi, "projects.register",
            json!({"name": "Proyek A"})).unwrap();
        let pindah = panggil(&ctx, &mut sesi, "projects.moveSession",
            json!({"key": "agent:main:main",
                   "projectId": "proyek-a"})).unwrap();
        assert_eq!(pindah["projectId"], "proyek-a");
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn terminal_agent_tools_dan_unavailable_jujur() {
        let (ctx, state) = konteks();
        let mut sesi = sesi_baru();
        std::fs::create_dir_all(state.join("workspace")).unwrap();
        // Terminal nyata: echo lewat stdin shell.
        let t = panggil(&ctx, &mut sesi, "terminal.open", json!({}))
            .unwrap();
        let tid = t["id"].as_str().unwrap().to_string();
        let hasil = panggil(&ctx, &mut sesi, "terminal.input",
            json!({"id": tid, "data": "echo halo-terminal\n"})).unwrap();
        assert!(hasil["output"].as_str().unwrap()
            .contains("halo-terminal"), "{hasil}");
        let tutup = panggil(&ctx, &mut sesi, "terminal.close",
            json!({"id": tid})).unwrap();
        assert_eq!(tutup["closed"], true);
        // Agent mock sinkron + agent.wait.
        let run = panggil(&ctx, &mut sesi, "agent",
            json!({"message": "halo agen"})).unwrap();
        assert_eq!(run["status"], "completed");
        assert!(run["reply"].as_str().unwrap().contains("halo agen"));
        let tunggu = panggil(&ctx, &mut sesi, "agent.wait",
            json!({"runId": run["runId"]})).unwrap();
        assert_eq!(tunggu["status"], "completed");
        // tools.invoke read/write/exec di workspace.
        panggil(&ctx, &mut sesi, "tools.invoke",
            json!({"tool": "write",
                   "args": {"path": "catatan.txt",
                            "content": "isi catatan"}})).unwrap();
        let baca = panggil(&ctx, &mut sesi, "tools.invoke",
            json!({"tool": "read",
                   "args": {"path": "catatan.txt"}})).unwrap();
        assert_eq!(baca["result"]["content"], "isi catatan");
        let exec = panggil(&ctx, &mut sesi, "tools.invoke",
            json!({"tool": "exec",
                   "args": {"command": "echo dari-exec"}})).unwrap();
        assert!(exec["result"]["stdout"].as_str().unwrap()
            .contains("dari-exec"));
        // tools.invoke edit (unik) + apply_patch (buat berkas).
        let edit = panggil(&ctx, &mut sesi, "tools.invoke",
            json!({"tool": "edit",
                   "args": {"path": "catatan.txt",
                            "oldText": "isi catatan",
                            "newText": "isi baru"}})).unwrap();
        assert!(edit["result"]["output"].as_str().unwrap()
            .contains("Teredit"), "{edit}");
        let patch = panggil(&ctx, &mut sesi, "tools.invoke",
            json!({"tool": "apply_patch",
                   "args": {"patch": "--- /dev/null\n+++ b/dari-patch.txt\n\
                                      @@ -0,0 +1 @@\n+halo patch\n"}}))
            .unwrap();
        assert!(patch["result"]["output"].as_str().unwrap()
            .contains("create dari-patch.txt"), "{patch}");
        assert_eq!(std::fs::read_to_string(
            state.join("workspace/dari-patch.txt")).unwrap(),
            "halo patch\n");
        // Traversal ditolak.
        assert!(panggil(&ctx, &mut sesi, "tools.invoke",
            json!({"tool": "read", "args": {"path": "../rahasia"}}))
            .is_err());
        assert!(panggil(&ctx, &mut sesi, "tools.invoke",
            json!({"tool": "edit",
                   "args": {"path": "../rahasia", "oldText": "a",
                            "newText": "b"}})).is_err());
        // UNAVAILABLE jujur, bukan sukses palsu.
        for m in ["talk.client.say", "secrets.store.set",
                  "sessions.github.publish", "desktop.observe",
                  "update.run", "models.authSetApiKey",
                  "push.web.subscribe", "gateway.restart.request"] {
            let err = panggil(&ctx, &mut sesi, m, json!({}))
                .unwrap_err();
            assert_eq!(err.kode, "UNAVAILABLE", "{m}: {}", err.pesan);
        }
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn worktree_git_nyata() {
        let (ctx, state) = konteks();
        let mut sesi = sesi_baru();
        let repo = state.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let jalan = |args: &[&str]| {
            let status = Command::new("git").args(args)
                .current_dir(&repo)
                .env("GIT_AUTHOR_NAME", "Uji")
                .env("GIT_AUTHOR_EMAIL", "uji@local")
                .env("GIT_COMMITTER_NAME", "Uji")
                .env("GIT_COMMITTER_EMAIL", "uji@local")
                .stdout(Stdio::null()).stderr(Stdio::null())
                .status().unwrap();
            assert!(status.success(), "git {args:?}");
        };
        jalan(&["init", "-q"]);
        std::fs::write(repo.join("a.txt"), "halo\n").unwrap();
        jalan(&["add", "."]);
        jalan(&["commit", "-qm", "awal"]);
        let repo_s = repo.display().to_string();
        let buat = panggil(&ctx, &mut sesi, "worktrees.create",
            json!({"name": "fitur", "repoPath": repo_s})).unwrap();
        assert!(Path::new(buat["path"].as_str().unwrap())
            .join("a.txt").is_file());
        let daftar = panggil(&ctx, &mut sesi, "worktrees.list",
            json!({"repoPath": repo_s})).unwrap();
        assert_eq!(daftar["worktrees"].as_array().unwrap().len(), 2);
        let pulih = panggil(&ctx, &mut sesi, "worktrees.recoverFile",
            json!({"repoPath": repo_s, "path": "a.txt"})).unwrap();
        assert_eq!(pulih["content"], "halo\n");
        let hapus = panggil(&ctx, &mut sesi, "worktrees.remove",
            json!({"id": "fitur", "repoPath": repo_s})).unwrap();
        assert_eq!(hapus["removed"], true);
        let _ = std::fs::remove_dir_all(&state);
    }
}

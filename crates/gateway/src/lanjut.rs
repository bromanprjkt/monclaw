//! Metode gateway TS lanjutan: plugins, users, board/workboard,
//! wizard, mcp.app, question, plugin approval, taskSuggestions,
//! themes, memory, audit, dan bacaan kecil lain.
//!
//! Semua keadaan nyata berbasis state yang ada: discovery plugin dari
//! `<state|workspace>/plugins/*/`, profil/board/kartu/wizard/question
//! persisten di registry JSON gateway, MCP lewat proses stdio dari
//! config `mcp_servers`, memory dari `memory.jsonl` + sesi.
//! Yang tidak bisa dilakukan gateway Rust (mis. install plugin dari
//! ClawHub jaringan, OAuth GitHub, talk realtime) menjawab galat
//! UNAVAILABLE jujur — tidak ada sukses palsu.

use crate::ed25519::dekode_base64url;
use crate::methods::{
    cron_run, daftar_agen, galat, slug, str_param, tidak_tersedia,
    wajib_str, workspace_agen, workspace_utama, HasilMetode,
};
use crate::protocol::{
    daftar_sesi, frame_event, id_sesi_ke_kunci, id_unik, kunci_ke_id_sesi,
    sekarang_ms, KonteksProtokol, SesiProtokol,
};
use crate::registry::{larik, seksi_larik, seksi_objek, sha256_hex, token_acak};
use monclaw_core::{Peran, Sesi};
use serde_json::{json, Map, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

// ---------- helper umum ----------

fn audit(ctx: &KonteksProtokol, aksi: &str, detail: Value) {
    ctx.registry.ubah(|dok| {
        let log = seksi_larik(dok, "auditLog");
        log.push(json!({
            "id": id_unik("audit"), "ts": sekarang_ms(),
            "action": aksi, "detail": detail,
        }));
        if log.len() > 500 {
            let buang = log.len() - 500;
            log.drain(..buang);
        }
    });
}

fn batas(params: &Value, bawaan: usize, maks: usize) -> usize {
    params.get("limit").and_then(|v| v.as_u64())
        .map(|n| (n as usize).clamp(1, maks)).unwrap_or(bawaan)
}

/// Cari entri larik registry berdasarkan bidang id.
fn cari<'a>(dok: &'a Value, seksi: &str, bidang: &str, id: &str)
    -> Option<&'a Value> {
    larik(dok, seksi).iter()
        .find(|e| e.get(bidang).and_then(|v| v.as_str()) == Some(id))
}

fn aman_rel(jalur: &str) -> Option<PathBuf> {
    let p = Path::new(jalur);
    if jalur.is_empty() || p.is_absolute() { return None; }
    let mut out = PathBuf::new();
    for komponen in p.components() {
        match komponen {
            std::path::Component::Normal(c) => out.push(c),
            std::path::Component::CurDir => {}
            _ => return None,
        }
    }
    if out.as_os_str().is_empty() { None } else { Some(out) }
}

// ---------- plugins: discovery nyata dari disk ----------

struct PluginDisk {
    id: String,
    nama: String,
    dir: PathBuf,
    manifest: Value,
    sumber: &'static str,
}

fn baca_json(jalur: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(jalur).ok()?).ok()
}

fn temukan_plugin(ctx: &KonteksProtokol) -> Vec<PluginDisk> {
    let workspace = workspace_utama(ctx);
    let mut hasil: Vec<PluginDisk> = Vec::new();
    for (akar, sumber) in [(ctx.state_dir.join("plugins"), "state"),
                           (workspace.join("plugins"), "workspace")] {
        let Ok(entri) = std::fs::read_dir(&akar) else { continue };
        let mut dirs: Vec<PathBuf> = entri.flatten()
            .map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        for dir in dirs {
            let manifest = ["monclaw.plugin.json", "openclaw.plugin.json"]
                .iter().find_map(|nama| baca_json(&dir.join(nama)))
                .or_else(|| baca_json(&dir.join("package.json"))
                    .and_then(|pkg| {
                        let ada = pkg.get("monclaw").is_some()
                            || pkg.get("openclaw").is_some();
                        if ada { Some(pkg) } else { None }
                    }));
            let Some(manifest) = manifest else { continue };
            let nama_dir = dir.file_name()
                .map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let id = manifest.get("id").and_then(|v| v.as_str())
                .or_else(|| manifest.get("name").and_then(|v| v.as_str()))
                .unwrap_or(&nama_dir).to_string();
            if hasil.iter().any(|p| p.id == id) { continue; }
            let nama = manifest.get("name").and_then(|v| v.as_str())
                .unwrap_or(&id).to_string();
            hasil.push(PluginDisk { id, nama, dir, manifest, sumber });
        }
    }
    hasil
}

fn plugin_aktif(ctx: &KonteksProtokol, id: &str) -> bool {
    ctx.registry.baca(|dok| dok.pointer(&format!("/pluginState/{id}/enabled"))
        .and_then(|v| v.as_bool()).unwrap_or(true))
}

fn entri_plugin(ctx: &KonteksProtokol, p: &PluginDisk) -> Value {
    let enabled = plugin_aktif(ctx, &p.id);
    let m = &p.manifest;
    let mut entri = json!({
        "id": p.id,
        "name": p.nama,
        "installed": true,
        "enabled": enabled,
        "state": if enabled { "enabled" } else { "disabled" },
        "origin": p.sumber,
        "removable": p.sumber == "state",
        "runtime": {"state": if enabled { "active" } else { "disabled" }},
    });
    for (dari, ke) in [("version", "version"), ("description", "description"),
                       ("packageName", "packageName")] {
        if let Some(v) = m.get(dari).filter(|v| !v.is_null()) {
            entri[ke] = v.clone();
        }
    }
    if let Some(kategori) = m.get("categories").filter(|v| v.is_array()) {
        entri["categories"] = kategori.clone();
    }
    let channels: Vec<Value> = m.get("channels").and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|c| c.as_str()
            .or_else(|| c.get("id").and_then(|v| v.as_str()))
            .map(|s| json!(s))).collect()).unwrap_or_default();
    if !channels.is_empty() { entri["channelIds"] = json!(channels); }
    entri
}

fn plugins_list(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let plugins = temukan_plugin(ctx);
    if params.get("projection").and_then(|v| v.as_str()) == Some("names") {
        return Ok(json!({"plugins": plugins.iter()
            .map(|p| json!({"name": p.nama})).collect::<Vec<_>>()}));
    }
    let generasi = ctx.registry.baca(|dok|
        dok.pointer("/pluginState/_generation").and_then(|v| v.as_u64())
            .unwrap_or(0));
    Ok(json!({
        "generation": generasi,
        "plugins": plugins.iter().map(|p| entri_plugin(ctx, p))
            .collect::<Vec<_>>(),
        "diagnostics": [],
        "mutationAllowed": true,
    }))
}

fn cari_plugin(ctx: &KonteksProtokol, id: &str) -> Result<PluginDisk, crate::methods::Galat> {
    temukan_plugin(ctx).into_iter().find(|p| p.id == id || p.nama == id)
        .ok_or_else(|| galat(format!("unknown plugin: {id}")))
}

fn plugins_inspect(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    if params.get("source").and_then(|v| v.as_str()) == Some("clawhub") {
        return Err(tidak_tersedia(
            "plugins.inspect sumber clawhub butuh jaringan ClawHub; gateway Rust hanya memeriksa plugin terpasang lokal"));
    }
    let id = str_param(params, "pluginId")
        .or_else(|| str_param(params, "catalogId"))
        .or_else(|| str_param(params, "id"))
        .ok_or_else(|| galat("plugins.inspect: pluginId wajib ada"))?;
    let p = cari_plugin(ctx, id)?;
    let mut hasil = entri_plugin(ctx, &p);
    hasil["plugin"] = hasil.clone();
    hasil["manifest"] = p.manifest.clone();
    hasil["path"] = json!(p.dir.display().to_string());
    hasil["tools"] = p.manifest.get("tools").cloned()
        .unwrap_or_else(|| json!([]));
    Ok(hasil)
}

fn cocok_plugin(p: &PluginDisk, query: &str) -> bool {
    let q = query.to_ascii_lowercase();
    p.id.to_ascii_lowercase().contains(&q)
        || p.nama.to_ascii_lowercase().contains(&q)
        || p.manifest.get("description").and_then(|v| v.as_str())
            .map(|d| d.to_ascii_lowercase().contains(&q)).unwrap_or(false)
}

fn plugins_search(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    // Pencarian atas plugin lokal terpasang (TS mencari ClawHub; tanpa
    // jaringan kami tidak mengarang hasil remote).
    let query = wajib_str(params, "query", "plugins.search")?;
    let hasil: Vec<Value> = temukan_plugin(ctx).iter()
        .filter(|p| cocok_plugin(p, &query))
        .take(batas(params, 20, 100))
        .map(|p| json!({
            "score": 1,
            "package": {
                "name": p.id, "displayName": p.nama,
                "family": "code-plugin", "channel": "private",
                "isOfficial": false,
                "summary": p.manifest.get("description").cloned()
                    .unwrap_or(Value::Null),
                "latestVersion": p.manifest.get("version").cloned()
                    .unwrap_or(Value::Null),
                "runtimeId": p.id,
            },
        })).collect();
    Ok(json!({"results": hasil, "source": "local"}))
}

fn entri_discovery(ctx: &KonteksProtokol, p: &PluginDisk) -> Value {
    let enabled = plugin_aktif(ctx, &p.id);
    json!({
        "id": p.id,
        "catalog": {
            "name": p.nama,
            "summary": p.manifest.get("description").cloned()
                .unwrap_or(Value::Null),
            "official": false,
            "categories": p.manifest.get("categories").cloned()
                .unwrap_or_else(|| json!([])),
            "latestVersion": p.manifest.get("version").cloned()
                .unwrap_or(Value::Null),
        },
        "local": {
            "present": true, "installed": true, "enabled": enabled,
            "state": if enabled { "enabled" } else { "disabled" },
            "pluginId": p.id, "action": "manage",
        },
    })
}

fn plugins_catalog_browse(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let query = str_param(params, "query").unwrap_or_default();
    let kategori = str_param(params, "category").map(String::from);
    let ukuran = params.get("pageSize").and_then(|v| v.as_u64())
        .map(|n| (n as usize).clamp(1, 100)).unwrap_or(20);
    let offset: usize = str_param(params, "cursor")
        .and_then(|c| c.parse().ok()).unwrap_or(0);
    let semua: Vec<PluginDisk> = temukan_plugin(ctx).into_iter()
        .filter(|p| query.is_empty() || cocok_plugin(p, query))
        .filter(|p| kategori.as_deref().map(|k| {
            p.manifest.get("categories").and_then(|v| v.as_array())
                .map(|a| a.iter().any(|c| c.as_str() == Some(k)))
                .unwrap_or(false)
        }).unwrap_or(true))
        .collect();
    let items: Vec<Value> = semua.iter().skip(offset).take(ukuran)
        .map(|p| entri_discovery(ctx, p)).collect();
    let mut hasil = json!({"items": items});
    if offset + ukuran < semua.len() {
        hasil["nextCursor"] = json!((offset + ukuran).to_string());
    }
    Ok(hasil)
}

fn plugins_catalog_categories(ctx: &KonteksProtokol) -> HasilMetode {
    let mut hitung: Map<String, Value> = Map::new();
    for p in temukan_plugin(ctx) {
        if let Some(daftar) = p.manifest.get("categories")
            .and_then(|v| v.as_array()) {
            for c in daftar.iter().filter_map(|c| c.as_str()) {
                let n = hitung.get(c).and_then(|v| v.as_u64()).unwrap_or(0);
                hitung.insert(c.to_string(), json!(n + 1));
            }
        }
    }
    let categories: Vec<Value> = hitung.into_iter()
        .map(|(id, count)| json!({"id": id, "label": id, "count": count}))
        .collect();
    Ok(json!({"categories": categories}))
}

fn plugins_set_enabled(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let id = wajib_str(params, "pluginId", "plugins.setEnabled")
        .or_else(|_| wajib_str(params, "id", "plugins.setEnabled"))?;
    let enabled = params.get("enabled").and_then(|v| v.as_bool())
        .ok_or_else(|| galat("plugins.setEnabled: enabled wajib ada"))?;
    let p = cari_plugin(ctx, &id)?;
    ctx.registry.ubah(|dok| {
        let state = seksi_objek(dok, "pluginState");
        let generasi = state.get("_generation")
            .and_then(|v| v.as_u64()).unwrap_or(0) + 1;
        state.insert("_generation".into(), json!(generasi));
        state.insert(p.id.clone(), json!({
            "enabled": enabled, "updatedAtMs": sekarang_ms(),
        }));
    });
    audit(ctx, "plugins.setEnabled", json!({"pluginId": p.id, "enabled": enabled}));
    Ok(json!({"ok": true, "plugin": entri_plugin(ctx, &p)}))
}

fn plugins_refresh(ctx: &KonteksProtokol) -> HasilMetode {
    let plugins = temukan_plugin(ctx);
    let generasi = ctx.registry.ubah(|dok| {
        let state = seksi_objek(dok, "pluginState");
        let g = state.get("_generation").and_then(|v| v.as_u64())
            .unwrap_or(0) + 1;
        state.insert("_generation".into(), json!(g));
        g
    });
    Ok(json!({
        "ok": true, "generation": generasi, "count": plugins.len(),
        "plugins": plugins.iter().map(|p| entri_plugin(ctx, p))
            .collect::<Vec<_>>(),
    }))
}

fn plugins_ui_descriptors(ctx: &KonteksProtokol) -> HasilMetode {
    let mut descriptors: Vec<Value> = Vec::new();
    let mut tabs: Vec<Value> = Vec::new();
    for p in temukan_plugin(ctx) {
        if !plugin_aktif(ctx, &p.id) { continue; }
        for kunci in ["uiDescriptors", "controlUiDescriptors"] {
            if let Some(daftar) = p.manifest.get(kunci)
                .and_then(|v| v.as_array()) {
                for d in daftar {
                    let mut d = d.clone();
                    if d.get("pluginId").is_none() { d["pluginId"] = json!(p.id); }
                    descriptors.push(d);
                }
            }
        }
        if let Some(daftar) = p.manifest.pointer("/controlUi/tabs")
            .and_then(|v| v.as_array()) {
            for t in daftar {
                let mut t = t.clone();
                if t.get("pluginId").is_none() { t["pluginId"] = json!(p.id); }
                tabs.push(t);
            }
        }
    }
    Ok(json!({
        "ok": true, "descriptors": descriptors,
        "controlUiTabs": tabs, "controlUiWidgetKinds": [],
    }))
}

fn plugins_recipes(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let kind = wajib_str(params, "kind", "plugins.recipes")?;
    let mut recipes: Vec<Value> = Vec::new();
    for p in temukan_plugin(ctx) {
        if let Some(daftar) = p.manifest.get("recipes")
            .and_then(|v| v.as_array()) {
            for r in daftar.iter()
                .filter(|r| r.get("kind").and_then(|v| v.as_str())
                    == Some(&kind)) {
                recipes.push(json!({
                    "pluginId": p.id, "pluginName": p.nama, "kind": kind,
                    "version": r.get("version").cloned().unwrap_or(json!(1)),
                    "id": r.get("id").cloned().unwrap_or(Value::Null),
                    "spec": r.get("spec").cloned().unwrap_or_else(|| json!({})),
                }));
            }
        }
    }
    Ok(json!({"recipes": recipes}))
}

fn plugins_skills_read(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let plugin_id = str_param(params, "pluginId")
        .ok_or_else(|| galat("plugins.skills.read: pluginId wajib ada"))?;
    let p = cari_plugin(ctx, plugin_id)?;
    let skill = str_param(params, "skillName").unwrap_or_default();
    let rel = str_param(params, "path").map(String::from)
        .unwrap_or_else(|| format!("skills/{skill}/SKILL.md"));
    let rel = aman_rel(&rel)
        .ok_or_else(|| galat("plugins.skills.read: path tidak valid"))?;
    let jalur = p.dir.join(&rel);
    let isi = std::fs::read_to_string(&jalur).map_err(|_| galat(format!(
        "plugins.skills.read: berkas tidak ditemukan: {}", rel.display())))?;
    Ok(json!({
        "pluginId": p.id, "skillName": skill,
        "path": rel.display().to_string(), "content": isi,
    }))
}

fn plugins_credentials_inspect(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    // Hanya nama kunci + keberadaan, nilai rahasia tidak pernah keluar.
    let id = str_param(params, "pluginId")
        .or_else(|| str_param(params, "id"))
        .ok_or_else(|| galat("plugins.credentials.inspect: pluginId wajib ada"))?;
    let p = cari_plugin(ctx, id)?;
    let config = crate::methods::config_bersama(ctx);
    let entri = config.lain.get("plugins")
        .and_then(|v| v.pointer(&format!("/entries/{}", p.id)))
        .cloned().unwrap_or_else(|| json!({}));
    let mut kunci: Vec<Value> = Vec::new();
    if let Some(obj) = entri.as_object() {
        for (k, v) in obj {
            kunci.push(json!({
                "key": k, "present": !v.is_null(),
                "redacted": true,
            }));
        }
    }
    Ok(json!({"pluginId": p.id, "credentials": kunci}))
}

fn plugins_control_ui_list(ctx: &KonteksProtokol) -> HasilMetode {
    let mut modules: Vec<Value> = Vec::new();
    for p in temukan_plugin(ctx) {
        if let Some(ui) = p.manifest.get("controlUi") {
            if let Some(entry) = ui.get("entry").and_then(|v| v.as_str()) {
                modules.push(json!({
                    "pluginId": p.id,
                    "name": ui.get("name").cloned().unwrap_or(json!(p.nama)),
                    "revision": sha256_hex(
                        format!("{}:{entry}", p.id).as_bytes())[..16].to_string(),
                    "entryUrl": entry,
                    "styles": ui.get("styles").cloned()
                        .unwrap_or_else(|| json!([])),
                }));
            }
        }
    }
    let revision = sha256_hex(
        serde_json::to_string(&modules).unwrap_or_default().as_bytes());
    Ok(json!({
        "revision": revision, "plugins": modules, "diagnostics": [],
    }))
}

fn plugins_control_ui_report(params: &Value, ctx: &KonteksProtokol,
                             sesi: &SesiProtokol) -> HasilMetode {
    let reports = params.get("reports").and_then(|v| v.as_array())
        .ok_or_else(|| galat("plugins.controlUi.report: reports wajib ada"))?
        .clone();
    let conn_id = sesi.conn_id.clone();
    ctx.registry.ubah(|dok| {
        let semua = seksi_objek(dok, "pluginControlUiReports");
        semua.insert(conn_id.clone(), json!(reports));
    });
    Ok(json!({"ok": true, "count": reports.len()}))
}

fn plugins_control_ui_status(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let plugin_id = str_param(params, "pluginId").map(String::from);
    let clients: Vec<Value> = ctx.registry.baca(|dok| {
        dok.get("pluginControlUiReports").and_then(|v| v.as_object())
            .map(|obj| obj.iter().map(|(conn, reports)| {
                let activations: Vec<Value> = reports.as_array()
                    .map(|a| a.iter()
                        .filter(|r| plugin_id.as_deref().map(|id|
                            r.get("pluginId").and_then(|v| v.as_str())
                                == Some(id)).unwrap_or(true))
                        .cloned().collect()).unwrap_or_default();
                json!({"connId": conn, "activations": activations})
            }).collect()).unwrap_or_default()
    });
    Ok(json!({"clients": clients}))
}

fn salin_dir(dari: &Path, ke: &Path) -> Result<(), String> {
    std::fs::create_dir_all(ke).map_err(|e| e.to_string())?;
    for entri in std::fs::read_dir(dari).map_err(|e| e.to_string())?.flatten() {
        let tujuan = ke.join(entri.file_name());
        if entri.path().is_dir() {
            if entri.file_name() == "node_modules" { continue; }
            salin_dir(&entri.path(), &tujuan)?;
        } else {
            std::fs::copy(entri.path(), &tujuan).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn plugins_install(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    // Install lokal dari direktori yang sudah ada di mesin ini nyata;
    // install jaringan (ClawHub/npm) tidak dikarang.
    let sumber = str_param(params, "path")
        .or_else(|| str_param(params, "sourcePath"))
        .or_else(|| params.pointer("/source/path").and_then(|v| v.as_str()));
    let Some(sumber) = sumber else {
        return Err(tidak_tersedia(
            "plugins.install dari ClawHub/npm belum tersedia di gateway Rust; berikan params.path direktori plugin lokal untuk install lokal"));
    };
    let dari = PathBuf::from(sumber);
    let manifest = ["monclaw.plugin.json", "openclaw.plugin.json"]
        .iter().find_map(|n| baca_json(&dari.join(n)))
        .ok_or_else(|| galat(format!(
            "plugins.install: manifest plugin tidak ditemukan di {sumber}")))?;
    let id = manifest.get("id").and_then(|v| v.as_str())
        .or_else(|| manifest.get("name").and_then(|v| v.as_str()))
        .map(slug).ok_or_else(|| galat("plugins.install: manifest tanpa id/name"))?;
    let tujuan = ctx.state_dir.join("plugins").join(&id);
    if tujuan.exists() {
        return Err(galat(format!("plugins.install: plugin {id} sudah terpasang")));
    }
    salin_dir(&dari, &tujuan).map_err(galat)?;
    audit(ctx, "plugins.install", json!({"pluginId": id, "source": sumber}));
    let p = cari_plugin(ctx, &id)?;
    Ok(json!({"ok": true, "plugin": entri_plugin(ctx, &p)}))
}

fn plugins_uninstall(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let id = wajib_str(params, "pluginId", "plugins.uninstall")
        .or_else(|_| wajib_str(params, "id", "plugins.uninstall"))?;
    let p = cari_plugin(ctx, &id)?;
    if p.sumber != "state" {
        return Err(galat(format!(
            "plugins.uninstall: plugin {} berasal dari workspace, hapus manual dari {}",
            p.id, p.dir.display())));
    }
    // Penjaga: hanya di bawah <state>/plugins.
    let akar = ctx.state_dir.join("plugins");
    if !p.dir.starts_with(&akar) {
        return Err(galat("plugins.uninstall: jalur plugin di luar state"));
    }
    std::fs::remove_dir_all(&p.dir).map_err(|e| galat(e.to_string()))?;
    ctx.registry.ubah(|dok| {
        seksi_objek(dok, "pluginState").remove(&p.id);
    });
    audit(ctx, "plugins.uninstall", json!({"pluginId": p.id}));
    Ok(json!({"ok": true, "pluginId": p.id, "uninstalled": true}))
}

// ---------- users: profil persisten registry ----------

fn profil_baru(nama: Option<&str>) -> Value {
    let sekarang = sekarang_ms();
    json!({
        "id": id_unik("user"),
        "displayName": nama,
        "avatarMime": null,
        "mergedInto": null,
        "createdAt": sekarang,
        "updatedAt": sekarang,
        "emails": [],
        "githubIdentity": null,
        "hasAvatar": false,
        "prefs": {},
        "authLinks": [],
        "channelIdentities": [],
        "selectedModelAccount": null,
        "githubPublishing": null,
    })
}

/// Bentuk profil publik TS (tanpa bidang internal prefs/links).
fn profil_publik(p: &Value) -> Value {
    let mut out = json!({
        "id": p.get("id").cloned().unwrap_or(Value::Null),
        "displayName": p.get("displayName").cloned().unwrap_or(Value::Null),
        "avatarMime": p.get("avatarMime").cloned().unwrap_or(Value::Null),
        "mergedInto": p.get("mergedInto").cloned().unwrap_or(Value::Null),
        "createdAt": p.get("createdAt").cloned().unwrap_or(json!(0)),
        "updatedAt": p.get("updatedAt").cloned().unwrap_or(json!(0)),
        "emails": p.get("emails").cloned().unwrap_or_else(|| json!([])),
        "githubIdentity": p.get("githubIdentity").cloned()
            .unwrap_or(Value::Null),
        "hasAvatar": p.get("hasAvatar").cloned().unwrap_or(json!(false)),
    });
    if let Some(role) = p.get("role").filter(|v| !v.is_null()) {
        out["role"] = role.clone();
        out["effectiveRole"] = role.clone();
        out["roleSource"] = json!("assigned");
    }
    out
}

/// Profil pemilik (self): dibuat sekali, ditandai _owner di registry.
/// Gateway Rust satu operator; inilah identitas durable-nya.
fn profil_self(ctx: &KonteksProtokol) -> Value {
    ctx.registry.ubah(|dok| {
        if let Some(ada) = larik(dok, "users").iter()
            .find(|u| u.get("_owner").and_then(|v| v.as_bool()) == Some(true)
                && u.get("mergedInto").map(|v| v.is_null()).unwrap_or(true)) {
            return ada.clone();
        }
        let mut p = profil_baru(Some("Owner"));
        p["_owner"] = json!(true);
        p["role"] = json!("owner");
        seksi_larik(dok, "users").push(p.clone());
        p
    })
}

fn cari_profil(ctx: &KonteksProtokol, id: &str) -> Result<Value, crate::methods::Galat> {
    ctx.registry.baca(|dok| cari(dok, "users", "id", id).cloned())
        .ok_or_else(|| galat(format!("unknown profileId: {id}")))
}

fn ubah_profil(ctx: &KonteksProtokol, id: &str,
               ubah: impl FnOnce(&mut Value)) -> Result<Value, crate::methods::Galat> {
    let hasil = ctx.registry.ubah(|dok| {
        let p = seksi_larik(dok, "users").iter_mut()
            .find(|u| u.get("id").and_then(|v| v.as_str()) == Some(id))?;
        ubah(p);
        p["updatedAt"] = json!(sekarang_ms());
        Some(p.clone())
    });
    hasil.ok_or_else(|| galat(format!("unknown profileId: {id}")))
}

fn users_list(ctx: &KonteksProtokol) -> HasilMetode {
    // Pastikan pemilik selalu ada supaya UI tidak kosong.
    let _ = profil_self(ctx);
    let profiles: Vec<Value> = ctx.registry.baca(|dok|
        larik(dok, "users").iter().map(profil_publik).collect());
    Ok(json!({"profiles": profiles}))
}

fn users_create(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let nama = wajib_str(params, "displayName", "users.create")?;
    let p = profil_baru(Some(&nama));
    let id = p["id"].clone();
    ctx.registry.ubah(|dok| seksi_larik(dok, "users").push(p));
    audit(ctx, "users.create", json!({"profileId": id}));
    Ok(json!({"profileId": id}))
}

fn users_link_email(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let email = wajib_str(params, "email", "users.linkEmail")?;
    if !email.contains('@') {
        return Err(galat("users.linkEmail: email tidak valid"));
    }
    let target = wajib_str(params, "targetProfileId", "users.linkEmail")?;
    // Email unik antar profil: lepas dari profil lain dulu.
    ctx.registry.ubah(|dok| {
        for u in seksi_larik(dok, "users").iter_mut() {
            if let Some(emails) = u.get_mut("emails")
                .and_then(|v| v.as_array_mut()) {
                emails.retain(|e| e.as_str() != Some(&email));
            }
        }
    });
    let p = ubah_profil(ctx, &target, |p| {
        if let Some(emails) = p.get_mut("emails").and_then(|v| v.as_array_mut()) {
            emails.push(json!(email));
        }
    })?;
    Ok(json!({"profile": profil_publik(&p)}))
}

fn users_merge(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let sumber = wajib_str(params, "sourceProfileId", "users.merge")?;
    let target = wajib_str(params, "targetProfileId", "users.merge")?;
    if sumber == target {
        return Err(galat("users.merge: source dan target sama"));
    }
    let hasil = ctx.registry.ubah(|dok| {
        let src = larik(dok, "users").iter()
            .find(|u| u.get("id").and_then(|v| v.as_str()) == Some(&sumber))?
            .clone();
        if !larik(dok, "users").iter()
            .any(|u| u.get("id").and_then(|v| v.as_str()) == Some(&target)) {
            return None;
        }
        let mut dipindah: Vec<&str> = Vec::new();
        for u in seksi_larik(dok, "users").iter_mut() {
            match u.get("id").and_then(|v| v.as_str()) {
                Some(id) if id == target => {
                    for (bidang, jenis) in [("emails", "email"),
                                            ("authLinks", "provider"),
                                            ("channelIdentities", "channel")] {
                        if let (Some(dst), Some(src_arr)) = (
                            u.get_mut(bidang).and_then(|v| v.as_array_mut()),
                            src.get(bidang).and_then(|v| v.as_array())) {
                            if !src_arr.is_empty()
                                && !dipindah.contains(&jenis) {
                                dipindah.push(jenis);
                            }
                            for item in src_arr {
                                if !dst.contains(item) { dst.push(item.clone()); }
                            }
                        }
                    }
                    u["updatedAt"] = json!(sekarang_ms());
                }
                Some(id) if id == sumber => {
                    u["mergedInto"] = json!(target);
                    u["updatedAt"] = json!(sekarang_ms());
                }
                _ => {}
            }
        }
        let profil = larik(dok, "users").iter()
            .find(|u| u.get("id").and_then(|v| v.as_str()) == Some(&target))
            .cloned()?;
        Some((profil, dipindah))
    });
    let Some((profil, dipindah)) = hasil else {
        return Err(galat("users.merge: profil tidak ditemukan"));
    };
    audit(ctx, "users.merge", json!({"source": sumber, "target": target}));
    Ok(json!({"profile": profil_publik(&profil), "movedAliasKinds": dipindah}))
}

fn users_set_avatar(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let id = wajib_str(params, "profileId", "users.setAvatar")?;
    let mime = wajib_str(params, "mime", "users.setAvatar")?;
    if !matches!(mime.as_str(), "image/png" | "image/jpeg" | "image/webp") {
        return Err(galat(format!("users.setAvatar: mime tidak didukung: {mime}")));
    }
    let b64 = wajib_str(params, "avatarBase64", "users.setAvatar")?;
    if b64.len() > 700_000 {
        return Err(galat("users.setAvatar: avatar terlalu besar"));
    }
    let bytes = dekode_base64url(&b64)
        .ok_or_else(|| galat("users.setAvatar: avatarBase64 tidak valid"))?;
    let _ = cari_profil(ctx, &id)?;
    let dir = ctx.state_dir.join("avatars");
    std::fs::create_dir_all(&dir).map_err(|e| galat(e.to_string()))?;
    let ekstensi = match mime.as_str() {
        "image/png" => "png", "image/jpeg" => "jpg", _ => "webp",
    };
    std::fs::write(dir.join(format!("{id}.{ekstensi}")), &bytes)
        .map_err(|e| galat(e.to_string()))?;
    let revisi = sha256_hex(&bytes)[..16].to_string();
    let p = ubah_profil(ctx, &id, |p| {
        p["avatarMime"] = json!(mime);
        p["hasAvatar"] = json!(true);
        p["avatarRevision"] = json!(revisi.clone());
    })?;
    Ok(json!({"profile": profil_publik(&p), "avatarRevision": revisi}))
}

fn users_prefs_get(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let self_p = profil_self(ctx);
    let prefs = self_p.get("prefs").cloned().unwrap_or_else(|| json!({}));
    let entries = match params.get("keys").and_then(|v| v.as_array()) {
        Some(keys) => {
            let mut out = Map::new();
            for k in keys.iter().filter_map(|k| k.as_str()) {
                if let Some(v) = prefs.get(k) { out.insert(k.into(), v.clone()); }
            }
            Value::Object(out)
        }
        None => prefs,
    };
    Ok(json!({"status": "ok", "entries": entries}))
}

fn users_prefs_set(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let entries = params.get("entries").and_then(|v| v.as_object())
        .ok_or_else(|| galat("users.prefs.set: entries wajib ada"))?.clone();
    let self_p = profil_self(ctx);
    let id = self_p["id"].as_str().unwrap_or_default().to_string();
    if let Some(expected) = params.get("expectedEntries")
        .and_then(|v| v.as_object()) {
        let prefs = self_p.get("prefs").cloned().unwrap_or_else(|| json!({}));
        for (k, v) in expected {
            if prefs.get(k) != Some(v) {
                return Ok(json!({"status": "conflict"}));
            }
        }
    }
    ubah_profil(ctx, &id, |p| {
        if !p.get("prefs").map(|v| v.is_object()).unwrap_or(false) {
            p["prefs"] = json!({});
        }
        if let Some(prefs) = p.get_mut("prefs").and_then(|v| v.as_object_mut()) {
            for (k, v) in &entries {
                if v.is_null() { prefs.remove(k); }
                else { prefs.insert(k.clone(), v.clone()); }
            }
        }
    })?;
    ctx.registry.siarkan_operator(frame_event("users.prefs.changed", json!({
        "profileId": id,
        "keys": entries.keys().collect::<Vec<_>>(),
    }), None));
    Ok(json!({"status": "ok"}))
}

fn berkas_personal(ctx: &KonteksProtokol, profile_id: &str, agent_id: &str)
    -> PathBuf {
    ctx.state_dir.join("users").join(profile_id)
        .join(format!("personal-{}.md", slug(agent_id)))
}

fn users_personal_file(params: &Value, ctx: &KonteksProtokol,
                       tulis: bool) -> HasilMetode {
    let agent_id = wajib_str(params, "agentId", "users.personalFile")?;
    let self_p = profil_self(ctx);
    let profile_id = self_p["id"].as_str().unwrap_or_default().to_string();
    let jalur = berkas_personal(ctx, &profile_id, &agent_id);
    if tulis {
        let content = params.get("content").and_then(|v| v.as_str())
            .ok_or_else(|| galat("users.personalFile.set: content wajib ada"))?;
        if content.len() > 4000 {
            return Err(galat("users.personalFile.set: content maks 4000 karakter"));
        }
        if let Some(expected) = params.get("expectedHash") {
            let sekarang = std::fs::read(&jalur).ok()
                .map(|b| sha256_hex(&b));
            let cocok = match (expected.as_str(), &sekarang) {
                (Some(h), Some(s)) => h == s,
                (None, None) => expected.is_null(),
                _ => false,
            };
            if !cocok {
                return Err(galat(
                    "users.personalFile.set: expectedHash tidak cocok (berkas berubah)"));
            }
        }
        if let Some(induk) = jalur.parent() {
            std::fs::create_dir_all(induk).map_err(|e| galat(e.to_string()))?;
        }
        std::fs::write(&jalur, content).map_err(|e| galat(e.to_string()))?;
    }
    let isi = std::fs::read_to_string(&jalur).ok();
    Ok(json!({
        "agentId": agent_id, "profileId": profile_id,
        "content": isi.clone().unwrap_or_default(),
        "hash": isi.as_ref().map(|s| sha256_hex(s.as_bytes())),
        "missing": isi.is_none(),
    }))
}

fn users_background(params: &Value, ctx: &KonteksProtokol,
                    aksi: &str) -> HasilMetode {
    let self_p = profil_self(ctx);
    let id = self_p["id"].as_str().unwrap_or_default().to_string();
    let dir = ctx.state_dir.join("users").join(&id);
    let jalur = dir.join("background.bin");
    match aksi {
        "upload" => {
            let b64 = str_param(params, "dataBase64")
                .or_else(|| str_param(params, "backgroundBase64"))
                .ok_or_else(|| galat("users.background.upload: dataBase64 wajib ada"))?;
            let bytes = dekode_base64url(b64)
                .ok_or_else(|| galat("users.background.upload: base64 tidak valid"))?;
            if bytes.len() > 5 * 1024 * 1024 {
                return Err(galat("users.background.upload: berkas terlalu besar"));
            }
            std::fs::create_dir_all(&dir).map_err(|e| galat(e.to_string()))?;
            std::fs::write(&jalur, &bytes).map_err(|e| galat(e.to_string()))?;
            let revisi = sha256_hex(&bytes)[..16].to_string();
            ubah_profil(ctx, &id, |p| {
                p["backgroundRevision"] = json!(revisi.clone());
            })?;
            Ok(json!({"ok": true, "revision": revisi, "size": bytes.len()}))
        }
        "remove" => {
            let ada = std::fs::remove_file(&jalur).is_ok();
            ubah_profil(ctx, &id, |p| { p["backgroundRevision"] = Value::Null; })?;
            Ok(json!({"ok": true, "removed": ada}))
        }
        _ => {
            let bytes = std::fs::read(&jalur).ok();
            Ok(json!({
                "exists": bytes.is_some(),
                "revision": self_p.get("backgroundRevision").cloned()
                    .unwrap_or(Value::Null),
                "size": bytes.map(|b| b.len()).unwrap_or(0),
            }))
        }
    }
}

fn identitas_kanal(params: &Value) -> Result<Value, crate::methods::Galat> {
    let identity = params.get("identity").cloned().unwrap_or_else(|| json!({}));
    for kunci in ["channelId", "accountId", "senderId"] {
        if identity.get(kunci).and_then(|v| v.as_str())
            .map(|s| s.trim().is_empty()).unwrap_or(true) {
            return Err(galat(format!(
                "users.channelIdentity: identity.{kunci} wajib ada")));
        }
    }
    Ok(identity)
}

fn users_channel_identity(params: &Value, ctx: &KonteksProtokol,
                          aksi: &str) -> HasilMetode {
    match aksi {
        "list" => {
            let id = wajib_str(params, "profileId",
                               "users.listChannelIdentities")?;
            let p = cari_profil(ctx, &id)?;
            let links: Vec<Value> = p.get("channelIdentities")
                .and_then(|v| v.as_array()).map(|a| a.iter()
                    .map(|identity| json!({
                        "profileId": id, "identity": identity,
                    })).collect()).unwrap_or_default();
            Ok(json!({"links": links}))
        }
        "resolve" => {
            // users.channelIdentity: cari profil pemilik identitas kanal.
            let identity = identitas_kanal(&json!({"identity": params}))?;
            let pemilik = ctx.registry.baca(|dok| larik(dok, "users").iter()
                .find(|u| u.get("channelIdentities")
                    .and_then(|v| v.as_array())
                    .map(|a| a.contains(&identity)).unwrap_or(false))
                .cloned());
            Ok(json!({
                "identity": identity,
                "profile": pemilik.as_ref().map(profil_publik),
                "profileId": pemilik.as_ref()
                    .and_then(|p| p.get("id").cloned()).unwrap_or(Value::Null),
            }))
        }
        _ => {
            let id = wajib_str(params, "profileId", "users.linkChannelIdentity")?;
            let identity = identitas_kanal(params)?;
            if aksi == "link" {
                ubah_profil(ctx, &id, |p| {
                    if !p.get("channelIdentities")
                        .map(|v| v.is_array()).unwrap_or(false) {
                        p["channelIdentities"] = json!([]);
                    }
                    if let Some(a) = p.get_mut("channelIdentities")
                        .and_then(|v| v.as_array_mut()) {
                        if !a.contains(&identity) { a.push(identity.clone()); }
                    }
                })?;
                Ok(json!({"profileId": id, "identity": identity}))
            } else {
                let sebelum = cari_profil(ctx, &id)?.get("channelIdentities")
                    .and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
                let p = ubah_profil(ctx, &id, |p| {
                    if let Some(a) = p.get_mut("channelIdentities")
                        .and_then(|v| v.as_array_mut()) {
                        a.retain(|i| i != &identity);
                    }
                })?;
                let sesudah = p.get("channelIdentities")
                    .and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
                Ok(json!({"removed": sesudah != sebelum}))
            }
        }
    }
}

/// Akun model dari config provider (authProfileId = provider).
fn akun_model(ctx: &KonteksProtokol, profil: &Value) -> Vec<Value> {
    let config = crate::methods::config_bersama(ctx);
    let mut nama: Vec<String> = vec![
        crate::protocol::pisah_model(&config.agents.model).0];
    for cadangan in &config.agents.fallback_models {
        let p = crate::protocol::pisah_model(cadangan).0;
        if !nama.contains(&p) { nama.push(p); }
    }
    for p in config.models.providers.keys() {
        if !nama.contains(p) { nama.push(p.clone()); }
    }
    let terpilih = profil.get("selectedModelAccount")
        .and_then(|v| v.as_str());
    nama.iter().map(|p| json!({
        "authProfileId": p, "provider": p, "label": p,
        "authType": "api_key",
        "selected": terpilih == Some(p.as_str()),
    })).collect()
}

fn tautan_auth(profil: &Value) -> Value {
    profil.get("authLinks").cloned().unwrap_or_else(|| json!([]))
}

fn users_model_accounts(params: &Value, ctx: &KonteksProtokol,
                        aksi: &str) -> HasilMetode {
    let id = str_param(params, "profileId").map(String::from)
        .unwrap_or_else(|| profil_self(ctx)["id"].as_str()
            .unwrap_or_default().to_string());
    match aksi {
        "list" => {
            let p = cari_profil(ctx, &id)?;
            Ok(json!({
                "profileId": id,
                "accounts": akun_model(ctx, &p),
                "links": tautan_auth(&p),
            }))
        }
        "select" => {
            let auth_id = wajib_str(params, "authProfileId",
                                    "users.selectModelAccount")?;
            let p = ubah_profil(ctx, &id, |p| {
                p["selectedModelAccount"] = json!(auth_id.clone());
                if !p.get("authLinks").map(|v| v.is_array()).unwrap_or(false) {
                    p["authLinks"] = json!([]);
                }
                if let Some(a) = p.get_mut("authLinks")
                    .and_then(|v| v.as_array_mut()) {
                    a.retain(|l| l.get("provider").and_then(|v| v.as_str())
                        != Some(&auth_id));
                    a.push(json!({
                        "provider": auth_id, "authProfileId": auth_id,
                        "updatedAt": sekarang_ms(),
                    }));
                }
            })?;
            Ok(json!({"links": tautan_auth(&p)}))
        }
        "link" => {
            let auth_id = wajib_str(params, "authProfileId",
                                    "users.linkAuthProfile")?;
            let p = ubah_profil(ctx, &id, |p| {
                if !p.get("authLinks").map(|v| v.is_array()).unwrap_or(false) {
                    p["authLinks"] = json!([]);
                }
                if let Some(a) = p.get_mut("authLinks")
                    .and_then(|v| v.as_array_mut()) {
                    a.retain(|l| l.get("authProfileId")
                        .and_then(|v| v.as_str()) != Some(&auth_id));
                    a.push(json!({
                        "provider": auth_id, "authProfileId": auth_id,
                        "updatedAt": sekarang_ms(),
                    }));
                }
            })?;
            Ok(json!({"links": tautan_auth(&p)}))
        }
        "unlink" => {
            let provider = wajib_str(params, "provider",
                                     "users.unlinkAuthProfile")?;
            let p = ubah_profil(ctx, &id, |p| {
                if let Some(a) = p.get_mut("authLinks")
                    .and_then(|v| v.as_array_mut()) {
                    a.retain(|l| l.get("provider").and_then(|v| v.as_str())
                        != Some(&provider));
                }
                if p.get("selectedModelAccount").and_then(|v| v.as_str())
                    == Some(&provider) {
                    p["selectedModelAccount"] = Value::Null;
                }
            })?;
            Ok(json!({"links": tautan_auth(&p)}))
        }
        _ => { // listAuthLinks
            let p = cari_profil(ctx, &id)?;
            Ok(json!({"links": tautan_auth(&p)}))
        }
    }
}

fn users_auth_connect(params: &Value, ctx: &KonteksProtokol,
                      aksi: &str) -> HasilMetode {
    match aksi {
        "catalog" => {
            let profil = profil_self(ctx);
            let providers: Vec<Value> = akun_model(ctx, &profil).iter()
                .map(|a| json!({
                    "id": a["provider"], "label": a["provider"],
                    "methods": [{
                        "id": "api-key", "label": "API key (env)",
                        "hint": "Kunci dibaca dari variabel lingkungan provider; gateway tidak menyimpan kunci mentah",
                    }],
                })).collect();
            Ok(json!({"providers": providers}))
        }
        "start" => {
            let profile_id = wajib_str(params, "profileId",
                                       "users.authConnect.start")?;
            let provider = wajib_str(params, "provider",
                                     "users.authConnect.start")?;
            let method = wajib_str(params, "method",
                                   "users.authConnect.start")?;
            let _ = cari_profil(ctx, &profile_id)?;
            let connect_id = id_unik("authconnect");
            let expires = sekarang_ms() + 10 * 60 * 1000;
            ctx.registry.ubah(|dok| seksi_larik(dok, "authConnect").push(json!({
                "connectId": connect_id, "profileId": profile_id,
                "provider": provider, "method": method,
                "status": "pending", "expiresAtMs": expires,
            })));
            Ok(json!({"connectId": connect_id, "expiresAtMs": expires}))
        }
        "answer" => {
            // Jawaban api-key TIDAK disimpan; yang dicatat hanya bahwa
            // operator mengonfirmasi env provider sudah diisi. Bila env
            // belum ada, status failed jujur.
            let connect_id = wajib_str(params, "connectId",
                                       "users.authConnect.answer")?;
            let sesi = ctx.registry.baca(|dok|
                cari(dok, "authConnect", "connectId", &connect_id).cloned())
                .ok_or_else(|| galat(format!(
                    "unknown connectId: {connect_id}")))?;
            let provider = sesi.get("provider").and_then(|v| v.as_str())
                .unwrap_or_default().to_string();
            let profile_id = sesi.get("profileId").and_then(|v| v.as_str())
                .unwrap_or_default().to_string();
            let config = crate::methods::config_bersama(ctx);
            let pcfg = config.provider(&provider);
            let env_ada = pcfg.api_key_env.as_ref().map(|env|
                std::env::var(env).map(|v| !v.trim().is_empty())
                    .unwrap_or(false)).unwrap_or(true);
            if !env_ada {
                ctx.registry.ubah(|dok| {
                    if let Some(s) = seksi_larik(dok, "authConnect")
                        .iter_mut().find(|s| s.get("connectId")
                            .and_then(|v| v.as_str()) == Some(&connect_id)) {
                        s["status"] = json!("failed");
                    }
                });
                return Ok(json!({"status": "failed", "reason": "unavailable"}));
            }
            ctx.registry.ubah(|dok| {
                if let Some(s) = seksi_larik(dok, "authConnect").iter_mut()
                    .find(|s| s.get("connectId").and_then(|v| v.as_str())
                        == Some(&connect_id)) {
                    s["status"] = json!("connected");
                }
            });
            let p = ubah_profil(ctx, &profile_id, |p| {
                p["selectedModelAccount"] = json!(provider.clone());
                if !p.get("authLinks").map(|v| v.is_array()).unwrap_or(false) {
                    p["authLinks"] = json!([]);
                }
                if let Some(a) = p.get_mut("authLinks")
                    .and_then(|v| v.as_array_mut()) {
                    a.retain(|l| l.get("provider").and_then(|v| v.as_str())
                        != Some(&provider));
                    a.push(json!({
                        "provider": provider, "authProfileId": provider,
                        "updatedAt": sekarang_ms(),
                    }));
                }
            })?;
            Ok(json!({
                "authProfileId": provider, "links": tautan_auth(&p),
            }))
        }
        "cancel" => {
            let connect_id = wajib_str(params, "connectId",
                                       "users.authConnect.cancel")?;
            let ada = ctx.registry.ubah(|dok| {
                match seksi_larik(dok, "authConnect").iter_mut()
                    .find(|s| s.get("connectId").and_then(|v| v.as_str())
                        == Some(&connect_id)) {
                    Some(s) => { s["status"] = json!("cancelled"); true }
                    None => false,
                }
            });
            if !ada {
                return Err(galat(format!("unknown connectId: {connect_id}")));
            }
            Ok(json!({"status": "cancelled"}))
        }
        _ => { // status
            let connect_id = wajib_str(params, "connectId",
                                       "users.authConnect.status")?;
            let sesi = ctx.registry.baca(|dok|
                cari(dok, "authConnect", "connectId", &connect_id).cloned())
                .ok_or_else(|| galat(format!(
                    "unknown connectId: {connect_id}")))?;
            let status = sesi.get("status").and_then(|v| v.as_str())
                .unwrap_or("pending");
            let kedaluwarsa = sesi.get("expiresAtMs").and_then(|v| v.as_u64())
                .map(|e| e < sekarang_ms()).unwrap_or(false);
            Ok(match (status, kedaluwarsa) {
                ("pending", true) => json!({"status": "expired"}),
                ("pending", false) => json!({
                    "status": "pending",
                    "step": {
                        "id": "api-key", "type": "note",
                        "title": "API key lewat env",
                        "message": "Isi variabel lingkungan API key provider lalu jawab langkah ini; gateway tidak menyimpan kunci mentah.",
                    },
                }),
                ("connected", _) => {
                    let profile_id = sesi.get("profileId")
                        .and_then(|v| v.as_str()).unwrap_or_default();
                    let p = cari_profil(ctx, profile_id)?;
                    json!({
                        "status": "connected",
                        "authProfileId": sesi.get("provider").cloned()
                            .unwrap_or(Value::Null),
                        "links": tautan_auth(&p),
                    })
                }
                ("cancelled", _) => json!({"status": "cancelled"}),
                _ => json!({"status": "failed", "reason": "unavailable"}),
            })
        }
    }
}

fn users_github(params: &Value, ctx: &KonteksProtokol,
                aksi: &str) -> HasilMetode {
    let self_p = profil_self(ctx);
    let id = self_p["id"].as_str().unwrap_or_default().to_string();
    match aksi {
        "status" => Ok(json!({
            "connected": self_p.get("githubIdentity")
                .map(|v| !v.is_null()).unwrap_or(false),
            "identity": self_p.get("githubIdentity").cloned()
                .unwrap_or(Value::Null),
            "publishingPreference": self_p.get("githubPublishing").cloned()
                .unwrap_or(Value::Null),
        })),
        "publishingPreference" => {
            if let Some(boleh) = params.get("allowConversationalPublishing")
                .and_then(|v| v.as_bool()) {
                ubah_profil(ctx, &id, |p| {
                    p["githubPublishing"] = json!(boleh);
                })?;
            }
            let p = cari_profil(ctx, &id)?;
            Ok(json!({
                "allowConversationalPublishing": p.get("githubPublishing")
                    .cloned().unwrap_or(Value::Null),
            }))
        }
        "disconnect" => {
            ubah_profil(ctx, &id, |p| { p["githubIdentity"] = Value::Null; })?;
            Ok(json!({"disconnected": true}))
        }
        _ => Err(tidak_tersedia(
            "OAuth GitHub belum tersedia di gateway MonClaw Rust")),
    }
}

// ---------- board: snapshot per sessionKey di registry ----------

fn board_bawaan(session_key: &str) -> Value {
    json!({
        "sessionKey": session_key, "revision": 0,
        "tabs": [{"tabId": "main", "title": "Main", "position": 0,
                  "chatDock": "right"}],
        "widgets": [], "events": [],
    })
}

fn board_snapshot(board: &Value) -> Value {
    json!({
        "sessionKey": board.get("sessionKey").cloned().unwrap_or(Value::Null),
        "revision": board.get("revision").cloned().unwrap_or(json!(0)),
        "tabs": board.get("tabs").cloned().unwrap_or_else(|| json!([])),
        "widgets": board.get("widgets").cloned().unwrap_or_else(|| json!([])),
    })
}

/// Ambil board (buat bila belum ada) dan terapkan mutasi; revision naik
/// hanya bila `naik` true. Mengembalikan snapshot publik.
fn board_ubah(ctx: &KonteksProtokol, session_key: &str, naik: bool,
              ubah: impl FnOnce(&mut Value) -> Result<Value, crate::methods::Galat>)
    -> HasilMetode {
    let hasil = ctx.registry.ubah(|dok| {
        let boards = seksi_objek(dok, "boards");
        let board = boards.entry(session_key.to_string())
            .or_insert_with(|| board_bawaan(session_key));
        if !board.is_object() { *board = board_bawaan(session_key); }
        match ubah(board) {
            Ok(tambahan) => {
                if naik {
                    let rev = board.get("revision")
                        .and_then(|v| v.as_u64()).unwrap_or(0) + 1;
                    board["revision"] = json!(rev);
                }
                Ok((board_snapshot(board), tambahan,
                    board.get("revision").cloned().unwrap_or(json!(0))))
            }
            Err(e) => Err(e),
        }
    });
    let (mut snapshot, tambahan, revision) = hasil?;
    if let (Some(dst), Some(src)) =
        (snapshot.as_object_mut(), tambahan.as_object()) {
        for (k, v) in src { dst.insert(k.clone(), v.clone()); }
    }
    if naik {
        ctx.registry.siarkan_operator(frame_event("board.changed", json!({
            "sessionKey": session_key, "revision": revision,
        }), None));
    }
    Ok(snapshot)
}

fn board_get(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let session_key = wajib_str(params, "sessionKey", "board.get")?;
    board_ubah(ctx, &session_key, false, |_| Ok(json!({})))
}

fn board_update(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let session_key = wajib_str(params, "sessionKey", "board.update")?;
    let ops = params.get("ops").and_then(|v| v.as_array())
        .ok_or_else(|| galat("board.update: ops wajib ada"))?.clone();
    board_ubah(ctx, &session_key, true, |board| {
        for op in &ops {
            let kind = op.get("kind").and_then(|v| v.as_str()).unwrap_or("");
            let tab_id = op.get("tabId").and_then(|v| v.as_str())
                .unwrap_or_default();
            match kind {
                "tab_create" => {
                    let tabs = board.get_mut("tabs")
                        .and_then(|v| v.as_array_mut())
                        .ok_or_else(|| galat("board: tabs rusak"))?;
                    if tabs.iter().any(|t| t.get("tabId")
                        .and_then(|v| v.as_str()) == Some(tab_id)) {
                        return Err(galat(format!("board: tab {tab_id} sudah ada")));
                    }
                    let posisi = tabs.len();
                    tabs.push(json!({
                        "tabId": tab_id,
                        "title": op.get("title").cloned().unwrap_or(json!(tab_id)),
                        "position": posisi,
                        "chatDock": op.get("chatDock").cloned()
                            .unwrap_or(json!("right")),
                    }));
                }
                "tab_update" => {
                    let tabs = board.get_mut("tabs")
                        .and_then(|v| v.as_array_mut())
                        .ok_or_else(|| galat("board: tabs rusak"))?;
                    let tab = tabs.iter_mut().find(|t| t.get("tabId")
                        .and_then(|v| v.as_str()) == Some(tab_id))
                        .ok_or_else(|| galat(format!("board: tab {tab_id} tidak ada")))?;
                    for kunci in ["title", "chatDock", "position"] {
                        if let Some(v) = op.get(kunci) { tab[kunci] = v.clone(); }
                    }
                }
                "tab_delete" => {
                    if let Some(tabs) = board.get_mut("tabs")
                        .and_then(|v| v.as_array_mut()) {
                        tabs.retain(|t| t.get("tabId")
                            .and_then(|v| v.as_str()) != Some(tab_id));
                    }
                    if let Some(widgets) = board.get_mut("widgets")
                        .and_then(|v| v.as_array_mut()) {
                        widgets.retain(|w| w.get("tabId")
                            .and_then(|v| v.as_str()) != Some(tab_id));
                    }
                }
                "tabs_reorder" => {
                    let urutan: Vec<String> = op.get("tabIds")
                        .and_then(|v| v.as_array()).map(|a| a.iter()
                            .filter_map(|t| t.as_str().map(String::from))
                            .collect()).unwrap_or_default();
                    if let Some(tabs) = board.get_mut("tabs")
                        .and_then(|v| v.as_array_mut()) {
                        tabs.sort_by_key(|t| urutan.iter().position(|id|
                            Some(id.as_str()) == t.get("tabId")
                                .and_then(|v| v.as_str())).unwrap_or(usize::MAX));
                        for (i, tab) in tabs.iter_mut().enumerate() {
                            tab["position"] = json!(i);
                        }
                    }
                }
                "widget_move" | "widget_resize" | "widget_remove" => {
                    let nama = op.get("name").and_then(|v| v.as_str())
                        .unwrap_or_default();
                    let widgets = board.get_mut("widgets")
                        .and_then(|v| v.as_array_mut())
                        .ok_or_else(|| galat("board: widgets rusak"))?;
                    if kind == "widget_remove" {
                        widgets.retain(|w| w.get("name")
                            .and_then(|v| v.as_str()) != Some(nama));
                    } else {
                        let w = widgets.iter_mut().find(|w| w.get("name")
                            .and_then(|v| v.as_str()) == Some(nama))
                            .ok_or_else(|| galat(format!(
                                "board: widget {nama} tidak ada")))?;
                        for kunci in ["tabId", "position", "sizeW", "sizeH",
                                      "heightMode"] {
                            if let Some(v) = op.get(kunci) {
                                w[kunci] = v.clone();
                            }
                        }
                        let rev = w.get("revision")
                            .and_then(|v| v.as_u64()).unwrap_or(1) + 1;
                        w["revision"] = json!(rev);
                    }
                }
                lain => return Err(galat(format!(
                    "board.update: op tidak dikenal: {lain}"))),
            }
        }
        Ok(json!({}))
    })
}

fn board_widget_put(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let session_key = wajib_str(params, "sessionKey", "board.widget.put")?;
    let nama = wajib_str(params, "name", "board.widget.put")?;
    let content = params.get("content").cloned()
        .ok_or_else(|| galat("board.widget.put: content wajib ada"))?;
    let kind = content.get("kind").and_then(|v| v.as_str())
        .unwrap_or_default().to_string();
    if !matches!(kind.as_str(), "html" | "mcp-app" | "plugin" | "registered") {
        return Err(tidak_tersedia(format!(
            "board.widget.put: content kind {kind} belum didukung gateway Rust")));
    }
    if kind == "html" {
        let html = content.get("html").and_then(|v| v.as_str())
            .ok_or_else(|| galat("board.widget.put: content.html wajib ada"))?;
        if html.len() > 262_144 {
            return Err(galat("board.widget.put: html terlalu besar"));
        }
    }
    let declared = params.get("declared").cloned();
    let placement = params.get("placement").cloned().unwrap_or_else(|| json!({}));
    let title = params.get("title").cloned();
    let nama2 = nama.clone();
    board_ubah(ctx, &session_key, true, |board| {
        let tab_id = placement.get("tabId").and_then(|v| v.as_str())
            .map(String::from)
            .or_else(|| board.pointer("/tabs/0/tabId")
                .and_then(|v| v.as_str()).map(String::from))
            .unwrap_or_else(|| "main".into());
        let widgets = board.get_mut("widgets")
            .and_then(|v| v.as_array_mut())
            .ok_or_else(|| galat("board: widgets rusak"))?;
        let jumlah_widget = widgets.len() as u64;
        let ada = widgets.iter_mut()
            .find(|w| w.get("name").and_then(|v| v.as_str()) == Some(&nama2));
        let (revision, posisi) = match &ada {
            Some(w) => (w.get("revision").and_then(|v| v.as_u64())
                            .unwrap_or(1) + 1,
                        w.get("position").and_then(|v| v.as_u64())
                            .unwrap_or(0)),
            None => (1, jumlah_widget),
        };
        // Widget dengan declared tools/origins butuh grant operator;
        // tanpa declared langsung granted (tidak ada kemampuan ekstra).
        let grant_state = if declared.as_ref()
            .map(|d| d.get("tools").map(|t| t.as_array()
                    .map(|a| !a.is_empty()).unwrap_or(false)).unwrap_or(false)
                || d.get("netOrigins").map(|t| t.as_array()
                    .map(|a| !a.is_empty()).unwrap_or(false)).unwrap_or(false))
            .unwrap_or(false) {
            "pending"
        } else { "granted" };
        let mut widget = json!({
            "name": nama2, "tabId": tab_id,
            "contentKind": kind,
            "sizeW": 6, "sizeH": 4, "position": posisi,
            "grantState": grant_state, "revision": revision,
            "instanceId": id_unik("widget"),
            "content": content,
        });
        if let Some(t) = title { widget["title"] = t; }
        if let Some(d) = declared { widget["declared"] = d; }
        match ada {
            Some(w) => *w = widget,
            None => widgets.push(widget),
        }
        Ok(json!({"resolvedWidgetName": nama2}))
    })
}

fn board_widget_grant(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let session_key = wajib_str(params, "sessionKey", "board.widget.grant")?;
    let nama = wajib_str(params, "name", "board.widget.grant")?;
    let decision = wajib_str(params, "decision", "board.widget.grant")?;
    if !matches!(decision.as_str(), "granted" | "rejected") {
        return Err(galat(format!(
            "board.widget.grant: decision tidak dikenal: {decision}")));
    }
    board_ubah(ctx, &session_key, true, |board| {
        let w = board.get_mut("widgets").and_then(|v| v.as_array_mut())
            .and_then(|a| a.iter_mut().find(|w| w.get("name")
                .and_then(|v| v.as_str()) == Some(&nama)))
            .ok_or_else(|| galat(format!("board: widget {nama} tidak ada")))?;
        if let Some(rev) = params.get("revision").and_then(|v| v.as_u64()) {
            if w.get("revision").and_then(|v| v.as_u64()) != Some(rev) {
                return Err(galat(
                    "board.widget.grant: revision tidak cocok (widget berubah)"));
            }
        }
        w["grantState"] = json!(decision);
        Ok(json!({}))
    })
}

/// Tiket board: viewId/token acak terikat sessionKey+widget, kedaluwarsa.
fn board_tiket_buat(ctx: &KonteksProtokol, session_key: &str, widget: &str)
    -> (String, u64) {
    let tiket = token_acak();
    let expires = sekarang_ms() + 15 * 60 * 1000;
    ctx.registry.ubah(|dok| {
        seksi_objek(dok, "boardTickets").insert(
            sha256_hex(tiket.as_bytes()), json!({
                "sessionKey": session_key, "widget": widget,
                "expiresAtMs": expires,
            }));
    });
    (tiket, expires)
}

fn board_tiket_baca(ctx: &KonteksProtokol, tiket: &str)
    -> Result<Value, crate::methods::Galat> {
    let entri = ctx.registry.baca(|dok| dok
        .pointer(&format!("/boardTickets/{}", sha256_hex(tiket.as_bytes())))
        .cloned())
        .ok_or_else(|| galat("board: ticket tidak dikenal"))?;
    if entri.get("expiresAtMs").and_then(|v| v.as_u64())
        .map(|e| e < sekarang_ms()).unwrap_or(true) {
        return Err(galat("board: ticket kedaluwarsa"));
    }
    Ok(entri)
}

fn board_widget_app_view(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let session_key = wajib_str(params, "sessionKey", "board.widget.appView")?;
    let nama = wajib_str(params, "name", "board.widget.appView")?;
    // Widget harus ada + granted.
    let board = board_get(&json!({"sessionKey": session_key}), ctx)?;
    let widget = board.get("widgets").and_then(|v| v.as_array())
        .and_then(|a| a.iter().find(|w| w.get("name")
            .and_then(|v| v.as_str()) == Some(&nama)).cloned())
        .ok_or_else(|| galat(format!("board: widget {nama} tidak ada")))?;
    if widget.get("grantState").and_then(|v| v.as_str()) != Some("granted") {
        return Err(galat(format!(
            "board.widget.appView: widget {nama} belum granted")));
    }
    let (view_id, expires) = board_tiket_buat(ctx, &session_key, &nama);
    Ok(json!({"viewId": view_id, "expiresAtMs": expires}))
}

fn board_event(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let (session_key, widget) = if let Some(tiket) = str_param(params, "ticket") {
        let entri = board_tiket_baca(ctx, tiket)?;
        (entri.get("sessionKey").and_then(|v| v.as_str())
             .unwrap_or_default().to_string(),
         entri.get("widget").and_then(|v| v.as_str())
             .unwrap_or_default().to_string())
    } else {
        (wajib_str(params, "sessionKey", "board.event")?,
         wajib_str(params, "widget", "board.event")?)
    };
    let payload = params.get("payload").cloned().unwrap_or(Value::Null);
    let hasil = board_ubah(ctx, &session_key, false, |board| {
        if !board.get("events").map(|v| v.is_array()).unwrap_or(false) {
            board["events"] = json!([]);
        }
        let events = board.get_mut("events")
            .and_then(|v| v.as_array_mut()).expect("larik");
        events.push(json!({
            "widget": widget, "payload": payload, "ts": sekarang_ms(),
        }));
        if events.len() > 200 {
            let buang = events.len() - 200;
            events.drain(..buang);
        }
        Ok(json!({"ok": true, "appended": true}))
    })?;
    Ok(json!({
        "ok": true,
        "appended": hasil.get("appended").cloned().unwrap_or(json!(true)),
    }))
}

fn board_prompt_authorize(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let tiket = wajib_str(params, "ticket", "board.prompt.authorize")?;
    let entri = board_tiket_baca(ctx, &tiket)?;
    Ok(json!({
        "ok": true, "authorized": true,
        "sessionKey": entri.get("sessionKey").cloned().unwrap_or(Value::Null),
        "widget": entri.get("widget").cloned().unwrap_or(Value::Null),
    }))
}

fn board_data_read(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let tiket = wajib_str(params, "ticket", "board.data.read")?;
    let entri = board_tiket_baca(ctx, &tiket)?;
    let session_key = entri.get("sessionKey").and_then(|v| v.as_str())
        .unwrap_or_default();
    // Binding yang benar-benar ada: ringkasan sesi board ini.
    // Query GitHub Actions TS butuh kredensial GitHub — tidak dikarang.
    if params.get("queryName").is_some() {
        return Err(tidak_tersedia(
            "board.data.read query GitHub Actions belum tersedia di gateway Rust"));
    }
    let binding = str_param(params, "bindingId").unwrap_or("session:report");
    if binding != "session:report" {
        return Err(tidak_tersedia(format!(
            "board.data.read: binding {binding} belum tersedia")));
    }
    let id = kunci_ke_id_sesi(session_key);
    let sesi = Sesi::muat(&ctx.state_dir, &id);
    let pesan: Vec<Value> = sesi.messages.iter()
        .filter(|m| m.role != Peran::System).rev().take(20)
        .map(|m| json!({
            "role": format!("{:?}", m.role).to_ascii_lowercase(),
            "text": m.content.chars().take(500).collect::<String>(),
        })).collect();
    Ok(json!({
        "bindingId": binding, "sessionKey": session_key,
        "data": {"messages": pesan},
    }))
}

fn board_action(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let tiket = wajib_str(params, "ticket", "board.action")?;
    let _ = board_tiket_baca(ctx, &tiket)?;
    let action = wajib_str(params, "action", "board.action")?;
    if action == "cron.trigger" {
        let job_id = wajib_str(params, "jobId", "board.action")?;
        return cron_run(&json!({"id": job_id}), ctx);
    }
    Err(tidak_tersedia(format!(
        "board.action: action {action} belum tersedia di gateway Rust")))
}

// ---------- workboard: boards + cards persisten registry ----------

fn wb_board_bawaan() -> Value {
    json!({
        "id": "default", "title": "Workboard", "kind": "cards",
        "archived": false, "createdAtMs": sekarang_ms(),
        "updatedAtMs": sekarang_ms(),
    })
}

fn wb_boards(ctx: &KonteksProtokol) -> Vec<Value> {
    ctx.registry.ubah(|dok| {
        if larik(dok, "workBoards").is_empty() {
            seksi_larik(dok, "workBoards").push(wb_board_bawaan());
        }
        larik(dok, "workBoards").to_vec()
    })
}

fn wb_kartu_baru(params: &Value) -> Result<Value, crate::methods::Galat> {
    let title = str_param(params, "title")
        .ok_or_else(|| galat("workboard.cards.create: title wajib ada"))?;
    let sekarang = sekarang_ms();
    let mut kartu = json!({
        "id": id_unik("card"),
        "boardId": str_param(params, "boardId").unwrap_or("default"),
        "title": title,
        "status": str_param(params, "status").unwrap_or("todo"),
        "position": params.get("position").cloned().unwrap_or(json!(0)),
        "archived": false,
        "comments": [], "links": [], "dependencies": [],
        "createdAtMs": sekarang, "updatedAtMs": sekarang,
    });
    for kunci in ["description", "sessionKey", "agentId", "assignee",
                  "priority", "labels", "metadata", "cwd"] {
        if let Some(v) = params.get(kunci).filter(|v| !v.is_null()) {
            kartu[kunci] = v.clone();
        }
    }
    Ok(kartu)
}

fn wb_ubah_kartu(ctx: &KonteksProtokol, id: &str,
                 ubah: impl FnOnce(&mut Value) -> Result<(), crate::methods::Galat>)
    -> HasilMetode {
    let hasil = ctx.registry.ubah(|dok| {
        let kartu = seksi_larik(dok, "workCards").iter_mut()
            .find(|k| k.get("id").and_then(|v| v.as_str()) == Some(id))?;
        match ubah(kartu) {
            Ok(()) => {
                kartu["updatedAtMs"] = json!(sekarang_ms());
                Some(Ok(kartu.clone()))
            }
            Err(e) => Some(Err(e)),
        }
    });
    match hasil {
        Some(Ok(kartu)) => Ok(json!({"card": kartu})),
        Some(Err(e)) => Err(e),
        None => Err(galat(format!("workboard: card tidak ditemukan: {id}"))),
    }
}

fn wb_id(params: &Value, metode: &str) -> Result<String, crate::methods::Galat> {
    str_param(params, "id").or_else(|| str_param(params, "cardId"))
        .map(String::from)
        .ok_or_else(|| galat(format!("{metode}: id wajib ada")))
}

fn workboard(metode: &str, params: &Value, ctx: &KonteksProtokol)
    -> Option<HasilMetode> {
    Some(match metode {
        "workboard.boards.list" => Ok(json!({"boards": wb_boards(ctx)})),
        "workboard.boards.upsert" => {
            let id = str_param(params, "id").map(String::from)
                .unwrap_or_else(|| slug(str_param(params, "title")
                    .unwrap_or("board")));
            let board = ctx.registry.ubah(|dok| {
                let boards = seksi_larik(dok, "workBoards");
                match boards.iter_mut()
                    .find(|b| b.get("id").and_then(|v| v.as_str())
                        == Some(&id)) {
                    Some(b) => {
                        for kunci in ["title", "kind", "description"] {
                            if let Some(v) = params.get(kunci) {
                                b[kunci] = v.clone();
                            }
                        }
                        b["updatedAtMs"] = json!(sekarang_ms());
                        b.clone()
                    }
                    None => {
                        let mut b = wb_board_bawaan();
                        b["id"] = json!(id);
                        if let Some(t) = params.get("title") {
                            b["title"] = t.clone();
                        }
                        if let Some(k) = params.get("kind") {
                            b["kind"] = k.clone();
                        }
                        boards.push(b.clone());
                        b
                    }
                }
            });
            Ok(json!({"board": board}))
        }
        "workboard.boards.archive" => {
            let id = match wb_id(params, metode) { Ok(v) => v, Err(e) => return Some(Err(e)) };
            let archived = params.get("archived")
                .and_then(|v| v.as_bool()).unwrap_or(true);
            let hasil = ctx.registry.ubah(|dok| {
                let b = seksi_larik(dok, "workBoards").iter_mut()
                    .find(|b| b.get("id").and_then(|v| v.as_str())
                        == Some(&id))?;
                b["archived"] = json!(archived);
                b["updatedAtMs"] = json!(sekarang_ms());
                Some(b.clone())
            });
            match hasil {
                Some(board) => Ok(json!({"board": board})),
                None => Err(galat(format!("workboard: board tidak ditemukan: {id}"))),
            }
        }
        "workboard.boards.delete" => {
            let id = match wb_id(params, metode) { Ok(v) => v, Err(e) => return Some(Err(e)) };
            let ada = ctx.registry.ubah(|dok| {
                let sebelum = larik(dok, "workBoards").len();
                seksi_larik(dok, "workBoards").retain(|b|
                    b.get("id").and_then(|v| v.as_str()) != Some(&id));
                seksi_larik(dok, "workCards").retain(|k|
                    k.get("boardId").and_then(|v| v.as_str()) != Some(&id));
                larik(dok, "workBoards").len() != sebelum
            });
            if ada { Ok(json!({"ok": true, "deleted": true, "id": id})) }
            else { Err(galat(format!("workboard: board tidak ditemukan: {id}"))) }
        }
        "workboard.cards.list" => {
            let board_id = str_param(params, "boardId").map(String::from);
            let session_key = str_param(params, "sessionKey").map(String::from);
            let cards: Vec<Value> = ctx.registry.baca(|dok|
                larik(dok, "workCards").iter()
                    .filter(|k| board_id.as_deref().map(|b|
                        k.get("boardId").and_then(|v| v.as_str()) == Some(b))
                        .unwrap_or(true))
                    .filter(|k| session_key.as_deref().map(|s|
                        k.get("sessionKey").and_then(|v| v.as_str()) == Some(s))
                        .unwrap_or(true))
                    .cloned().collect());
            Ok(json!({
                "cards": cards, "boards": wb_boards(ctx),
                "revision": {"epoch": 1, "revision": cards.len()},
            }))
        }
        "workboard.cards.create" | "workboard.cards.captureSession" => {
            let mut masukan = params.clone();
            if metode.ends_with("captureSession") {
                let session_key = match wajib_str(params, "sessionKey", metode) {
                    Ok(v) => v, Err(e) => return Some(Err(e)),
                };
                if masukan.get("title").is_none() {
                    masukan["title"] = json!(format!("Sesi {session_key}"));
                }
            }
            match wb_kartu_baru(&masukan) {
                Ok(kartu) => {
                    ctx.registry.ubah(|dok|
                        seksi_larik(dok, "workCards").push(kartu.clone()));
                    Ok(json!({"card": kartu}))
                }
                Err(e) => Err(e),
            }
        }
        "workboard.cards.update" => {
            let id = match wb_id(params, metode) { Ok(v) => v, Err(e) => return Some(Err(e)) };
            let patch = params.get("patch").cloned()
                .unwrap_or_else(|| params.clone());
            wb_ubah_kartu(ctx, &id, |kartu| {
                for kunci in ["title", "description", "status", "position",
                              "assignee", "priority", "labels", "metadata",
                              "sessionKey", "agentId", "boardId"] {
                    if let Some(v) = patch.get(kunci) {
                        kartu[kunci] = v.clone();
                    }
                }
                Ok(())
            })
        }
        "workboard.cards.move" => {
            let id = match wb_id(params, metode) { Ok(v) => v, Err(e) => return Some(Err(e)) };
            let status = str_param(params, "status").map(String::from);
            let posisi = params.get("position").cloned();
            wb_ubah_kartu(ctx, &id, |kartu| {
                if let Some(s) = &status { kartu["status"] = json!(s); }
                if let Some(p) = &posisi { kartu["position"] = p.clone(); }
                Ok(())
            })
        }
        "workboard.cards.delete" => {
            let id = match wb_id(params, metode) { Ok(v) => v, Err(e) => return Some(Err(e)) };
            let ada = ctx.registry.ubah(|dok| {
                let sebelum = larik(dok, "workCards").len();
                seksi_larik(dok, "workCards").retain(|k|
                    k.get("id").and_then(|v| v.as_str()) != Some(&id));
                larik(dok, "workCards").len() != sebelum
            });
            if ada { Ok(json!({"ok": true, "deleted": true, "id": id})) }
            else { Err(galat(format!("workboard: card tidak ditemukan: {id}"))) }
        }
        "workboard.cards.comment" => {
            let id = match wb_id(params, metode) { Ok(v) => v, Err(e) => return Some(Err(e)) };
            let teks = match str_param(params, "text")
                .or_else(|| str_param(params, "body"))
                .ok_or_else(|| galat("workboard.cards.comment: text wajib ada")) {
                Ok(v) => v.to_string(), Err(e) => return Some(Err(e)),
            };
            wb_ubah_kartu(ctx, &id, |kartu| {
                if !kartu.get("comments").map(|v| v.is_array()).unwrap_or(false) {
                    kartu["comments"] = json!([]);
                }
                kartu.get_mut("comments").and_then(|v| v.as_array_mut())
                    .expect("larik").push(json!({
                        "id": id_unik("comment"), "text": teks,
                        "createdAtMs": sekarang_ms(),
                    }));
                Ok(())
            })
        }
        "workboard.cards.link" => {
            let id = match wb_id(params, metode) { Ok(v) => v, Err(e) => return Some(Err(e)) };
            let url = match wajib_str(params, "url", metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)),
            };
            wb_ubah_kartu(ctx, &id, |kartu| {
                if !kartu.get("links").map(|v| v.is_array()).unwrap_or(false) {
                    kartu["links"] = json!([]);
                }
                kartu.get_mut("links").and_then(|v| v.as_array_mut())
                    .expect("larik").push(json!({
                        "url": url,
                        "title": params.get("title").cloned()
                            .unwrap_or(Value::Null),
                    }));
                Ok(())
            })
        }
        "workboard.cards.linkDependency" => {
            let parent = match wajib_str(params, "parentId", metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)),
            };
            let child = match wajib_str(params, "childId", metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)),
            };
            wb_ubah_kartu(ctx, &child, |kartu| {
                if !kartu.get("dependencies")
                    .map(|v| v.is_array()).unwrap_or(false) {
                    kartu["dependencies"] = json!([]);
                }
                let deps = kartu.get_mut("dependencies")
                    .and_then(|v| v.as_array_mut()).expect("larik");
                if !deps.iter().any(|d| d.as_str() == Some(&parent)) {
                    deps.push(json!(parent));
                }
                Ok(())
            })
        }
        "workboard.cards.claim" => {
            let id = match wb_id(params, metode) { Ok(v) => v, Err(e) => return Some(Err(e)) };
            let pemilik = str_param(params, "ownerId")
                .or_else(|| str_param(params, "assignee"))
                .unwrap_or("operator").to_string();
            let token = token_acak();
            let hasil = wb_ubah_kartu(ctx, &id, |kartu| {
                if let Some(ada) = kartu.get("claim")
                    .filter(|c| !c.is_null()) {
                    let kedaluwarsa = ada.get("expiresAtMs")
                        .and_then(|v| v.as_u64())
                        .map(|e| e < sekarang_ms()).unwrap_or(false);
                    if !kedaluwarsa {
                        return Err(galat(
                            "workboard.cards.claim: kartu sudah diklaim"));
                    }
                }
                kartu["claim"] = json!({
                    "ownerId": pemilik,
                    "tokenHash": sha256_hex(token.as_bytes()),
                    "claimedAtMs": sekarang_ms(),
                    "expiresAtMs": sekarang_ms() + 30 * 60 * 1000,
                });
                kartu["status"] = json!("in_progress");
                Ok(())
            });
            match hasil {
                Ok(mut v) => {
                    // Token mentah hanya sekali keluar; hash yang disimpan.
                    if let Some(kartu) = v.get_mut("card") {
                        if let Some(claim) = kartu.get_mut("claim")
                            .and_then(|c| c.as_object_mut()) {
                            claim.remove("tokenHash");
                        }
                    }
                    v["claimToken"] = json!(token);
                    Ok(v)
                }
                Err(e) => Err(e),
            }
        }
        "workboard.cards.heartbeat" | "workboard.cards.release" => {
            let id = match wb_id(params, metode) { Ok(v) => v, Err(e) => return Some(Err(e)) };
            let lepas = metode.ends_with("release");
            wb_ubah_kartu(ctx, &id, |kartu| {
                if lepas {
                    kartu["claim"] = Value::Null;
                } else if let Some(claim) = kartu.get_mut("claim")
                    .filter(|c| c.is_object()) {
                    claim["expiresAtMs"] =
                        json!(sekarang_ms() + 30 * 60 * 1000);
                    claim["heartbeatAtMs"] = json!(sekarang_ms());
                } else {
                    return Err(galat(
                        "workboard.cards.heartbeat: kartu belum diklaim"));
                }
                Ok(())
            })
        }
        "workboard.cards.complete" | "workboard.cards.block"
        | "workboard.cards.unblock" | "workboard.cards.promote"
        | "workboard.cards.archive" => {
            let id = match wb_id(params, metode) { Ok(v) => v, Err(e) => return Some(Err(e)) };
            let status = match metode {
                "workboard.cards.complete" => Some("done"),
                "workboard.cards.block" => Some("blocked"),
                "workboard.cards.unblock" => Some("todo"),
                "workboard.cards.promote" => Some("ready"),
                _ => None,
            };
            let archived = params.get("archived")
                .and_then(|v| v.as_bool()).unwrap_or(true);
            wb_ubah_kartu(ctx, &id, |kartu| {
                if let Some(s) = status { kartu["status"] = json!(s); }
                if metode.ends_with("archive") {
                    kartu["archived"] = json!(archived);
                }
                if metode.ends_with("complete") {
                    kartu["claim"] = Value::Null;
                    kartu["completedAtMs"] = json!(sekarang_ms());
                }
                Ok(())
            })
        }
        "workboard.cards.bulk" => {
            let ids: Vec<String> = params.get("ids")
                .and_then(|v| v.as_array()).map(|a| a.iter()
                    .filter_map(|i| i.as_str().map(String::from)).collect())
                .unwrap_or_default();
            let patch = params.get("patch").cloned().unwrap_or_else(|| json!({}));
            let cards: Vec<Value> = ctx.registry.ubah(|dok| {
                let mut hasil = Vec::new();
                for kartu in seksi_larik(dok, "workCards").iter_mut() {
                    if ids.iter().any(|id| kartu.get("id")
                        .and_then(|v| v.as_str()) == Some(id)) {
                        for kunci in ["status", "assignee", "priority",
                                      "labels", "boardId"] {
                            if let Some(v) = patch.get(kunci) {
                                kartu[kunci] = v.clone();
                            }
                        }
                        kartu["updatedAtMs"] = json!(sekarang_ms());
                        hasil.push(kartu.clone());
                    }
                }
                hasil
            });
            Ok(json!({"cards": cards}))
        }
        "workboard.cards.stats" => {
            let board_id = str_param(params, "boardId").map(String::from);
            let mut per_status = Map::new();
            let mut total = 0u64;
            ctx.registry.baca(|dok| {
                for k in larik(dok, "workCards").iter()
                    .filter(|k| board_id.as_deref().map(|b|
                        k.get("boardId").and_then(|v| v.as_str()) == Some(b))
                        .unwrap_or(true)) {
                    total += 1;
                    let s = k.get("status").and_then(|v| v.as_str())
                        .unwrap_or("todo");
                    let n = per_status.get(s).and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    per_status.insert(s.to_string(), json!(n + 1));
                }
            });
            Ok(json!({"total": total, "byStatus": per_status}))
        }
        "workboard.cards.export" => Ok(json!({
            "boards": wb_boards(ctx),
            "cards": ctx.registry.baca(|dok| larik(dok, "workCards").to_vec()),
            "exportedAtMs": sekarang_ms(),
        })),
        "workboard.cards.diagnostics" => {
            let cards = ctx.registry.baca(|dok|
                larik(dok, "workCards").len());
            Ok(json!({
                "ok": true, "cards": cards,
                "boards": wb_boards(ctx).len(),
                "store": "gateway-registry",
            }))
        }
        _ => return None,
    })
}

// ---------- wizard: alur setup nyata di atas config ----------

fn wizard_langkah(flow: &str) -> Vec<Value> {
    if flow == "channels" {
        let options: Vec<Value> = ["telegram", "discord", "whatsapp",
            "slack", "signal", "matrix", "irc", "webhook"]
            .iter().map(|c| json!({"value": c, "label": c})).collect();
        vec![
            json!({"id": "channel", "type": "select",
                   "title": "Kanal",
                   "message": "Pilih kanal yang mau diaktifkan. Kanal berjalan sebagai daemon terpisah; wizard mencatat pilihan enabled di gateway.",
                   "options": options}),
            json!({"id": "confirm", "type": "confirm",
                   "title": "Aktifkan kanal ini?"}),
        ]
    } else {
        vec![
            json!({"id": "model", "type": "text",
                   "title": "Model",
                   "message": "Model provider/model, mis. anthropic/claude-sonnet-4-5 atau mock/mock untuk uji.",
                   "placeholder": "anthropic/claude-sonnet-4-5"}),
            json!({"id": "workspace", "type": "text",
                   "title": "Workspace",
                   "message": "Direktori workspace agen (kosongkan untuk bawaan)."}),
            json!({"id": "exec", "type": "confirm",
                   "title": "Izinkan tool exec di workspace?"}),
        ]
    }
}

fn wizard_simpan(ctx: &KonteksProtokol, sesi: Value) {
    let id = sesi.get("sessionId").and_then(|v| v.as_str())
        .unwrap_or_default().to_string();
    ctx.registry.ubah(|dok| {
        let daftar = seksi_larik(dok, "wizardSessions");
        match daftar.iter_mut()
            .find(|s| s.get("sessionId").and_then(|v| v.as_str())
                == Some(&id)) {
            Some(ada) => *ada = sesi,
            None => daftar.push(sesi),
        }
    });
}

fn wizard_ambil(ctx: &KonteksProtokol, id: &str)
    -> Result<Value, crate::methods::Galat> {
    ctx.registry.baca(|dok| cari(dok, "wizardSessions", "sessionId", id)
        .cloned())
        .ok_or_else(|| galat("wizard not running"))
}

fn wizard_hasil(sesi: &Value) -> Value {
    let flow = sesi.get("flow").and_then(|v| v.as_str()).unwrap_or("setup");
    let langkah = wizard_langkah(flow);
    let indeks = sesi.get("stepIndex").and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;
    let status = sesi.get("status").and_then(|v| v.as_str())
        .unwrap_or("running");
    if status != "running" || indeks >= langkah.len() {
        return json!({
            "done": true, "status": status,
            "channels": sesi.get("channels").cloned()
                .unwrap_or_else(|| json!([])),
        });
    }
    json!({"done": false, "status": "running", "step": langkah[indeks]})
}

fn wizard_start(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let flow = str_param(params, "flow").unwrap_or("setup");
    if !matches!(flow, "setup" | "channels") {
        return Err(galat(format!("wizard.start: flow tidak dikenal: {flow}")));
    }
    if params.get("mode").and_then(|v| v.as_str()) == Some("remote") {
        return Err(tidak_tersedia(
            "wizard.start mode remote belum tersedia di gateway Rust"));
    }
    let session_id = id_unik("wizard");
    let mut jawaban = Map::new();
    if let Some(ws) = str_param(params, "workspace") {
        jawaban.insert("workspace".into(), json!(ws));
    }
    if let Some(channel) = str_param(params, "channel") {
        jawaban.insert("channel".into(), json!(channel));
    }
    let sesi = json!({
        "sessionId": session_id, "flow": flow, "status": "running",
        "stepIndex": 0, "answers": jawaban,
        "createdAtMs": sekarang_ms(),
    });
    wizard_simpan(ctx, sesi.clone());
    let mut hasil = wizard_hasil(&sesi);
    hasil["sessionId"] = json!(session_id);
    Ok(hasil)
}

fn wizard_terapkan(sesi: &Value, ctx: &KonteksProtokol)
    -> Result<Vec<String>, crate::methods::Galat> {
    let flow = sesi.get("flow").and_then(|v| v.as_str()).unwrap_or("setup");
    let jawaban = sesi.get("answers").cloned().unwrap_or_else(|| json!({}));
    if flow == "channels" {
        let channel = jawaban.get("channel").and_then(|v| v.as_str())
            .unwrap_or_default().to_string();
        let setuju = jawaban.get("confirm").and_then(|v| v.as_bool())
            .unwrap_or(false);
        if channel.is_empty() || !setuju {
            return Ok(vec![]);
        }
        ctx.registry.ubah(|dok| {
            let channels = seksi_objek(dok, "channels");
            let entri = channels.entry(channel.clone())
                .or_insert_with(|| json!({}));
            entri["enabled"] = json!(true);
            entri["lastStartAt"] = json!(sekarang_ms());
        });
        audit(ctx, "wizard.channels", json!({"channel": channel}));
        return Ok(vec![channel]);
    }
    // flow setup: tulis config bersama + berkas config.
    let mut config = crate::methods::config_bersama(ctx);
    if let Some(model) = jawaban.get("model").and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty()) {
        config.agents.model = model.trim().to_string();
    }
    if let Some(ws) = jawaban.get("workspace").and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty()) {
        config.agents.workspace = Some(ws.trim().to_string());
        let _ = std::fs::create_dir_all(ws.trim());
    }
    if let Some(exec) = jawaban.get("exec").and_then(|v| v.as_bool()) {
        config.tools.exec_enabled = exec;
    }
    config.simpan_ke(&ctx.config_path).map_err(galat)?;
    *ctx.registry.config.lock().unwrap_or_else(|e| e.into_inner()) = config;
    audit(ctx, "wizard.setup", json!({
        "model": jawaban.get("model").cloned().unwrap_or(Value::Null),
    }));
    Ok(vec![])
}

fn wizard_next(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let session_id = wajib_str(params, "sessionId", "wizard.next")?;
    let mut sesi = wizard_ambil(ctx, &session_id)?;
    if sesi.get("status").and_then(|v| v.as_str()) != Some("running") {
        return Ok(wizard_hasil(&sesi));
    }
    let flow = sesi.get("flow").and_then(|v| v.as_str())
        .unwrap_or("setup").to_string();
    let langkah = wizard_langkah(&flow);
    let indeks = sesi.get("stepIndex").and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;
    if let Some(answer) = params.get("answer") {
        let step_id = answer.get("stepId").and_then(|v| v.as_str())
            .unwrap_or_default();
        let diharapkan = langkah.get(indeks)
            .and_then(|l| l.get("id")).and_then(|v| v.as_str())
            .unwrap_or_default();
        if step_id != diharapkan {
            return Err(galat(format!(
                "wizard.next: stepId {step_id} tidak cocok dengan langkah {diharapkan}")));
        }
        if sesi.get("answers").map(|v| !v.is_object()).unwrap_or(true) {
            sesi["answers"] = json!({});
        }
        if let Some(jawaban) = sesi.get_mut("answers")
            .and_then(|v| v.as_object_mut()) {
            jawaban.insert(step_id.to_string(),
                answer.get("value").cloned().unwrap_or(Value::Null));
        }
        sesi["stepIndex"] = json!(indeks + 1);
    }
    let indeks_baru = sesi.get("stepIndex").and_then(|v| v.as_u64())
        .unwrap_or(0) as usize;
    if indeks_baru >= langkah.len() {
        match wizard_terapkan(&sesi, ctx) {
            Ok(channels) => {
                sesi["status"] = json!("done");
                sesi["channels"] = json!(channels);
            }
            Err(e) => {
                sesi["status"] = json!("error");
                sesi["error"] = json!(e.pesan);
            }
        }
    }
    wizard_simpan(ctx, sesi.clone());
    let mut hasil = wizard_hasil(&sesi);
    if let Some(error) = sesi.get("error") {
        hasil["error"] = error.clone();
    }
    Ok(hasil)
}

fn wizard_cancel(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let session_id = wajib_str(params, "sessionId", "wizard.cancel")?;
    let mut sesi = wizard_ambil(ctx, &session_id)?;
    if sesi.get("status").and_then(|v| v.as_str()) == Some("running") {
        sesi["status"] = json!("cancelled");
        wizard_simpan(ctx, sesi.clone());
    }
    Ok(json!({
        "status": sesi.get("status").cloned().unwrap_or(json!("cancelled")),
    }))
}

fn wizard_status(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let session_id = wajib_str(params, "sessionId", "wizard.status")?;
    let sesi = wizard_ambil(ctx, &session_id)?;
    let mut hasil = json!({
        "status": sesi.get("status").cloned().unwrap_or(json!("running")),
    });
    if let Some(error) = sesi.get("error") {
        hasil["error"] = error.clone();
    }
    Ok(hasil)
}

// ---------- MCP: klien stdio JSON-RPC dari config mcp_servers ----------

fn mcp_panggil(ctx: &KonteksProtokol, server: &str, metode: &str,
               params_mcp: Value) -> HasilMetode {
    let config = crate::methods::config_bersama(ctx);
    let srv = config.mcp_servers.get(server).ok_or_else(|| galat(format!(
        "mcp: server tidak dikenal: {server} (isi config mcp_servers)")))?;
    if srv.command.is_empty() {
        return Err(galat(format!("mcp: command server {server} kosong")));
    }
    let perintah = srv.command.clone();
    let metode = metode.to_string();
    // Thread + timeout supaya server MCP macet tidak menggantung gateway.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let hasil = (|| -> Result<Value, String> {
            let mut anak = std::process::Command::new(&perintah[0])
                .args(&perintah[1..])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn().map_err(|e| format!("mcp spawn gagal: {e}"))?;
            let mut stdin = anak.stdin.take().expect("stdin");
            let stdout = anak.stdout.take().expect("stdout");
            let mut pembaca = BufReader::new(stdout);
            let kirim = |stdin: &mut std::process::ChildStdin,
                         nilai: &Value| -> Result<(), String> {
                writeln!(stdin, "{nilai}").map_err(|e| e.to_string())?;
                stdin.flush().map_err(|e| e.to_string())
            };
            let baca_id = |pembaca: &mut BufReader<std::process::ChildStdout>,
                           id: u64| -> Result<Value, String> {
                let mut baris = String::new();
                loop {
                    baris.clear();
                    let n = pembaca.read_line(&mut baris)
                        .map_err(|e| e.to_string())?;
                    if n == 0 {
                        return Err("mcp: server menutup stdout".into());
                    }
                    if let Ok(v) = serde_json::from_str::<Value>(&baris) {
                        if v.get("id").and_then(|x| x.as_u64()) == Some(id) {
                            if let Some(error) = v.get("error") {
                                return Err(format!("mcp error: {error}"));
                            }
                            return Ok(v.get("result").cloned()
                                .unwrap_or(Value::Null));
                        }
                    }
                }
            };
            kirim(&mut stdin, &json!({
                "jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "clientInfo": {"name": "monclaw-gateway",
                                   "version": env!("CARGO_PKG_VERSION")},
                },
            }))?;
            let _ = baca_id(&mut pembaca, 1)?;
            kirim(&mut stdin, &json!({
                "jsonrpc": "2.0", "method": "notifications/initialized",
            }))?;
            kirim(&mut stdin, &json!({
                "jsonrpc": "2.0", "id": 2, "method": metode,
                "params": params_mcp,
            }))?;
            let hasil = baca_id(&mut pembaca, 2);
            let _ = anak.kill();
            hasil
        })();
        let _ = tx.send(hasil);
    });
    match rx.recv_timeout(Duration::from_secs(15)) {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(tidak_tersedia(e)),
        Err(_) => Err(tidak_tersedia(format!(
            "mcp: server {server} tidak menjawab dalam 15 detik"))),
    }
}

fn mcp_server_param(params: &Value, ctx: &KonteksProtokol)
    -> Result<String, crate::methods::Galat> {
    if let Some(s) = str_param(params, "serverName")
        .or_else(|| str_param(params, "server")) {
        return Ok(s.to_string());
    }
    let config = crate::methods::config_bersama(ctx);
    let mut nama: Vec<&String> = config.mcp_servers.keys().collect();
    nama.sort();
    match nama.len() {
        1 => Ok(nama[0].clone()),
        0 => Err(galat(
            "mcp: tidak ada server MCP terkonfigurasi (config mcp_servers kosong)")),
        _ => Err(galat("mcp: serverName wajib ada (beberapa server terkonfigurasi)")),
    }
}

fn mcp_catat_event(ctx: &KonteksProtokol, server: &str, jenis: &str,
                   detail: Value) {
    ctx.registry.ubah(|dok| {
        let events = seksi_larik(dok, "mcpEvents");
        events.push(json!({
            "id": id_unik("mcpevent"), "serverName": server,
            "type": jenis, "detail": detail, "ts": sekarang_ms(),
        }));
        if events.len() > 200 {
            let buang = events.len() - 200;
            events.drain(..buang);
        }
    });
}

fn mcp_app(metode: &str, params: &Value, ctx: &KonteksProtokol)
    -> Option<HasilMetode> {
    Some(match metode {
        "mcp.authStatus" => {
            let config = crate::methods::config_bersama(ctx);
            let servers: Vec<Value> = config.mcp_servers.iter()
                .map(|(nama, srv)| json!({
                    "serverName": nama,
                    "configured": !srv.command.is_empty(),
                    "auth": "none",
                    "status": if srv.command.is_empty() {
                        "unconfigured"
                    } else { "configured" },
                })).collect();
            Ok(json!({"servers": servers}))
        }
        "mcp.events.list" => {
            let server = str_param(params, "serverName").map(String::from);
            let events: Vec<Value> = ctx.registry.baca(|dok|
                larik(dok, "mcpEvents").iter().rev()
                    .filter(|e| server.as_deref().map(|s|
                        e.get("serverName").and_then(|v| v.as_str())
                            == Some(s)).unwrap_or(true))
                    .take(batas(params, 50, 200)).cloned().collect());
            Ok(json!({"events": events}))
        }
        "mcp.app.listTools" | "mcp.app.listResources"
        | "mcp.app.listResourceTemplates" => {
            let server = match mcp_server_param(params, ctx) {
                Ok(s) => s, Err(e) => return Some(Err(e)),
            };
            let metode_mcp = match metode {
                "mcp.app.listTools" => "tools/list",
                "mcp.app.listResources" => "resources/list",
                _ => "resources/templates/list",
            };
            match mcp_panggil(ctx, &server, metode_mcp, json!({})) {
                Ok(mut hasil) => {
                    if hasil.is_object() {
                        hasil["serverName"] = json!(server);
                    }
                    Ok(hasil)
                }
                Err(e) => Err(e),
            }
        }
        "mcp.app.readResource" => {
            let server = match mcp_server_param(params, ctx) {
                Ok(s) => s, Err(e) => return Some(Err(e)),
            };
            let uri = match wajib_str(params, "uri", metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)),
            };
            mcp_panggil(ctx, &server, "resources/read", json!({"uri": uri}))
        }
        "mcp.app.callTool" => {
            let server = match mcp_server_param(params, ctx) {
                Ok(s) => s, Err(e) => return Some(Err(e)),
            };
            let nama = match str_param(params, "toolName")
                .or_else(|| str_param(params, "name"))
                .ok_or_else(|| galat("mcp.app.callTool: toolName wajib ada")) {
                Ok(v) => v.to_string(), Err(e) => return Some(Err(e)),
            };
            let argumen = params.get("arguments").cloned()
                .unwrap_or_else(|| json!({}));
            let hasil = mcp_panggil(ctx, &server, "tools/call", json!({
                "name": nama, "arguments": argumen,
            }));
            mcp_catat_event(ctx, &server, "tool.call", json!({
                "toolName": nama, "ok": hasil.is_ok(),
            }));
            hasil
        }
        "mcp.app.view" => {
            // View MCP app: baca resource UI dari server MCP nyata.
            let server = match mcp_server_param(params, ctx) {
                Ok(s) => s, Err(e) => return Some(Err(e)),
            };
            let uri = match str_param(params, "uiResourceUri")
                .or_else(|| str_param(params, "uri"))
                .ok_or_else(|| galat("mcp.app.view: uiResourceUri wajib ada")) {
                Ok(v) => v.to_string(), Err(e) => return Some(Err(e)),
            };
            match mcp_panggil(ctx, &server, "resources/read",
                              json!({"uri": uri})) {
                Ok(hasil) => Ok(json!({
                    "serverName": server, "uiResourceUri": uri,
                    "contents": hasil.get("contents").cloned()
                        .unwrap_or_else(|| json!([])),
                })),
                Err(e) => Err(e),
            }
        }
        "mcp.app.updateModelContext" => {
            let session_key = str_param(params, "sessionKey")
                .unwrap_or("agent:main:main").to_string();
            let konteks = params.get("context").cloned()
                .or_else(|| params.get("modelContext").cloned())
                .unwrap_or(Value::Null);
            ctx.registry.ubah(|dok| {
                let semua = seksi_objek(dok, "mcpModelContext");
                let daftar = semua.entry(session_key.clone())
                    .or_insert_with(|| json!([]));
                if !daftar.is_array() { *daftar = json!([]); }
                daftar.as_array_mut().expect("larik").push(json!({
                    "context": konteks, "ts": sekarang_ms(),
                }));
            });
            Ok(json!({"ok": true, "sessionKey": session_key}))
        }
        "mcp.app.modelContext" => {
            let session_key = str_param(params, "sessionKey")
                .unwrap_or("agent:main:main");
            let daftar = ctx.registry.baca(|dok| dok
                .pointer(&format!("/mcpModelContext/{session_key}"))
                .cloned().unwrap_or_else(|| json!([])));
            Ok(json!({"sessionKey": session_key, "entries": daftar}))
        }
        "mcp.app.removeModelContext" => {
            let session_key = str_param(params, "sessionKey")
                .unwrap_or("agent:main:main").to_string();
            let indeks = params.get("index").and_then(|v| v.as_u64())
                .map(|n| n as usize);
            let terhapus = ctx.registry.ubah(|dok| {
                let semua = seksi_objek(dok, "mcpModelContext");
                match indeks {
                    Some(i) => semua.get_mut(&session_key)
                        .and_then(|v| v.as_array_mut())
                        .map(|a| if i < a.len() { a.remove(i); true }
                             else { false })
                        .unwrap_or(false),
                    None => semua.remove(&session_key).is_some(),
                }
            });
            Ok(json!({"ok": true, "removed": terhapus}))
        }
        "mcp.app.settings" => {
            let config = crate::methods::config_bersama(ctx);
            Ok(json!({
                "servers": config.mcp_servers.keys().collect::<Vec<_>>(),
                "transport": "stdio",
            }))
        }
        "mcp.authLogout" => {
            // Tidak ada token OAuth MCP tersimpan di gateway Rust.
            let server = match wajib_str(params, "serverName", metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)),
            };
            Ok(json!({
                "ok": true, "serverName": server,
                "note": "tidak ada kredensial OAuth MCP tersimpan; server stdio tidak memakai login",
            }))
        }
        _ => return None,
    })
}

// ---------- question + plugin approval ----------

fn question_request(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let questions = params.get("questions").and_then(|v| v.as_array())
        .filter(|a| !a.is_empty() && a.len() <= 3)
        .ok_or_else(|| galat("question.request: questions wajib ada (1-3)"))?
        .clone();
    let sekarang = sekarang_ms();
    let timeout = params.get("timeoutMs").and_then(|v| v.as_u64())
        .unwrap_or(5 * 60 * 1000);
    let record = json!({
        "id": str_param(params, "id").map(String::from)
            .unwrap_or_else(|| id_unik("question")),
        "status": "pending",
        "questions": questions,
        "agentId": params.get("agentId").cloned().unwrap_or(Value::Null),
        "sessionKey": params.get("sessionKey").cloned().unwrap_or(Value::Null),
        "runId": params.get("runId").cloned().unwrap_or(Value::Null),
        "createdAtMs": sekarang,
        "expiresAtMs": sekarang + timeout,
    });
    ctx.registry.ubah(|dok|
        seksi_larik(dok, "questions").push(record.clone()));
    ctx.registry.siarkan_operator(
        frame_event("question.requested", record.clone(), None));
    Ok(json!({
        "id": record["id"], "status": "pending",
        "expiresAtMs": record["expiresAtMs"],
    }))
}

fn question_ambil(ctx: &KonteksProtokol, id: &str)
    -> Result<Value, crate::methods::Galat> {
    ctx.registry.baca(|dok| cari(dok, "questions", "id", id).cloned())
        .ok_or_else(|| galat(format!("unknown question id: {id}")))
}

fn question_resolve(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let id = wajib_str(params, "id", "question.resolve")?;
    let answers = params.get("answers").cloned()
        .ok_or_else(|| galat("question.resolve: answers wajib ada"))?;
    let hasil = ctx.registry.ubah(|dok| {
        let q = seksi_larik(dok, "questions").iter_mut()
            .find(|q| q.get("id").and_then(|v| v.as_str()) == Some(&id))?;
        if q.get("status").and_then(|v| v.as_str()) != Some("pending") {
            return Some((false, q.clone()));
        }
        q["status"] = json!("answered");
        q["answers"] = answers.clone();
        q["resolvedAtMs"] = json!(sekarang_ms());
        Some((true, q.clone()))
    });
    let Some((berubah, record)) = hasil else {
        return Err(galat(format!("unknown question id: {id}")));
    };
    if berubah {
        ctx.registry.siarkan_operator(
            frame_event("question.resolved", record.clone(), None));
    }
    Ok(json!({
        "id": id, "status": record.get("status").cloned()
            .unwrap_or(Value::Null),
        "answers": record.get("answers").cloned().unwrap_or(Value::Null),
    }))
}

fn question_wait(params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let id = wajib_str(params, "id", "question.waitAnswer")?;
    let _ = question_ambil(ctx, &id)?;
    let timeout = params.get("timeoutMs").and_then(|v| v.as_u64())
        .unwrap_or(0).min(120_000);
    let hasil = ctx.registry.tunggu(Duration::from_millis(timeout), |dok| {
        cari(dok, "questions", "id", &id)
            .filter(|q| q.get("status").and_then(|v| v.as_str())
                != Some("pending"))
            .cloned()
    });
    match hasil {
        Some(q) => Ok(json!({
            "status": q.get("status").cloned().unwrap_or(Value::Null),
            "answers": q.get("answers").cloned().unwrap_or(Value::Null),
            "id": id,
        })),
        None => Ok(json!({"status": "pending", "id": id})),
    }
}

fn plugin_approval(metode: &str, params: &Value, ctx: &KonteksProtokol)
    -> HasilMetode {
    // Berbagi store approvals dengan exec approval, kind="plugin".
    match metode {
        "plugin.approval.list" => {
            let sekarang = sekarang_ms();
            let approvals: Vec<Value> = ctx.registry.baca(|dok|
                larik(dok, "approvals").iter()
                    .filter(|a| a.get("kind").and_then(|v| v.as_str())
                        == Some("plugin")
                        && a.get("status").and_then(|v| v.as_str())
                            == Some("pending")
                        && a.get("expiresAtMs").and_then(|v| v.as_u64())
                            .map(|e| e > sekarang).unwrap_or(true))
                    .cloned().collect());
            Ok(json!({"approvals": approvals}))
        }
        "plugin.approval.request" => {
            let request = params.get("request").cloned()
                .unwrap_or_else(|| params.clone());
            let sekarang = sekarang_ms();
            let timeout = params.get("timeoutMs").and_then(|v| v.as_u64())
                .unwrap_or(5 * 60 * 1000);
            let approval = json!({
                "id": str_param(params, "id").map(String::from)
                    .unwrap_or_else(|| id_unik("plugin-approval")),
                "kind": "plugin",
                "pluginId": request.get("pluginId").cloned()
                    .unwrap_or(Value::Null),
                "request": request,
                "status": "pending",
                "createdAtMs": sekarang,
                "expiresAtMs": sekarang + timeout,
            });
            ctx.registry.ubah(|dok|
                seksi_larik(dok, "approvals").push(approval.clone()));
            ctx.registry.siarkan_operator(frame_event(
                "exec.approval.requested", approval.clone(), None));
            Ok(json!({
                "id": approval["id"], "status": "pending",
                "approval": approval,
            }))
        }
        "plugin.approval.resolve" => {
            let id = wajib_str(params, "id", metode)?;
            let decision = wajib_str(params, "decision", metode)?;
            if !matches!(decision.as_str(),
                         "allow-once" | "allow-always" | "deny") {
                return Err(galat(format!(
                    "plugin.approval.resolve: decision tidak dikenal: {decision}")));
            }
            let hasil = ctx.registry.ubah(|dok| {
                let a = seksi_larik(dok, "approvals").iter_mut()
                    .find(|a| a.get("id").and_then(|v| v.as_str())
                        == Some(&id)
                        && a.get("kind").and_then(|v| v.as_str())
                            == Some("plugin"))?;
                if a.get("status").and_then(|v| v.as_str()) == Some("pending") {
                    a["status"] = json!(if decision == "deny" {
                        "denied"
                    } else { "approved" });
                    a["decision"] = json!(decision);
                    a["resolvedAtMs"] = json!(sekarang_ms());
                }
                Some(a.clone())
            });
            match hasil {
                Some(a) => Ok(json!({
                    "ok": true, "id": id,
                    "decision": a.get("decision").cloned()
                        .unwrap_or(Value::Null),
                    "status": a.get("status").cloned().unwrap_or(Value::Null),
                })),
                None => Err(galat(format!("unknown approval id: {id}"))),
            }
        }
        _ => { // waitDecision
            let id = wajib_str(params, "id", metode)?;
            let ada = ctx.registry.baca(|dok|
                cari(dok, "approvals", "id", &id).is_some());
            if !ada {
                return Err(galat(format!("unknown approval id: {id}")));
            }
            let timeout = params.get("timeoutMs").and_then(|v| v.as_u64())
                .unwrap_or(0).min(120_000);
            let hasil = ctx.registry.tunggu(
                Duration::from_millis(timeout), |dok| {
                    cari(dok, "approvals", "id", &id)
                        .filter(|a| a.get("status").and_then(|v| v.as_str())
                            != Some("pending"))
                        .cloned()
                });
            match hasil {
                Some(a) => Ok(json!({
                    "id": id,
                    "decision": a.get("decision").cloned()
                        .unwrap_or(Value::Null),
                    "status": a.get("status").cloned().unwrap_or(Value::Null),
                })),
                None => Ok(json!({"id": id, "decision": null,
                                  "status": "pending"})),
            }
        }
    }
}

// ---------- taskSuggestions + themes ----------

fn task_suggestions(metode: &str, params: &Value, ctx: &KonteksProtokol)
    -> HasilMetode {
    match metode {
        "taskSuggestions.list" => {
            let session_key = str_param(params, "sessionKey")
                .map(String::from);
            let agent_id = str_param(params, "agentId").map(String::from);
            let suggestions: Vec<Value> = ctx.registry.baca(|dok|
                larik(dok, "taskSuggestions").iter()
                    .filter(|t| t.get("status").and_then(|v| v.as_str())
                        == Some("pending"))
                    .filter(|t| session_key.as_deref().map(|s|
                        t.get("sessionKey").and_then(|v| v.as_str())
                            == Some(s)).unwrap_or(true))
                    .filter(|t| agent_id.as_deref().map(|a|
                        t.get("agentId").and_then(|v| v.as_str()) == Some(a))
                        .unwrap_or(true))
                    .map(|t| {
                        let mut s = t.clone();
                        if let Some(obj) = s.as_object_mut() {
                            obj.remove("status");
                        }
                        s
                    }).collect());
            Ok(json!({"suggestions": suggestions}))
        }
        "taskSuggestions.create" => {
            let suggestion = json!({
                "id": id_unik("task"),
                "title": wajib_str(params, "title", metode)?,
                "prompt": wajib_str(params, "prompt", metode)?,
                "tldr": wajib_str(params, "tldr", metode)?,
                "cwd": wajib_str(params, "cwd", metode)?,
                "sessionKey": wajib_str(params, "sessionKey", metode)?,
                "agentId": params.get("agentId").cloned()
                    .unwrap_or(Value::Null),
                "createdAt": sekarang_ms(),
                "status": "pending",
            });
            ctx.registry.ubah(|dok|
                seksi_larik(dok, "taskSuggestions").push(suggestion.clone()));
            let mut publik = suggestion.clone();
            if let Some(obj) = publik.as_object_mut() { obj.remove("status"); }
            Ok(json!({"taskId": suggestion["id"], "suggestion": publik}))
        }
        "taskSuggestions.dismiss" => {
            let task_id = wajib_str(params, "taskId", metode)?;
            let ada = ctx.registry.ubah(|dok| {
                match seksi_larik(dok, "taskSuggestions").iter_mut()
                    .find(|t| t.get("id").and_then(|v| v.as_str())
                        == Some(&task_id)) {
                    Some(t) => {
                        t["status"] = json!("dismissed");
                        if let Some(r) = params.get("reason") {
                            t["dismissReason"] = r.clone();
                        }
                        true
                    }
                    None => false,
                }
            });
            Ok(json!({"taskId": task_id, "dismissed": ada}))
        }
        _ => { // accept: buat sesi baru berisi prompt sebagai pesan awal
            let task_id = wajib_str(params, "taskId", metode)?;
            let mode = str_param(params, "mode").unwrap_or("session");
            if matches!(mode, "worktree" | "cloud") {
                return Err(tidak_tersedia(format!(
                    "taskSuggestions.accept mode {mode} belum tersedia di gateway Rust; pakai mode session/local")));
            }
            let tugas = ctx.registry.baca(|dok|
                cari(dok, "taskSuggestions", "id", &task_id).cloned())
                .ok_or_else(|| galat(format!(
                    "unknown taskId: {task_id}")))?;
            if tugas.get("status").and_then(|v| v.as_str()) != Some("pending") {
                return Err(galat(format!(
                    "taskSuggestions.accept: tugas {task_id} sudah diputuskan")));
            }
            let id_sesi = id_unik("task");
            let mut sesi = Sesi::baru(&id_sesi);
            sesi.messages.push(monclaw_core::Pesan::pengguna(
                tugas.get("prompt").and_then(|v| v.as_str())
                    .unwrap_or_default()));
            sesi.simpan(&ctx.state_dir).map_err(galat)?;
            ctx.registry.ubah(|dok| {
                if let Some(t) = seksi_larik(dok, "taskSuggestions")
                    .iter_mut().find(|t| t.get("id")
                        .and_then(|v| v.as_str()) == Some(&task_id)) {
                    t["status"] = json!("accepted");
                    t["acceptedSessionKey"] = json!(id_sesi_ke_kunci(&id_sesi));
                }
            });
            Ok(json!({"taskId": task_id, "key": id_sesi_ke_kunci(&id_sesi)}))
        }
    }
}

fn tema_bawaan() -> Vec<Value> {
    vec![json!({
        "id": "monclaw", "name": "MonClaw",
        "description": "Tema bawaan MonClaw",
    })]
}

fn themes(metode: &str, params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let keadaan = ctx.registry.baca(|dok|
        dok.get("themes").cloned().unwrap_or_else(|| json!({})));
    let terpasang: Vec<Value> = keadaan.get("installed")
        .and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut semua = tema_bawaan();
    for t in &terpasang {
        semua.push(json!({
            "id": t.get("id").cloned().unwrap_or(Value::Null),
            "name": t.pointer("/definition/name").cloned()
                .unwrap_or(Value::Null),
            "description": t.pointer("/definition/description").cloned()
                .unwrap_or(Value::Null),
        }));
    }
    let current_id = keadaan.get("currentId").and_then(|v| v.as_str())
        .unwrap_or("monclaw").to_string();
    let mode = keadaan.get("mode").and_then(|v| v.as_str())
        .unwrap_or("system").to_string();
    let current = json!({
        "id": current_id, "mode": mode, "scope": "gateway",
        "overrides": {},
    });
    let tema_aktif = semua.iter()
        .find(|t| t.get("id").and_then(|v| v.as_str())
            == Some(current_id.as_str()))
        .cloned().unwrap_or_else(|| tema_bawaan()[0].clone());
    match metode {
        "themes.list" => Ok(json!({
            "current": current, "theme": tema_aktif, "themes": semua,
        })),
        "themes.get" => {
            let id = str_param(params, "id").unwrap_or(&current_id);
            let tema = semua.iter()
                .find(|t| t.get("id").and_then(|v| v.as_str()) == Some(id))
                .cloned()
                .ok_or_else(|| galat(format!("unknown theme: {id}")))?;
            let definisi = terpasang.iter()
                .find(|t| t.get("id").and_then(|v| v.as_str()) == Some(id))
                .and_then(|t| t.get("definition").cloned());
            let mut hasil = json!({"current": current, "theme": tema});
            if let Some(d) = definisi { hasil["definition"] = d; }
            Ok(hasil)
        }
        "themes.set" => {
            if let Some(id) = params.get("id").and_then(|v| v.as_str()) {
                if !semua.iter().any(|t| t.get("id")
                    .and_then(|v| v.as_str()) == Some(id)) {
                    return Err(galat(format!("unknown theme: {id}")));
                }
            }
            if let Some(mode) = params.get("mode").and_then(|v| v.as_str()) {
                if !matches!(mode, "system" | "light" | "dark") {
                    return Err(galat(format!(
                        "themes.set: mode tidak dikenal: {mode}")));
                }
            }
            ctx.registry.ubah(|dok| {
                let themes = seksi_objek(dok, "themes");
                if let Some(id) = params.get("id") {
                    if id.is_null() { themes.remove("currentId"); }
                    else { themes.insert("currentId".into(), id.clone()); }
                }
                if let Some(mode) = params.get("mode") {
                    if mode.is_null() { themes.remove("mode"); }
                    else { themes.insert("mode".into(), mode.clone()); }
                }
                if let Some(appearance) = params.get("appearance") {
                    themes.insert("appearance".into(), appearance.clone());
                }
            });
            let mut hasil = themes("themes.get", &json!({}), ctx)?;
            hasil["application"] = json!("saved");
            Ok(hasil)
        }
        _ => { // import
            let id = wajib_str(params, "id", metode)?;
            let definition = params.get("definition").cloned()
                .filter(|v| v.is_object())
                .ok_or_else(|| galat("themes.import: definition wajib ada"))?;
            if definition.get("name").and_then(|v| v.as_str()).is_none()
                || definition.get("description")
                    .and_then(|v| v.as_str()).is_none() {
                return Err(galat(
                    "themes.import: definition.name/description wajib ada"));
            }
            let apply = params.get("apply").and_then(|v| v.as_bool())
                .unwrap_or(false);
            ctx.registry.ubah(|dok| {
                let themes = seksi_objek(dok, "themes");
                let installed = themes.entry("installed".to_string())
                    .or_insert_with(|| json!([]));
                if !installed.is_array() { *installed = json!([]); }
                let daftar = installed.as_array_mut().expect("larik");
                daftar.retain(|t| t.get("id").and_then(|v| v.as_str())
                    != Some(&id));
                daftar.push(json!({"id": id, "definition": definition}));
                if apply {
                    themes.insert("currentId".into(), json!(id));
                }
                if let Some(mode) = params.get("mode") {
                    themes.insert("mode".into(), mode.clone());
                }
            });
            let mut hasil = themes("themes.get", &json!({"id": id}), ctx)?;
            hasil["application"] = json!("saved");
            Ok(hasil)
        }
    }
}

// ---------- memory + audit + misc kecil ----------

fn entri_memori(ctx: &KonteksProtokol) -> Vec<Value> {
    let jalur = ctx.state_dir.join("memory.jsonl");
    let isi = std::fs::read_to_string(&jalur).unwrap_or_default();
    isi.lines().filter(|b| !b.trim().is_empty()).enumerate()
        .map(|(i, baris)| {
            let nilai: Value = serde_json::from_str(baris)
                .unwrap_or_else(|_| json!({"text": baris}));
            json!({
                "id": nilai.get("id").cloned()
                    .unwrap_or_else(|| json!(format!("mem-{i}"))),
                "text": nilai.get("text").cloned()
                    .unwrap_or_else(|| json!(baris)),
                "ts": nilai.get("ts").cloned().unwrap_or(Value::Null),
            })
        }).collect()
}

fn memory(metode: &str, params: &Value, ctx: &KonteksProtokol) -> HasilMetode {
    let entri = entri_memori(ctx);
    match metode {
        "memory.status" => Ok(json!({
            "ok": true,
            "path": ctx.state_dir.join("memory.jsonl")
                .display().to_string(),
            "entries": entri.len(),
            "provider": "jsonl",
        })),
        "memory.get" => {
            let id = wajib_str(params, "id", metode)?;
            entri.into_iter()
                .find(|e| e.get("id").and_then(|v| v.as_str()) == Some(&id))
                .map(|e| json!({"entry": e}))
                .ok_or_else(|| galat(format!("unknown memory id: {id}")))
        }
        _ => { // search (+ owner)
            let query = str_param(params, "query")
                .or_else(|| str_param(params, "q")).unwrap_or_default()
                .to_ascii_lowercase();
            let hasil: Vec<Value> = entri.into_iter()
                .filter(|e| query.is_empty() || e.get("text")
                    .and_then(|v| v.as_str())
                    .map(|t| t.to_ascii_lowercase().contains(&query))
                    .unwrap_or(false))
                .take(batas(params, 20, 100))
                .map(|e| json!({
                    "id": e["id"], "text": e["text"],
                    "snippet": e["text"], "score": 1,
                })).collect();
            Ok(json!({"results": hasil, "query": query}))
        }
    }
}

fn audit_list(params: &Value, ctx: &KonteksProtokol,
              aktivitas: bool) -> HasilMetode {
    let aksi = str_param(params, "action").map(String::from);
    let entries: Vec<Value> = ctx.registry.baca(|dok|
        larik(dok, "auditLog").iter().rev()
            .filter(|e| aksi.as_deref().map(|a|
                e.get("action").and_then(|v| v.as_str()) == Some(a))
                .unwrap_or(true))
            .take(batas(params, 100, 500)).cloned().collect());
    if aktivitas {
        Ok(json!({"activities": entries}))
    } else {
        Ok(json!({"entries": entries}))
    }
}

fn misc(metode: &str, params: &Value, ctx: &KonteksProtokol,
        sesi: &SesiProtokol) -> Option<HasilMetode> {
    Some(match metode {
        "agents.workspace.list" => {
            let workspaces: Vec<Value> = daftar_agen(ctx).iter()
                .map(|a| json!({
                    "agentId": a.get("id").cloned().unwrap_or(Value::Null),
                    "workspace": a.get("workspace").cloned()
                        .unwrap_or(Value::Null),
                })).collect();
            Ok(json!({"workspaces": workspaces}))
        }
        "agents.workspace.get" => {
            match workspace_agen(params, ctx) {
                Ok((agent_id, ws)) => Ok(json!({
                    "agentId": agent_id,
                    "workspace": ws.display().to_string(),
                    "exists": ws.is_dir(),
                })),
                Err(e) => Err(e),
            }
        }
        "fs.listDir" => {
            let workspace = workspace_utama(ctx);
            let rel = str_param(params, "path").unwrap_or(".");
            let dir = if rel == "." || rel.is_empty() {
                workspace.clone()
            } else {
                match aman_rel(rel) {
                    Some(r) => workspace.join(r),
                    None => return Some(Err(galat(
                        "fs.listDir: path harus relatif di dalam workspace"))),
                }
            };
            if !dir.is_dir() {
                return Some(Err(galat(format!(
                    "fs.listDir: direktori tidak ditemukan: {rel}"))));
            }
            let mut entries: Vec<Value> = Vec::new();
            if let Ok(daftar) = std::fs::read_dir(&dir) {
                for e in daftar.flatten() {
                    let meta = e.metadata().ok();
                    entries.push(json!({
                        "name": e.file_name().to_string_lossy(),
                        "type": if e.path().is_dir() { "dir" } else { "file" },
                        "size": meta.as_ref().map(|m| m.len()),
                    }));
                }
            }
            entries.sort_by(|a, b| a.get("name").and_then(|v| v.as_str())
                .cmp(&b.get("name").and_then(|v| v.as_str())));
            Ok(json!({"path": rel, "entries": entries}))
        }
        "system.info" => Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "protocol": crate::protocol::VERSI_PROTOKOL,
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "stateDir": ctx.state_dir.display().to_string(),
            "uptimeMs": sekarang_ms()
                .saturating_sub(ctx.registry.mulai_ms),
            "connections": ctx.registry.presence().len(),
            "methods": crate::protocol::METODE_DIDUKUNG.len(),
        })),
        "diagnostics.capabilities" => Ok(json!({
            "methods": crate::protocol::METODE_DIDUKUNG,
            "events": crate::protocol::EVENT_DIDUKUNG,
            "protocol": crate::protocol::VERSI_PROTOKOL,
        })),
        "diagnostics.lanes" => Ok(json!({"lanes": [{
            "id": "main", "active": ctx.registry.presence().len(),
            "queued": 0,
        }]})),
        "hooks.status" => {
            let config = crate::methods::config_bersama(ctx);
            Ok(json!({
                "enabled": config.lain.get("hooks")
                    .and_then(|v| v.pointer("/enabled"))
                    .and_then(|v| v.as_bool()).unwrap_or(false),
                "hooks": config.lain.get("hooks")
                    .cloned().unwrap_or_else(|| json!({})),
            }))
        }
        "backup.status" => {
            let backup = ctx.registry.baca(|dok|
                dok.get("backup").cloned().unwrap_or_else(|| json!({})));
            Ok(json!({
                "lastOutcome": backup.get("lastOutcome").cloned()
                    .unwrap_or(Value::Null),
                "lastAtMs": backup.get("lastAtMs").cloned()
                    .unwrap_or(Value::Null),
                "stateDir": ctx.state_dir.display().to_string(),
            }))
        }
        "backup.recordOutcome" => {
            let outcome = params.get("outcome").cloned()
                .unwrap_or_else(|| params.clone());
            ctx.registry.ubah(|dok| {
                dok["backup"] = json!({
                    "lastOutcome": outcome, "lastAtMs": sekarang_ms(),
                });
            });
            Ok(json!({"ok": true}))
        }
        "storage.locations.list" | "storage.locations.probe" => {
            let workspace = workspace_utama(ctx);
            let lokasi = [
                ("state", ctx.state_dir.clone()),
                ("workspace", workspace),
                ("sessions", ctx.state_dir.join("sessions")),
                ("plugins", ctx.state_dir.join("plugins")),
                ("skills", ctx.state_dir.join("skills")),
            ];
            let locations: Vec<Value> = lokasi.iter()
                .map(|(nama, jalur)| json!({
                    "id": nama, "path": jalur.display().to_string(),
                    "exists": jalur.exists(),
                    "writable": jalur.is_dir(),
                })).collect();
            Ok(json!({"locations": locations}))
        }
        "voicewake.get" | "voicewake.routing.get" => {
            let vw = ctx.registry.baca(|dok|
                dok.get("voicewake").cloned().unwrap_or_else(|| json!({})));
            Ok(json!({
                "enabled": vw.get("enabled").and_then(|v| v.as_bool())
                    .unwrap_or(false),
                "triggers": vw.get("triggers").cloned()
                    .unwrap_or_else(|| json!([])),
                "routing": vw.get("routing").cloned()
                    .unwrap_or_else(|| json!({})),
            }))
        }
        "voicewake.set" => {
            ctx.registry.ubah(|dok| {
                let vw = seksi_objek(dok, "voicewake");
                for kunci in ["enabled", "triggers", "routing"] {
                    if let Some(v) = params.get(kunci) {
                        vw.insert(kunci.into(), v.clone());
                    }
                }
            });
            misc("voicewake.get", params, ctx, sesi)
                .unwrap_or_else(|| Ok(json!({"ok": true})))
        }
        "cron.scratch.get" => {
            let job_id = match str_param(params, "jobId")
                .or_else(|| str_param(params, "id"))
                .ok_or_else(|| galat("cron.scratch.get: jobId wajib ada")) {
                Ok(v) => v.to_string(), Err(e) => return Some(Err(e)),
            };
            let nilai = ctx.registry.baca(|dok| dok
                .pointer(&format!("/cronScratch/{job_id}"))
                .cloned().unwrap_or(Value::Null));
            Ok(json!({"jobId": job_id, "value": nilai}))
        }
        "cron.scratch.set" => {
            let job_id = match str_param(params, "jobId")
                .or_else(|| str_param(params, "id"))
                .ok_or_else(|| galat("cron.scratch.set: jobId wajib ada")) {
                Ok(v) => v.to_string(), Err(e) => return Some(Err(e)),
            };
            let nilai = params.get("value").cloned().unwrap_or(Value::Null);
            ctx.registry.ubah(|dok| {
                seksi_objek(dok, "cronScratch")
                    .insert(job_id.clone(), nilai.clone());
            });
            Ok(json!({"ok": true, "jobId": job_id, "value": nilai}))
        }
        "cron.acknowledgeFailure" => {
            let job_id = str_param(params, "jobId")
                .or_else(|| str_param(params, "id"))
                .map(String::from);
            let run_id = str_param(params, "runId").map(String::from);
            let n = ctx.registry.ubah(|dok| {
                let mut n = 0;
                for run in seksi_larik(dok, "cronRuns").iter_mut() {
                    let cocok = run_id.as_deref().map(|r|
                        run.get("id").and_then(|v| v.as_str()) == Some(r))
                        .unwrap_or_else(|| job_id.as_deref().map(|j|
                            run.get("jobId").and_then(|v| v.as_str())
                                == Some(j)).unwrap_or(false));
                    if cocok && run.get("status").and_then(|v| v.as_str())
                        == Some("error") {
                        run["acknowledgedAtMs"] = json!(sekarang_ms());
                        n += 1;
                    }
                }
                n
            });
            Ok(json!({"ok": true, "acknowledged": n}))
        }
        "skills.categories" => {
            // Kategori dari frontmatter category: di SKILL.md lokal.
            let workspace = workspace_utama(ctx);
            let mut hitung = Map::new();
            for akar in [workspace.join("skills"),
                         ctx.state_dir.join("skills")] {
                if let Ok(entri) = std::fs::read_dir(&akar) {
                    for e in entri.flatten() {
                        let isi = std::fs::read_to_string(
                            e.path().join("SKILL.md")).unwrap_or_default();
                        let kategori = isi.lines()
                            .find_map(|b| b.strip_prefix("category:"))
                            .map(|s| s.trim().trim_matches('"').to_string())
                            .unwrap_or_else(|| "umum".into());
                        let n = hitung.get(&kategori)
                            .and_then(|v| v.as_u64()).unwrap_or(0);
                        hitung.insert(kategori, json!(n + 1));
                    }
                }
            }
            Ok(json!({"categories": hitung.into_iter()
                .map(|(id, count)| json!({"id": id, "count": count}))
                .collect::<Vec<_>>()}))
        }
        "skills.detail" | "skills.search" | "skills.files.get" => {
            let workspace = workspace_utama(ctx);
            let mut skills: Vec<Value> = Vec::new();
            for akar in [workspace.join("skills"),
                         ctx.state_dir.join("skills")] {
                if let Ok(entri) = std::fs::read_dir(&akar) {
                    for e in entri.flatten() {
                        let jalur = e.path().join("SKILL.md");
                        let Ok(isi) = std::fs::read_to_string(&jalur)
                        else { continue };
                        let nama = isi.lines()
                            .find_map(|b| b.strip_prefix("name:"))
                            .map(|s| s.trim().trim_matches('"').to_string())
                            .unwrap_or_else(|| e.file_name()
                                .to_string_lossy().to_string());
                        if skills.iter().any(|s| s.get("name")
                            .and_then(|v| v.as_str()) == Some(&nama)) {
                            continue;
                        }
                        skills.push(json!({
                            "name": nama,
                            "description": isi.lines()
                                .find_map(|b| b.strip_prefix("description:"))
                                .map(|s| s.trim().trim_matches('"')
                                    .to_string()).unwrap_or_default(),
                            "path": jalur.display().to_string(),
                            "content": isi,
                        }));
                    }
                }
            }
            match metode {
                "skills.search" => {
                    let query = str_param(params, "query")
                        .unwrap_or_default().to_ascii_lowercase();
                    let hasil: Vec<Value> = skills.into_iter()
                        .filter(|s| query.is_empty()
                            || s.to_string().to_ascii_lowercase()
                                .contains(&query))
                        .map(|mut s| {
                            if let Some(obj) = s.as_object_mut() {
                                obj.remove("content");
                            }
                            s
                        }).collect();
                    Ok(json!({"skills": hasil}))
                }
                _ => {
                    let nama = match str_param(params, "name")
                        .or_else(|| str_param(params, "skillName"))
                        .ok_or_else(|| galat(format!(
                            "{metode}: name wajib ada"))) {
                        Ok(v) => v.to_string(), Err(e) => return Some(Err(e)),
                    };
                    match skills.into_iter().find(|s| s.get("name")
                        .and_then(|v| v.as_str()) == Some(&nama)) {
                        Some(skill) => Ok(json!({"skill": skill})),
                        None => Err(galat(format!("unknown skill: {nama}"))),
                    }
                }
            }
        }
        "sessions.files.list" | "sessions.files.get"
        | "sessions.files.stat" => {
            // Berkas workspace sesi (workspace agen utama).
            let workspace = workspace_utama(ctx);
            if metode.ends_with("list") {
                let mut files: Vec<Value> = Vec::new();
                if let Ok(entri) = std::fs::read_dir(&workspace) {
                    for e in entri.flatten() {
                        if e.path().is_file() {
                            files.push(json!({
                                "name": e.file_name().to_string_lossy(),
                                "size": e.metadata().map(|m| m.len()).ok(),
                            }));
                        }
                    }
                }
                files.sort_by(|a, b| a.get("name")
                    .and_then(|v| v.as_str())
                    .cmp(&b.get("name").and_then(|v| v.as_str())));
                Ok(json!({
                    "workspace": workspace.display().to_string(),
                    "files": files,
                }))
            } else {
                let nama = match str_param(params, "path")
                    .or_else(|| str_param(params, "name"))
                    .ok_or_else(|| galat(format!(
                        "{metode}: path wajib ada"))) {
                    Ok(v) => v.to_string(), Err(e) => return Some(Err(e)),
                };
                let rel = match aman_rel(&nama) {
                    Some(r) => r,
                    None => return Some(Err(galat(format!(
                        "{metode}: path harus relatif di dalam workspace")))),
                };
                let jalur = workspace.join(&rel);
                let meta = std::fs::metadata(&jalur).ok();
                let mut hasil = json!({
                    "path": nama, "exists": meta.is_some(),
                    "size": meta.as_ref().map(|m| m.len()),
                });
                if metode.ends_with("get") {
                    hasil["content"] = json!(
                        std::fs::read_to_string(&jalur).unwrap_or_default());
                }
                Ok(hasil)
            }
        }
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
            let teks = str_param(params, "text")
                .or_else(|| str_param(params, "message"))
                .unwrap_or_default().to_string();
            ctx.registry.ubah(|dok| {
                let events = seksi_larik(dok, "systemEvents");
                events.push(json!({
                    "text": teks, "ts": sekarang_ms(),
                }));
                if events.len() > 100 {
                    let buang = events.len() - 100;
                    events.drain(..buang);
                }
            });
            ctx.registry.siarkan_operator(frame_event("system-event",
                json!({"text": teks, "ts": sekarang_ms()}), None));
            Ok(json!({"ok": true}))
        }
        "systems.history" => Ok(json!({
            "events": ctx.registry.baca(|dok|
                larik(dok, "systemEvents").to_vec()),
        })),
        "gateway.suspend.status" => Ok(json!({
            "suspended": false, "state": "running",
        })),
        "gateway.restart.preflight" => Ok(json!({
            "ok": true, "canRestart": false,
            "reason": "gateway Rust tidak mengelola restart prosesnya sendiri; restart lewat supervisor (systemd/CLI)",
            "connections": ctx.registry.presence().len(),
        })),
        "models.authLogout" => {
            let provider = str_param(params, "provider")
                .map(String::from);
            let self_p = profil_self(ctx);
            let id = self_p["id"].as_str().unwrap_or_default().to_string();
            if let Err(e) = ubah_profil(ctx, &id, |p| {
                if let Some(a) = p.get_mut("authLinks")
                    .and_then(|v| v.as_array_mut()) {
                    a.retain(|l| provider.as_deref().map(|pr|
                        l.get("provider").and_then(|v| v.as_str())
                            != Some(pr)).unwrap_or(false));
                }
                if provider.is_none()
                    || p.get("selectedModelAccount").and_then(|v| v.as_str())
                        == provider.as_deref() {
                    p["selectedModelAccount"] = Value::Null;
                }
            }) {
                return Some(Err(e));
            }
            Ok(json!({"ok": true, "provider": provider}))
        }
        "mentions.list" => Ok(json!({
            "mentions": ctx.registry.baca(|dok|
                larik(dok, "mentions").iter()
                    .filter(|m| m.get("dismissed")
                        .and_then(|v| v.as_bool()) != Some(true))
                    .cloned().collect::<Vec<_>>()),
        })),
        "mentions.dismiss" => {
            let id = match wb_id(params, metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)),
            };
            let ada = ctx.registry.ubah(|dok| {
                match seksi_larik(dok, "mentions").iter_mut()
                    .find(|m| m.get("id").and_then(|v| v.as_str())
                        == Some(&id)) {
                    Some(m) => { m["dismissed"] = json!(true); true }
                    None => false,
                }
            });
            Ok(json!({"ok": true, "dismissed": ada}))
        }
        "progressCard.get" | "progressCard.put"
        | "progressCard.refresh" => {
            let session_key = str_param(params, "sessionKey")
                .unwrap_or("agent:main:main").to_string();
            if metode.ends_with("put") {
                let card = params.get("card").cloned()
                    .unwrap_or_else(|| params.clone());
                ctx.registry.ubah(|dok| {
                    seksi_objek(dok, "progressCards")
                        .insert(session_key.clone(), json!({
                            "card": card, "updatedAtMs": sekarang_ms(),
                        }));
                });
            }
            let entri = ctx.registry.baca(|dok| dok
                .pointer(&format!("/progressCards/{session_key}"))
                .cloned().unwrap_or(Value::Null));
            Ok(json!({
                "sessionKey": session_key,
                "card": entri.get("card").cloned().unwrap_or(Value::Null),
                "updatedAtMs": entri.get("updatedAtMs").cloned()
                    .unwrap_or(Value::Null),
            }))
        }
        "transcripts.list" | "transcripts.status" => {
            let sesi = daftar_sesi(&ctx.state_dir);
            let transcripts: Vec<Value> = sesi.iter().map(|s| json!({
                "sessionKey": id_sesi_ke_kunci(&s.id),
                "sessionId": s.id,
                "messages": s.sesi.messages.len(),
                "updatedAt": s.diubah_ms,
            })).collect();
            Ok(json!({"transcripts": transcripts, "count": transcripts.len()}))
        }
        "transcripts.get" | "transcripts.export" => {
            let kunci = match str_param(params, "sessionKey")
                .or_else(|| str_param(params, "key"))
                .ok_or_else(|| galat(format!(
                    "{metode}: sessionKey wajib ada"))) {
                Ok(v) => v.to_string(), Err(e) => return Some(Err(e)),
            };
            let id = kunci_ke_id_sesi(&kunci);
            let sesi = Sesi::muat(&ctx.state_dir, &id);
            let messages: Vec<Value> = sesi.messages.iter()
                .filter(|m| m.role != Peran::System)
                .map(|m| json!({
                    "role": format!("{:?}", m.role).to_ascii_lowercase(),
                    "content": m.content,
                })).collect();
            Ok(json!({
                "sessionKey": kunci, "sessionId": id,
                "messages": messages,
            }))
        }
        _ => return None,
    })
}

// ---------- dispatch ----------

/// Tangani metode lanjutan; None = bukan urusan modul ini.
/// Mutasi yang berhasil dicatat ke auditLog (audit.list membacanya).
pub fn tangani(metode: &str, params: &Value, ctx: &KonteksProtokol,
               sesi: &mut SesiProtokol) -> Option<HasilMetode> {
    let hasil = tangani_dalam(metode, params, ctx, sesi);
    let baca_saja = [".list", ".get", ".status", ".search", ".browse",
        ".inspect", ".catalog", ".categories", ".read", ".view",
        ".export", ".stats", ".diagnostics", ".history", ".preview",
        ".capabilities", ".lanes", ".info", ".probe", ".recipes",
        ".uiDescriptors", ".self", ".mentionable", ".channelIdentity",
        ".authStatus", ".settings", ".modelContext", ".authorize",
        ".preflight", ".suspend.status", ".waitAnswer", ".waitDecision"]
        .iter().any(|akhiran| metode.ends_with(akhiran));
    if !baca_saja {
        if let Some(Ok(_)) = &hasil {
            audit(ctx, metode, json!({}));
        }
    }
    hasil
}

fn tangani_dalam(metode: &str, params: &Value, ctx: &KonteksProtokol,
                 sesi: &mut SesiProtokol) -> Option<HasilMetode> {
    if let Some(hasil) = workboard(metode, params, ctx) {
        return Some(hasil);
    }
    if let Some(hasil) = mcp_app(metode, params, ctx) {
        return Some(hasil);
    }
    if let Some(hasil) = misc(metode, params, ctx, sesi) {
        return Some(hasil);
    }
    Some(match metode {
        // plugins
        "plugins.list" => plugins_list(params, ctx),
        "plugins.inspect" => plugins_inspect(params, ctx),
        "plugins.search" => plugins_search(params, ctx),
        "plugins.catalog.browse" | "catalog.browse" =>
            plugins_catalog_browse(params, ctx),
        "plugins.catalog.categories" => plugins_catalog_categories(ctx),
        "plugins.catalog.get" => plugins_inspect(params, ctx),
        "catalog.searchKeywords" => plugins_search(params, ctx),
        "plugins.setEnabled" => plugins_set_enabled(params, ctx),
        "plugins.refresh" | "plugins.reload" => plugins_refresh(ctx),
        "plugins.uiDescriptors" => plugins_ui_descriptors(ctx),
        "plugins.recipes" => plugins_recipes(params, ctx),
        "plugins.skills.read" => plugins_skills_read(params, ctx),
        "plugins.credentials.inspect" =>
            plugins_credentials_inspect(params, ctx),
        "plugins.controlUi.list" => plugins_control_ui_list(ctx),
        "plugins.controlUi.reload" => plugins_control_ui_list(ctx),
        "plugins.controlUi.report" =>
            plugins_control_ui_report(params, ctx, sesi),
        "plugins.controlUi.status" =>
            plugins_control_ui_status(params, ctx),
        "plugins.install" => plugins_install(params, ctx),
        "plugins.uninstall" => plugins_uninstall(params, ctx),
        "plugins.sessionAction" => Err(tidak_tersedia(
            "plugins.sessionAction butuh runtime plugin TS aktif; gateway Rust tidak menjalankannya")),
        // users
        "users.list" => users_list(ctx),
        "users.self" => Ok(json!({"profile": profil_publik(&profil_self(ctx))})),
        "users.create" => users_create(params, ctx),
        "users.linkEmail" => users_link_email(params, ctx),
        "users.merge" => users_merge(params, ctx),
        "users.setDisplayName" => {
            let id = match wajib_str(params, "profileId", metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)),
            };
            let nama = params.get("displayName").cloned()
                .unwrap_or(Value::Null);
            match ubah_profil(ctx, &id, |p| { p["displayName"] = nama; }) {
                Ok(p) => Ok(json!({"profile": profil_publik(&p)})),
                Err(e) => Err(e),
            }
        }
        "users.setRole" => {
            let id = match wajib_str(params, "profileId", metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)),
            };
            let role = params.get("role").cloned().unwrap_or(Value::Null);
            match ubah_profil(ctx, &id, |p| { p["role"] = role; }) {
                Ok(p) => Ok(json!({"profile": profil_publik(&p)})),
                Err(e) => Err(e),
            }
        }
        "users.setAvatar" => users_set_avatar(params, ctx),
        "users.prefs.get" => users_prefs_get(params, ctx),
        "users.prefs.set" => users_prefs_set(params, ctx),
        "users.personalFile.get" => users_personal_file(params, ctx, false),
        "users.personalFile.set" => users_personal_file(params, ctx, true),
        "users.background.get" => users_background(params, ctx, "get"),
        "users.background.upload" => users_background(params, ctx, "upload"),
        "users.background.remove" => users_background(params, ctx, "remove"),
        "users.linkChannelIdentity" =>
            users_channel_identity(params, ctx, "link"),
        "users.unlinkChannelIdentity" =>
            users_channel_identity(params, ctx, "unlink"),
        "users.listChannelIdentities" =>
            users_channel_identity(params, ctx, "list"),
        "users.channelIdentity" =>
            users_channel_identity(params, ctx, "resolve"),
        "users.listAuthLinks" => users_model_accounts(params, ctx, "links"),
        "users.linkAuthProfile" => users_model_accounts(params, ctx, "link"),
        "users.unlinkAuthProfile" =>
            users_model_accounts(params, ctx, "unlink"),
        "users.listModelAccounts" => users_model_accounts(params, ctx, "list"),
        "users.selectModelAccount" =>
            users_model_accounts(params, ctx, "select"),
        "users.authConnect.catalog" =>
            users_auth_connect(params, ctx, "catalog"),
        "users.authConnect.start" => users_auth_connect(params, ctx, "start"),
        "users.authConnect.answer" =>
            users_auth_connect(params, ctx, "answer"),
        "users.authConnect.status" =>
            users_auth_connect(params, ctx, "status"),
        "users.authConnect.cancel" =>
            users_auth_connect(params, ctx, "cancel"),
        "users.github.status" => users_github(params, ctx, "status"),
        "users.github.publishingPreference" =>
            users_github(params, ctx, "publishingPreference"),
        "users.github.disconnect" => users_github(params, ctx, "disconnect"),
        "users.github.authorize.start" | "users.github.authorize.poll"
        | "users.github.authorize.cancel" =>
            users_github(params, ctx, "authorize"),
        "users.mentionable" => Ok(json!({
            "users": ctx.registry.baca(|dok| larik(dok, "users").iter()
                .filter(|u| u.get("mergedInto")
                    .map(|v| v.is_null()).unwrap_or(true))
                .map(profil_publik).collect::<Vec<_>>()),
        })),
        // board
        "board.get" => board_get(params, ctx),
        "board.update" => board_update(params, ctx),
        "board.widget.put" => board_widget_put(params, ctx),
        "board.widget.grant" => board_widget_grant(params, ctx),
        "board.widget.appView" => board_widget_app_view(params, ctx),
        "board.event" => board_event(params, ctx),
        "board.prompt.authorize" => board_prompt_authorize(params, ctx),
        "board.data.read" => board_data_read(params, ctx),
        "board.action" => board_action(params, ctx),
        // wizard
        "wizard.start" => wizard_start(params, ctx),
        "wizard.next" => wizard_next(params, ctx),
        "wizard.cancel" => wizard_cancel(params, ctx),
        "wizard.status" => wizard_status(params, ctx),
        // question + plugin approval
        "question.request" => question_request(params, ctx),
        "question.list" => Ok(json!({
            "questions": ctx.registry.baca(|dok|
                larik(dok, "questions").iter()
                    .filter(|q| q.get("status").and_then(|v| v.as_str())
                        == Some("pending"))
                    .cloned().collect::<Vec<_>>()),
        })),
        "question.get" => {
            let id = match wajib_str(params, "id", metode) {
                Ok(v) => v, Err(e) => return Some(Err(e)),
            };
            match question_ambil(ctx, &id) {
                Ok(q) => Ok(json!({"question": q})),
                Err(e) => Err(e),
            }
        }
        "question.resolve" => question_resolve(params, ctx),
        "question.waitAnswer" => question_wait(params, ctx),
        "plugin.approval.list" | "plugin.approval.request"
        | "plugin.approval.resolve" | "plugin.approval.waitDecision" =>
            plugin_approval(metode, params, ctx),
        // taskSuggestions / themes / memory / audit
        "taskSuggestions.list" | "taskSuggestions.create"
        | "taskSuggestions.accept" | "taskSuggestions.dismiss" =>
            task_suggestions(metode, params, ctx),
        "themes.list" | "themes.get" | "themes.set" | "themes.import" =>
            themes(metode, params, ctx),
        "memory.status" | "memory.get" | "memory.search"
        | "memory.search.owner" => memory(metode, params, ctx),
        "audit.list" => audit_list(params, ctx, false),
        "audit.activity.list" => audit_list(params, ctx, true),
        "audit.run.inspect" => {
            let id = match str_param(params, "id")
                .or_else(|| str_param(params, "runId"))
                .ok_or_else(|| galat("audit.run.inspect: id wajib ada")) {
                Ok(v) => v.to_string(), Err(e) => return Some(Err(e)),
            };
            match ctx.registry.baca(|dok|
                cari(dok, "auditLog", "id", &id).cloned()) {
                Some(entri) => Ok(json!({"entry": entri})),
                None => Err(galat(format!("unknown audit id: {id}"))),
            }
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::PengirimFrame;
    use std::sync::{Arc, Mutex};

    fn konteks() -> (KonteksProtokol, PathBuf) {
        let state = std::env::temp_dir().join(format!(
            "monclaw-lanjut-test-{}-{}", std::process::id(), id_unik("t")));
        std::fs::create_dir_all(&state).unwrap();
        let mut config = monclaw_core::Config::default();
        config.agents.model = "mock/mock".into();
        (KonteksProtokol::baru(config, state.clone(), None,
                               Arc::new(Mutex::new(()))), state)
    }

    fn sesi() -> SesiProtokol {
        let pengirim: PengirimFrame = Arc::new(|_| {});
        SesiProtokol::baru(pengirim)
    }

    fn panggil(ctx: &KonteksProtokol, metode: &str, params: Value) -> Value {
        tangani(metode, &params, ctx, &mut sesi())
            .unwrap_or_else(|| panic!("metode {metode} tidak ditangani"))
            .unwrap_or_else(|e| panic!("{metode} gagal: {}", e.pesan))
    }

    #[test]
    fn plugins_discovery_set_enabled_install_uninstall() {
        let (ctx, state) = konteks();
        // Plugin lokal di state/plugins.
        let dir = state.join("plugins/demo");
        std::fs::create_dir_all(dir.join("skills/halo")).unwrap();
        std::fs::write(dir.join("monclaw.plugin.json"), json!({
            "id": "demo", "name": "Demo", "version": "1.0.0",
            "description": "Plugin demo uji", "categories": ["tools"],
            "channels": [], "tools": [{"name": "halo"}],
        }).to_string()).unwrap();
        std::fs::write(dir.join("skills/halo/SKILL.md"),
                       "name: halo\ndescription: sapa\n").unwrap();

        let daftar = panggil(&ctx, "plugins.list", json!({}));
        assert_eq!(daftar["plugins"][0]["id"], "demo");
        assert_eq!(daftar["plugins"][0]["enabled"], true);
        let cari = panggil(&ctx, "plugins.search", json!({"query": "demo"}));
        assert_eq!(cari["results"][0]["package"]["name"], "demo");
        let browse = panggil(&ctx, "plugins.catalog.browse", json!({}));
        assert_eq!(browse["items"][0]["local"]["installed"], true);
        let kategori = panggil(&ctx, "plugins.catalog.categories", json!({}));
        assert_eq!(kategori["categories"][0]["id"], "tools");
        let skill = panggil(&ctx, "plugins.skills.read", json!({
            "pluginId": "demo", "skillName": "halo",
        }));
        assert!(skill["content"].as_str().unwrap().contains("halo"));
        // Traversal ditolak.
        assert!(tangani("plugins.skills.read", &json!({
            "pluginId": "demo", "path": "../rahasia",
        }), &ctx, &mut sesi()).unwrap().is_err());

        let mati = panggil(&ctx, "plugins.setEnabled",
                           json!({"pluginId": "demo", "enabled": false}));
        assert_eq!(mati["plugin"]["enabled"], false);
        assert_eq!(panggil(&ctx, "plugins.list", json!({}))
            ["plugins"][0]["state"], "disabled");

        // Install lokal dari direktori sumber, lalu uninstall.
        let sumber = state.join("sumber-plugin");
        std::fs::create_dir_all(&sumber).unwrap();
        std::fs::write(sumber.join("monclaw.plugin.json"), json!({
            "id": "kedua", "name": "Kedua",
        }).to_string()).unwrap();
        let terpasang = panggil(&ctx, "plugins.install",
                                json!({"path": sumber.display().to_string()}));
        assert_eq!(terpasang["plugin"]["id"], "kedua");
        assert!(state.join("plugins/kedua/monclaw.plugin.json").is_file());
        // Install jaringan jujur UNAVAILABLE.
        let galat_install = tangani("plugins.install",
            &json!({"packageName": "x"}), &ctx, &mut sesi())
            .unwrap().unwrap_err();
        assert_eq!(galat_install.kode, "UNAVAILABLE");
        let lepas = panggil(&ctx, "plugins.uninstall",
                            json!({"pluginId": "kedua"}));
        assert_eq!(lepas["uninstalled"], true);
        assert!(!state.join("plugins/kedua").exists());
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn users_profil_prefs_merge_dan_tautan() {
        let (ctx, state) = konteks();
        let self_p = panggil(&ctx, "users.self", json!({}));
        let owner_id = self_p["profile"]["id"].as_str().unwrap().to_string();
        let dibuat = panggil(&ctx, "users.create",
                             json!({"displayName": "Budi"}));
        let budi = dibuat["profileId"].as_str().unwrap().to_string();
        panggil(&ctx, "users.linkEmail",
                json!({"email": "budi@contoh.id", "targetProfileId": budi}));
        panggil(&ctx, "users.setDisplayName",
                json!({"profileId": budi, "displayName": "Budi Santoso"}));
        let daftar = panggil(&ctx, "users.list", json!({}));
        assert_eq!(daftar["profiles"].as_array().unwrap().len(), 2);

        // Prefs owner + konflik expectedEntries.
        assert_eq!(panggil(&ctx, "users.prefs.set",
            json!({"entries": {"ui.theme": "gelap"}}))["status"], "ok");
        assert_eq!(panggil(&ctx, "users.prefs.get",
            json!({"keys": ["ui.theme"]}))["entries"]["ui.theme"], "gelap");
        assert_eq!(panggil(&ctx, "users.prefs.set", json!({
            "entries": {"ui.theme": "terang"},
            "expectedEntries": {"ui.theme": "lain"},
        }))["status"], "conflict");

        // Personal file + hash.
        let kosong = panggil(&ctx, "users.personalFile.get",
                             json!({"agentId": "main"}));
        assert_eq!(kosong["missing"], true);
        let ditulis = panggil(&ctx, "users.personalFile.set", json!({
            "agentId": "main", "content": "catatan pribadi",
            "expectedHash": null,
        }));
        assert_eq!(ditulis["missing"], false);
        assert!(ditulis["hash"].as_str().is_some());

        // Identitas kanal + resolve.
        let identity = json!({
            "channelId": "telegram", "accountId": "default",
            "senderId": "123",
        });
        panggil(&ctx, "users.linkChannelIdentity",
                json!({"profileId": budi, "identity": identity}));
        let resolve = panggil(&ctx, "users.channelIdentity", identity.clone());
        assert_eq!(resolve["profileId"], budi);

        // Merge Budi ke owner: email + channel pindah.
        let gabung = panggil(&ctx, "users.merge", json!({
            "sourceProfileId": budi, "targetProfileId": owner_id,
        }));
        assert!(gabung["movedAliasKinds"].as_array().unwrap()
            .iter().any(|k| k == "email"));
        assert!(gabung["profile"]["emails"].as_array().unwrap()
            .iter().any(|e| e == "budi@contoh.id"));
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn board_dan_workboard_crud() {
        let (ctx, state) = konteks();
        let kunci = "agent:main:main";
        let kosong = panggil(&ctx, "board.get",
                             json!({"sessionKey": kunci}));
        assert_eq!(kosong["revision"], 0);
        assert_eq!(kosong["tabs"][0]["tabId"], "main");
        let put = panggil(&ctx, "board.widget.put", json!({
            "sessionKey": kunci, "name": "jam", "title": "Jam",
            "content": {"kind": "html", "html": "<b>halo</b>"},
            "declared": {"tools": ["cron.trigger:job1"]},
        }));
        assert_eq!(put["resolvedWidgetName"], "jam");
        assert_eq!(put["widgets"][0]["grantState"], "pending");
        let grant = panggil(&ctx, "board.widget.grant", json!({
            "sessionKey": kunci, "name": "jam",
            "decision": "granted", "revision": 1,
            "instanceId": put["widgets"][0]["instanceId"],
        }));
        assert_eq!(grant["widgets"][0]["grantState"], "granted");
        let view = panggil(&ctx, "board.widget.appView", json!({
            "sessionKey": kunci, "name": "jam", "revision": 1,
            "instanceId": put["widgets"][0]["instanceId"],
        }));
        let tiket = view["viewId"].as_str().unwrap().to_string();
        assert_eq!(panggil(&ctx, "board.prompt.authorize",
            json!({"ticket": tiket}))["authorized"], true);
        assert_eq!(panggil(&ctx, "board.event", json!({
            "ticket": tiket, "payload": {"klik": true},
        }))["appended"], true);
        assert!(tangani("board.event", &json!({
            "ticket": "tiket-palsu", "payload": {},
        }), &ctx, &mut sesi()).unwrap().is_err());
        let update = panggil(&ctx, "board.update", json!({
            "sessionKey": kunci,
            "ops": [{"kind": "tab_create", "tabId": "kerja",
                     "title": "Kerja"},
                    {"kind": "widget_move", "name": "jam",
                     "tabId": "kerja", "position": 0}],
        }));
        assert_eq!(update["widgets"][0]["tabId"], "kerja");

        // Workboard.
        let kartu = panggil(&ctx, "workboard.cards.create",
                            json!({"title": "Tugas satu"}));
        let card_id = kartu["card"]["id"].as_str().unwrap().to_string();
        assert_eq!(panggil(&ctx, "workboard.cards.list", json!({}))
            ["cards"].as_array().unwrap().len(), 1);
        let klaim = panggil(&ctx, "workboard.cards.claim",
                            json!({"id": card_id, "ownerId": "agen-1"}));
        assert!(klaim["claimToken"].as_str().is_some());
        assert!(klaim["card"]["claim"].get("tokenHash").is_none());
        // Klaim kedua saat masih aktif ditolak.
        assert!(tangani("workboard.cards.claim",
            &json!({"id": card_id}), &ctx, &mut sesi())
            .unwrap().is_err());
        panggil(&ctx, "workboard.cards.comment",
                json!({"id": card_id, "text": "mulai"}));
        let selesai = panggil(&ctx, "workboard.cards.complete",
                              json!({"id": card_id}));
        assert_eq!(selesai["card"]["status"], "done");
        assert_eq!(panggil(&ctx, "workboard.cards.stats", json!({}))
            ["byStatus"]["done"], 1);
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn wizard_setup_menulis_config_dan_batal() {
        let (ctx, state) = konteks();
        let mulai = panggil(&ctx, "wizard.start", json!({"flow": "setup"}));
        let session_id = mulai["sessionId"].as_str().unwrap().to_string();
        assert_eq!(mulai["step"]["id"], "model");
        let mut hasil = panggil(&ctx, "wizard.next", json!({
            "sessionId": session_id,
            "answer": {"stepId": "model", "value": "mock/mock"},
        }));
        assert_eq!(hasil["step"]["id"], "workspace");
        hasil = panggil(&ctx, "wizard.next", json!({
            "sessionId": session_id,
            "answer": {"stepId": "workspace", "value": ""},
        }));
        assert_eq!(hasil["step"]["id"], "exec");
        hasil = panggil(&ctx, "wizard.next", json!({
            "sessionId": session_id,
            "answer": {"stepId": "exec", "value": false},
        }));
        assert_eq!(hasil["done"], true);
        assert_eq!(hasil["status"], "done");
        assert_eq!(panggil(&ctx, "wizard.status",
            json!({"sessionId": session_id}))["status"], "done");
        // Config benar-benar berubah + tertulis.
        assert!(!crate::methods::config_bersama(&ctx).tools.exec_enabled);
        assert!(ctx.config_path.is_file());

        let mulai2 = panggil(&ctx, "wizard.start",
                             json!({"flow": "channels"}));
        let id2 = mulai2["sessionId"].as_str().unwrap().to_string();
        assert_eq!(panggil(&ctx, "wizard.cancel",
            json!({"sessionId": id2}))["status"], "cancelled");
        assert!(tangani("wizard.status", &json!({"sessionId": "ngawur"}),
                        &ctx, &mut sesi()).unwrap().is_err());
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn mcp_stdio_nyata_dan_question_task_themes_memory() {
        let (mut ctx, state) = konteks();
        // Server MCP uji: skrip python stdio JSON-RPC minimal.
        let skrip = state.join("mcp-uji.py");
        std::fs::write(&skrip, r#"
import sys, json
for baris in sys.stdin:
    try: req = json.loads(baris)
    except Exception: continue
    metode = req.get("method")
    if metode == "initialize":
        print(json.dumps({"jsonrpc":"2.0","id":req["id"],"result":{"protocolVersion":"2024-11-05","capabilities":{},"serverInfo":{"name":"uji","version":"1"}}}), flush=True)
    elif metode == "tools/list":
        print(json.dumps({"jsonrpc":"2.0","id":req["id"],"result":{"tools":[{"name":"sapa","description":"sapa","inputSchema":{"type":"object"}}]}}), flush=True)
    elif metode == "tools/call":
        nama = req["params"]["name"]
        print(json.dumps({"jsonrpc":"2.0","id":req["id"],"result":{"content":[{"type":"text","text":"halo dari "+nama}]}}), flush=True)
    elif metode == "resources/list":
        print(json.dumps({"jsonrpc":"2.0","id":req["id"],"result":{"resources":[]}}), flush=True)
"#).unwrap();
        let mut config = crate::methods::config_bersama(&ctx);
        config.mcp_servers.insert("uji".into(),
            monclaw_core::McpServerConfig {
                command: vec!["python3".into(),
                              skrip.display().to_string()],
            });
        *ctx.registry.config.lock().unwrap() = config;
        ctx.config = crate::methods::config_bersama(&ctx);

        let tools = panggil(&ctx, "mcp.app.listTools", json!({}));
        assert_eq!(tools["tools"][0]["name"], "sapa");
        let panggil_tool = panggil(&ctx, "mcp.app.callTool", json!({
            "toolName": "sapa", "arguments": {},
        }));
        assert_eq!(panggil_tool["content"][0]["text"], "halo dari sapa");
        assert_eq!(panggil(&ctx, "mcp.events.list", json!({}))
            ["events"].as_array().unwrap().len(), 1);
        assert_eq!(panggil(&ctx, "mcp.authStatus", json!({}))
            ["servers"][0]["configured"], true);
        // Server tak dikenal: galat jujur.
        assert!(tangani("mcp.app.listTools",
            &json!({"serverName": "ngawur"}), &ctx, &mut sesi())
            .unwrap().is_err());

        // Question request/resolve/wait.
        let q = panggil(&ctx, "question.request", json!({
            "questions": [{"id": "warna", "question": "Warna?",
                           "options": [{"label": "Merah"}]}],
        }));
        let qid = q["id"].as_str().unwrap().to_string();
        assert_eq!(panggil(&ctx, "question.waitAnswer",
            json!({"id": qid, "timeoutMs": 10}))["status"], "pending");
        panggil(&ctx, "question.resolve", json!({
            "id": qid, "answers": {"answers": {"warna": ["Merah"]}},
        }));
        assert_eq!(panggil(&ctx, "question.waitAnswer",
            json!({"id": qid}))["status"], "answered");

        // Task suggestion accept membuat sesi.
        let tugas = panggil(&ctx, "taskSuggestions.create", json!({
            "title": "Cek log", "prompt": "periksa log gateway",
            "tldr": "log", "cwd": "/tmp",
            "sessionKey": "agent:main:main",
        }));
        let task_id = tugas["taskId"].as_str().unwrap().to_string();
        let terima = panggil(&ctx, "taskSuggestions.accept",
                             json!({"taskId": task_id, "mode": "session"}));
        assert!(terima["key"].as_str().unwrap().starts_with("agent:main:"));
        assert_eq!(panggil(&ctx, "taskSuggestions.list", json!({}))
            ["suggestions"].as_array().unwrap().len(), 0);

        // Themes import + set.
        panggil(&ctx, "themes.import", json!({
            "id": "gelap-uji",
            "definition": {"name": "Gelap Uji", "description": "uji"},
            "apply": true, "mode": "dark",
        }));
        let tema = panggil(&ctx, "themes.list", json!({}));
        assert_eq!(tema["current"]["id"], "gelap-uji");
        assert_eq!(tema["current"]["mode"], "dark");

        // Memory search dari memory.jsonl.
        std::fs::write(state.join("memory.jsonl"),
            "{\"id\":\"m1\",\"text\":\"kucing oranye\"}\n").unwrap();
        assert_eq!(panggil(&ctx, "memory.search", json!({"query": "kucing"}))
            ["results"][0]["id"], "m1");
        assert_eq!(panggil(&ctx, "memory.status", json!({}))["entries"], 1);

        // Audit mencatat mutasi di atas.
        assert!(!panggil(&ctx, "audit.list", json!({}))
            ["entries"].as_array().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&state);
    }
}

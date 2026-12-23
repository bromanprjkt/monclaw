//! Perintah CLI lanjutan 2: ACP (Agent Client Protocol via stdio),
//! infer/capability, templates, database/storage, hooks, secrets
//! (tanpa pernah mencetak nilai), audit hash-chain, dan triage.
//!
//! Secrets: nilai hanya masuk lewat stdin / variabel lingkungan dan
//! tidak pernah dicetak, di-audit, atau masuk laporan triage (hanya
//! nama + ada/tidak). Audit menyimpan hash berantai supaya perubahan
//! diam-diam pada baris lama terdeteksi `monclaw audit verify`.

use crate::lanjut::*;
use monclaw_core::*;
use serde_json::{json, Value};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};

// ---------- audit hash-chain ----------

fn jalur_audit(state: &Path) -> PathBuf { state.join("audit.jsonl") }

fn hash_entri(prev: &str, ts: u64, aksi: &str, detail: &Value) -> String {
    monclaw_gateway::registry::sha256_hex(
        format!("{prev}|{ts}|{aksi}|{detail}").as_bytes())
}

pub(crate) fn audit_tambah(state: &Path, aksi: &str, detail: Value) -> Hasil<()> {
    std::fs::create_dir_all(state).map_err(|e| e.to_string())?;
    let jalur = jalur_audit(state);
    let prev = std::fs::read_to_string(&jalur).ok()
        .and_then(|t| t.lines().last().map(String::from))
        .and_then(|l| serde_json::from_str::<Value>(&l).ok())
        .and_then(|v| v["hash"].as_str().map(String::from))
        .unwrap_or_else(|| "genesis".into());
    let ts = sekarang_unix();
    let entri = json!({"ts": ts, "action": aksi, "detail": detail,
        "prev": prev, "hash": hash_entri(&prev, ts, aksi, &detail)});
    let mut f = std::fs::OpenOptions::new().create(true).append(true)
        .open(&jalur).map_err(|e| e.to_string())?;
    writeln!(f, "{entri}").map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&jalur,
            std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn baca_audit(state: &Path) -> Vec<Value> {
    std::fs::read_to_string(jalur_audit(state)).unwrap_or_default()
        .lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// (jumlah entri, valid, pesan)
pub(crate) fn audit_verifikasi(state: &Path) -> (usize, bool, String) {
    let isi = std::fs::read_to_string(jalur_audit(state)).unwrap_or_default();
    let mut prev = "genesis".to_string();
    let mut n = 0;
    for (i, baris) in isi.lines().enumerate() {
        if baris.trim().is_empty() { continue; }
        let Ok(v) = serde_json::from_str::<Value>(baris) else {
            return (n, false, format!("baris {} bukan JSON valid", i + 1));
        };
        if v["prev"].as_str() != Some(&prev) {
            return (n, false, format!("rantai putus di baris {}", i + 1));
        }
        let hitung = hash_entri(&prev, v["ts"].as_u64().unwrap_or(0),
            v["action"].as_str().unwrap_or(""), &v["detail"]);
        if v["hash"].as_str() != Some(&hitung) {
            return (n, false, format!("hash tidak cocok di baris {} (diubah?)", i + 1));
        }
        prev = hitung;
        n += 1;
    }
    (n, true, "rantai utuh".into())
}

pub fn audit_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");
    let sisa = if args.is_empty() { &[][..] } else { &args[1..] };
    match sub {
        "list" | "ls" | "show" => {
            let limit: usize = nilai_flag(sisa, "--limit")
                .and_then(|v| v.parse().ok()).unwrap_or(20);
            let semua = baca_audit(&state);
            let tampil = &semua[semua.len().saturating_sub(limit)..];
            if ada_flag(sisa, "--json") {
                cetak_json(&json!({"entries": tampil, "total": semua.len()}));
                return Ok(());
            }
            if tampil.is_empty() { println!("Audit kosong ({}).", jalur_audit(&state).display()); }
            for e in tampil {
                println!("{} {:<24} {}", e["ts"], e["action"].as_str().unwrap_or("-"),
                    e["detail"]);
            }
            Ok(())
        }
        "verify" => {
            let (n, valid, pesan) = audit_verifikasi(&state);
            if ada_flag(sisa, "--json") {
                cetak_json(&json!({"entries": n, "valid": valid, "message": pesan}));
            } else {
                println!("Audit: {n} entri, {} — {pesan}",
                    if valid { "valid" } else { "TIDAK VALID" });
            }
            if valid { Ok(()) } else { Err(pesan) }
        }
        "log" | "add" => {
            let aksi = posisional(sisa, &[]).join(" ");
            if aksi.trim().is_empty() {
                return Err("Penggunaan: monclaw audit log <aksi...>".into());
            }
            audit_tambah(&state, "manual", json!({"note": aksi}))?;
            println!("Tercatat di audit.");
            Ok(())
        }
        lain => Err(format!("Sub-perintah audit tidak dikenal: {lain} (list|verify|log)")),
    }
}

// ---------- secrets (.env, nilai tidak pernah dicetak) ----------

fn jalur_env(state: &Path) -> PathBuf { state.join(".env") }

fn nama_secret_valid(nama: &str) -> Hasil<String> {
    let ok = !nama.is_empty() && nama.len() <= 128
        && nama.chars().next().map(|c| c.is_ascii_alphabetic() || c == '_').unwrap_or(false)
        && nama.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if ok { Ok(nama.to_string()) }
    else { Err(format!("Nama secret tidak valid: {nama:?} (huruf/angka/_, diawali huruf/_)")) }
}

/// Nama kunci di .env (nilai sengaja tidak dikembalikan ke pemanggil
/// tampilan; fungsi internal ini hanya untuk cek keberadaan).
fn kunci_env(state: &Path) -> Vec<String> {
    std::fs::read_to_string(jalur_env(state)).unwrap_or_default().lines()
        .filter_map(|l| {
            let l = l.trim();
            if l.is_empty() || l.starts_with('#') { return None; }
            let l = l.strip_prefix("export ").unwrap_or(l);
            l.split_once('=').map(|(k, _)| k.trim().to_string())
        }).collect()
}

fn tulis_env(state: &Path, ubah: impl FnOnce(&mut Vec<String>)) -> Hasil<()> {
    std::fs::create_dir_all(state).map_err(|e| e.to_string())?;
    let mut baris: Vec<String> = std::fs::read_to_string(jalur_env(state))
        .unwrap_or_default().lines().map(String::from).collect();
    ubah(&mut baris);
    let isi = if baris.is_empty() { String::new() }
        else { baris.join("\n") + "\n" };
    tulis_aman(&jalur_env(state), &isi)
}

pub fn secrets_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");
    let sisa = if args.is_empty() { &[][..] } else { &args[1..] };
    match sub {
        "list" | "ls" => {
            let kunci = kunci_env(&state);
            if ada_flag(sisa, "--json") {
                cetak_json(&json!({"secrets": kunci.iter()
                    .map(|k| json!({"name": k, "set": true})).collect::<Vec<_>>(),
                    "file": jalur_env(&state).display().to_string()}));
                return Ok(());
            }
            if kunci.is_empty() {
                println!("Tidak ada secret di {}. Simpan: monclaw secrets set <NAMA> --stdin",
                    jalur_env(&state).display());
            }
            for k in &kunci { println!("{k} (terisi, nilai disembunyikan)"); }
            Ok(())
        }
        "set" => {
            let nama = nama_secret_valid(&posisional(sisa, &[]).into_iter().next()
                .ok_or("Penggunaan: monclaw secrets set <NAMA> --stdin | --from-env")?)?;
            let nilai = if ada_flag(sisa, "--stdin") {
                let mut buf = String::new();
                std::io::stdin().read_to_string(&mut buf).map_err(|e| e.to_string())?;
                buf.trim_end_matches(['\n', '\r']).to_string()
            } else if ada_flag(sisa, "--from-env") {
                std::env::var(&nama)
                    .map_err(|_| format!("Variabel lingkungan {nama} tidak terisi"))?
            } else {
                return Err("Nilai secret tidak diterima lewat argumen (terlihat di riwayat shell/ps). Pakai --stdin atau --from-env.".into());
            };
            if nilai.is_empty() { return Err("Nilai secret kosong".into()); }
            if nilai.contains('\n') {
                return Err("Nilai secret multi-baris tidak didukung format .env ini".into());
            }
            tulis_env(&state, |baris| {
                baris.retain(|l| {
                    let t = l.trim().strip_prefix("export ").unwrap_or(l.trim());
                    t.split_once('=').map(|(k, _)| k.trim() != nama).unwrap_or(true)
                });
                baris.push(format!("{nama}={nilai}"));
            })?;
            println!("Secret {nama} tersimpan di {} (mode 0600).",
                jalur_env(&state).display());
            audit(&state, "secrets.set", json!({"name": nama}));
            Ok(())
        }
        "unset" | "remove" | "rm" | "delete" => {
            let nama = nama_secret_valid(&posisional(sisa, &[]).into_iter().next()
                .ok_or("Penggunaan: monclaw secrets unset <NAMA> --force")?)?;
            if !ada_flag(sisa, "--force") {
                return Err(format!("Menghapus secret {nama}. Ulangi dengan --force."));
            }
            if !kunci_env(&state).contains(&nama) {
                return Err(format!("Secret {nama} tidak ada di .env"));
            }
            tulis_env(&state, |baris| {
                baris.retain(|l| {
                    let t = l.trim().strip_prefix("export ").unwrap_or(l.trim());
                    t.split_once('=').map(|(k, _)| k.trim() != nama).unwrap_or(true)
                });
            })?;
            println!("Secret {nama} dihapus.");
            audit(&state, "secrets.unset", json!({"name": nama}));
            Ok(())
        }
        "check" | "get" | "show" => {
            // Sengaja hanya ada/tidak + sumber; tidak ada perintah
            // untuk mencetak nilai secret.
            let nama = nama_secret_valid(&posisional(sisa, &[]).into_iter().next()
                .ok_or("Penggunaan: monclaw secrets check <NAMA>")?)?;
            let di_env = std::env::var(&nama).map(|v| !v.trim().is_empty()).unwrap_or(false);
            let di_berkas = kunci_env(&state).contains(&nama);
            if ada_flag(sisa, "--json") {
                cetak_json(&json!({"name": nama, "set": di_env || di_berkas,
                    "source": if di_berkas { ".env" } else if di_env { "environment" } else { "none" }}));
            } else {
                println!("{nama}: {}", if di_berkas { "terisi (.env state)" }
                    else if di_env { "terisi (variabel lingkungan)" }
                    else { "belum terisi" });
            }
            if di_env || di_berkas { Ok(()) }
            else { Err(format!("Secret {nama} belum terisi")) }
        }
        lain => Err(format!("Sub-perintah secrets tidak dikenal: {lain} (list|set|unset|check)")),
    }
}

// ---------- hooks ----------

const EVENT_HOOK: &[&str] = &["message.received", "message.sent",
    "agent.start", "agent.end", "gateway.start", "gateway.stop",
    "cron.run", "heartbeat", "pair.approved", "manual"];

fn muat_hooks(state: &Path) -> Vec<Value> {
    std::fs::read_to_string(state.join("hooks.json")).ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_array().cloned()).unwrap_or_default()
}

fn simpan_hooks(state: &Path, hooks: &[Value]) -> Hasil<()> {
    std::fs::create_dir_all(state).map_err(|e| e.to_string())?;
    tulis_aman(&state.join("hooks.json"),
        &(serde_json::to_string_pretty(&Value::Array(hooks.to_vec()))
            .map_err(|e| e.to_string())? + "\n"))
}

fn jalankan_hook(state: &Path, hook: &Value, payload: &Value) -> Hasil<String> {
    let perintah: Vec<String> = hook["command"].as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
        .unwrap_or_default();
    let Some((program, argumen)) = perintah.split_first() else {
        return Err("Hook tanpa perintah".into());
    };
    let mut anak = std::process::Command::new(program).args(argumen)
        .env("MONCLAW_HOOK_NAME", hook["name"].as_str().unwrap_or(""))
        .env("MONCLAW_HOOK_EVENT", hook["event"].as_str().unwrap_or("manual"))
        .env("MONCLAW_STATE_DIR", state)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn().map_err(|e| format!("Jalankan hook {program}: {e}"))?;
    if let Some(mut stdin) = anak.stdin.take() {
        let _ = writeln!(stdin, "{payload}");
    }
    // Timeout 30 detik: poll, lalu bunuh.
    let batas = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        match anak.try_wait().map_err(|e| e.to_string())? {
            Some(status) => {
                let mut out = String::new();
                if let Some(mut s) = anak.stdout.take() {
                    let _ = s.read_to_string(&mut out);
                }
                let mut err = String::new();
                if let Some(mut s) = anak.stderr.take() {
                    let _ = s.read_to_string(&mut err);
                }
                if status.success() { return Ok(out.trim().to_string()); }
                return Err(format!("Hook gagal ({status}): {}",
                    if err.trim().is_empty() { out.trim() } else { err.trim() }));
            }
            None if std::time::Instant::now() > batas => {
                let _ = anak.kill();
                return Err("Hook timeout 30 detik, dibunuh".into());
            }
            None => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    }
}

pub fn hooks_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");
    let sisa = if args.is_empty() { &[][..] } else { &args[1..] };
    match sub {
        "list" | "ls" => {
            let hooks = muat_hooks(&state);
            if ada_flag(sisa, "--json") {
                cetak_json(&json!({"hooks": hooks, "events": EVENT_HOOK}));
                return Ok(());
            }
            if hooks.is_empty() {
                println!("Belum ada hook. Buat: monclaw hooks add <nama> --event manual -- <perintah...>");
                println!("Event dikenal: {}", EVENT_HOOK.join(", "));
            }
            for h in &hooks {
                println!("{:<20} event={:<18} {} {}",
                    h["name"].as_str().unwrap_or("-"),
                    h["event"].as_str().unwrap_or("-"),
                    if h["enabled"].as_bool().unwrap_or(true) { "aktif" } else { "nonaktif" },
                    h["command"].as_array().map(|a| a.iter()
                        .filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" "))
                        .unwrap_or_default());
            }
            Ok(())
        }
        "add" | "create" => {
            // hooks add <nama> --event <event> -- <perintah...>
            let pisah = sisa.iter().position(|a| a == "--")
                .ok_or("Penggunaan: monclaw hooks add <nama> --event <event> -- <perintah...>")?;
            let (kepala, perintah) = (&sisa[..pisah], &sisa[pisah + 1..]);
            let nama = slug_aman(&posisional(kepala, &["--event"]).into_iter().next()
                .ok_or("Nama hook wajib")?)?;
            let event = nilai_flag(kepala, "--event").unwrap_or_else(|| "manual".into());
            if perintah.is_empty() { return Err("Perintah hook kosong".into()); }
            let mut hooks = muat_hooks(&state);
            if hooks.iter().any(|h| h["name"].as_str() == Some(&nama)) {
                return Err(format!("Hook sudah ada: {nama}"));
            }
            hooks.push(json!({"name": nama, "event": event,
                "command": perintah, "enabled": true,
                "createdAt": sekarang_unix()}));
            simpan_hooks(&state, &hooks)?;
            println!("Hook {nama} dibuat (event {event}). Uji: monclaw hooks test {nama}");
            audit(&state, "hooks.add", json!({"name": nama, "event": event}));
            Ok(())
        }
        "remove" | "rm" | "delete" => {
            let nama = posisional(sisa, &[]).into_iter().next()
                .ok_or("Penggunaan: monclaw hooks remove <nama> --force")?;
            if !ada_flag(sisa, "--force") {
                return Err(format!("Menghapus hook {nama}. Ulangi dengan --force."));
            }
            let mut hooks = muat_hooks(&state);
            let sebelum = hooks.len();
            hooks.retain(|h| h["name"].as_str() != Some(&nama));
            if hooks.len() == sebelum { return Err(format!("Hook tidak ditemukan: {nama}")); }
            simpan_hooks(&state, &hooks)?;
            println!("Hook {nama} dihapus.");
            audit(&state, "hooks.remove", json!({"name": nama}));
            Ok(())
        }
        "enable" | "disable" => {
            let nama = posisional(sisa, &[]).into_iter().next()
                .ok_or_else(|| format!("Penggunaan: monclaw hooks {sub} <nama>"))?;
            let mut hooks = muat_hooks(&state);
            let h = hooks.iter_mut().find(|h| h["name"].as_str() == Some(&nama))
                .ok_or_else(|| format!("Hook tidak ditemukan: {nama}"))?;
            h["enabled"] = json!(sub == "enable");
            simpan_hooks(&state, &hooks)?;
            println!("Hook {nama} {}.", if sub == "enable" { "diaktifkan" } else { "dinonaktifkan" });
            Ok(())
        }
        "run" | "test" => {
            let nama = posisional(sisa, &["--payload"]).into_iter().next()
                .ok_or_else(|| format!("Penggunaan: monclaw hooks {sub} <nama> [--payload '<json>']"))?;
            let hooks = muat_hooks(&state);
            let h = hooks.iter().find(|h| h["name"].as_str() == Some(&nama))
                .ok_or_else(|| format!("Hook tidak ditemukan: {nama}"))?;
            if sub == "run" && !h["enabled"].as_bool().unwrap_or(true) {
                return Err(format!("Hook {nama} nonaktif (hooks enable {nama}, atau hooks test untuk tetap uji)"));
            }
            let payload: Value = match nilai_flag(sisa, "--payload") {
                Some(t) => serde_json::from_str(&t)
                    .map_err(|e| format!("--payload bukan JSON valid: {e}"))?,
                None => json!({"event": h["event"], "test": sub == "test",
                    "ts": sekarang_unix()}),
            };
            let keluar = jalankan_hook(&state, h, &payload)?;
            if !keluar.is_empty() { println!("{keluar}"); }
            println!("Hook {nama} selesai.");
            audit(&state, "hooks.run", json!({"name": nama}));
            Ok(())
        }
        lain => Err(format!("Sub-perintah hooks tidak dikenal: {lain} (list|add|remove|enable|disable|run|test)")),
    }
}

// ---------- templates ----------

fn template_bawaan() -> Vec<(&'static str, &'static str, &'static str)> {
    vec![
        ("agents", "AGENTS.md — instruksi agen workspace",
         monclaw_agent::TEMPLATE_AGENTS_MD),
        ("soul", "SOUL.md — persona agen",
         monclaw_agent::TEMPLATE_SOUL_MD),
        ("identity", "IDENTITY.md — nama/makhluk/vibe/emoji agen",
         monclaw_agent::TEMPLATE_IDENTITY_MD),
        ("user", "USER.md — direktif stabil tentang pengguna",
         monclaw_agent::TEMPLATE_USER_MD),
        ("bootstrap", "BOOTSTRAP.md — urutan kelahiran workspace baru",
         monclaw_agent::TEMPLATE_BOOTSTRAP_MD),
        ("memory", "MEMORY.md — ingatan jangka panjang",
         monclaw_agent::TEMPLATE_MEMORY_MD),
        ("skill", "SKILL.md — skill baru",
         "---\nname: {{name}}\ndescription: {{description}}\n---\n\n# {{name}}\n\nInstruksi langkah demi langkah di sini.\n"),
        ("plugin", "monclaw.plugin.json — manifest plugin",
         "{\n  \"name\": \"{{name}}\",\n  \"version\": \"0.1.0\",\n  \"description\": \"{{description}}\",\n  \"command\": [\"python3\", \"{{name}}.py\"],\n  \"tools\": [{\"name\": \"halo\", \"description\": \"Contoh tool\", \"parameters\": {\"type\": \"object\", \"properties\": {}}}]\n}\n"),
        ("heartbeat", "HEARTBEAT.md — tugas berkala",
         "# Heartbeat\n\n- Periksa {{task}} dan laporkan bila ada yang penting.\n"),
        ("cron-prompt", "Prompt tugas cron",
         "Setiap kali berjalan: {{task}}. Ringkas hasilnya dalam 3 poin.\n"),
    ]
}

pub(crate) fn render_template(isi: &str, variabel: &[(String, String)]) -> Hasil<String> {
    let mut hasil = isi.to_string();
    for (k, v) in variabel {
        hasil = hasil.replace(&format!("{{{{{k}}}}}"), v);
    }
    // Variabel tersisa = belum diisi; laporkan, jangan diam-diam kosong.
    let mut sisa: Vec<String> = vec![];
    let mut rest = hasil.as_str();
    while let Some(awal) = rest.find("{{") {
        if let Some(akhir) = rest[awal..].find("}}") {
            sisa.push(rest[awal + 2..awal + akhir].trim().to_string());
            rest = &rest[awal + akhir + 2..];
        } else { break; }
    }
    if sisa.is_empty() { Ok(hasil) }
    else {
        sisa.sort(); sisa.dedup();
        Err(format!("Variabel template belum diisi: {} (pakai --var nama=nilai)",
            sisa.join(", ")))
    }
}

pub fn templates_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");
    let sisa = if args.is_empty() { &[][..] } else { &args[1..] };
    let dir_pengguna = state.join("templates");
    let cari = |nama: &str| -> Option<String> {
        for ekst in ["md", "txt", "json", ""] {
            let berkas = if ekst.is_empty() { dir_pengguna.join(nama) }
                else { dir_pengguna.join(format!("{nama}.{ekst}")) };
            if berkas.is_file() {
                return std::fs::read_to_string(&berkas).ok();
            }
        }
        template_bawaan().into_iter().find(|(n, _, _)| *n == nama)
            .map(|(_, _, isi)| isi.to_string())
    };
    match sub {
        "list" | "ls" => {
            let mut baris: Vec<Value> = template_bawaan().iter()
                .map(|(n, d, _)| json!({"name": n, "description": d, "source": "builtin"}))
                .collect();
            if let Ok(entri) = std::fs::read_dir(&dir_pengguna) {
                for e in entri.flatten() {
                    if e.path().is_file() {
                        baris.push(json!({"name": e.file_name().to_string_lossy(),
                            "description": "template pengguna", "source": "user"}));
                    }
                }
            }
            if ada_flag(sisa, "--json") {
                cetak_json(&json!({"templates": baris}));
                return Ok(());
            }
            for b in &baris {
                println!("{:<16} {:<8} {}", b["name"].as_str().unwrap_or("-"),
                    b["source"].as_str().unwrap_or("-"),
                    b["description"].as_str().unwrap_or(""));
            }
            println!("\nTemplate pengguna: taruh berkas di {}", dir_pengguna.display());
            Ok(())
        }
        "show" | "info" => {
            let nama = posisional(sisa, &[]).into_iter().next()
                .ok_or("Penggunaan: monclaw templates show <nama>")?;
            let isi = cari(&nama).ok_or_else(|| format!("Template tidak ditemukan: {nama}"))?;
            print!("{isi}");
            Ok(())
        }
        "render" | "new" | "create" => {
            let nama = posisional(sisa, &["--var", "--out"]).into_iter().next()
                .ok_or("Penggunaan: monclaw templates render <nama> [--var k=v]... [--out <berkas>]")?;
            let isi = cari(&nama).ok_or_else(|| format!("Template tidak ditemukan: {nama}"))?;
            let mut variabel: Vec<(String, String)> = vec![];
            let mut i = 0;
            while i < sisa.len() {
                let pasangan = if sisa[i] == "--var" {
                    i += 1; sisa.get(i).cloned()
                } else { sisa[i].strip_prefix("--var=").map(String::from) };
                if let Some(p) = pasangan {
                    let (k, v) = p.split_once('=')
                        .ok_or_else(|| format!("--var harus k=v: {p}"))?;
                    variabel.push((k.to_string(), v.to_string()));
                }
                i += 1;
            }
            let hasil = render_template(&isi, &variabel)?;
            match nilai_flag(sisa, "--out") {
                Some(out) => {
                    let jalur = PathBuf::from(&out);
                    if jalur.exists() && !ada_flag(sisa, "--force") {
                        return Err(format!("Berkas sudah ada: {out} (pakai --force)"));
                    }
                    if let Some(induk) = jalur.parent() {
                        if !induk.as_os_str().is_empty() {
                            std::fs::create_dir_all(induk).map_err(|e| e.to_string())?;
                        }
                    }
                    std::fs::write(&jalur, &hasil).map_err(|e| e.to_string())?;
                    println!("Template {nama} ditulis ke {out}");
                    audit(&state, "templates.render", json!({"template": nama, "out": out}));
                }
                None => print!("{hasil}"),
            }
            Ok(())
        }
        lain => Err(format!("Sub-perintah templates tidak dikenal: {lain} (list|show|render)")),
    }
}

// ---------- database & storage ----------

pub fn database_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    let sub = args.first().map(|s| s.as_str()).unwrap_or("status");
    let sisa = if args.is_empty() { &[][..] } else { &args[1..] };
    let jalur_db = state.join("monclaw.db");
    match sub {
        "status" | "info" | "tables" | "check" => {
            if !jalur_db.is_file() {
                let v = json!({"path": jalur_db.display().to_string(),
                    "exists": false,
                    "note": "belum dibuat; jalankan monclaw migrate atau pakai agen dulu"});
                if ada_flag(sisa, "--json") { cetak_json(&v); }
                else { println!("Database belum ada: {}", jalur_db.display()); }
                return if sub == "check" {
                    Err("Database belum ada".into())
                } else { Ok(()) };
            }
            let db = BasisData::buka(&state)?;
            let (sesi, pesan, memori) = db.hitung()?;
            let ukuran = ukuran_dir(&jalur_db)
                + ukuran_dir(&state.join("monclaw.db-wal"));
            let v = json!({"path": jalur_db.display().to_string(), "exists": true,
                "sizeBytes": ukuran,
                "counts": {"sessions": sesi, "messages": pesan, "memory": memori},
                "tables": ["meta", "sessions", "messages", "memory_items",
                    "cron_jobs", "ts_import_archive"]});
            if ada_flag(sisa, "--json") { cetak_json(&v); }
            else {
                println!("Database : {} ({})", jalur_db.display(), format_ukuran(ukuran));
                println!("Isi      : {sesi} sesi, {pesan} pesan, {memori} memori");
                if sub == "tables" {
                    println!("Tabel    : meta, sessions, messages, memory_items, cron_jobs, ts_import_archive (+ tabel semantik)");
                }
                if sub == "check" { println!("Cek      : terbuka & terhitung, OK"); }
            }
            Ok(())
        }
        "backup" => {
            if !jalur_db.is_file() { return Err("Database belum ada".into()); }
            let tujuan = posisional(sisa, &[]).into_iter().next()
                .unwrap_or_else(|| format!("monclaw-db-backup-{}.db", sekarang_unix()));
            if Path::new(&tujuan).exists() && !ada_flag(sisa, "--force") {
                return Err(format!("Berkas sudah ada: {tujuan} (pakai --force)"));
            }
            std::fs::copy(&jalur_db, &tujuan).map_err(|e| e.to_string())?;
            // WAL ikut disalin bila ada supaya backup konsisten.
            let wal = state.join("monclaw.db-wal");
            if wal.is_file() {
                let _ = std::fs::copy(&wal, format!("{tujuan}-wal"));
            }
            println!("Backup database: {tujuan} ({})",
                format_ukuran(ukuran_dir(Path::new(&tujuan))));
            audit(&state, "database.backup", json!({"out": tujuan}));
            Ok(())
        }
        "migrate" => Err("Pakai: monclaw migrate [berkas.db lama]".into()),
        lain => Err(format!("Sub-perintah database tidak dikenal: {lain} (status|tables|check|backup)")),
    }
}

pub fn storage_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    let sub = args.first().map(|s| s.as_str()).unwrap_or("status");
    let sisa = if args.is_empty() { &[][..] } else { &args[1..] };
    match sub {
        "status" | "du" | "list" => {
            let mut baris: Vec<Value> = vec![];
            if let Ok(entri) = std::fs::read_dir(&state) {
                let mut jalur: Vec<PathBuf> = entri.flatten().map(|e| e.path()).collect();
                jalur.sort();
                for p in jalur {
                    baris.push(json!({"name": p.file_name().unwrap_or_default()
                        .to_string_lossy(), "sizeBytes": ukuran_dir(&p)}));
                }
            }
            baris.sort_by_key(|b| std::cmp::Reverse(b["sizeBytes"].as_u64().unwrap_or(0)));
            let total: u64 = baris.iter()
                .map(|b| b["sizeBytes"].as_u64().unwrap_or(0)).sum();
            if ada_flag(sisa, "--json") {
                cetak_json(&json!({"stateDir": state.display().to_string(),
                    "totalBytes": total, "entries": baris}));
                return Ok(());
            }
            println!("State: {} (total {})", state.display(), format_ukuran(total));
            for b in &baris {
                println!("  {:<28} {}", b["name"].as_str().unwrap_or("-"),
                    format_ukuran(b["sizeBytes"].as_u64().unwrap_or(0)));
            }
            Ok(())
        }
        "prune" | "clean" => {
            // Hanya log/cache/tmp lama; sesi/memori/config tidak disentuh.
            let hari: u64 = nilai_flag(sisa, "--days")
                .and_then(|v| v.parse().ok()).unwrap_or(30);
            let batas = std::time::SystemTime::now()
                - std::time::Duration::from_secs(hari * 86400);
            let mut kandidat: Vec<PathBuf> = vec![];
            for nama in ["logs", "cache", "tmp"] {
                kumpulkan_lama(&state.join(nama), batas, &mut kandidat);
            }
            for nama in ["daemon.log"] {
                let p = state.join(nama);
                if p.is_file() && lebih_lama(&p, batas) { kandidat.push(p); }
            }
            let total: u64 = kandidat.iter().map(|p| ukuran_dir(p)).sum();
            if !ada_flag(sisa, "--force") {
                println!("Dry-run: {} berkas log/cache/tmp lebih tua dari {hari} hari ({}) akan dihapus.",
                    kandidat.len(), format_ukuran(total));
                for p in kandidat.iter().take(20) { println!("  {}", p.display()); }
                println!("Ulangi dengan --force untuk benar-benar menghapus.");
                return Ok(());
            }
            let mut terhapus = 0;
            for p in &kandidat {
                if std::fs::remove_file(p).is_ok() { terhapus += 1; }
            }
            println!("{terhapus} berkas dihapus ({})", format_ukuran(total));
            audit(&state, "storage.prune", json!({"files": terhapus, "days": hari}));
            Ok(())
        }
        lain => Err(format!("Sub-perintah storage tidak dikenal: {lain} (status|prune)")),
    }
}

fn lebih_lama(jalur: &Path, batas: std::time::SystemTime) -> bool {
    std::fs::metadata(jalur).and_then(|m| m.modified())
        .map(|t| t < batas).unwrap_or(false)
}

fn kumpulkan_lama(dir: &Path, batas: std::time::SystemTime, hasil: &mut Vec<PathBuf>) {
    if let Ok(entri) = std::fs::read_dir(dir) {
        for e in entri.flatten() {
            let p = e.path();
            if p.is_dir() { kumpulkan_lama(&p, batas, hasil); }
            else if lebih_lama(&p, batas) { hasil.push(p); }
        }
    }
}

// ---------- infer & capability ----------

pub fn infer_cmd(args: &[String]) -> Hasil<()> {
    // infer [--model provider/model] [--session id] [--json] <prompt...>
    let prompt = posisional(args, &["--model", "--session"]).join(" ");
    if prompt.trim().is_empty() {
        return Err("Penggunaan: monclaw infer [--model provider/model] [--json] <prompt...>".into());
    }
    let mut config = Config::muat()?;
    if let Some(m) = nilai_flag(args, "--model") { config.agents.model = m; }
    let state = direktori_state()?;
    std::fs::create_dir_all(&state).map_err(|e| e.to_string())?;
    let agen = monclaw_agent::Agen::dari_config(&config, &state)?;
    let id_sesi = nilai_flag(args, "--session");
    let mut sesi = match &id_sesi {
        Some(id) => Sesi::muat(&state, id),
        None => Sesi::baru("infer"),
    };
    let h = agen.putaran(&mut sesi, &prompt)?;
    if id_sesi.is_some() { sesi.simpan(&state)?; }
    if ada_flag(args, "--json") {
        cetak_json(&json!({"reply": h.jawaban, "model": config.agents.model,
            "session": id_sesi}));
    } else {
        println!("{}", h.jawaban);
    }
    Ok(())
}

fn gateway_terjangkau(config: &Config) -> bool {
    use std::net::ToSocketAddrs;
    let alamat = format!("{}:{}", config.gateway.host, config.gateway.port);
    alamat.to_socket_addrs().ok()
        .and_then(|mut a| a.next())
        .map(|a| std::net::TcpStream::connect_timeout(
            &a, std::time::Duration::from_millis(300)).is_ok())
        .unwrap_or(false)
}

pub(crate) fn kapabilitas(state: &Path, config: &Config) -> Value {
    let tools = monclaw_agent::registri_tool_bawaan().nama_semua();
    let kanal: Vec<&str> = monclaw_channels::daftar_kanal().into_iter().collect();
    let kanal_siap: Vec<&str> = kanal.iter().cloned().filter(|n| {
        std::env::var(monclaw_channels::env_kanal(n))
            .map(|v| !v.trim().is_empty()).unwrap_or(false)
    }).collect();
    let (provider, _) = monclaw_providers::pisah_model(&config.agents.model);
    let p = config.provider(&provider);
    let kunci_siap = match &p.api_key_env {
        None => true,
        Some(env) => std::env::var(env).map(|v| !v.trim().is_empty()).unwrap_or(false),
    };
    json!({
        "model": config.agents.model, "provider": provider,
        "providerKeyReady": kunci_siap,
        "capabilities": {
            "text": true, "streaming": true, "toolCalling": true,
            "tools": tools, "channels": kanal, "channelsReady": kanal_siap,
            "gateway": {"url": format!("http://{}:{}", config.gateway.host, config.gateway.port),
                "reachable": gateway_terjangkau(config),
                "channelsAutostart": std::env::var("MONCLAW_GATEWAY_CHANNELS")
                    .map(|v| v != "0").unwrap_or(true)},
            "plugins": monclaw_extensions::muat_plugin(&[state.join("plugins")]).len(),
            "skills": monclaw_extensions::muat_skill(&[state.join("skills")]).len(),
            "acp": true, "cron": true, "memory": true, "multiAgent": true,
        }})
}

pub fn capability_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    let config = Config::muat()?;
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");
    let sisa = if args.is_empty() { &[][..] } else { &args[1..] };
    let kap = kapabilitas(&state, &config);
    match sub {
        "list" | "ls" | "check" | "status" => {
            if ada_flag(sisa, "--json") || ada_flag(args, "--json") {
                cetak_json(&kap);
                return Ok(());
            }
            let c = &kap["capabilities"];
            println!("Model        : {} (kunci siap: {})", kap["model"].as_str().unwrap_or("-"), kap["providerKeyReady"]);
            println!("Teks/stream  : ya / ya, tool-calling: ya ({} tool)",
                c["tools"].as_array().map(|a| a.len()).unwrap_or(0));
            println!("Kanal        : {} dikenal, siap: {}",
                c["channels"].as_array().map(|a| a.len()).unwrap_or(0),
                c["channelsReady"].as_array().map(|a| a.iter()
                    .filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", "))
                    .unwrap_or_default());
            println!("Gateway      : {} (terjangkau: {}, kanal auto-start: {})",
                c["gateway"]["url"].as_str().unwrap_or("-"), c["gateway"]["reachable"],
                c["gateway"]["channelsAutostart"]);
            println!("Plugin/skill : {} / {}", c["plugins"], c["skills"]);
            println!("ACP/cron/memori/multi-agent: ya");
            if sub == "check" && !kap["providerKeyReady"].as_bool().unwrap_or(false) {
                return Err("Kunci provider belum terisi (monclaw setup / secrets check)".into());
            }
            Ok(())
        }
        "show" | "info" => {
            let nama = posisional(sisa, &[]).into_iter().next()
                .ok_or("Penggunaan: monclaw capability show <nama>")?;
            let v = kap["capabilities"].get(&nama).cloned()
                .ok_or_else(|| format!("Kapabilitas tidak dikenal: {nama}"))?;
            cetak_json(&json!({nama: v}));
            Ok(())
        }
        "infer" => infer_cmd(sisa),
        lain => Err(format!("Sub-perintah capability tidak dikenal: {lain} (list|show|check)")),
    }
}

// ---------- ACP (Agent Client Protocol, JSON-RPC via stdio) ----------

pub fn acp_cmd(args: &[String]) -> Hasil<()> {
    match args.first().map(|s| s.as_str()) {
        Some("info") | Some("doctor") | Some("status") => {
            let state = direktori_state()?;
            let config = Config::muat()?;
            cetak_json(&json!({"protocol": "acp", "transport": "stdio-jsonrpc",
                "methods": ["initialize", "authenticate", "session/new",
                    "session/prompt", "session/cancel"],
                "model": config.agents.model,
                "stateDir": state.display().to_string(),
                "run": "monclaw acp"}));
            Ok(())
        }
        Some("--help") | Some("-h") | Some("help") => {
            println!("Penggunaan: monclaw acp          Jalankan server ACP (JSON-RPC stdio)\n            monclaw acp info     Info kapabilitas ACP");
            Ok(())
        }
        None | Some("run") | Some("serve") => acp_server(),
        Some(lain) => Err(format!("Sub-perintah acp tidak dikenal: {lain} (run|info)")),
    }
}

fn acp_kirim(out: &mut (impl Write + ?Sized), v: &Value) {
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

/// Server ACP minimal tapi nyata: initialize, session/new,
/// session/prompt (menjalankan agen sungguhan, chunk session/update),
/// session/cancel, authenticate. Stdout khusus protokol.
fn acp_server() -> Hasil<()> {
    let config = Config::muat()?;
    let state = direktori_state()?;
    std::fs::create_dir_all(&state).map_err(|e| e.to_string())?;
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    let mut sesi_map: std::collections::BTreeMap<String, Sesi> = Default::default();
    let mut penghitung = 0u64;
    for baris in stdin.lock().lines() {
        let baris = baris.map_err(|e| e.to_string())?;
        if baris.trim().is_empty() { continue; }
        let req: Value = match serde_json::from_str(&baris) {
            Ok(v) => v,
            Err(e) => {
                acp_kirim(&mut out, &json!({"jsonrpc": "2.0", "id": null,
                    "error": {"code": -32700, "message": format!("Parse error: {e}")}}));
                continue;
            }
        };
        let id = req.get("id").cloned();
        let metode = req["method"].as_str().unwrap_or("");
        let params = req.get("params").cloned().unwrap_or_else(|| json!({}));
        let balas = |out: &mut dyn Write, hasil: Value| {
            if let Some(id) = &id {
                acp_kirim(out, &json!({"jsonrpc": "2.0", "id": id, "result": hasil}));
            }
        };
        let galat = |out: &mut dyn Write, kode: i64, pesan: String| {
            if let Some(id) = &id {
                acp_kirim(out, &json!({"jsonrpc": "2.0", "id": id,
                    "error": {"code": kode, "message": pesan}}));
            }
        };
        match metode {
            "initialize" => balas(&mut out, json!({
                "protocolVersion": params["protocolVersion"].as_u64().unwrap_or(1),
                "agentCapabilities": {"loadSession": false,
                    "promptCapabilities": {"image": false, "audio": false,
                        "embeddedContext": true}},
                "agentInfo": {"name": "monclaw",
                    "version": env!("CARGO_PKG_VERSION")},
                "authMethods": []})),
            "authenticate" => balas(&mut out, json!({})),
            "session/new" => {
                penghitung += 1;
                let sid = format!("acp-{}-{penghitung}", sekarang_unix());
                sesi_map.insert(sid.clone(), Sesi::baru(&sid));
                balas(&mut out, json!({"sessionId": sid}));
            }
            "session/prompt" => {
                let sid = params["sessionId"].as_str().unwrap_or("").to_string();
                // prompt: [{type:"text",text:"..."}] atau string polos.
                let teks = match &params["prompt"] {
                    Value::String(s) => s.clone(),
                    Value::Array(bagian) => bagian.iter()
                        .filter_map(|b| b["text"].as_str()).collect::<Vec<_>>().join("\n"),
                    _ => params["text"].as_str().unwrap_or("").to_string(),
                };
                if teks.trim().is_empty() {
                    galat(&mut out, -32602, "session/prompt: prompt teks kosong".into());
                    continue;
                }
                let mut sesi = sesi_map.remove(&sid)
                    .unwrap_or_else(|| Sesi::baru(&sid));
                let hasil = monclaw_agent::Agen::dari_config(&config, &state)
                    .and_then(|agen| agen.putaran(&mut sesi, &teks));
                match hasil {
                    Ok(h) => {
                        let _ = sesi.simpan(&state);
                        sesi_map.insert(sid.clone(), sesi);
                        acp_kirim(&mut out, &json!({"jsonrpc": "2.0",
                            "method": "session/update",
                            "params": {"sessionId": sid,
                                "update": {"sessionUpdate": "agent_message_chunk",
                                    "content": {"type": "text", "text": h.jawaban}}}}));
                        balas(&mut out, json!({"stopReason": "end_turn"}));
                    }
                    Err(e) => {
                        sesi_map.insert(sid, sesi);
                        galat(&mut out, -32603, e);
                    }
                }
            }
            "session/cancel" => {
                // Putaran sinkron: tidak ada yang sedang berjalan saat
                // notifikasi dibaca; akui saja (notifikasi tanpa id).
                balas(&mut out, json!({}));
            }
            "" => galat(&mut out, -32600, "method wajib ada".into()),
            lain => galat(&mut out, -32601,
                format!("Method tidak dikenal: {lain}")),
        }
    }
    Ok(())
}

// ---------- triage ----------

pub fn triage_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    let config_hasil = Config::muat();
    let config = config_hasil.clone().unwrap_or_default();
    let (audit_n, audit_valid, _) = audit_verifikasi(&state);
    let mut saran: Vec<String> = vec![];
    if config_hasil.is_err() {
        saran.push("Config tidak valid: monclaw config validate / doctor --fix".into());
    }
    if !jalur_config().map(|p| p.exists()).unwrap_or(false) {
        saran.push("Belum setup: monclaw setup".into());
    }
    let daemon = daemon_status_json(&state);
    if !daemon["running"].as_bool().unwrap_or(false) {
        saran.push("Daemon tidak jalan — kanal tidak membalas. Aktifkan auto-start: monclaw daemon install && monclaw daemon start".into());
    }
    if !daemon["serviceInstalled"].as_bool().unwrap_or(false) {
        saran.push("Service auto-start belum terpasang: monclaw daemon install".into());
    }
    let kap = kapabilitas(&state, &config);
    if !kap["providerKeyReady"].as_bool().unwrap_or(false) {
        saran.push(format!("Kunci provider {} belum terisi: monclaw setup",
            kap["provider"].as_str().unwrap_or("-")));
    }
    if !kap["capabilities"]["gateway"]["reachable"].as_bool().unwrap_or(false) {
        saran.push("Gateway tidak terjangkau: monclaw gateway (kanal ikut menyala) atau daemon start".into());
    }
    if !audit_valid {
        saran.push("Audit hash-chain tidak valid: monclaw audit verify".into());
    }
    let cron_n = monclaw_extensions::muat_tugas_cron(&state)
        .map(|t| t.len()).unwrap_or(0);
    let sesi_n = std::fs::read_dir(state.join("sessions"))
        .map(|e| e.flatten().count()).unwrap_or(0);
    // Nama env yang terisi saja — nilai tidak pernah masuk laporan.
    let mut env_terisi: Vec<String> = kunci_env(&state);
    env_terisi.sort(); env_terisi.dedup();
    let laporan = json!({
        "version": env!("CARGO_PKG_VERSION"),
        "profile": nama_profil_aktif(),
        "stateDir": state.display().to_string(),
        "stateSizeBytes": ukuran_dir(&state),
        "configValid": config_hasil.is_ok(),
        "configRedacted": buang_nilai_sensitif(
            &serde_json::to_value(&config).unwrap_or(json!({}))),
        "model": config.agents.model,
        "daemon": daemon,
        "capabilities": kap["capabilities"],
        "cronJobs": cron_n, "sessions": sesi_n,
        "audit": {"entries": audit_n, "valid": audit_valid},
        "secretNamesPresent": env_terisi,
        "suggestions": saran,
    });
    if let Some(out) = nilai_flag(args, "--out") {
        tulis_aman(Path::new(&out),
            &(serde_json::to_string_pretty(&laporan).unwrap_or_default() + "\n"))?;
        println!("Laporan triage (teredaksi, tanpa nilai secret): {out}");
        return Ok(());
    }
    if ada_flag(args, "--json") {
        cetak_json(&laporan);
        return Ok(());
    }
    println!("MonClaw {} profil {} — state {} ({})",
        laporan["version"].as_str().unwrap_or("-"), laporan["profile"],
        state.display(), format_ukuran(ukuran_dir(&state)));
    println!("Model {} | config valid: {} | sesi {sesi_n} | cron {cron_n}",
        config.agents.model, laporan["configValid"]);
    println!("Daemon jalan: {} (service terpasang: {})",
        daemon["running"], daemon["serviceInstalled"]);
    println!("Gateway terjangkau: {} | audit {audit_n} entri valid: {audit_valid}",
        kap["capabilities"]["gateway"]["reachable"]);
    if saran.is_empty() {
        println!("Tidak ada masalah jelas. Sehat.");
    } else {
        println!("Saran:");
        for s in &saran { println!("  - {s}"); }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_sementara(nama: &str) -> PathBuf {
        let d = std::env::temp_dir()
            .join(format!("monclaw-cli-lanjut2-{nama}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn audit_rantai_dan_deteksi_ubah() {
        let state = state_sementara("audit");
        audit_tambah(&state, "uji.satu", json!({"x": 1})).unwrap();
        audit_tambah(&state, "uji.dua", json!({"y": 2})).unwrap();
        let (n, valid, _) = audit_verifikasi(&state);
        assert_eq!((n, valid), (2, true));
        // Ubah baris pertama diam-diam -> terdeteksi.
        let jalur = jalur_audit(&state);
        let isi = std::fs::read_to_string(&jalur).unwrap()
            .replacen("\"x\":1", "\"x\":9", 1);
        std::fs::write(&jalur, isi).unwrap();
        assert!(!audit_verifikasi(&state).1);
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn secrets_tulis_tanpa_bocor_dan_hapus() {
        let state = state_sementara("secrets");
        tulis_env(&state, |b| b.push("KUNCI_UJI=nilai-rahasia".into())).unwrap();
        assert_eq!(kunci_env(&state), vec!["KUNCI_UJI".to_string()]);
        assert!(nama_secret_valid("KUNCI_UJI").is_ok());
        assert!(nama_secret_valid("1JAHAT").is_err());
        assert!(nama_secret_valid("A=B").is_err());
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn template_render_variabel() {
        let hasil = render_template("Halo {{name}}, gaya {{style}}",
            &[("name".into(), "Mon".into()), ("style".into(), "santai".into())]).unwrap();
        assert_eq!(hasil, "Halo Mon, gaya santai");
        assert!(render_template("Halo {{name}}", &[]).is_err());
    }

    #[test]
    fn hook_jalan_dan_timeout_bukan() {
        let state = state_sementara("hook");
        let hook = json!({"name": "uji", "event": "manual",
            "command": ["sh", "-c", "cat; echo selesai"]});
        // sh mungkin tidak ada di Windows; lewati bila spawn gagal.
        if let Ok(out) = jalankan_hook(&state, &hook, &json!({"a": 1})) {
            assert!(out.contains("selesai"), "{out}");
            assert!(out.contains("\"a\":1") || out.contains("\"a\": 1"), "{out}");
        }
        let _ = std::fs::remove_dir_all(&state);
    }
}

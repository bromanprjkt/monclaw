//! Perintah user-facing tambahan setara CLI OpenClaw: dashboard, health,
//! sessions, agents, backup, reset, message, completion, config get/set.

use monclaw_core::*;
use std::io::Read;
use std::time::Duration;

pub fn dashboard_cmd() -> Hasil<()> {
    let c = Config::muat()?;
    let url = format!("http://{}:{}/", c.gateway.host, c.gateway.port);
    println!("Control UI: {url}");
    println!("Jalankan gateway dulu bila belum: monclaw gateway");
    #[cfg(target_os = "linux")]
    let _ = std::process::Command::new("xdg-open").arg(&url).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(&url).spawn();
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", &url]).spawn();
    Ok(())
}

pub fn health_cmd() -> Hasil<()> {
    let c = Config::muat()?;
    let url = format!("http://{}:{}/health", c.gateway.host, c.gateway.port);
    let resp = agen_http(&url, Some(Duration::from_secs(5))).get(&url).call()
        .map_err(|e| format!("Gateway tidak terjangkau di {url}: {e}. Jalankan: monclaw gateway"))?;
    let mut isi = String::new();
    resp.into_reader().read_to_string(&mut isi).map_err(|e| e.to_string())?;
    println!("{isi}");
    Ok(())
}

pub fn sessions_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    match args.first().map(|s| s.as_str()) {
        Some("list") | None => {
            let dir = state.join("sessions");
            let mut ada = false;
            if let Ok(entri) = std::fs::read_dir(&dir) {
                for e in entri.flatten() {
                    let nama = e.file_name().to_string_lossy().to_string();
                    if let Some(id) = nama.strip_suffix(".json") {
                        let s = Sesi::muat(&state, id);
                        println!("{id:<24} {} pesan", s.messages.len());
                        ada = true;
                    }
                }
            }
            if !ada { println!("Belum ada sesi. Mulai: monclaw agent \"halo\""); }
            Ok(())
        }
        Some(lain) => Err(format!("Sub-perintah sessions tidak dikenal: {lain} (list)")),
    }
}

pub fn agents_cmd(args: &[String]) -> Hasil<()> {
    let c = Config::muat()?;
    match args.first().map(|s| s.as_str()) {
        Some("list") | None => {
            let nama = c.lain.get("agent_name").and_then(|v| v.as_str()).unwrap_or("utama");
            println!("{nama:<16} model {} workspace {}",
                c.agents.model,
                c.agents.workspace.as_deref().unwrap_or("-"));
            for m in &c.agents.fallback_models { println!("  cadangan: {m}"); }
            Ok(())
        }
        Some(lain) => Err(format!("Sub-perintah agents tidak dikenal: {lain} (list)")),
    }
}

pub fn backup_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    match args.first().map(|s| s.as_str()) {
        Some("create") | None => {
            let tujuan = args.get(1).cloned()
                .unwrap_or_else(|| format!("monclaw-backup-{}.tar.gz", sekarang_unix()));
            let induk = state.parent().map(|p| p.to_path_buf()).unwrap_or_default();
            let nama = state.file_name().map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| ".monclaw".into());
            let status = std::process::Command::new("tar")
                .args(["-czf", &tujuan, "-C"]).arg(&induk).arg(&nama)
                .status().map_err(|e| format!("tar: {e}"))?;
            if !status.success() { return Err("Backup gagal.".into()); }
            println!("Backup dibuat: {tujuan} (berisi kredensial .env — simpan aman)");
            Ok(())
        }
        Some(lain) => Err(format!("Sub-perintah backup tidak dikenal: {lain} (create [berkas])")),
    }
}

pub fn reset_cmd(args: &[String]) -> Hasil<()> {
    if !args.iter().any(|a| a == "--force" || a == "--yes") {
        return Err("Reset menghapus config+kredensial+sesi profil aktif. \
                    Ulangi dengan --force bila yakin (workspace dipertahankan).".into());
    }
    let state = direktori_state()?;
    for nama in ["monclaw.json", ".env"] {
        let _ = std::fs::remove_file(state.join(nama));
    }
    let _ = std::fs::remove_dir_all(state.join("sessions"));
    println!("Config, kredensial, dan sesi direset. Jalankan: monclaw setup");
    Ok(())
}

pub fn message_cmd(args: &[String]) -> Hasil<()> {
    // message send --channel telegram --target <id> <teks...>
    let mut kanal = String::new();
    let mut tujuan = String::new();
    let mut teks: Vec<String> = vec![];
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "send" => {}
            "--channel" => { i += 1; kanal = args.get(i).cloned().unwrap_or_default(); }
            "--target" | "--to" => { i += 1; tujuan = args.get(i).cloned().unwrap_or_default(); }
            lain => teks.push(lain.to_string()),
        }
        i += 1;
    }
    if kanal.is_empty() || tujuan.is_empty() || teks.is_empty() {
        return Err("Penggunaan: monclaw message send --channel telegram --target <id> <teks...>".into());
    }
    let k = monclaw_channels::kanal_dari_env(&kanal)?;
    println!("Terkirim, id: {}", k.kirim(&tujuan, &teks.join(" "))?);
    Ok(())
}

pub fn completion_cmd(args: &[String]) -> Hasil<()> {
    let shell = args.first().map(|s| s.as_str()).unwrap_or("bash");
    let perintah = "setup onboard configure update agent gateway daemon status doctor health dashboard config models profile memory tools channels plugins skills cron mcp migrate subagent sessions agents backup reset message completion";
    match shell {
        "bash" => println!("complete -W \"{perintah}\" monclaw"),
        "zsh" => println!("#compdef monclaw\n_arguments '1:perintah:({perintah})'"),
        "fish" => {
            for p in perintah.split(' ') { println!("complete -c monclaw -n '__fish_use_subcommand' -a {p}"); }
        }
        lain => return Err(format!("Shell tidak dikenal: {lain} (bash|zsh|fish)")),
    }
    Ok(())
}

/// config get/set/unset/validate/file di atas JSON config (jalur titik).
pub fn config_lanjut(args: &[String]) -> Option<Hasil<()>> {
    let sub = args.first().map(|s| s.as_str())?;
    if !matches!(sub, "get" | "set" | "unset" | "validate" | "file") { return None; }
    Some((|| {
        let jalur = jalur_config()?;
        match sub {
            "file" => { println!("{}", jalur.display()); Ok(()) }
            "validate" => { Config::muat()?; println!("Config valid: {}", jalur.display()); Ok(()) }
            "get" => {
                let kunci = args.get(1).ok_or("Penggunaan: monclaw config get <kunci.titik>")?;
                let isi = std::fs::read_to_string(&jalur).unwrap_or_else(|_| "{}".into());
                let v: serde_json::Value = serde_json::from_str(&isi).map_err(|e| e.to_string())?;
                let mut kini = &v;
                for bagian in kunci.split('.') {
                    kini = kini.get(bagian).ok_or_else(|| format!("Kunci tidak ditemukan: {kunci}"))?;
                }
                println!("{}", serde_json::to_string_pretty(kini).unwrap());
                Ok(())
            }
            "set" | "unset" => {
                let kunci = args.get(1).ok_or("Penggunaan: monclaw config set <kunci.titik> <nilai>")?;
                let isi = std::fs::read_to_string(&jalur).unwrap_or_else(|_| "{}".into());
                let mut v: serde_json::Value = serde_json::from_str(&isi).map_err(|e| e.to_string())?;
                let bagian: Vec<&str> = kunci.split('.').collect();
                let mut kini = &mut v;
                for b in &bagian[..bagian.len() - 1] {
                    if !kini.get(b).map(|x| x.is_object()).unwrap_or(false) {
                        kini[*b] = serde_json::json!({});
                    }
                    kini = &mut kini[*b];
                }
                let akhir = bagian[bagian.len() - 1];
                if sub == "unset" {
                    if let Some(obj) = kini.as_object_mut() { obj.remove(akhir); }
                } else {
                    let mentah = args.get(2).ok_or("Nilai wajib: monclaw config set <kunci> <nilai>")?;
                    kini[akhir] = serde_json::from_str(mentah)
                        .unwrap_or_else(|_| serde_json::json!(mentah));
                }
                tulis_aman(&jalur, &(serde_json::to_string_pretty(&v).unwrap() + "\n"))?;
                println!("{kunci} {}", if sub == "set" { "diatur" } else { "dihapus" });
                Ok(())
            }
            _ => unreachable!(),
        }
    })())
}

pub fn transcripts_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    match args.first().map(|s| s.as_str()) {
        Some("list") | None => sessions_cmd(&["list".into()]),
        Some("show") => {
            let id = args.get(1).ok_or("Penggunaan: monclaw transcripts show <sesi>")?;
            let s = Sesi::muat(&state, id);
            if s.messages.is_empty() { return Err(format!("Sesi {id} kosong/tidak ditemukan")); }
            for m in &s.messages { println!("{:?}: {}", m.role, m.content); }
            Ok(())
        }
        Some(lain) => Err(format!("Sub-perintah transcripts tidak dikenal: {lain} (list|show)")),
    }
}

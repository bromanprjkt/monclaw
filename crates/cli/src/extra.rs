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

/// Sesi yang benar-benar ada di disk. `Sesi::muat` sengaja
/// mengembalikan sesi kosong untuk id baru (jalur agen), jadi
/// show/delete/export wajib memeriksa berkasnya dulu supaya tidak
/// berpura-pura sesi kosong itu ada.
fn sesi_ada(state: &std::path::Path, id: &str) -> Hasil<Sesi> {
    let jalur = Sesi::jalur(state, id);
    if !jalur.is_file() {
        return Err(format!(
            "Sesi {id} tidak ditemukan ({}). Lihat: monclaw sessions list",
            jalur.display()));
    }
    let isi = std::fs::read_to_string(&jalur)
        .map_err(|e| format!("Baca {}: {e}", jalur.display()))?;
    serde_json::from_str(&isi)
        .map_err(|e| format!("Sesi {id} rusak ({}): {e}", jalur.display()))
}

fn peran_teks(peran: &Peran) -> &'static str {
    match peran {
        Peran::System => "system", Peran::User => "user",
        Peran::Assistant => "assistant", Peran::Tool => "tool",
    }
}

pub(crate) fn sesi_ke_markdown(sesi: &Sesi) -> String {
    let mut hasil = format!("# Sesi {}\n\nDibuat (unix): {}\nPesan: {}\n",
        sesi.id, sesi.created_at, sesi.messages.len());
    for m in &sesi.messages {
        hasil.push_str(&format!("\n## {}\n\n{}\n", peran_teks(&m.role), m.content));
        for tc in &m.tool_calls {
            hasil.push_str(&format!("\n- tool call `{}`: {}\n", tc.name, tc.arguments));
        }
    }
    hasil
}

pub fn sessions_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");
    let sisa = if args.is_empty() { &[][..] } else { &args[1..] };
    let json = sisa.iter().any(|a| a == "--json");
    match sub {
        "list" | "ls" => {
            let dir = state.join("sessions");
            let mut daftar: Vec<(String, usize, u64)> = vec![];
            if let Ok(entri) = std::fs::read_dir(&dir) {
                for e in entri.flatten() {
                    let nama = e.file_name().to_string_lossy().to_string();
                    if let Some(id) = nama.strip_suffix(".json") {
                        let s = Sesi::muat(&state, id);
                        daftar.push((id.to_string(), s.messages.len(), s.created_at));
                    }
                }
            }
            daftar.sort();
            if json {
                println!("{}", serde_json::json!({"sessions": daftar.iter()
                    .map(|(id, n, dibuat)| serde_json::json!(
                        {"id": id, "messages": n, "createdAt": dibuat}))
                    .collect::<Vec<_>>()}));
                return Ok(());
            }
            if daftar.is_empty() { println!("Belum ada sesi. Mulai: monclaw agent \"halo\""); }
            for (id, n, _) in &daftar { println!("{id:<24} {n} pesan"); }
            Ok(())
        }
        "show" | "get" => {
            let id = sisa.iter().find(|a| !a.starts_with("--"))
                .ok_or("Penggunaan: monclaw sessions show <id> [--json]")?;
            let sesi = sesi_ada(&state, id)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&sesi)
                    .map_err(|e| e.to_string())?);
                return Ok(());
            }
            println!("Sesi {} (dibuat unix {}, {} pesan)",
                sesi.id, sesi.created_at, sesi.messages.len());
            for m in &sesi.messages {
                println!("\n[{}] {}", peran_teks(&m.role), m.content);
                for tc in &m.tool_calls {
                    println!("  tool call {}: {}", tc.name, tc.arguments);
                }
            }
            Ok(())
        }
        "delete" | "rm" | "remove" => {
            let id = sisa.iter().find(|a| !a.starts_with("--"))
                .ok_or("Penggunaan: monclaw sessions delete <id> --force")?;
            // Pastikan ada dulu supaya pesan galatnya jujur, bukan
            // soal --force untuk sesi yang memang tidak ada.
            let sesi = sesi_ada(&state, id)?;
            if !sisa.iter().any(|a| a == "--force" || a == "--yes") {
                return Err(format!(
                    "Menghapus sesi {} ({} pesan) permanen. Ulangi dengan --force.",
                    sesi.id, sesi.messages.len()));
            }
            let jalur = Sesi::jalur(&state, id);
            std::fs::remove_file(&jalur)
                .map_err(|e| format!("Hapus {}: {e}", jalur.display()))?;
            crate::lanjut::audit(&state, "sessions.delete",
                serde_json::json!({"id": sesi.id, "messages": sesi.messages.len()}));
            println!("Sesi {} dihapus ({} pesan).", sesi.id, sesi.messages.len());
            Ok(())
        }
        "export" => {
            // sessions export <id> [--format json|md] [--out berkas] [--force]
            let mut id: Option<String> = None;
            let mut format = "json".to_string();
            let mut out: Option<String> = None;
            let mut paksa = false;
            let mut i = 0;
            while i < sisa.len() {
                match sisa[i].as_str() {
                    "--format" => { i += 1;
                        format = sisa.get(i).cloned().ok_or("--format butuh json|md")?; }
                    "--out" | "-o" => { i += 1;
                        out = Some(sisa.get(i).cloned().ok_or("--out butuh jalur")?); }
                    "--force" | "--yes" => paksa = true,
                    "--json" => format = "json".into(),
                    "--md" | "--markdown" => format = "md".into(),
                    lain if lain.starts_with("--format=") =>
                        format = lain["--format=".len()..].to_string(),
                    lain if lain.starts_with("--out=") =>
                        out = Some(lain["--out=".len()..].to_string()),
                    lain if lain.starts_with("--") =>
                        return Err(format!("Argumen sessions export tidak dikenal: {lain}")),
                    lain => {
                        if id.is_some() {
                            return Err("sessions export hanya satu id sesi".into());
                        }
                        id = Some(lain.to_string());
                    }
                }
                i += 1;
            }
            let id = id.ok_or(
                "Penggunaan: monclaw sessions export <id> [--format json|md] [--out berkas]")?;
            let sesi = sesi_ada(&state, &id)?;
            let isi = match format.as_str() {
                "json" => serde_json::to_string_pretty(&sesi)
                    .map_err(|e| e.to_string())? + "\n",
                "md" | "markdown" => sesi_ke_markdown(&sesi),
                lain => return Err(format!("Format export tidak dikenal: {lain} (json|md)")),
            };
            match out {
                Some(jalur) => {
                    let p = std::path::Path::new(&jalur);
                    if p.exists() && !paksa {
                        return Err(format!(
                            "{jalur} sudah ada; ulangi dengan --force untuk menimpa."));
                    }
                    tulis_aman(p, &isi)?;
                    println!("Sesi {} diekspor ({format}) ke {jalur} ({} pesan).",
                        sesi.id, sesi.messages.len());
                    Ok(())
                }
                None => { print!("{isi}"); Ok(()) }
            }
        }
        lain => Err(format!(
            "Sub-perintah sessions tidak dikenal: {lain} (list|show|delete|export)")),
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

const PENGGUNAAN_MESSAGE: &str = "\
Penggunaan:
  monclaw message send --channel <kanal> --target <id> <teks...>
  monclaw message send --channel <kanal> --target <id> --media <berkas> [--caption <teks>]
  monclaw message react --channel <kanal> --target <id> --message-id <id> --emoji <emoji>
  monclaw message edit --channel <kanal> --target <id> --message-id <id> <teks baru...>
  monclaw message delete --channel <kanal> --target <id> --message-id <id>
Tambah --json untuk keluaran JSON. Teks yang diawali -- pisahkan dengan -- .";

pub fn message_cmd(args: &[String]) -> Hasil<()> {
    // Sub-perintah opsional demi kompatibilitas lama
    // (`message --channel x --target y teks` = send).
    let (aksi, sisa): (&str, &[String]) = match args.first().map(|s| s.as_str()) {
        Some("send") => ("send", &args[1..]),
        Some("react" | "reaction") => ("react", &args[1..]),
        Some("edit") => ("edit", &args[1..]),
        Some("delete" | "remove" | "hapus") => ("delete", &args[1..]),
        Some(lain) if !lain.starts_with("--") => {
            return Err(format!("Sub-perintah message tidak dikenal: {lain}\n{PENGGUNAAN_MESSAGE}"));
        }
        _ => ("send", args),
    };
    let mut kanal = String::new();
    let mut tujuan = String::new();
    let mut media: Option<String> = None;
    let mut caption: Option<String> = None;
    let mut id_pesan = String::new();
    let mut emoji = String::new();
    let mut json = false;
    let mut teks: Vec<String> = vec![];
    let mut i = 0;
    let mut hanya_teks = false;
    while i < sisa.len() {
        let a = &sisa[i];
        if hanya_teks { teks.push(a.clone()); i += 1; continue; }
        // Nilai flag: --nama nilai atau --nama=nilai.
        let (nama_flag, nilai_inline) = match a.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v.to_string())),
            _ => (a.as_str(), None),
        };
        let ambil_nilai = |i: &mut usize| -> Hasil<String> {
            if let Some(v) = &nilai_inline { return Ok(v.clone()); }
            *i += 1;
            sisa.get(*i).cloned()
                .ok_or_else(|| format!("{nama_flag} butuh nilai\n{PENGGUNAAN_MESSAGE}"))
        };
        match nama_flag {
            "--" => hanya_teks = true,
            "--channel" => kanal = ambil_nilai(&mut i)?,
            "--target" | "--to" => tujuan = ambil_nilai(&mut i)?,
            "--media" | "--file" => media = Some(ambil_nilai(&mut i)?),
            "--caption" => caption = Some(ambil_nilai(&mut i)?),
            "--message-id" | "--message" | "--id" => id_pesan = ambil_nilai(&mut i)?,
            "--emoji" => emoji = ambil_nilai(&mut i)?,
            "--text" => teks.push(ambil_nilai(&mut i)?),
            "--json" => json = true,
            lain if lain.starts_with("--") => {
                return Err(format!("Argumen message tidak dikenal: {lain}\n{PENGGUNAAN_MESSAGE}"));
            }
            _ => teks.push(a.clone()),
        }
        i += 1;
    }
    if kanal.is_empty() || tujuan.is_empty() {
        return Err(format!("--channel dan --target wajib.\n{PENGGUNAAN_MESSAGE}"));
    }
    let teks = teks.join(" ");
    let lapor = |id_hasil: &str, pesan_manusia: String| {
        if json {
            println!("{}", serde_json::json!({"ok": true, "action": aksi,
                "channel": kanal, "target": tujuan, "messageId": id_hasil}));
        } else {
            println!("{pesan_manusia}");
        }
    };
    match aksi {
        "send" => {
            if let Some(jalur_media) = &media {
                let jalur = std::path::Path::new(jalur_media);
                if !jalur.is_file() {
                    return Err(format!("Berkas media tidak ditemukan: {jalur_media}"));
                }
                if caption.is_some() && !teks.trim().is_empty() {
                    return Err("Caption ganda: pakai --caption atau teks posisional, bukan keduanya.".into());
                }
                let caption_akhir = caption.as_deref()
                    .or(if teks.trim().is_empty() { None } else { Some(teks.as_str()) });
                let k = monclaw_channels::kanal_dari_env(&kanal)?;
                let id = k.kirim_media(&tujuan, jalur, caption_akhir)?;
                lapor(&id, format!("Media terkirim, id: {id}"));
            } else {
                if caption.is_some() {
                    return Err("--caption hanya untuk kiriman --media.".into());
                }
                if teks.trim().is_empty() {
                    return Err(format!("Teks pesan kosong.\n{PENGGUNAAN_MESSAGE}"));
                }
                let k = monclaw_channels::kanal_dari_env(&kanal)?;
                let id = k.kirim(&tujuan, &teks)?;
                lapor(&id, format!("Terkirim, id: {id}"));
            }
            Ok(())
        }
        "react" => {
            let emoji_akhir = if !emoji.is_empty() { emoji.clone() } else { teks.clone() };
            if id_pesan.is_empty() || emoji_akhir.trim().is_empty() {
                return Err(format!("--message-id dan --emoji wajib untuk react.\n{PENGGUNAAN_MESSAGE}"));
            }
            let k = monclaw_channels::kanal_dari_env(&kanal)?;
            k.reaksi(&tujuan, &id_pesan, emoji_akhir.trim())?;
            lapor(&id_pesan, format!("Reaksi {} terkirim ke pesan {id_pesan}.", emoji_akhir.trim()));
            Ok(())
        }
        "edit" => {
            if id_pesan.is_empty() || teks.trim().is_empty() {
                return Err(format!("--message-id dan teks baru wajib untuk edit.\n{PENGGUNAAN_MESSAGE}"));
            }
            let k = monclaw_channels::kanal_dari_env(&kanal)?;
            k.sunting(&tujuan, &id_pesan, &teks)?;
            lapor(&id_pesan, format!("Pesan {id_pesan} disunting."));
            Ok(())
        }
        "delete" => {
            if id_pesan.is_empty() {
                return Err(format!("--message-id wajib untuk delete.\n{PENGGUNAAN_MESSAGE}"));
            }
            let k = monclaw_channels::kanal_dari_env(&kanal)?;
            k.hapus(&tujuan, &id_pesan)?;
            lapor(&id_pesan, format!("Pesan {id_pesan} dihapus."));
            Ok(())
        }
        _ => unreachable!(),
    }
}

pub fn completion_cmd(args: &[String]) -> Hasil<()> {
    let shell = args.first().map(|s| s.as_str()).unwrap_or("bash");
    let perintah = "setup onboard configure update agent chat tui gateway daemon status doctor health dashboard config models profile memory tools channels plugins skills cron mcp migrate subagent sessions agents backup reset message completion nodes devices pair qr acp infer capability templates database storage hooks secrets audit triage logs security uninstall transcripts docs";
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sesi_ada_dan_export_markdown() {
        let state = std::env::temp_dir()
            .join(format!("monclaw-cli-extra-sesi-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&state);
        std::fs::create_dir_all(&state).unwrap();
        // Id yang belum ada: galat jujur, bukan sesi kosong palsu.
        assert!(sesi_ada(&state, "belum-ada").is_err());
        let mut sesi = Sesi::baru("uji");
        sesi.messages.push(Pesan::pengguna("halo"));
        sesi.messages.push(Pesan::asisten("hai juga"));
        sesi.simpan(&state).unwrap();
        let dimuat = sesi_ada(&state, "uji").unwrap();
        assert_eq!(dimuat.messages.len(), 2);
        let md = sesi_ke_markdown(&dimuat);
        assert!(md.contains("# Sesi uji"));
        assert!(md.contains("## user\n\nhalo"));
        assert!(md.contains("## assistant\n\nhai juga"));
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn message_validasi_tanpa_jaringan() {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // Sub-perintah & flag tidak dikenal, argumen wajib hilang,
        // media tidak ada: semua gagal sebelum menyentuh jaringan.
        assert!(message_cmd(&v(&["loncat"])).is_err());
        assert!(message_cmd(&v(&["send", "--channel", "telegram"])).is_err());
        assert!(message_cmd(&v(&["send", "--channel", "telegram",
            "--target", "1", "--aneh", "x"])).is_err());
        assert!(message_cmd(&v(&["send", "--channel", "telegram",
            "--target", "1", "--media", "/tidak/ada/berkas.png"])).is_err());
        assert!(message_cmd(&v(&["react", "--channel", "telegram",
            "--target", "1"])).is_err());
        assert!(message_cmd(&v(&["edit", "--channel", "telegram",
            "--target", "1", "--message-id", "9"])).is_err());
        assert!(message_cmd(&v(&["delete", "--channel", "telegram",
            "--target", "1"])).is_err());
    }
}

//! `monclaw update`: periksa & pasang rilis terbaru dari GitHub Releases
//! bromanprjkt/monclaw. Aset: monclaw-<tag>-<target>.tar.gz (+ .sha256),
//! Windows .zip. Verifikasi SHA-256 wajib bila berkas checksum ada.

use monclaw_core::*;
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

const REPO: &str = "bromanprjkt/monclaw";

pub fn target_saat_ini() -> Option<&'static str> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
        ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
        ("macos", "x86_64") => "x86_64-apple-darwin",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        ("windows", "x86_64") => "x86_64-pc-windows-msvc",
        _ => return None,
    })
}

fn urai_versi(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches('v').split(['.', '-'])
        .map(|p| p.parse().unwrap_or(0)).collect()
}
pub fn lebih_baru(terbaru: &str, saat_ini: &str) -> bool {
    urai_versi(terbaru) > urai_versi(saat_ini)
}

fn unduh(url: &str) -> Hasil<Vec<u8>> {
    let resp = agen_http(url, Some(Duration::from_secs(120))).get(url)
        .set("User-Agent", "monclaw-update").call()
        .map_err(|e| format!("Unduh {url}: {e}"))?;
    let mut buf = Vec::new();
    resp.into_reader().read_to_end(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}

pub fn versi_terbaru() -> Hasil<String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let isi = unduh(&url)?;
    let v: serde_json::Value = serde_json::from_slice(&isi)
        .map_err(|e| format!("Respons GitHub tidak valid: {e}"))?;
    v.get("tag_name").and_then(|t| t.as_str()).map(|s| s.to_string())
        .ok_or_else(|| "Rilis terbaru tidak ditemukan di GitHub.".into())
}

pub fn update_cmd(args: &[String]) -> Hasil<()> {
    let mut cek_saja = false;
    let mut tanpa_restart = false;
    let mut versi_pilihan: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--check" => cek_saja = true,
            "--no-restart" => tanpa_restart = true,
            "--yes" | "-y" => {}
            "--version" => { i += 1; versi_pilihan = args.get(i).cloned(); }
            "--help" | "-h" => {
                println!("Penggunaan: monclaw update [--check] [--version vX.Y.Z] [--no-restart]\n\
                          Periksa/pasang rilis terbaru dari github.com/{REPO}/releases.\n\
                          --check hanya memeriksa tanpa memasang.\n\
                          Daemon yang jalan direstart otomatis setelah update; --no-restart melewatinya.");
                return Ok(());
            }
            lain if lain.starts_with("--version=") => {
                versi_pilihan = Some(lain.trim_start_matches("--version=").into());
            }
            lain => return Err(format!("Opsi update tidak dikenal: {lain}")),
        }
        i += 1;
    }
    let saat_ini = monclaw_core::VERSI;
    let eksplisit = versi_pilihan.is_some();
    let mut tag = match versi_pilihan { Some(v) => v, None => versi_terbaru()? };
    if !tag.starts_with('v') { tag = format!("v{tag}"); }
    println!("Versi terpasang: v{saat_ini}");
    println!("Versi rilis    : {tag}");
    if tag.trim_start_matches('v') == saat_ini || (!eksplisit && !lebih_baru(&tag, saat_ini)) {
        println!("Sudah versi terbaru.");
        return Ok(());
    }
    if cek_saja {
        println!("Jalankan `monclaw update` untuk memasang {tag}.");
        return Ok(());
    }
    let target = target_saat_ini()
        .ok_or_else(|| format!("Platform {}/{} belum didukung rilis biner; build dari sumber.",
            std::env::consts::OS, std::env::consts::ARCH))?;
    let ekstensi = if cfg!(windows) { "zip" } else { "tar.gz" };
    let arsip = format!("monclaw-{tag}-{target}.{ekstensi}");
    let base = format!("https://github.com/{REPO}/releases/download/{tag}");
    println!("Mengunduh {arsip}...");
    let data = unduh(&format!("{base}/{arsip}"))?;
    // Verifikasi checksum bila tersedia.
    if let Ok(checksum) = unduh(&format!("{base}/{arsip}.sha256")) {
        let diharapkan = String::from_utf8_lossy(&checksum)
            .split_whitespace().next().unwrap_or("").to_ascii_lowercase();
        let aktual = monclaw_providers::sigv4::sha256_hex(&data);
        if diharapkan.len() == 64 && diharapkan != aktual {
            return Err(format!("Checksum tidak cocok untuk {arsip}; pembaruan dibatalkan."));
        }
        println!("Checksum SHA-256 cocok.");
    }
    let tmp = std::env::temp_dir().join(format!("monclaw-update-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let jalur_arsip = tmp.join(&arsip);
    std::fs::write(&jalur_arsip, &data).map_err(|e| e.to_string())?;
    let status = if cfg!(windows) {
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command",
                &format!("Expand-Archive -Force '{}' '{}'",
                    jalur_arsip.display(), tmp.display())]).status()
    } else {
        std::process::Command::new("tar")
            .args(["-xzf"]).arg(&jalur_arsip).arg("-C").arg(&tmp).status()
    }.map_err(|e| format!("Ekstrak arsip: {e}"))?;
    if !status.success() { return Err("Ekstrak arsip rilis gagal.".into()); }
    let nama_bin = if cfg!(windows) { "monclaw.exe" } else { "monclaw" };
    let bin_baru = tmp.join(nama_bin);
    if !bin_baru.exists() { return Err(format!("{nama_bin} tidak ada di arsip rilis.")); }
    let bin_saat_ini: PathBuf = std::env::current_exe().map_err(|e| e.to_string())?;
    let cadangan = bin_saat_ini.with_extension("old");
    let _ = std::fs::remove_file(&cadangan);
    std::fs::rename(&bin_saat_ini, &cadangan)
        .map_err(|e| format!("Ganti biner lama {}: {e} (coba jalankan ulang install.sh)", bin_saat_ini.display()))?;
    match std::fs::copy(&bin_baru, &bin_saat_ini) {
        Ok(_) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&bin_saat_ini, std::fs::Permissions::from_mode(0o755));
            }
            let _ = std::fs::remove_file(&cadangan);
            let _ = std::fs::remove_dir_all(&tmp);
            println!("MonClaw {tag} terpasang di {}.", bin_saat_ini.display());
            if tanpa_restart {
                println!("Restart daemon dilewati (--no-restart); daemon lama masih memakai versi sebelumnya sampai direstart.");
            } else {
                println!("{}", crate::lanjut::restart_daemon_setelah_update());
            }
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::rename(&cadangan, &bin_saat_ini);
            Err(format!("Pasang biner baru gagal ({e}); versi lama dipulihkan."))
        }
    }
}

#[cfg(test)]
mod tes {
    use super::*;
    #[test]
    fn banding_versi() {
        assert!(lebih_baru("v0.2.0", "0.1.0"));
        assert!(lebih_baru("v0.1.1", "0.1.0"));
        assert!(!lebih_baru("v0.1.0", "0.1.0"));
        assert!(!lebih_baru("v0.0.9", "0.1.0"));
    }
}

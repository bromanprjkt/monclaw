//! Perintah CLI lanjutan 3: `logs`, `security audit`, `uninstall`.
//!
//! Catatan kejujuran implementasi:
//! - Log berkas yang benar-benar ditulis: `<state>/daemon.log`
//!   (fallback pidfile, launchd StandardOut/Error, skrip Windows) dan
//!   berkas apa pun di `<state>/logs/*.log`. Gateway/daemon foreground
//!   menulis ke terminal, BUKAN ke berkas; `logs/gateway.log` hanya
//!   dirujuk metode gateway `logs.tail` dan tidak ada penulisnya,
//!   jadi berkas itu hanya tampil bila memang ada isinya dari sumber
//!   lain. Service systemd menulis ke journal (lihat
//!   `monclaw daemon logs`), bukan berkas — `logs` tidak berpura-pura
//!   membaca journal.
//! - `security audit` hanya membaca; nilai secret tidak pernah
//!   dicetak (temuan hanya menyebut jalur kunci di config).
//! - `uninstall` tidak menghapus binary yang sedang berjalan dan
//!   tidak pernah menghapus workspace, termasuk saat `--purge-state`
//!   (workspace bawaan ada di dalam state dan dipertahankan).

use crate::lanjut::*;
use monclaw_core::*;
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

// ---------- logs ----------

/// Berkas log yang ada saat ini, urut stabil: daemon.log dulu, lalu
/// `<state>/logs/*.log` menurut nama.
pub(crate) fn kandidat_log(state: &Path) -> Vec<PathBuf> {
    let mut hasil = vec![];
    let daemon = state.join("daemon.log");
    if daemon.is_file() { hasil.push(daemon); }
    if let Ok(entri) = std::fs::read_dir(state.join("logs")) {
        let mut lain: Vec<PathBuf> = entri.flatten().map(|e| e.path())
            .filter(|p| p.is_file()
                && p.extension().map(|e| e == "log").unwrap_or(false))
            .collect();
        lain.sort();
        hasil.extend(lain);
    }
    hasil
}

/// Baca `n` baris terakhir berkas (blok mundur dari akhir, berkas
/// besar tidak dimuat utuh). Mengembalikan (teks, offset akhir berkas
/// untuk --follow). Teks diakhiri newline bila tidak kosong.
pub(crate) fn ekor_berkas(jalur: &Path, n: usize) -> Hasil<(String, u64)> {
    let mut berkas = std::fs::File::open(jalur)
        .map_err(|e| format!("Baca log {}: {e}", jalur.display()))?;
    let panjang = berkas.metadata().map_err(|e| e.to_string())?.len();
    if n == 0 || panjang == 0 { return Ok((String::new(), panjang)); }
    let mut sisa = panjang;
    let mut potongan: Vec<Vec<u8>> = vec![];
    let mut newline = 0usize;
    while sisa > 0 && newline <= n {
        let ambil = sisa.min(64 * 1024);
        let mulai = sisa - ambil;
        berkas.seek(SeekFrom::Start(mulai)).map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; ambil as usize];
        berkas.read_exact(&mut buf).map_err(|e| e.to_string())?;
        newline += buf.iter().filter(|b| **b == b'\n').count();
        potongan.push(buf);
        sisa = mulai;
    }
    potongan.reverse();
    let mentah: Vec<u8> = potongan.concat();
    let teks = String::from_utf8_lossy(&mentah);
    let baris: Vec<&str> = teks.lines().collect();
    let tampil = &baris[baris.len().saturating_sub(n)..];
    if tampil.is_empty() { return Ok((String::new(), panjang)); }
    Ok((tampil.join("\n") + "\n", panjang))
}

fn pesan_tidak_ada_log(state: &Path) -> String {
    format!(
        "Tidak ada berkas log yang bisa dibaca. Diperiksa:\n  {}\n  {} (dan *.log lain di folder itu)\n\
         Gateway/daemon yang jalan di foreground menulis log ke terminal, bukan berkas. \
         Service systemd menulis ke journal: `monclaw daemon logs` atau \
         `journalctl --user -u monclaw.service -f`. Log berkas (daemon.log) terisi bila daemon jalan \
         lewat fallback/launchd/Task Scheduler: `monclaw daemon install && monclaw daemon start`.",
        state.join("daemon.log").display(),
        state.join("logs/gateway.log").display())
}

pub fn logs_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    let mut baris_n: usize = 50;
    let mut ikuti = false;
    let mut berkas_paksa: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        match a.as_str() {
            "tail" => {}
            "--follow" | "-f" => ikuti = true,
            "--lines" | "-n" => {
                i += 1;
                let v = args.get(i).ok_or("--lines butuh angka")?;
                baris_n = v.parse().map_err(|_| format!("--lines bukan angka: {v}"))?;
            }
            "--file" => {
                i += 1;
                berkas_paksa = Some(PathBuf::from(
                    args.get(i).ok_or("--file butuh jalur")?));
            }
            lain if lain.starts_with("--lines=") => {
                let v = &lain["--lines=".len()..];
                baris_n = v.parse().map_err(|_| format!("--lines bukan angka: {v}"))?;
            }
            lain if lain.starts_with("--file=") => {
                berkas_paksa = Some(PathBuf::from(&lain["--file=".len()..]));
            }
            lain => return Err(format!(
                "Argumen logs tidak dikenal: {lain} (pakai [--lines N] [--follow] [--file jalur])")),
        }
        i += 1;
    }
    if baris_n > 1_000_000 {
        return Err("--lines terlalu besar (maks 1000000)".into());
    }
    let mut berkas: Vec<PathBuf> = match &berkas_paksa {
        Some(p) => vec![p.clone()],
        None => kandidat_log(&state),
    };
    if berkas.is_empty() && !ikuti {
        return Err(pesan_tidak_ada_log(&state));
    }
    if let Some(p) = &berkas_paksa {
        if !p.is_file() && !ikuti {
            return Err(format!("Berkas log {} tidak ditemukan.", p.display()));
        }
    }
    // offset per berkas untuk --follow.
    let mut offset: Vec<(PathBuf, u64)> = vec![];
    let stdout = std::io::stdout();
    for p in &berkas {
        if p.is_file() {
            eprintln!("==> {} <==", p.display());
            let (teks, akhir) = ekor_berkas(p, baris_n)?;
            print!("{teks}");
            let _ = stdout.lock().flush();
            offset.push((p.clone(), akhir));
        } else {
            eprintln!("Menunggu berkas log {} muncul… (Ctrl+C berhenti)", p.display());
            offset.push((p.clone(), 0));
        }
    }
    if berkas.is_empty() {
        eprintln!("Belum ada berkas log; menunggu… (Ctrl+C berhenti)\n{}",
            pesan_tidak_ada_log(&state));
    }
    if !ikuti { return Ok(()); }
    loop {
        std::thread::sleep(std::time::Duration::from_millis(400));
        // Berkas log baru yang muncul ikut diikuti (kecuali --file).
        if berkas_paksa.is_none() {
            for p in kandidat_log(&state) {
                if !offset.iter().any(|(q, _)| q == &p) {
                    eprintln!("==> {} <==", p.display());
                    let (teks, akhir) = ekor_berkas(&p, baris_n).unwrap_or_default();
                    print!("{teks}");
                    let _ = stdout.lock().flush();
                    offset.push((p, akhir));
                }
            }
        }
        for (p, posisi) in offset.iter_mut() {
            let Ok(meta) = std::fs::metadata(&**p) else { continue };
            let panjang = meta.len();
            if panjang < *posisi {
                eprintln!("==> {} terpotong/terotasi, mulai dari awal <==", p.display());
                *posisi = 0;
            }
            if panjang > *posisi {
                if let Ok(mut f) = std::fs::File::open(&**p) {
                    if f.seek(SeekFrom::Start(*posisi)).is_ok() {
                        let mut buf = Vec::new();
                        if f.read_to_end(&mut buf).is_ok() {
                            print!("{}", String::from_utf8_lossy(&buf));
                            let _ = stdout.lock().flush();
                            *posisi = panjang;
                        }
                    }
                }
            }
        }
        let _ = &mut berkas;
    }
}

// ---------- security audit ----------

#[derive(Debug, Clone)]
pub(crate) struct Temuan {
    pub id: &'static str,
    /// "ok" | "info" | "warn" | "critical"
    pub tingkat: &'static str,
    pub judul: String,
    pub detail: String,
    pub perbaikan: String,
}

fn temuan(id: &'static str, tingkat: &'static str, judul: impl Into<String>,
          detail: impl Into<String>, perbaikan: impl Into<String>) -> Temuan {
    Temuan { id, tingkat, judul: judul.into(), detail: detail.into(),
             perbaikan: perbaikan.into() }
}

#[cfg(unix)]
fn mode_berkas(jalur: &Path) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(jalur).ok().map(|m| m.permissions().mode() & 0o777)
}

fn periksa_mode(hasil: &mut Vec<Temuan>, id: &'static str, label: &str,
                jalur: &Path, wajib_ada: bool) {
    if !jalur.exists() {
        hasil.push(temuan(id, if wajib_ada { "warn" } else { "info" },
            format!("{label} belum ada"),
            format!("{} tidak ditemukan.", jalur.display()),
            "Jalankan `monclaw setup` bila belum pernah disiapkan."));
        return;
    }
    #[cfg(unix)]
    {
        if let Some(mode) = mode_berkas(jalur) {
            if mode & 0o077 != 0 {
                hasil.push(temuan(id, "warn",
                    format!("{label} bisa diakses pengguna lain (mode {mode:04o})"),
                    format!("{} sebaiknya 0600 (berkas) / 0700 (folder).", jalur.display()),
                    format!("chmod {} {}", if jalur.is_dir() { "700" } else { "600" },
                        jalur.display())));
            } else {
                hasil.push(temuan(id, "ok", format!("{label} mode {mode:04o}"),
                    jalur.display().to_string(), ""));
            }
            return;
        }
    }
    #[cfg(not(unix))]
    {
        let _ = wajib_ada;
        hasil.push(temuan(id, "info",
            format!("{label}: mode POSIX tidak diperiksa di platform ini"),
            jalur.display().to_string(),
            "Pastikan ACL folder state hanya untuk pengguna Anda."));
    }
}

fn host_lokal(host: &str) -> bool {
    let h = host.trim().trim_matches(['[', ']']).to_ascii_lowercase();
    h == "localhost" || h == "::1" || h.starts_with("127.")
}

/// Kunci config yang nilainya tidak boleh berupa secret mentah.
/// `*_env` dikecualikan: isinya NAMA variabel, bukan nilai.
fn kunci_rahasia(kunci: &str) -> bool {
    let k = kunci.to_ascii_lowercase();
    if k.ends_with("_env") || k.ends_with("env") && k.contains("token") {
        return false;
    }
    ["token", "secret", "password", "passwd", "api_key", "api-key",
     "apikey", "credential", "private_key", "auth_key"]
        .iter().any(|p| k.contains(p))
}

/// Pola nilai yang mirip secret walau kuncinya netral. Mengembalikan
/// jenis polanya saja — nilai tidak pernah dikembalikan/dicetak.
fn pola_secret(nilai: &str) -> Option<&'static str> {
    let v = nilai.trim();
    if v.len() < 12 { return None; }
    if v.starts_with("${") || v.starts_with("env:") || v.starts_with("secretref:") {
        return None; // referensi, bukan nilai
    }
    if v.contains("-----BEGIN") && v.contains("PRIVATE KEY") {
        return Some("kunci privat PEM");
    }
    for (awalan, jenis) in [("sk-", "kunci API mirip OpenAI"), ("sk-ant-", "kunci API Anthropic"),
        ("ghp_", "token GitHub"), ("github_pat_", "token GitHub"),
        ("xoxb-", "token Slack bot"), ("xoxp-", "token Slack"),
        ("AKIA", "kunci akses AWS"), ("AIza", "kunci API Google")] {
        if v.starts_with(awalan) && v.len() >= awalan.len() + 12 {
            return Some(jenis);
        }
    }
    // Token bot Telegram: <angka>:AA<35 karakter>
    if let Some((angka, sisa)) = v.split_once(':') {
        if angka.len() >= 6 && angka.chars().all(|c| c.is_ascii_digit())
            && sisa.starts_with("AA") && sisa.len() >= 30 {
            return Some("token bot Telegram");
        }
    }
    // URL dengan kata sandi tertanam: skema://pengguna:sandi@host
    if let Some((_, sesudah)) = v.split_once("://") {
        if let Some((kredensial, _)) = sesudah.split_once('@') {
            if kredensial.contains(':') {
                return Some("URL dengan kata sandi tertanam");
            }
        }
    }
    None
}

/// Pindai config mentah; hasil hanya jalur kunci + alasan, teredaksi.
pub(crate) fn pindai_secret_config(v: &Value, jalur: &str, hasil: &mut Vec<(String, String)>) {
    match v {
        Value::Object(obj) => {
            for (k, nilai) in obj {
                let jalur_anak = if jalur.is_empty() { k.clone() }
                    else { format!("{jalur}.{k}") };
                if let Value::String(s) = nilai {
                    let s = s.trim();
                    if !s.is_empty() && !s.starts_with("${") && !s.starts_with("env:") {
                        if kunci_rahasia(k) {
                            hasil.push((jalur_anak.clone(),
                                "nilai secret mentah di config".into()));
                            continue;
                        }
                        if let Some(jenis) = pola_secret(s) {
                            hasil.push((jalur_anak.clone(),
                                format!("nilai mirip {jenis}")));
                            continue;
                        }
                    }
                }
                pindai_secret_config(nilai, &jalur_anak, hasil);
            }
        }
        Value::Array(larik) => {
            for (idx, nilai) in larik.iter().enumerate() {
                pindai_secret_config(nilai, &format!("{jalur}[{idx}]"), hasil);
            }
        }
        _ => {}
    }
}

/// Inti audit (murni terhadap masukan, untuk tes). `ambil_env`
/// mengembalikan nilai variabel lingkungan/.env bila terisi —
/// nilainya hanya dipakai untuk cek ada/panjang, tidak dicetak.
pub(crate) fn audit_keamanan(state: &Path, jalur_cfg: &Path,
                             config: Option<&Config>,
                             config_mentah: Option<&Value>,
                             ambil_env: &dyn Fn(&str) -> Option<String>)
    -> Vec<Temuan>
{
    let mut hasil = vec![];
    periksa_mode(&mut hasil, "state-dir", "Folder state", state, false);
    periksa_mode(&mut hasil, "env-file", "Berkas .env (kredensial)",
        &state.join(".env"), false);
    periksa_mode(&mut hasil, "config-file", "Berkas config", jalur_cfg, false);

    match config_mentah {
        Some(mentah) => {
            let mut temuan_secret = vec![];
            pindai_secret_config(mentah, "", &mut temuan_secret);
            if temuan_secret.is_empty() {
                hasil.push(temuan("config-secrets", "ok",
                    "Tidak ada secret mentah di config",
                    "Secret sebaiknya di .env state (mode 0600), config hanya menyebut nama variabel (*_env).",
                    ""));
            } else {
                for (jalur_kunci, alasan) in temuan_secret {
                    hasil.push(temuan("config-secrets", "critical",
                        format!("Secret di config: {jalur_kunci}"),
                        format!("{alasan} (nilai disembunyikan). Siapa pun yang bisa membaca config mendapat kredensial ini."),
                        "Pindahkan ke .env (`monclaw secrets set <NAMA> --stdin`), ganti di config dengan nama variabel (*_env), lalu rotasi kredensialnya."));
                }
            }
        }
        None => hasil.push(temuan("config-secrets", "info",
            "Config belum ada / tidak terbaca sebagai JSON",
            "Pemindaian secret config dilewati.",
            "Jalankan `monclaw setup` atau perbaiki config.")),
    }

    let Some(config) = config else { return hasil };

    // Gateway: bind + token.
    let host = &config.gateway.host;
    let lokal = host_lokal(host);
    let token_terisi = config.gateway.token_env.as_ref()
        .and_then(|nama| ambil_env(nama))
        .map(|v| !v.trim().is_empty()).unwrap_or(false);
    let token_pendek = config.gateway.token_env.as_ref()
        .and_then(|nama| ambil_env(nama))
        .map(|v| v.trim().len() < 16).unwrap_or(false);
    if !lokal && !token_terisi {
        hasil.push(temuan("gateway-bind", "critical",
            format!("Gateway bind ke {host} tanpa token"),
            "Siapa pun di jaringan bisa memakai gateway (termasuk tool agen) tanpa autentikasi.",
            "Bind ke 127.0.0.1, atau atur token: `monclaw setup --gateway-token <token-acak-panjang>` (tersimpan di .env)."));
    } else if !lokal {
        hasil.push(temuan("gateway-bind", "warn",
            format!("Gateway bind ke {host} (bukan loopback) dengan token"),
            "Terjangkau dari jaringan; token adalah satu-satunya penjaga. Pertimbangkan reverse proxy/TLS atau bind loopback + tunnel.",
            ""));
    } else if token_terisi {
        hasil.push(temuan("gateway-bind", "ok",
            format!("Gateway loopback ({host}) dengan token"), "", ""));
    } else {
        hasil.push(temuan("gateway-bind", "info",
            format!("Gateway loopback ({host}) tanpa token"),
            "Hanya proses lokal yang bisa menjangkau, tetapi proses/pengguna lokal lain pun bisa memakai gateway tanpa autentikasi.",
            "Atur token bila mesin dipakai bersama: `monclaw setup --gateway-token <token-acak-panjang>`."));
    }
    if token_pendek {
        hasil.push(temuan("gateway-token", "warn",
            "Token gateway terlalu pendek (<16 karakter)",
            "Token pendek mudah ditebak/dibrute-force.",
            "Ganti dengan token acak minimal 32 karakter."));
    }

    // Tool exec.
    if config.tools.exec_enabled {
        hasil.push(temuan("tools-exec", "warn",
            "Tool exec aktif",
            "Agen bisa menjalankan perintah shell di workspace. Ini kekuatan sekaligus risiko terbesar bila prompt/kanal dibajak.",
            "Matikan bila tidak perlu: `monclaw config set tools.exec_enabled false`."));
    } else {
        hasil.push(temuan("tools-exec", "ok", "Tool exec mati", "", ""));
    }

    // Workspace.
    let workspace = config.agents.workspace.as_ref().map(PathBuf::from)
        .unwrap_or_else(|| state.join("workspace"));
    if !workspace.is_dir() {
        hasil.push(temuan("workspace", "info",
            "Workspace belum ada",
            workspace.display().to_string(),
            "Dibuat otomatis saat setup/agen pertama jalan."));
    } else {
        if let Ok(rumah) = direktori_rumah() {
            let sama_rumah = workspace.canonicalize().ok()
                .zip(rumah.canonicalize().ok())
                .map(|(a, b)| a == b).unwrap_or(false);
            if sama_rumah {
                hasil.push(temuan("workspace", "critical",
                    "Workspace adalah folder rumah",
                    "Tool agen (baca/tulis/exec) menjangkau seluruh folder rumah.",
                    "Pindah workspace ke folder khusus, mis. <state>/workspace lewat `monclaw setup --workspace <dir>`."));
            }
        }
        #[cfg(unix)]
        if let Some(mode) = mode_berkas(&workspace) {
            if mode & 0o002 != 0 {
                hasil.push(temuan("workspace", "warn",
                    format!("Workspace bisa ditulis semua pengguna (mode {mode:04o})"),
                    workspace.display().to_string(),
                    format!("chmod 755 {}", workspace.display())));
            }
        }
        let env_workspace: Vec<String> = std::fs::read_dir(&workspace)
            .map(|e| e.flatten().map(|x| x.file_name().to_string_lossy().to_string())
                .filter(|n| n == ".env" || n.starts_with(".env."))
                .collect())
            .unwrap_or_default();
        if !env_workspace.is_empty() {
            hasil.push(temuan("workspace", "warn",
                format!("Berkas .env di workspace: {}", env_workspace.join(", ")),
                "Tool agen membaca workspace; kredensial di sana bisa ikut terbaca/terkirim ke model.",
                "Pindahkan kredensial ke .env state (`monclaw secrets set`), bukan workspace."));
        }
        if !hasil.iter().any(|t| t.id == "workspace") {
            hasil.push(temuan("workspace", "ok",
                "Workspace khusus", workspace.display().to_string(), ""));
        }
    }
    hasil
}

pub fn security_cmd(args: &[String]) -> Hasil<()> {
    let sub = args.first().map(|s| s.as_str()).unwrap_or("audit");
    if sub != "audit" {
        return Err(format!("Sub-perintah security tidak dikenal: {sub} (audit [--json])"));
    }
    let sisa = if args.is_empty() { &[][..] } else { &args[1..] };
    for a in sisa {
        if a != "--json" {
            return Err(format!("Argumen security audit tidak dikenal: {a} (pakai [--json])"));
        }
    }
    let state = direktori_state()?;
    let jalur_cfg = jalur_config()?;
    let config_hasil = Config::muat();
    let mentah: Option<Value> = std::fs::read_to_string(&jalur_cfg).ok()
        .and_then(|isi| serde_json::from_str(&isi).ok());
    // Nilai env: proses dulu, lalu .env state (muat_env_state sudah
    // memuatnya, ini cadangan bila variabel proses kosong).
    let env_berkas: std::collections::BTreeMap<String, String> =
        std::fs::read_to_string(state.join(".env")).ok()
            .map(|isi| crate::setup::urai_env(&isi).into_iter().collect())
            .unwrap_or_default();
    let ambil_env = |nama: &str| -> Option<String> {
        std::env::var(nama).ok().filter(|v| !v.trim().is_empty())
            .or_else(|| env_berkas.get(nama).cloned())
    };
    let mut temuan_semua = audit_keamanan(&state, &jalur_cfg,
        config_hasil.as_ref().ok(), mentah.as_ref(), &ambil_env);
    if let Err(e) = &config_hasil {
        temuan_semua.insert(0, temuan("config-valid", "critical",
            "Config tidak valid", e.clone(),
            "Perbaiki config atau `monclaw doctor --fix`. Cek gateway/exec/workspace dilewati."));
    }
    let hitung = |tingkat: &str| temuan_semua.iter()
        .filter(|t| t.tingkat == tingkat).count();
    let (n_ok, n_info, n_warn, n_critical) =
        (hitung("ok"), hitung("info"), hitung("warn"), hitung("critical"));
    if ada_flag(sisa, "--json") {
        cetak_json(&json!({
            "ok": n_critical == 0,
            "stateDir": state.display().to_string(),
            "configPath": jalur_cfg.display().to_string(),
            "summary": {"ok": n_ok, "info": n_info, "warn": n_warn,
                        "critical": n_critical},
            "findings": temuan_semua.iter().map(|t| json!({
                "id": t.id, "severity": t.tingkat, "title": t.judul,
                "detail": t.detail, "remediation": t.perbaikan,
            })).collect::<Vec<_>>(),
        }));
    } else {
        println!("Audit keamanan MonClaw — state {}", state.display());
        for t in &temuan_semua {
            let tanda = match t.tingkat {
                "ok" => "[ok]  ", "info" => "[info]",
                "warn" => "[!]   ", _ => "[KRITIS]",
            };
            println!("{tanda} {}", t.judul);
            if !t.detail.is_empty() { println!("       {}", t.detail); }
            if !t.perbaikan.is_empty() { println!("       Perbaikan: {}", t.perbaikan); }
        }
        println!("\nRingkasan: {n_ok} ok, {n_info} info, {n_warn} peringatan, {n_critical} kritis.");
    }
    if n_critical > 0 {
        Err(format!("{n_critical} temuan kritis keamanan — lihat di atas."))
    } else {
        Ok(())
    }
}

// ---------- uninstall ----------

/// Hapus isi `dir` rekursif kecuali subtree `pertahankan`
/// (workspace). Mengembalikan jumlah entri terhapus. Symlink tidak
/// diikuti; symlink yang menunjuk ke workspace dipertahankan.
pub(crate) fn bersihkan_kecuali(dir: &Path, pertahankan: &Path) -> Hasil<usize> {
    let mut terhapus = 0;
    let entri = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return Ok(0),
    };
    for e in entri.flatten() {
        let jalur = e.path();
        let kanon = jalur.canonicalize().unwrap_or_else(|_| jalur.clone());
        if kanon == pertahankan {
            continue; // workspace itu sendiri: jangan disentuh
        }
        let meta = std::fs::symlink_metadata(&jalur)
            .map_err(|err| format!("{}: {err}", jalur.display()))?;
        if meta.is_dir() && pertahankan.starts_with(&kanon) {
            // Leluhur workspace: bersihkan isinya, foldernya tinggal.
            terhapus += bersihkan_kecuali(&jalur, pertahankan)?;
        } else if meta.is_dir() {
            std::fs::remove_dir_all(&jalur)
                .map_err(|err| format!("Hapus {}: {err}", jalur.display()))?;
            terhapus += 1;
        } else {
            std::fs::remove_file(&jalur)
                .map_err(|err| format!("Hapus {}: {err}", jalur.display()))?;
            terhapus += 1;
        }
    }
    Ok(terhapus)
}

pub fn uninstall_cmd(args: &[String]) -> Hasil<()> {
    let mut paksa = false;
    let mut purge = false;
    for a in args {
        match a.as_str() {
            "--force" | "--yes" => paksa = true,
            "--purge-state" => purge = true,
            lain => return Err(format!(
                "Argumen uninstall tidak dikenal: {lain} (pakai [--force] [--purge-state])")),
        }
    }
    let state = direktori_state()?;
    let jalur_cfg = jalur_config()?;
    let config = Config::muat().unwrap_or_default();
    let workspace = config.agents.workspace.as_ref().map(PathBuf::from)
        .unwrap_or_else(|| state.join("workspace"));
    let exe = std::env::current_exe().ok();

    if purge && !paksa {
        return Err("--purge-state menghapus state profil aktif dan butuh --force. \
                    Workspace tetap tidak akan dihapus.".into());
    }
    if !paksa {
        println!("Rencana uninstall MonClaw (belum dijalankan):");
        println!("  1. Daemon dihentikan & service auto-start dihapus (systemd/launchd/Task Scheduler).");
        println!("  2. Binary TIDAK dihapus otomatis{}", exe.as_ref()
            .map(|e| format!(": {}", e.display())).unwrap_or_default());
        println!("  3. State dipertahankan: {}", state.display());
        println!("     Tambah --purge-state untuk menghapus state profil aktif \
                  (config, .env, sesi, memori).");
        println!("  4. Workspace TIDAK PERNAH dihapus: {}", workspace.display());
        return Err("Ulangi dengan --force untuk menjalankan uninstall.".into());
    }

    // Penjaga purge sebelum apa pun dihapus.
    let workspace_kanon = workspace.canonicalize()
        .unwrap_or_else(|_| workspace.clone());
    if purge {
        if !state.exists() {
            println!("State {} memang belum ada; tidak ada yang di-purge.", state.display());
        } else {
            let state_kanon = state.canonicalize()
                .map_err(|e| format!("State {}: {e}", state.display()))?;
            if state_kanon.parent().is_none() {
                return Err("Menolak purge: state adalah folder akar.".into());
            }
            if let Ok(rumah) = direktori_rumah() {
                if rumah.canonicalize().map(|r| r == state_kanon).unwrap_or(false) {
                    return Err("Menolak purge: state adalah folder rumah.".into());
                }
            }
            if workspace_kanon == state_kanon {
                return Err(format!(
                    "Menolak purge: workspace ({}) sama dengan state; menghapus state berarti menghapus workspace.",
                    workspace.display()));
            }
            if state_kanon.starts_with(&workspace_kanon) && workspace.exists() {
                return Err(format!(
                    "Menolak purge: state ada di dalam workspace ({}); hapus manual bila yakin.",
                    workspace.display()));
            }
        }
    }

    // 1. Service daemon.
    match crate::lanjut::daemon_service_cmd(&["uninstall".to_string()]) {
        Some(Ok(())) => {}
        Some(Err(e)) => eprintln!(
            "Peringatan: uninstall service daemon gagal: {e}\n\
             Hentikan daemon manual bila masih jalan."),
        None => {}
    }

    // 2. Purge state (workspace dipertahankan di mana pun ia berada).
    if purge && state.exists() {
        audit(&state, "uninstall.purge-state",
            json!({"workspaceKept": workspace.display().to_string()}));
        let n = bersihkan_kecuali(&state, &workspace_kanon)?;
        // Folder state sendiri hanya dihapus bila kosong (workspace
        // di luar state); bila workspace di dalam, state tinggal
        // berisi workspace saja.
        let kosong = std::fs::read_dir(&state)
            .map(|mut e| e.next().is_none()).unwrap_or(false);
        if kosong {
            let _ = std::fs::remove_dir(&state);
            println!("State profil aktif dihapus: {} ({n} entri).", state.display());
        } else {
            println!("State dibersihkan ({n} entri dihapus); yang tinggal hanya workspace di {}.",
                workspace.display());
        }
        if !jalur_cfg.starts_with(&state) && jalur_cfg.exists() {
            println!("Catatan: config di luar state tidak dihapus: {}", jalur_cfg.display());
        }
        println!("Profil lain (bila ada) tidak disentuh.");
    } else if !purge {
        audit(&state, "uninstall", json!({"purgeState": false}));
        println!("State dipertahankan: {} (hapus manual atau ulangi dengan --purge-state --force).",
            state.display());
    }
    println!("Workspace dipertahankan: {}", workspace.display());

    // 3. Binary: instruksi saja, tidak menghapus yang sedang jalan.
    match &exe {
        Some(e) => {
            println!("\nBinary tidak dihapus otomatis (sedang berjalan): {}", e.display());
            if cfg!(windows) {
                println!("Setelah perintah ini selesai, hapus manual: del \"{}\"", e.display());
            } else {
                println!("Hapus manual bila yakin: rm \"{}\"", e.display());
            }
            println!("Bila dipasang lewat pengelola paket, pakai cara uninstall pengelola itu.");
        }
        None => println!("\nBinary tidak dihapus otomatis; hapus berkas monclaw manual."),
    }
    println!("Uninstall selesai.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir_sementara(nama: &str) -> PathBuf {
        let d = std::env::temp_dir()
            .join(format!("monclaw-cli-lanjut3-{nama}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn ekor_dan_kandidat_log() {
        let state = dir_sementara("logs");
        assert!(kandidat_log(&state).is_empty());
        assert!(pesan_tidak_ada_log(&state).contains("daemon.log"));
        std::fs::write(state.join("daemon.log"), "satu\ndua\ntiga\n").unwrap();
        std::fs::create_dir_all(state.join("logs")).unwrap();
        std::fs::write(state.join("logs/gateway.log"), "gw1\ngw2").unwrap();
        std::fs::write(state.join("logs/bukan.txt"), "abaikan").unwrap();
        let kandidat = kandidat_log(&state);
        assert_eq!(kandidat.len(), 2);
        assert!(kandidat[0].ends_with("daemon.log"));
        let (teks, akhir) = ekor_berkas(&kandidat[0], 2).unwrap();
        assert_eq!(teks, "dua\ntiga\n");
        assert_eq!(akhir, 14);
        let (teks, _) = ekor_berkas(&kandidat[1], 50).unwrap();
        assert_eq!(teks, "gw1\ngw2\n");
        assert_eq!(ekor_berkas(&kandidat[0], 0).unwrap().0, "");
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn audit_deteksi_secret_bind_exec_tanpa_bocor() {
        let state = dir_sementara("audit");
        std::fs::create_dir_all(state.join("workspace")).unwrap();
        std::fs::write(state.join(".env"), "KUNCI=nilai\n").unwrap();
        let mut config = Config::default();
        config.gateway.host = "0.0.0.0".into();
        config.tools.exec_enabled = true;
        config.agents.workspace = Some(state.join("workspace").display().to_string());
        let mentah = json!({
            "gateway": {"host": "0.0.0.0", "token": "rahasia-super-panjang-123"},
            "models": {"providers": {"x": {"api_key_env": "X_API_KEY",
                                           "catatan": "sk-1234567890abcdefghij"}}}
        });
        let temuan = audit_keamanan(&state, &state.join("monclaw.json"),
            Some(&config), Some(&mentah), &|_| None);
        let teks = format!("{temuan:?}");
        assert!(!teks.contains("rahasia-super"), "nilai secret bocor: {teks}");
        assert!(!teks.contains("sk-1234"), "nilai secret bocor: {teks}");
        assert!(temuan.iter().any(|t| t.id == "config-secrets"
            && t.tingkat == "critical" && t.judul.contains("gateway.token")));
        assert!(temuan.iter().any(|t| t.id == "config-secrets"
            && t.judul.contains("catatan")));
        // api_key_env adalah nama variabel, bukan temuan.
        assert!(!temuan.iter().any(|t| t.judul.contains("api_key_env")));
        assert!(temuan.iter().any(|t| t.id == "gateway-bind"
            && t.tingkat == "critical"));
        assert!(temuan.iter().any(|t| t.id == "tools-exec"
            && t.tingkat == "warn"));
        // Bind loopback + token terisi + exec mati = tanpa kritis.
        let mut aman = Config::default();
        aman.tools.exec_enabled = false;
        aman.gateway.token_env = Some("MONCLAW_GATEWAY_TOKEN".into());
        aman.agents.workspace = config.agents.workspace.clone();
        let temuan = audit_keamanan(&state, &state.join("monclaw.json"),
            Some(&aman), Some(&json!({})),
            &|nama| (nama == "MONCLAW_GATEWAY_TOKEN")
                .then(|| "token-acak-yang-cukup-panjang-123".to_string()));
        assert!(!temuan.iter().any(|t| t.tingkat == "critical"), "{temuan:?}");
        assert!(temuan.iter().any(|t| t.id == "gateway-bind" && t.tingkat == "ok"));
        let _ = std::fs::remove_dir_all(&state);
    }

    #[cfg(unix)]
    #[test]
    fn audit_mode_env_longgar() {
        use std::os::unix::fs::PermissionsExt;
        let state = dir_sementara("mode");
        std::fs::write(state.join(".env"), "K=v\n").unwrap();
        std::fs::set_permissions(state.join(".env"),
            std::fs::Permissions::from_mode(0o644)).unwrap();
        let temuan = audit_keamanan(&state, &state.join("monclaw.json"),
            None, None, &|_| None);
        assert!(temuan.iter().any(|t| t.id == "env-file" && t.tingkat == "warn"));
        std::fs::set_permissions(state.join(".env"),
            std::fs::Permissions::from_mode(0o600)).unwrap();
        let temuan = audit_keamanan(&state, &state.join("monclaw.json"),
            None, None, &|_| None);
        assert!(temuan.iter().any(|t| t.id == "env-file" && t.tingkat == "ok"));
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn purge_pertahankan_workspace_di_dalam_state() {
        let state = dir_sementara("purge");
        let workspace = state.join("workspace");
        std::fs::create_dir_all(workspace.join("sub")).unwrap();
        std::fs::write(workspace.join("SOUL.md"), "jiwa").unwrap();
        std::fs::write(workspace.join("sub/catatan.md"), "catatan").unwrap();
        std::fs::write(state.join(".env"), "K=v").unwrap();
        std::fs::write(state.join("monclaw.json"), "{}").unwrap();
        std::fs::create_dir_all(state.join("sessions")).unwrap();
        std::fs::write(state.join("sessions/utama.json"), "{}").unwrap();
        let kanon = workspace.canonicalize().unwrap();
        let n = bersihkan_kecuali(&state, &kanon).unwrap();
        assert!(n >= 3);
        assert!(workspace.join("SOUL.md").exists());
        assert!(workspace.join("sub/catatan.md").exists());
        assert!(!state.join(".env").exists());
        assert!(!state.join("sessions").exists());
        let _ = std::fs::remove_dir_all(&state);
    }
}

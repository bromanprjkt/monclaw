//! Perintah CLI lanjutan: daemon sebagai service OS, siklus hidup
//! plugin/skill, node/device/pairing/QR, dan multi-agent (add/bind/team).
//!
//! Catatan kejujuran implementasi:
//! - Service: systemd (user) di Linux, launchd di macOS, Task Scheduler
//!   di Windows; bila manajer service tidak tersedia/gagal, fallback
//!   pidfile (`<state>/daemon.pid` + `daemon.log`) dipakai dan dilaporkan
//!   apa adanya — tidak ada sukses palsu.
//! - Node/device/agents menulis dokumen yang sama dengan gateway
//!   (`<state>/gateway-registry.json`, skema seksi yang sama). Bila
//!   gateway sedang berjalan, ia memegang salinan di memori dan bisa
//!   menimpa perubahan CLI saat menulis berikutnya; untuk approve
//!   pairing saat gateway jalan, utamakan Control UI/gateway RPC.
//! - Install plugin/skill tidak pernah menjalankan skrip dari paket
//!   (npm hanya `npm pack`, tanpa lifecycle script); berkas `.env*`,
//!   symlink, `.git`, `node_modules`, dan `target` tidak disalin.

use monclaw_core::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

// ---------- helper bersama (dipakai lanjut2 juga) ----------

pub(crate) fn ada_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

/// Nilai `--nama nilai` atau `--nama=nilai`.
pub(crate) fn nilai_flag(args: &[String], nama: &str) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        if args[i] == nama {
            return args.get(i + 1).cloned();
        }
        if let Some(v) = args[i].strip_prefix(&format!("{nama}=")) {
            return Some(v.to_string());
        }
        i += 1;
    }
    None
}

/// Argumen posisional (bukan flag dan bukan nilai flag yang dikenal).
pub(crate) fn posisional(args: &[String], flag_bernilai: &[&str]) -> Vec<String> {
    let mut hasil = vec![];
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if flag_bernilai.contains(&a.as_str()) {
            i += 2;
            continue;
        }
        if a.starts_with("--") {
            i += 1;
            continue;
        }
        hasil.push(a.clone());
        i += 1;
    }
    hasil
}

pub(crate) fn cetak_json(v: &Value) {
    println!("{}", serde_json::to_string_pretty(v).unwrap_or_else(|_| "{}".into()));
}

pub(crate) fn slug_aman(nama: &str) -> Hasil<String> {
    let n = nama.trim().to_ascii_lowercase();
    let ok = !n.is_empty()
        && n.len() <= 64
        && n.chars().next().map(|c| c.is_ascii_alphanumeric()).unwrap_or(false)
        && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !n.contains("..");
    if ok { Ok(n) } else {
        Err(format!("Nama tidak valid: {nama:?} (huruf kecil/angka/-/_/. , maks 64)"))
    }
}

pub(crate) fn slug_dari(nama: &str) -> String {
    let s: String = nama.to_ascii_lowercase().chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() { "agen".into() } else { s }
}

/// Dokumen registry gateway (seksi yang sama dengan crates/gateway).
pub(crate) fn muat_registry(state: &Path) -> Value {
    let jalur = state.join("gateway-registry.json");
    std::fs::read_to_string(&jalur).ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .filter(|v: &Value| v.is_object())
        .unwrap_or_else(|| json!({}))
}

pub(crate) fn simpan_registry(state: &Path, dok: &Value) -> Hasil<()> {
    std::fs::create_dir_all(state).map_err(|e| e.to_string())?;
    tulis_aman(&state.join("gateway-registry.json"),
        &(serde_json::to_string_pretty(dok).map_err(|e| e.to_string())? + "\n"))
}

pub(crate) fn seksi_larik<'a>(dok: &'a mut Value, nama: &str) -> &'a mut Vec<Value> {
    if !dok.is_object() { *dok = json!({}); }
    let obj = dok.as_object_mut().unwrap();
    let entri = obj.entry(nama.to_string()).or_insert_with(|| json!([]));
    if !entri.is_array() { *entri = json!([]); }
    entri.as_array_mut().unwrap()
}

pub(crate) fn larik<'a>(dok: &'a Value, nama: &str) -> &'a [Value] {
    dok.get(nama).and_then(|v| v.as_array()).map(|a| a.as_slice()).unwrap_or(&[])
}

pub(crate) fn ukuran_dir(jalur: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(jalur) else { return 0 };
    if meta.is_file() { return meta.len(); }
    if !meta.is_dir() { return 0; }
    std::fs::read_dir(jalur).map(|e| e.flatten().map(|x| ukuran_dir(&x.path())).sum())
        .unwrap_or(0)
}

pub(crate) fn format_ukuran(b: u64) -> String {
    if b < 1024 { format!("{b} B") }
    else if b < 1024 * 1024 { format!("{:.1} KiB", b as f64 / 1024.0) }
    else if b < 1024 * 1024 * 1024 { format!("{:.1} MiB", b as f64 / 1048576.0) }
    else { format!("{:.2} GiB", b as f64 / 1073741824.0) }
}

/// Catat audit hash-chain (tanpa nilai rahasia — pemanggil wajib hanya
/// mengirim nama/aksi). Kegagalan audit tidak menggagalkan perintah.
pub(crate) fn audit(state: &Path, aksi: &str, detail: Value) {
    let _ = crate::lanjut2::audit_tambah(state, aksi, detail);
}

fn jalankan_perintah(program: &str, args: &[&str]) -> Hasil<String> {
    let out = Command::new(program).args(args).output()
        .map_err(|e| format!("{program} tidak bisa dijalankan: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if out.status.success() {
        Ok(if stdout.is_empty() { stderr } else { stdout })
    } else {
        Err(format!("{program} {} gagal ({}): {}",
            args.join(" "), out.status,
            if stderr.is_empty() { stdout } else { stderr }))
    }
}

// ---------- daemon service ----------

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Platform { Linux, Macos, Windows }

impl Platform {
    fn kini() -> Self {
        if cfg!(target_os = "windows") { Platform::Windows }
        else if cfg!(target_os = "macos") { Platform::Macos }
        else { Platform::Linux }
    }
    fn dari_nama(nama: &str) -> Hasil<Self> {
        match nama {
            "linux" | "systemd" => Ok(Platform::Linux),
            "macos" | "darwin" | "launchd" => Ok(Platform::Macos),
            "windows" | "win32" => Ok(Platform::Windows),
            lain => Err(format!("Platform tidak dikenal: {lain} (linux|macos|windows)")),
        }
    }
    fn nama(&self) -> &'static str {
        match self { Platform::Linux => "linux/systemd",
                     Platform::Macos => "macos/launchd",
                     Platform::Windows => "windows/task-scheduler" }
    }
}

const LABEL_SERVICE: &str = "ai.monclaw.daemon";

fn kutip_systemd(jalur: &Path) -> String {
    format!("\"{}\"", jalur.display().to_string().replace('\\', "\\\\").replace('"', "\\\""))
}

pub(crate) fn unit_systemd(exe: &Path, state: &Path) -> String {
    format!("[Unit]\nDescription=MonClaw daemon (gateway, cron, kanal)\nAfter=network-online.target\nWants=network-online.target\n\n[Service]\nType=simple\nExecStart={} daemon run\nEnvironment=MONCLAW_STATE_DIR={}\nRestart=on-failure\nRestartSec=5\n\n[Install]\nWantedBy=default.target\n",
        kutip_systemd(exe), state.display())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub(crate) fn plist_launchd(exe: &Path, state: &Path) -> String {
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key><string>{LABEL_SERVICE}</string>\n  <key>ProgramArguments</key>\n  <array><string>{}</string><string>daemon</string><string>run</string></array>\n  <key>EnvironmentVariables</key>\n  <dict><key>MONCLAW_STATE_DIR</key><string>{}</string></dict>\n  <key>RunAtLoad</key><true/>\n  <key>KeepAlive</key><true/>\n  <key>StandardOutPath</key><string>{}</string>\n  <key>StandardErrorPath</key><string>{}</string>\n</dict>\n</plist>\n",
        xml_escape(&exe.display().to_string()), xml_escape(&state.display().to_string()),
        xml_escape(&state.join("daemon.log").display().to_string()),
        xml_escape(&state.join("daemon.log").display().to_string()))
}

pub(crate) fn skrip_windows(exe: &Path, state: &Path) -> String {
    format!("@echo off\r\nset MONCLAW_STATE_DIR={}\r\n\"{}\" daemon run >> \"{}\" 2>&1\r\n",
        state.display(), exe.display(), state.join("daemon.log").display())
}

/// Argumen schtasks untuk mendaftarkan task logon.
pub(crate) fn argumen_schtasks(sksrip: &Path) -> Vec<String> {
    vec!["/Create".into(), "/TN".into(), "MonClaw".into(), "/SC".into(),
         "ONLOGON".into(), "/TR".into(), format!("\"{}\"", sksrip.display()),
         "/F".into()]
}

fn jalur_service(platform: Platform, state: &Path) -> Hasil<PathBuf> {
    // Override untuk tes / pemasangan manual ke direktori lain.
    if let Ok(dir) = std::env::var("MONCLAW_SERVICE_DIR") {
        if !dir.trim().is_empty() {
            let nama = match platform {
                Platform::Linux => "monclaw.service",
                Platform::Macos => "ai.monclaw.daemon.plist",
                Platform::Windows => "monclaw-daemon.cmd",
            };
            return Ok(PathBuf::from(dir).join(nama));
        }
    }
    let rumah = direktori_rumah()?;
    Ok(match platform {
        Platform::Linux => rumah.join(".config/systemd/user/monclaw.service"),
        Platform::Macos => rumah.join("Library/LaunchAgents/ai.monclaw.daemon.plist"),
        Platform::Windows => state.join("monclaw-daemon.cmd"),
    })
}

fn isi_service(platform: Platform, exe: &Path, state: &Path) -> String {
    match platform {
        Platform::Linux => unit_systemd(exe, state),
        Platform::Macos => plist_launchd(exe, state),
        Platform::Windows => skrip_windows(exe, state),
    }
}

fn exe_kini() -> Hasil<PathBuf> {
    std::env::current_exe().map_err(|e| format!("Lokasi binary monclaw tidak diketahui: {e}"))
}

fn daemon_install(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    let platform = match nilai_flag(args, "--platform") {
        Some(p) => Platform::dari_nama(&p)?,
        None => Platform::kini(),
    };
    let exe = nilai_flag(args, "--exe").map(PathBuf::from)
        .map(Ok).unwrap_or_else(exe_kini)?;
    let jalur = jalur_service(platform, &state)?;
    let isi = isi_service(platform, &exe, &state);
    if ada_flag(args, "--dry-run") {
        if ada_flag(args, "--json") {
            cetak_json(&json!({"platform": platform.nama(), "path": jalur.display().to_string(),
                "exe": exe.display().to_string(), "content": isi, "dryRun": true}));
        } else {
            println!("# {} -> {}\n{isi}", platform.nama(), jalur.display());
            if platform == Platform::Windows {
                println!("# lalu: schtasks {}", argumen_schtasks(&jalur).join(" "));
            }
        }
        return Ok(());
    }
    if platform != Platform::kini() && !ada_flag(args, "--force") {
        return Err(format!("Platform {} != platform ini ({}); pakai --dry-run untuk melihat isinya, atau --force untuk tetap menulis berkasnya.",
            platform.nama(), Platform::kini().nama()));
    }
    if let Some(induk) = jalur.parent() {
        std::fs::create_dir_all(induk).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir_all(&state).map_err(|e| e.to_string())?;
    std::fs::write(&jalur, &isi).map_err(|e| format!("Tulis {}: {e}", jalur.display()))?;
    println!("Service ditulis: {} ({})", jalur.display(), platform.nama());
    audit(&state, "daemon.install", json!({"platform": platform.nama(),
        "path": jalur.display().to_string()}));
    if ada_flag(args, "--no-register") {
        println!("Registrasi dilewati (--no-register).");
        return Ok(());
    }
    // Registrasi ke manajer service; kegagalan dilaporkan jujur.
    let hasil = match platform {
        Platform::Linux => jalankan_perintah("systemctl",
            &["--user", "daemon-reload"])
            .and_then(|_| jalankan_perintah("systemctl",
                &["--user", "enable", "monclaw.service"])),
        Platform::Macos => {
            let uid = std::env::var("UID").unwrap_or_default();
            let target = format!("gui/{uid}");
            jalankan_perintah("launchctl",
                &["bootstrap", &target, &jalur.display().to_string()])
                .or_else(|_| jalankan_perintah("launchctl",
                    &["load", "-w", &jalur.display().to_string()]))
        }
        Platform::Windows => {
            let a = argumen_schtasks(&jalur);
            let refs: Vec<&str> = a.iter().map(|s| s.as_str()).collect();
            jalankan_perintah("schtasks", &refs)
        }
    };
    match hasil {
        Ok(_) => {
            println!("Terdaftar. Jalankan: monclaw daemon start");
            Ok(())
        }
        Err(e) => Err(format!("Berkas service sudah ditulis di {}, tetapi registrasi gagal: {e}\nFallback: monclaw daemon start --fallback",
            jalur.display())),
    }
}

fn jalur_pid(state: &Path) -> PathBuf { state.join("daemon.pid") }

fn baca_pid(state: &Path) -> Option<u32> {
    std::fs::read_to_string(jalur_pid(state)).ok()?
        .lines().next()?.trim().parse().ok()
}

fn pid_hidup(pid: u32) -> bool {
    #[cfg(unix)]
    {
        // /proc bila ada; selain itu kill -0.
        if Path::new(&format!("/proc/{pid}")).exists() { return true; }
        if Path::new("/proc").exists() { return false; }
        Command::new("kill").args(["-0", &pid.to_string()])
            .stdout(Stdio::null()).stderr(Stdio::null())
            .status().map(|s| s.success()).unwrap_or(false)
    }
    #[cfg(windows)]
    {
        jalankan_perintah("tasklist", &["/FI", &format!("PID eq {pid}"), "/NH"])
            .map(|o| o.contains(&pid.to_string())).unwrap_or(false)
    }
    #[cfg(not(any(unix, windows)))]
    { let _ = pid; false }
}

/// Pastikan pid memang daemon monclaw (hindari membunuh pid daur-ulang).
fn pid_milik_monclaw(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        if let Ok(cmd) = std::fs::read(format!("/proc/{pid}/cmdline")) {
            let teks = String::from_utf8_lossy(&cmd).replace('\0', " ");
            return teks.contains("monclaw") && teks.contains("daemon");
        }
        false
    }
    #[cfg(not(target_os = "linux"))]
    { let _ = pid; true }
}

fn daemon_start_fallback(state: &Path) -> Hasil<()> {
    if let Some(pid) = baca_pid(state) {
        if pid_hidup(pid) && pid_milik_monclaw(pid) {
            println!("Daemon sudah jalan (pid {pid}, fallback pidfile).");
            return Ok(());
        }
    }
    std::fs::create_dir_all(state).map_err(|e| e.to_string())?;
    let log = std::fs::OpenOptions::new().create(true).append(true)
        .open(state.join("daemon.log")).map_err(|e| e.to_string())?;
    let log2 = log.try_clone().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(exe_kini()?);
    cmd.args(["daemon", "run"])
        .env("MONCLAW_STATE_DIR", state)
        .stdin(Stdio::null()).stdout(log).stderr(log2);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let anak = cmd.spawn().map_err(|e| format!("Spawn daemon: {e}"))?;
    let pid = anak.id();
    tulis_aman(&jalur_pid(state), &format!("{pid}\n"))?;
    // Beri kesempatan gagal bind dsb. supaya status jujur.
    std::thread::sleep(std::time::Duration::from_millis(400));
    if !pid_hidup(pid) {
        let _ = std::fs::remove_file(jalur_pid(state));
        return Err(format!("Daemon langsung berhenti; lihat {}",
            state.join("daemon.log").display()));
    }
    println!("Daemon jalan (pid {pid}, fallback pidfile). Log: {}",
        state.join("daemon.log").display());
    audit(state, "daemon.start", json!({"mode": "fallback", "pid": pid}));
    Ok(())
}

fn daemon_stop_fallback(state: &Path, paksa: bool) -> Hasil<()> {
    let Some(pid) = baca_pid(state) else {
        println!("Tidak ada pidfile daemon ({}).", jalur_pid(state).display());
        return Ok(());
    };
    if !pid_hidup(pid) {
        let _ = std::fs::remove_file(jalur_pid(state));
        println!("Daemon tidak jalan (pid {pid} sudah mati, pidfile dibersihkan).");
        return Ok(());
    }
    if !pid_milik_monclaw(pid) {
        return Err(format!("Pid {pid} di pidfile bukan daemon monclaw (mungkin pid daur-ulang); menolak membunuh. Hapus {} manual bila yakin.",
            jalur_pid(state).display()));
    }
    #[cfg(unix)]
    jalankan_perintah("kill", &[if paksa { "-KILL" } else { "-TERM" },
        &pid.to_string()])?;
    #[cfg(windows)]
    {
        let mut a = vec!["/PID".to_string(), pid.to_string()];
        if paksa { a.push("/F".into()); }
        let refs: Vec<&str> = a.iter().map(|s| s.as_str()).collect();
        jalankan_perintah("taskkill", &refs)?;
    }
    for _ in 0..30 {
        if !pid_hidup(pid) { break; }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    if pid_hidup(pid) && !paksa {
        return Err(format!("Daemon pid {pid} belum berhenti setelah SIGTERM; ulangi dengan --force."));
    }
    let _ = std::fs::remove_file(jalur_pid(state));
    println!("Daemon berhenti (pid {pid}).");
    audit(state, "daemon.stop", json!({"mode": "fallback", "pid": pid}));
    Ok(())
}

fn perintah_service(platform: Platform, aksi: &str, state: &Path) -> Hasil<String> {
    match (platform, aksi) {
        (Platform::Linux, _) => jalankan_perintah("systemctl",
            &["--user", aksi, "monclaw.service"]),
        (Platform::Macos, "start") => {
            let uid = std::env::var("UID").unwrap_or_default();
            jalankan_perintah("launchctl",
                &["kickstart", &format!("gui/{uid}/{LABEL_SERVICE}")])
                .or_else(|_| {
                    let p = jalur_service(platform, state)?;
                    jalankan_perintah("launchctl", &["load", "-w", &p.display().to_string()])
                })
        }
        (Platform::Macos, "stop") => {
            let uid = std::env::var("UID").unwrap_or_default();
            jalankan_perintah("launchctl",
                &["bootout", &format!("gui/{uid}/{LABEL_SERVICE}")])
        }
        (Platform::Macos, _) => {
            let uid = std::env::var("UID").unwrap_or_default();
            jalankan_perintah("launchctl",
                &["print", &format!("gui/{uid}/{LABEL_SERVICE}")])
        }
        (Platform::Windows, "start") =>
            jalankan_perintah("schtasks", &["/Run", "/TN", "MonClaw"]),
        (Platform::Windows, "stop") =>
            jalankan_perintah("schtasks", &["/End", "/TN", "MonClaw"]),
        (Platform::Windows, _) =>
            jalankan_perintah("schtasks", &["/Query", "/TN", "MonClaw"]),
    }
}

pub(crate) fn daemon_status_json(state: &Path) -> Value {
    let platform = Platform::kini();
    let jalur = jalur_service(platform, state).ok();
    let terpasang = jalur.as_ref().map(|p| p.exists()).unwrap_or(false);
    let pid = baca_pid(state);
    let pid_jalan = pid.map(|p| pid_hidup(p) && pid_milik_monclaw(p)).unwrap_or(false);
    let service_jalan = if terpasang {
        match platform {
            Platform::Linux => jalankan_perintah("systemctl",
                &["--user", "is-active", "monclaw.service"])
                .map(|o| o.trim() == "active").unwrap_or(false),
            Platform::Macos => perintah_service(platform, "status", state).is_ok(),
            Platform::Windows => perintah_service(platform, "status", state)
                .map(|o| o.contains("Running")).unwrap_or(false),
        }
    } else { false };
    json!({"platform": platform.nama(),
        "serviceInstalled": terpasang,
        "servicePath": jalur.map(|p| p.display().to_string()),
        "serviceRunning": service_jalan,
        "fallbackPid": pid, "fallbackRunning": pid_jalan,
        "running": service_jalan || pid_jalan,
        "log": state.join("daemon.log").display().to_string()})
}

/// Restart daemon setelah update binary: hanya bila daemon sedang jalan
/// atau service auto-start terpasang (supaya binary baru yang dipakai,
/// bukan proses lama). Mengembalikan pesan untuk dicetak.
pub(crate) fn restart_daemon_setelah_update() -> String {
    let state = match direktori_state() { Ok(s) => s, Err(e) => return format!("Daemon tidak direstart: {e}") };
    let v = daemon_status_json(&state);
    let jalan = v["running"].as_bool().unwrap_or(false);
    let terpasang = v["serviceInstalled"].as_bool().unwrap_or(false);
    if !jalan && !terpasang {
        return "Daemon tidak jalan dan service belum terpasang; tidak ada yang direstart.".into();
    }
    println!("Merestart daemon agar memakai versi baru…");
    match daemon_service_cmd(&["restart".into()]) {
        Some(Ok(())) => {
            // Beri waktu proses baru naik, lalu verifikasi jujur.
            for _ in 0..20 {
                std::thread::sleep(std::time::Duration::from_millis(250));
                if daemon_status_json(&state)["running"].as_bool().unwrap_or(false) {
                    return "Daemon direstart dan jalan dengan versi baru.".into();
                }
            }
            "Daemon direstart, tetapi belum terkonfirmasi jalan; cek `monclaw daemon status` dan `monclaw daemon logs`.".into()
        }
        Some(Err(e)) => format!("Restart daemon gagal: {e}. Jalankan `monclaw daemon restart` manual."),
        None => "Restart daemon tidak tersedia.".into(),
    }
}

/// `daemon install|start|stop|status|restart|uninstall|logs`.
/// Mengembalikan None untuk `daemon`/`daemon run` (foreground, di main).
pub fn daemon_service_cmd(args: &[String]) -> Option<Hasil<()>> {
    let sub = args.first().map(|s| s.as_str())?;
    if matches!(sub, "run" | "foreground") { return None; }
    Some((|| {
        let state = direktori_state()?;
        let sisa = &args[1..];
        match sub {
            "install" => daemon_install(sisa),
            "start" => {
                if ada_flag(sisa, "--fallback") { return daemon_start_fallback(&state); }
                let platform = Platform::kini();
                let terpasang = jalur_service(platform, &state)
                    .map(|p| p.exists()).unwrap_or(false);
                if terpasang {
                    match perintah_service(platform, "start", &state) {
                        Ok(_) => { println!("Daemon dimulai via {}.", platform.nama());
                                   audit(&state, "daemon.start", json!({"mode": platform.nama()})); Ok(()) }
                        Err(e) => {
                            eprintln!("Service gagal dimulai ({e}); mencoba fallback pidfile…");
                            daemon_start_fallback(&state)
                        }
                    }
                } else {
                    println!("Service belum terpasang (monclaw daemon install); memakai fallback pidfile.");
                    daemon_start_fallback(&state)
                }
            }
            "stop" => {
                let paksa = ada_flag(sisa, "--force");
                if ada_flag(sisa, "--fallback") { return daemon_stop_fallback(&state, paksa); }
                let platform = Platform::kini();
                let terpasang = jalur_service(platform, &state)
                    .map(|p| p.exists()).unwrap_or(false);
                if terpasang {
                    match perintah_service(platform, "stop", &state) {
                        Ok(_) => { println!("Daemon dihentikan via {}.", platform.nama());
                                   audit(&state, "daemon.stop", json!({"mode": platform.nama()})); Ok(()) }
                        Err(e) => {
                            eprintln!("Service gagal dihentikan ({e}); mencoba fallback pidfile…");
                            daemon_stop_fallback(&state, paksa)
                        }
                    }
                } else { daemon_stop_fallback(&state, paksa) }
            }
            "restart" => {
                let _ = daemon_service_cmd(&["stop".into()]);
                daemon_service_cmd(&["start".into()]).unwrap_or(Ok(()))
            }
            "status" => {
                let v = daemon_status_json(&state);
                if ada_flag(sisa, "--json") { cetak_json(&v); }
                else {
                    println!("Platform        : {}", v["platform"].as_str().unwrap_or("-"));
                    println!("Service terpasang: {} ({})",
                        if v["serviceInstalled"].as_bool().unwrap_or(false) { "ya" } else { "tidak — monclaw daemon install" },
                        v["servicePath"].as_str().unwrap_or("-"));
                    println!("Service jalan   : {}", v["serviceRunning"]);
                    println!("Fallback pid    : {} (jalan: {})",
                        v["fallbackPid"].to_string(), v["fallbackRunning"]);
                    println!("Daemon jalan    : {}", v["running"]);
                    println!("Log             : {}", v["log"].as_str().unwrap_or("-"));
                }
                Ok(())
            }
            "uninstall" => {
                let platform = Platform::kini();
                let jalur = jalur_service(platform, &state)?;
                let _ = daemon_service_cmd(&["stop".into()]);
                match platform {
                    Platform::Linux => {
                        let _ = jalankan_perintah("systemctl",
                            &["--user", "disable", "monclaw.service"]);
                    }
                    Platform::Windows => {
                        let _ = jalankan_perintah("schtasks",
                            &["/Delete", "/TN", "MonClaw", "/F"]);
                    }
                    Platform::Macos => {}
                }
                if jalur.exists() {
                    std::fs::remove_file(&jalur).map_err(|e| e.to_string())?;
                    println!("Service dihapus: {}", jalur.display());
                } else {
                    println!("Service memang belum terpasang ({}).", jalur.display());
                }
                if platform == Platform::Linux {
                    let _ = jalankan_perintah("systemctl", &["--user", "daemon-reload"]);
                }
                audit(&state, "daemon.uninstall", json!({"platform": platform.nama()}));
                Ok(())
            }
            "logs" | "log" => {
                let n: usize = nilai_flag(sisa, "-n")
                    .or_else(|| nilai_flag(sisa, "--lines"))
                    .and_then(|v| v.parse().ok()).unwrap_or(50);
                if Platform::kini() == Platform::Linux
                    && !ada_flag(sisa, "--fallback") {
                    if let Ok(out) = jalankan_perintah("journalctl",
                        &["--user", "-u", "monclaw.service", "-n", &n.to_string(),
                          "--no-pager"]) {
                        if !out.is_empty() && !out.contains("No entries") { println!("{out}"); return Ok(()); }
                    }
                }
                let log = state.join("daemon.log");
                let isi = std::fs::read_to_string(&log)
                    .map_err(|e| format!("Log {} tidak terbaca: {e}", log.display()))?;
                let baris: Vec<&str> = isi.lines().collect();
                for b in &baris[baris.len().saturating_sub(n)..] { println!("{b}"); }
                Ok(())
            }
            lain => Err(format!("Sub-perintah daemon tidak dikenal: {lain} (run|install|start|stop|restart|status|uninstall|logs)")),
        }
    })())
}

// ---------- plugin & skill: install/update/list/remove ----------

#[derive(Debug, Clone, Copy, PartialEq)]
enum JenisPaket { Plugin, Skill }
impl JenisPaket {
    fn dir(&self) -> &'static str {
        match self { JenisPaket::Plugin => "plugins", JenisPaket::Skill => "skills" }
    }
    fn nama(&self) -> &'static str {
        match self { JenisPaket::Plugin => "plugin", JenisPaket::Skill => "skill" }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SumberPaket {
    Lokal(PathBuf),
    Git { url: String, referensi: Option<String> },
    Npm { spec: String },
}

/// Klasifikasi sumber: path lokal, git (url/github:/git+), npm
/// (`npm:pkg`, `@scope/pkg[@versi]`, `pkg@versi`), atau nama polos
/// (dianggap npm bila bukan path yang ada).
pub(crate) fn klasifikasi_sumber(sumber: &str, referensi: Option<String>) -> Hasil<SumberPaket> {
    let s = sumber.trim();
    if s.is_empty() { return Err("Sumber kosong".into()); }
    if let Some(spec) = s.strip_prefix("npm:") {
        return Ok(SumberPaket::Npm { spec: spec.to_string() });
    }
    if let Some(sisa) = s.strip_prefix("github:") {
        let (repo, r) = match sisa.split_once('#') {
            Some((a, b)) => (a, Some(b.to_string())),
            None => (sisa, referensi),
        };
        if repo.matches('/').count() != 1 || repo.contains("..") {
            return Err(format!("Sumber github harus owner/repo: {s}"));
        }
        return Ok(SumberPaket::Git {
            url: format!("https://github.com/{repo}.git"), referensi: r });
    }
    let git_url = s.strip_prefix("git+").unwrap_or(s);
    if git_url.starts_with("git@") || git_url.ends_with(".git")
        || git_url.starts_with("ssh://") || git_url.starts_with("file://") {
        tolak_kredensial_url(git_url)?;
        return Ok(SumberPaket::Git { url: git_url.to_string(), referensi });
    }
    if (git_url.starts_with("https://") || git_url.starts_with("http://"))
        && !Path::new(s).exists() {
        tolak_kredensial_url(git_url)?;
        return Ok(SumberPaket::Git { url: git_url.to_string(), referensi });
    }
    if Path::new(s).exists() {
        return Ok(SumberPaket::Lokal(PathBuf::from(s)));
    }
    if s.starts_with('@') || s.contains('@') {
        return Ok(SumberPaket::Npm { spec: s.to_string() });
    }
    Err(format!("Sumber tidak ditemukan / tidak dikenal: {s}\nPakai path lokal, URL git, github:owner/repo, atau npm:<paket>."))
}

fn tolak_kredensial_url(url: &str) -> Hasil<()> {
    // https://user:pass@host/... — jangan pernah simpan/echo kredensial.
    if let Some(sisa) = url.split("://").nth(1) {
        if let Some((userinfo, _)) = sisa.split_once('@') {
            if userinfo.contains(':') {
                return Err("URL mengandung kredensial; pakai URL tanpa password (kredensial git helper/SSH).".into());
            }
        }
    }
    Ok(())
}

fn salin_paket(sumber: &Path, tujuan: &Path, hitung: &mut (usize, u64)) -> Hasil<()> {
    std::fs::create_dir_all(tujuan).map_err(|e| e.to_string())?;
    for entri in std::fs::read_dir(sumber).map_err(|e| e.to_string())?.flatten() {
        let nama = entri.file_name().to_string_lossy().to_string();
        if matches!(nama.as_str(), ".git" | "node_modules" | "target" | ".monclaw-source.json")
            || nama == ".env" || nama.starts_with(".env.") {
            continue;
        }
        let dari = entri.path();
        let meta = std::fs::symlink_metadata(&dari).map_err(|e| e.to_string())?;
        if meta.file_type().is_symlink() {
            return Err(format!("Symlink tidak disalin (keamanan): {}", dari.display()));
        }
        let ke = tujuan.join(&nama);
        if meta.is_dir() {
            salin_paket(&dari, &ke, hitung)?;
        } else if meta.is_file() {
            hitung.0 += 1;
            hitung.1 += meta.len();
            if hitung.0 > 10_000 || hitung.1 > 200 * 1024 * 1024 {
                return Err("Paket terlalu besar (maks 10000 berkas / 200 MiB)".into());
            }
            std::fs::copy(&dari, &ke).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Nama + validasi paket di direktori staging.
fn nama_paket(dir: &Path, jenis: JenisPaket) -> Hasil<String> {
    match jenis {
        JenisPaket::Skill => {
            let berkas = dir.join("SKILL.md");
            if !berkas.is_file() {
                return Err("Skill tidak valid: SKILL.md tidak ada di akar paket".into());
            }
            let skill = monclaw_extensions::muat_skill_dari_berkas(&berkas)?;
            slug_aman(&slug_dari(&skill.name))
        }
        JenisPaket::Plugin => {
            for manifest in ["monclaw.plugin.json", "openclaw.plugin.json"] {
                let jalur = dir.join(manifest);
                if jalur.is_file() {
                    let v: Value = serde_json::from_str(
                        &std::fs::read_to_string(&jalur).map_err(|e| e.to_string())?)
                        .map_err(|e| format!("Manifest {manifest} tidak valid: {e}"))?;
                    let nama = v.get("name").or_else(|| v.get("id"))
                        .and_then(|x| x.as_str()).unwrap_or("");
                    if nama.is_empty() {
                        return Err(format!("Manifest {manifest}: name/id kosong"));
                    }
                    return slug_aman(&slug_dari(nama.rsplit('/').next().unwrap_or(nama)));
                }
            }
            let pkg = dir.join("package.json");
            if pkg.is_file() {
                let v: Value = serde_json::from_str(
                    &std::fs::read_to_string(&pkg).map_err(|e| e.to_string())?)
                    .map_err(|e| format!("package.json tidak valid: {e}"))?;
                if v.get("monclaw").is_some() || v.get("openclaw").is_some() {
                    let nama = v.get("name").and_then(|x| x.as_str()).unwrap_or("");
                    if !nama.is_empty() {
                        return slug_aman(&slug_dari(nama.rsplit('/').next().unwrap_or(nama)));
                    }
                }
                return Err("package.json tanpa field monclaw/openclaw — bukan plugin MonClaw".into());
            }
            Err("Plugin tidak valid: monclaw.plugin.json / openclaw.plugin.json / package.json (field monclaw) tidak ada".into())
        }
    }
}

fn dir_sementara(state: &Path, awalan: &str) -> Hasil<PathBuf> {
    let dir = state.join(format!(".tmp-{awalan}-{}-{}", std::process::id(), sekarang_unix()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Ambil sumber ke direktori staging `isi/`; kembalikan (dir_isi, asal).
fn ambil_sumber(state: &Path, sumber: &SumberPaket) -> Hasil<(PathBuf, PathBuf, Value)> {
    let tmp = dir_sementara(state, "paket")?;
    let hasil = (|| -> Hasil<(PathBuf, Value)> {
        match sumber {
            SumberPaket::Lokal(jalur) => {
                if jalur.is_file() {
                    let nama = jalur.file_name().unwrap_or_default().to_string_lossy();
                    if nama.ends_with(".tgz") || nama.ends_with(".tar.gz") {
                        let isi = tmp.join("isi");
                        std::fs::create_dir_all(&isi).map_err(|e| e.to_string())?;
                        jalankan_perintah("tar", &["-xzf",
                            &jalur.canonicalize().map_err(|e| e.to_string())?.display().to_string(),
                            "-C", &isi.display().to_string()])?;
                        // Tarball npm membungkus package/
                        let akar = if isi.join("package").is_dir() { isi.join("package") } else { isi };
                        return Ok((akar, json!({"type": "local-tarball",
                            "origin": jalur.display().to_string()})));
                    }
                    return Err(format!("Berkas lokal harus .tgz/.tar.gz: {}", jalur.display()));
                }
                Ok((jalur.clone(), json!({"type": "local",
                    "origin": jalur.canonicalize().unwrap_or_else(|_| jalur.clone())
                        .display().to_string()})))
            }
            SumberPaket::Git { url, referensi } => {
                let isi = tmp.join("isi");
                let mut args: Vec<String> = vec!["clone".into(), "--depth".into(), "1".into()];
                if let Some(r) = referensi {
                    if r.starts_with('-') { return Err("Ref git tidak valid".into()); }
                    args.push("--branch".into()); args.push(r.clone());
                }
                args.push("--".into()); args.push(url.clone());
                args.push(isi.display().to_string());
                let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
                jalankan_perintah("git", &refs)
                    .map_err(|e| format!("git clone gagal: {e}"))?;
                Ok((isi, json!({"type": "git", "origin": url, "ref": referensi})))
            }
            SumberPaket::Npm { spec } => {
                if spec.starts_with('-') { return Err("Spec npm tidak valid".into()); }
                // npm pack hanya mengunduh tarball; tidak ada lifecycle
                // script yang dijalankan (beda dengan npm install).
                let out = Command::new("npm")
                    .args(["pack", "--silent", "--ignore-scripts", spec])
                    .current_dir(&tmp).output()
                    .map_err(|e| format!("npm tidak bisa dijalankan: {e}"))?;
                if !out.status.success() {
                    return Err(format!("npm pack {spec} gagal: {}",
                        String::from_utf8_lossy(&out.stderr).trim()));
                }
                let tgz = std::fs::read_dir(&tmp).map_err(|e| e.to_string())?
                    .flatten().map(|e| e.path())
                    .find(|p| p.extension().map(|x| x == "tgz").unwrap_or(false))
                    .ok_or("npm pack tidak menghasilkan tarball")?;
                let isi = tmp.join("isi");
                std::fs::create_dir_all(&isi).map_err(|e| e.to_string())?;
                jalankan_perintah("tar", &["-xzf", &tgz.display().to_string(),
                    "-C", &isi.display().to_string()])?;
                let akar = if isi.join("package").is_dir() { isi.join("package") } else { isi };
                Ok((akar, json!({"type": "npm", "origin": spec})))
            }
        }
    })();
    match hasil {
        Ok((isi, asal)) => Ok((isi, tmp, asal)),
        Err(e) => { let _ = std::fs::remove_dir_all(&tmp); Err(e) }
    }
}

fn pasang_paket(state: &Path, jenis: JenisPaket, sumber_teks: &str,
                args: &[String], nama_timpa: Option<&str>) -> Hasil<String> {
    let referensi = nilai_flag(args, "--ref");
    let sumber = klasifikasi_sumber(sumber_teks, referensi)?;
    let (isi, tmp, asal) = ambil_sumber(state, &sumber)?;
    let hasil = (|| -> Hasil<String> {
        // Plugin yang terbaca sebagai ekstensi (manifest id aman)
        // dipasang lewat jalur resmi extensions::pasang_ekstensi
        // (staging, anti-symlink, .env dilewati, tanda terima
        // .monclaw-install.json); provenance CLI tetap ditulis untuk
        // `update`. Manifest tanpa id aman / entry hilang jatuh ke
        // jalur lama di bawah (nama di-slug dari manifest), persis
        // perilaku sebelumnya.
        if jenis == JenisPaket::Plugin {
            if let Ok(Some(ekstensi)) = monclaw_extensions::baca_ekstensi_dir(&isi) {
                let nama_cocok = nama_timpa
                    .map(|n| n == ekstensi.id)
                    .unwrap_or(true);
                if nama_cocok {
                    let induk = state.join(jenis.dir());
                    std::fs::create_dir_all(&induk).map_err(|e| e.to_string())?;
                    let tujuan = induk.join(&ekstensi.id);
                    if tujuan.exists() && !ada_flag(args, "--force") {
                        return Err(format!("{} \"{}\" sudah terpasang di {}. Pakai update, atau install --force.",
                            jenis.nama(), ekstensi.id, tujuan.display()));
                    }
                    let opsi = monclaw_extensions::OpsiPasang {
                        timpa: ada_flag(args, "--force"),
                        // Batas sama dengan penyalin paket CLI lama.
                        maks_berkas: 10_000,
                        maks_byte: 200 * 1024 * 1024,
                    };
                    let terpasang = monclaw_extensions::pasang_ekstensi(&isi, &induk, &opsi)?;
                    let nama = terpasang.ekstensi.id.clone();
                    let mut prov = asal.clone();
                    prov["name"] = json!(nama);
                    prov["kind"] = json!(jenis.nama());
                    prov["installedAt"] = json!(sekarang_unix());
                    let _ = tulis_aman(&tujuan.join(".monclaw-source.json"),
                        &(serde_json::to_string_pretty(&prov).unwrap_or_default() + "\n"));
                    println!("{} \"{nama}\" terpasang di {} ({} berkas, {})",
                        jenis.nama(), tujuan.display(),
                        terpasang.berkas_disalin, format_ukuran(terpasang.byte_disalin));
                    audit(state, &format!("{}.install", jenis.nama()),
                        json!({"name": nama, "sourceType": asal["type"]}));
                    return Ok(nama);
                }
            }
        }
        let nama = match nama_timpa {
            Some(n) => slug_aman(n)?,
            None => nama_paket(&isi, jenis)?,
        };
        let induk = state.join(jenis.dir());
        std::fs::create_dir_all(&induk).map_err(|e| e.to_string())?;
        let tujuan = induk.join(&nama);
        if tujuan.exists() && !ada_flag(args, "--force") {
            return Err(format!("{} \"{nama}\" sudah terpasang di {}. Pakai update, atau install --force.",
                jenis.nama(), tujuan.display()));
        }
        // Stage dulu, baru tukar — kegagalan tidak merusak yang lama.
        let staging = induk.join(format!(".staging-{nama}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&staging);
        let mut hitung = (0usize, 0u64);
        let salin = salin_paket(&isi, &staging, &mut hitung)
            .and_then(|_| nama_paket(&staging, jenis).map(|_| ()));
        if let Err(e) = salin {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(e);
        }
        let mut prov = asal.clone();
        prov["name"] = json!(nama);
        prov["kind"] = json!(jenis.nama());
        prov["installedAt"] = json!(sekarang_unix());
        let _ = tulis_aman(&staging.join(".monclaw-source.json"),
            &(serde_json::to_string_pretty(&prov).unwrap_or_default() + "\n"));
        let cadangan = induk.join(format!(".lama-{nama}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&cadangan);
        if tujuan.exists() {
            std::fs::rename(&tujuan, &cadangan).map_err(|e| e.to_string())?;
        }
        match std::fs::rename(&staging, &tujuan) {
            Ok(()) => { let _ = std::fs::remove_dir_all(&cadangan); }
            Err(e) => {
                if cadangan.exists() { let _ = std::fs::rename(&cadangan, &tujuan); }
                return Err(format!("Pasang {}: {e}", tujuan.display()));
            }
        }
        println!("{} \"{nama}\" terpasang di {} ({} berkas, {})",
            jenis.nama(), tujuan.display(), hitung.0, format_ukuran(hitung.1));
        audit(state, &format!("{}.install", jenis.nama()),
            json!({"name": nama, "sourceType": asal["type"]}));
        Ok(nama)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    hasil
}

fn daftar_paket(state: &Path, jenis: JenisPaket, json_out: bool) -> Hasil<()> {
    let induk = state.join(jenis.dir());
    let nonaktif = state.join(format!("{}-disabled", jenis.dir()));
    let mut baris: Vec<Value> = vec![];
    let kumpulkan = |dir: &Path, aktif: bool, baris: &mut Vec<Value>| {
        if let Ok(entri) = std::fs::read_dir(dir) {
            let mut nama: Vec<PathBuf> = entri.flatten().map(|e| e.path())
                .filter(|p| p.is_dir()
                    && !p.file_name().unwrap_or_default().to_string_lossy().starts_with('.'))
                .collect();
            nama.sort();
            for p in nama {
                let prov: Value = std::fs::read_to_string(p.join(".monclaw-source.json"))
                    .ok().and_then(|t| serde_json::from_str(&t).ok())
                    .unwrap_or_else(|| json!({"type": "manual"}));
                baris.push(json!({
                    "name": p.file_name().unwrap_or_default().to_string_lossy(),
                    "path": p.display().to_string(), "enabled": aktif,
                    "source": prov, "sizeBytes": ukuran_dir(&p)}));
            }
        }
    };
    kumpulkan(&induk, true, &mut baris);
    kumpulkan(&nonaktif, false, &mut baris);
    // Plugin: laporan penemuan resmi extensions (bentuk, tool/kanal,
    // status native katalog, diagnostik manifest rusak/ganda).
    let laporan = if jenis == JenisPaket::Plugin {
        monclaw_extensions::temukan_ekstensi(&[induk.clone(), nonaktif.clone()])
    } else {
        Default::default()
    };
    if json_out {
        let mut keluar = json!({jenis.dir(): baris});
        if jenis == JenisPaket::Plugin {
            keluar["discovered"] = serde_json::to_value(&laporan.ekstensi)
                .unwrap_or_else(|_| json!([]));
            keluar["problems"] = serde_json::to_value(&laporan.masalah)
                .unwrap_or_else(|_| json!([]));
        }
        cetak_json(&keluar);
        return Ok(());
    }
    if baris.is_empty() && laporan.masalah.is_empty() {
        println!("Tidak ada {}. Pasang: monclaw {} install <path|git|npm:pkg>",
            jenis.nama(), jenis.dir());
        return Ok(());
    }
    // Deskripsi dari pemuat resmi bila aktif; penemuan ekstensi
    // melengkapi plugin TS/bundel yang tidak dimuat muat_plugin.
    let mut deskripsi: std::collections::BTreeMap<String, String> = match jenis {
        JenisPaket::Plugin => monclaw_extensions::muat_plugin(&[induk.clone()])
            .into_iter().map(|p| (p.name, p.description)).collect(),
        JenisPaket::Skill => monclaw_extensions::muat_skill(&[induk.clone()])
            .into_iter().map(|s| (s.name, s.description)).collect(),
    };
    for e in &laporan.ekstensi {
        deskripsi.entry(e.id.clone()).or_insert_with(|| e.description.clone());
        if let Some(dir_nama) = e.dir.file_name().map(|n| n.to_string_lossy().to_string()) {
            deskripsi.entry(dir_nama).or_insert_with(|| e.description.clone());
        }
    }
    for b in &baris {
        let nama = b["name"].as_str().unwrap_or("-");
        println!("{:<24} {} {:<14} {}",
            nama,
            if b["enabled"].as_bool().unwrap_or(false) { "aktif  " } else { "nonaktif" },
            b["source"]["type"].as_str().unwrap_or("manual"),
            deskripsi.get(nama).cloned().unwrap_or_default());
    }
    for masalah in &laporan.masalah {
        println!("! {}: {}", masalah.dir.display(), masalah.pesan);
    }
    Ok(())
}

pub fn paket_cmd(jenis_plugin: bool, args: &[String]) -> Hasil<()> {
    let jenis = if jenis_plugin { JenisPaket::Plugin } else { JenisPaket::Skill };
    let state = direktori_state()?;
    std::fs::create_dir_all(state.join(jenis.dir())).map_err(|e| e.to_string())?;
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");
    let sisa = if args.is_empty() { &[][..] } else { &args[1..] };
    match sub {
        "list" | "ls" => daftar_paket(&state, jenis, ada_flag(sisa, "--json")),
        "discover" | "temukan" | "scan" => {
            if jenis != JenisPaket::Plugin {
                return Err("discover hanya untuk plugins (penemuan ekstensi); skills pakai list".into());
            }
            let dirs: Vec<PathBuf> = posisional(sisa, &[]).into_iter()
                .map(PathBuf::from).collect();
            let dirs = if dirs.is_empty() {
                vec![state.join("plugins"), state.join("plugins-disabled")]
            } else { dirs };
            let laporan = monclaw_extensions::temukan_ekstensi(&dirs);
            if ada_flag(sisa, "--json") {
                cetak_json(&json!({
                    "discovered": serde_json::to_value(&laporan.ekstensi)
                        .unwrap_or_else(|_| json!([])),
                    "problems": serde_json::to_value(&laporan.masalah)
                        .unwrap_or_else(|_| json!([])),
                }));
                return Ok(());
            }
            if laporan.ekstensi.is_empty() && laporan.masalah.is_empty() {
                println!("Tidak ada ekstensi ditemukan di {}.",
                    dirs.iter().map(|d| d.display().to_string())
                        .collect::<Vec<_>>().join(", "));
                return Ok(());
            }
            for e in &laporan.ekstensi {
                let versi = if e.version.is_empty() {
                    String::new()
                } else { format!(" v{}", e.version) };
                println!("{:<24} {:?}{} {} — {}",
                    e.id, e.bentuk, versi, e.dir.display(), e.description);
            }
            for masalah in &laporan.masalah {
                println!("! {}: {}", masalah.dir.display(), masalah.pesan);
            }
            Ok(())
        }
        "install" | "add" => {
            let sumber = posisional(sisa, &["--ref", "--name"]).into_iter().next()
                .ok_or_else(|| format!("Penggunaan: monclaw {} install <path|url-git|github:owner/repo|npm:pkg> [--ref <branch>] [--force]",
                    jenis.dir()))?;
            let nama = nilai_flag(sisa, "--name");
            pasang_paket(&state, jenis, &sumber, sisa, nama.as_deref())?;
            Ok(())
        }
        "update" | "upgrade" => {
            let target = posisional(sisa, &["--ref"]);
            let nama_list: Vec<String> = if ada_flag(sisa, "--all") || target.is_empty() {
                let induk = state.join(jenis.dir());
                std::fs::read_dir(&induk).map(|e| e.flatten()
                    .filter(|x| x.path().join(".monclaw-source.json").is_file())
                    .map(|x| x.file_name().to_string_lossy().to_string()).collect())
                    .unwrap_or_default()
            } else { target };
            if nama_list.is_empty() {
                println!("Tidak ada {} dengan catatan sumber untuk di-update.", jenis.nama());
                return Ok(());
            }
            let mut gagal = 0;
            for nama in &nama_list {
                let nama = slug_aman(nama)?;
                let prov_path = state.join(jenis.dir()).join(&nama)
                    .join(".monclaw-source.json");
                let prov: Value = std::fs::read_to_string(&prov_path).ok()
                    .and_then(|t| serde_json::from_str(&t).ok())
                    .ok_or_else(|| format!("{nama}: tidak ada .monclaw-source.json (pasang manual?) — update tidak tahu sumbernya, install ulang dengan --force"))?;
                let asal = prov["origin"].as_str().unwrap_or_default().to_string();
                let sumber_teks = match prov["type"].as_str() {
                    Some("npm") => format!("npm:{asal}"),
                    _ => asal,
                };
                let mut a: Vec<String> = vec!["--force".into()];
                if let Some(r) = nilai_flag(sisa, "--ref")
                    .or_else(|| prov["ref"].as_str().map(String::from)) {
                    a.push("--ref".into()); a.push(r);
                }
                match pasang_paket(&state, jenis, &sumber_teks, &a, Some(&nama)) {
                    Ok(_) => {}
                    Err(e) => { eprintln!("Update {nama} gagal: {e}"); gagal += 1; }
                }
            }
            if gagal > 0 { Err(format!("{gagal} update gagal")) } else { Ok(()) }
        }
        "remove" | "rm" | "uninstall" | "delete" => {
            let nama = posisional(sisa, &[]).into_iter().next()
                .ok_or_else(|| format!("Penggunaan: monclaw {} remove <nama> --force", jenis.dir()))?;
            let nama = slug_aman(&nama)?;
            if !ada_flag(sisa, "--force") && !ada_flag(sisa, "--yes") {
                return Err(format!("Menghapus {} \"{nama}\" permanen. Ulangi dengan --force (atau disable untuk menonaktifkan).",
                    jenis.nama()));
            }
            let mut ada = false;
            for induk in [jenis.dir().to_string(), format!("{}-disabled", jenis.dir())] {
                let induk_path = state.join(&induk);
                let tujuan = induk_path.join(&nama);
                if !tujuan.is_dir() { continue; }
                // Plugin: jalur resmi copot_ekstensi (hanya menghapus
                // bila manifest/tanda terima cocok dengan id); paket
                // manual ber-slug beda jatuh ke hapus langsung lama.
                let dicopot = jenis == JenisPaket::Plugin
                    && monclaw_extensions::copot_ekstensi(&induk_path, &nama).is_ok();
                if !dicopot {
                    std::fs::remove_dir_all(&tujuan).map_err(|e| e.to_string())?;
                }
                ada = true;
            }
            if !ada { return Err(format!("{} \"{nama}\" tidak ditemukan", jenis.nama())); }
            println!("{} \"{nama}\" dihapus.", jenis.nama());
            audit(&state, &format!("{}.remove", jenis.nama()), json!({"name": nama}));
            Ok(())
        }
        "enable" | "disable" => {
            let nama = posisional(sisa, &[]).into_iter().next()
                .ok_or_else(|| format!("Penggunaan: monclaw {} {sub} <nama>", jenis.dir()))?;
            let nama = slug_aman(&nama)?;
            let (dari, ke) = if sub == "disable" {
                (state.join(jenis.dir()).join(&nama),
                 state.join(format!("{}-disabled", jenis.dir())).join(&nama))
            } else {
                (state.join(format!("{}-disabled", jenis.dir())).join(&nama),
                 state.join(jenis.dir()).join(&nama))
            };
            if !dari.is_dir() {
                return Err(format!("{} \"{nama}\" tidak ada di {}", jenis.nama(), dari.display()));
            }
            if ke.exists() { return Err(format!("Tujuan sudah ada: {}", ke.display())); }
            if let Some(induk) = ke.parent() {
                std::fs::create_dir_all(induk).map_err(|e| e.to_string())?;
            }
            std::fs::rename(&dari, &ke).map_err(|e| e.to_string())?;
            println!("{} \"{nama}\" {}.", jenis.nama(),
                if sub == "disable" { "dinonaktifkan" } else { "diaktifkan" });
            audit(&state, &format!("{}.{sub}", jenis.nama()), json!({"name": nama}));
            Ok(())
        }
        "info" | "show" => {
            let nama = posisional(sisa, &[]).into_iter().next()
                .ok_or_else(|| format!("Penggunaan: monclaw {} info <nama>", jenis.dir()))?;
            let nama = slug_aman(&nama)?;
            for (induk, aktif) in [(jenis.dir().to_string(), true),
                                   (format!("{}-disabled", jenis.dir()), false)] {
                let dir = state.join(&induk).join(&nama);
                if dir.is_dir() {
                    let prov: Value = std::fs::read_to_string(dir.join(".monclaw-source.json"))
                        .ok().and_then(|t| serde_json::from_str(&t).ok())
                        .unwrap_or_else(|| json!({"type": "manual"}));
                    let mut keluar = json!({"name": nama, "kind": jenis.nama(),
                        "enabled": aktif, "path": dir.display().to_string(),
                        "sizeBytes": ukuran_dir(&dir), "source": prov});
                    if jenis == JenisPaket::Plugin {
                        keluar["extension"] =
                            match monclaw_extensions::baca_ekstensi_dir(&dir) {
                                Ok(Some(e)) => serde_json::to_value(&e)
                                    .unwrap_or(Value::Null),
                                Ok(None) => Value::Null,
                                Err(pesan) => json!({"error": pesan}),
                            };
                    }
                    cetak_json(&keluar);
                    return Ok(());
                }
            }
            Err(format!("{} \"{nama}\" tidak ditemukan", jenis.nama()))
        }
        lain => Err(format!("Sub-perintah {} tidak dikenal: {lain} (list|discover|install|update|remove|enable|disable|info)",
            jenis.dir())),
    }
}

// ---------- nodes / devices / pair / qr ----------

fn redaksi(v: &Value) -> Value {
    monclaw_gateway::methods::redaksi_perangkat(v)
}

fn tampil_perangkat(dok: &Value, hanya_node: bool, json_out: bool) {
    let pending: Vec<Value> = larik(dok, "pendingDevices").iter()
        .filter(|p| !hanya_node || p.get("role").and_then(|v| v.as_str()) == Some("node"))
        .cloned().collect();
    let paired: Vec<Value> = larik(dok, "pairedDevices").iter()
        .filter(|p| !hanya_node
            || p.get("role").and_then(|v| v.as_str()) == Some("node")
            || p.get("roles").and_then(|v| v.as_array())
                .map(|a| a.iter().any(|r| r.as_str() == Some("node"))).unwrap_or(false))
        .map(redaksi).collect();
    let nodes = dok.get("nodes").cloned().unwrap_or_else(|| json!({}));
    if json_out {
        cetak_json(&json!({"pending": pending, "paired": paired, "nodes": nodes}));
        return;
    }
    println!("Pending ({}):", pending.len());
    for p in &pending {
        println!("  {} device={} role={} {}",
            p["requestId"].as_str().unwrap_or("-"),
            p["deviceId"].as_str().unwrap_or("-"),
            p["role"].as_str().unwrap_or("-"),
            p["displayName"].as_str().unwrap_or(""));
    }
    println!("Terpairing ({}):", paired.len());
    for p in &paired {
        println!("  {} role={} {} {}",
            p["deviceId"].as_str().unwrap_or("-"),
            p["role"].as_str().unwrap_or("-"),
            p["operatorLabel"].as_str()
                .or_else(|| p["displayName"].as_str()).unwrap_or(""),
            p["platform"].as_str().unwrap_or(""));
    }
    if hanya_node {
        if let Some(obj) = nodes.as_object() {
            println!("Node dikenal ({}):", obj.len());
            for (id, n) in obj {
                println!("  {id} {} perintah={}",
                    n["displayName"].as_str().unwrap_or(""),
                    n.get("commands").map(|c| c.to_string()).unwrap_or_default());
            }
        }
    }
    if pending.is_empty() && paired.is_empty() {
        println!("Belum ada perangkat. Buat kode setup: monclaw qr");
    }
}

/// Setujui/tolak permintaan pairing berdasarkan requestId, deviceId,
/// atau kode 8 karakter. Mengembalikan deviceId.
fn putus_pairing(state: &Path, kunci: &str, setujui: bool) -> Hasil<String> {
    let mut dok = muat_registry(state);
    let permintaan = larik(&dok, "pendingDevices").iter().find(|p| {
        p["requestId"].as_str() == Some(kunci) || p["deviceId"].as_str() == Some(kunci)
    }).cloned().or_else(|| {
        let kode = kunci.to_ascii_uppercase();
        let entri = larik(&dok, "pairCodes").iter()
            .find(|k| k["code"].as_str() == Some(&kode)).cloned()?;
        let rid = entri["requestId"].as_str()?.to_string();
        larik(&dok, "pendingDevices").iter()
            .find(|p| p["requestId"].as_str() == Some(&rid)).cloned()
    }).ok_or_else(|| format!("Permintaan pairing tidak ditemukan: {kunci} (lihat: monclaw pair list)"))?;
    let request_id = permintaan["requestId"].as_str().unwrap_or_default().to_string();
    let device_id = permintaan["deviceId"].as_str().unwrap_or_default().to_string();
    if setujui {
        let role = permintaan["role"].as_str().unwrap_or("operator").to_string();
        let scopes: Vec<String> = permintaan.get("scopes")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect())
            .unwrap_or_default();
        // Token diterbitkan & hanya hash-nya disimpan; token mentah
        // tidak dicetak (perangkat menerimanya saat connect ulang).
        let (_perangkat, _token) = monclaw_gateway::methods::pasangkan_perangkat(
            &mut dok, &permintaan, &role, &scopes, "cli");
        if role == "node" {
            monclaw_gateway::methods::catat_node(&mut dok, &device_id, &permintaan, false);
        }
    } else {
        seksi_larik(&mut dok, "pendingDevices")
            .retain(|p| p["requestId"].as_str() != Some(&request_id));
    }
    for kode in seksi_larik(&mut dok, "pairCodes").iter_mut() {
        if kode["requestId"].as_str() == Some(&request_id) {
            kode["status"] = json!(if setujui { "approved" } else { "rejected" });
        }
    }
    simpan_registry(state, &dok)?;
    audit(state, if setujui { "pair.approve" } else { "pair.reject" },
        json!({"deviceId": device_id, "requestId": request_id}));
    Ok(device_id)
}

fn hapus_perangkat(state: &Path, device_id: &str, hanya_node: bool) -> Hasil<()> {
    let mut dok = muat_registry(state);
    let sebelum = larik(&dok, "pairedDevices").len();
    seksi_larik(&mut dok, "pairedDevices")
        .retain(|d| d["deviceId"].as_str() != Some(device_id));
    let mut ada_node = false;
    if hanya_node {
        if let Some(obj) = dok.get_mut("nodes").and_then(|n| n.as_object_mut()) {
            ada_node = obj.remove(device_id).is_some();
        }
        if let Some(obj) = dok.get_mut("pendingWork").and_then(|n| n.as_object_mut()) {
            obj.remove(device_id);
        }
    }
    if larik(&dok, "pairedDevices").len() == sebelum && !ada_node {
        return Err(format!("Perangkat/node tidak ditemukan: {device_id}"));
    }
    simpan_registry(state, &dok)?;
    audit(state, "device.remove", json!({"deviceId": device_id}));
    println!("{device_id} dihapus (token pairing ikut dicabut).");
    Ok(())
}

pub fn nodes_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");
    let sisa = if args.is_empty() { &[][..] } else { &args[1..] };
    match sub {
        "list" | "ls" | "status" =>
            { tampil_perangkat(&muat_registry(&state), true, ada_flag(sisa, "--json")); Ok(()) }
        "describe" | "show" | "info" => {
            let id = posisional(sisa, &[]).into_iter().next()
                .ok_or("Penggunaan: monclaw nodes describe <nodeId>")?;
            let dok = muat_registry(&state);
            let node = dok.get("nodes").and_then(|n| n.get(&id)).cloned();
            let perangkat = larik(&dok, "pairedDevices").iter()
                .find(|d| d["deviceId"].as_str() == Some(&id)).map(redaksi);
            if node.is_none() && perangkat.is_none() {
                return Err(format!("Node tidak dikenal: {id}"));
            }
            cetak_json(&json!({"nodeId": id, "node": node, "device": perangkat,
                "note": "status connected hanya diketahui gateway yang sedang jalan"}));
            Ok(())
        }
        "rename" => {
            let pos = posisional(sisa, &[]);
            let (Some(id), Some(_nama)) = (pos.first(), pos.get(1)) else {
                return Err("Penggunaan: monclaw nodes rename <nodeId> <nama...>".into());
            };
            let nama = pos[1..].join(" ");
            let mut dok = muat_registry(&state);
            let mut ada = false;
            if let Some(n) = dok.get_mut("nodes").and_then(|x| x.as_object_mut())
                .and_then(|o| o.get_mut(id)) {
                n["displayName"] = json!(nama); ada = true;
            }
            for p in seksi_larik(&mut dok, "pairedDevices").iter_mut() {
                if p["deviceId"].as_str() == Some(id) {
                    p["operatorLabel"] = json!(nama); ada = true;
                }
            }
            if !ada { return Err(format!("Node tidak dikenal: {id}")); }
            simpan_registry(&state, &dok)?;
            println!("Node {id} -> \"{nama}\"");
            Ok(())
        }
        "remove" | "rm" => {
            let id = posisional(sisa, &[]).into_iter().next()
                .ok_or("Penggunaan: monclaw nodes remove <nodeId> --force")?;
            if !ada_flag(sisa, "--force") {
                return Err("Menghapus node mencabut pairing-nya. Ulangi dengan --force.".into());
            }
            hapus_perangkat(&state, &id, true)
        }
        "invoke" => {
            // Antrekan invoke persis skema gateway; gateway mengirimnya
            // saat node connect (flush_invoke_node) / node online.
            let pos = posisional(sisa, &["--params", "--idempotency-key"]);
            let (Some(id), Some(perintah)) = (pos.first(), pos.get(1)) else {
                return Err("Penggunaan: monclaw nodes invoke <nodeId> <command> [--params '<json>']".into());
            };
            let params: Value = match nilai_flag(sisa, "--params") {
                Some(t) => serde_json::from_str(&t)
                    .map_err(|e| format!("--params bukan JSON valid: {e}"))?,
                None => Value::Null,
            };
            let mut dok = muat_registry(&state);
            let dikenal = dok.get("nodes").and_then(|n| n.get(id)).is_some()
                || larik(&dok, "pairedDevices").iter()
                    .any(|d| d["deviceId"].as_str() == Some(id));
            if !dikenal { return Err(format!("Node tidak dikenal: {id}")); }
            let invoke_id = format!("invoke-{}-{}", sekarang_unix(), std::process::id());
            let idem = nilai_flag(sisa, "--idempotency-key")
                .unwrap_or_else(|| invoke_id.clone());
            if let Some(lama) = larik(&dok, "invokes").iter().find(|i|
                i["idempotencyKey"].as_str() == Some(&idem)
                && i["nodeId"].as_str() == Some(id)) {
                println!("Invoke sudah ada: {} status={}",
                    lama["id"].as_str().unwrap_or("-"),
                    lama["status"].as_str().unwrap_or("-"));
                return Ok(());
            }
            seksi_larik(&mut dok, "invokes").push(json!({
                "id": invoke_id, "nodeId": id, "command": perintah,
                "params": params, "timeoutMs": 30000,
                "idempotencyKey": idem, "status": "queued",
                "createdAtMs": sekarang_unix() * 1000, "progress": []}));
            simpan_registry(&state, &dok)?;
            println!("Invoke {invoke_id} diantrekan untuk node {id} ({perintah}); terkirim saat node terhubung ke gateway.");
            audit(&state, "node.invoke.queue", json!({"nodeId": id, "command": perintah}));
            Ok(())
        }
        "pending" => {
            let dok = muat_registry(&state);
            cetak_json(&json!({"pendingWork": dok.get("pendingWork").cloned().unwrap_or(json!({})),
                "invokes": larik(&dok, "invokes")}));
            Ok(())
        }
        lain => Err(format!("Sub-perintah nodes tidak dikenal: {lain} (list|describe|rename|remove|invoke|pending)")),
    }
}

pub fn devices_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");
    let sisa = if args.is_empty() { &[][..] } else { &args[1..] };
    match sub {
        "list" | "ls" => { tampil_perangkat(&muat_registry(&state), false, ada_flag(sisa, "--json")); Ok(()) }
        "pending" => {
            let dok = muat_registry(&state);
            cetak_json(&json!({"pending": larik(&dok, "pendingDevices")}));
            Ok(())
        }
        "approve" => {
            let kunci = posisional(sisa, &[]).into_iter().next()
                .ok_or("Penggunaan: monclaw devices approve <requestId|deviceId|kode>")?;
            let id = putus_pairing(&state, &kunci, true)?;
            println!("Perangkat {id} disetujui.");
            Ok(())
        }
        "reject" => {
            let kunci = posisional(sisa, &[]).into_iter().next()
                .ok_or("Penggunaan: monclaw devices reject <requestId|deviceId|kode>")?;
            let id = putus_pairing(&state, &kunci, false)?;
            println!("Permintaan perangkat {id} ditolak.");
            Ok(())
        }
        "remove" | "rm" => {
            let id = posisional(sisa, &[]).into_iter().next()
                .ok_or("Penggunaan: monclaw devices remove <deviceId> --force")?;
            if !ada_flag(sisa, "--force") {
                return Err("Menghapus perangkat mencabut token-nya. Ulangi dengan --force.".into());
            }
            hapus_perangkat(&state, &id, false)
        }
        "rename" => {
            let pos = posisional(sisa, &[]);
            let (Some(id), Some(_)) = (pos.first(), pos.get(1)) else {
                return Err("Penggunaan: monclaw devices rename <deviceId> <label...>".into());
            };
            let label = pos[1..].join(" ");
            if label.chars().count() > 64 { return Err("Label maks 64 karakter".into()); }
            let mut dok = muat_registry(&state);
            let mut ada = false;
            for p in seksi_larik(&mut dok, "pairedDevices").iter_mut() {
                if p["deviceId"].as_str() == Some(id) {
                    p["operatorLabel"] = json!(label); ada = true;
                }
            }
            if !ada { return Err(format!("Perangkat tidak ditemukan: {id}")); }
            simpan_registry(&state, &dok)?;
            println!("Perangkat {id} -> \"{label}\"");
            Ok(())
        }
        lain => Err(format!("Sub-perintah devices tidak dikenal: {lain} (list|pending|approve|reject|remove|rename)")),
    }
}

pub fn pair_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");
    let sisa = if args.is_empty() { &[][..] } else { &args[1..] };
    match sub {
        "list" | "ls" => { tampil_perangkat(&muat_registry(&state), false, ada_flag(sisa, "--json")); Ok(()) }
        "approve" | "reject" => {
            let kunci = posisional(sisa, &[]).into_iter().next()
                .ok_or_else(|| format!("Penggunaan: monclaw pair {sub} <requestId|deviceId|kode>"))?;
            let id = putus_pairing(&state, &kunci, sub == "approve")?;
            println!("Pairing {id} {}.", if sub == "approve" { "disetujui" } else { "ditolak" });
            Ok(())
        }
        "code" => {
            let kode = posisional(sisa, &[]).into_iter().next()
                .ok_or("Penggunaan: monclaw pair code <KODE> [--approve|--reject]")?;
            if ada_flag(sisa, "--approve") || ada_flag(sisa, "--reject") {
                let id = putus_pairing(&state, &kode, ada_flag(sisa, "--approve"))?;
                println!("Pairing {id} diputuskan lewat kode.");
                return Ok(());
            }
            let dok = muat_registry(&state);
            let entri = larik(&dok, "pairCodes").iter()
                .find(|k| k["code"].as_str() == Some(&kode.to_ascii_uppercase()))
                .cloned().ok_or_else(|| format!("Kode pairing tidak dikenal: {kode}"))?;
            cetak_json(&entri);
            Ok(())
        }
        "setup" | "qr" => qr_cmd(sisa),
        lain => Err(format!("Sub-perintah pair tidak dikenal: {lain} (list|approve|reject|code|setup)")),
    }
}

/// Buat setup code (skema sama device.pair.setupCode gateway: hanya
/// hash bootstrap token disimpan, kode berlaku 10 menit) dan tampilkan
/// sebagai QR terminal bila `qrencode` tersedia.
pub fn qr_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    let config = Config::muat()?;
    let url = nilai_flag(args, "--url")
        .unwrap_or_else(|| format!("ws://{}:{}", config.gateway.host, config.gateway.port));
    let profil = nilai_flag(args, "--access")
        .or_else(|| nilai_flag(args, "--bootstrap-profile"))
        .unwrap_or_else(|| "limited".into());
    let access = match profil.as_str() {
        "node" | "voice-node" => "node",
        "limited" | "operator" => "limited",
        lain => return Err(format!("Profil setup tidak dikenal: {lain} (limited|node|voice-node)")),
    };
    let bootstrap = monclaw_gateway::registry::token_acak();
    let expires = sekarang_unix() * 1000 + 10 * 60 * 1000;
    let setup_id = format!("setup-{}-{}", sekarang_unix(), std::process::id());
    let mut dok = muat_registry(&state);
    // Bersihkan setup code kedaluwarsa sekalian.
    let kini = sekarang_unix() * 1000;
    seksi_larik(&mut dok, "setupCodes")
        .retain(|s| s["expiresAtMs"].as_u64().map(|e| e > kini).unwrap_or(false));
    seksi_larik(&mut dok, "setupCodes").push(json!({
        "setupId": setup_id,
        "bootstrapTokenHash": monclaw_gateway::registry::sha256_hex(bootstrap.as_bytes()),
        "profile": profil, "access": access,
        "expiresAtMs": expires, "createdAtMs": kini}));
    simpan_registry(&state, &dok)?;
    let payload = json!({"url": url, "bootstrapToken": bootstrap, "expiresAtMs": expires});
    let setup_code = monclaw_gateway::registry::base64url(payload.to_string().as_bytes());
    audit(&state, "pair.setupCode", json!({"setupId": setup_id, "access": access}));
    if ada_flag(args, "--json") {
        cetak_json(&json!({"setupId": setup_id, "setupCode": setup_code,
            "gatewayUrl": url, "access": access, "expiresAtMs": expires}));
        return Ok(());
    }
    println!("Setup code (berlaku 10 menit, sekali pakai — jangan dibagikan):");
    println!("{setup_code}");
    println!("Gateway: {url}  akses: {access}");
    match jalankan_perintah("qrencode", &["-t", "ANSIUTF8", &setup_code]) {
        Ok(qr) if !qr.is_empty() => println!("{qr}"),
        _ => println!("(QR terminal butuh `qrencode`; tanpa itu, tempel setup code di aplikasi/perangkat.)"),
    }
    Ok(())
}

// ---------- agents add/bind/team (multi-agent) ----------

fn daftar_agen_registry(state: &Path, config: &Config) -> Vec<Value> {
    let dok = muat_registry(state);
    let mut hasil = vec![json!({
        "id": "main",
        "name": config.lain.get("agent_name").and_then(|v| v.as_str()).unwrap_or("utama"),
        "workspace": config.agents.workspace.clone()
            .unwrap_or_else(|| state.join("workspace").display().to_string()),
        "model": {"primary": config.agents.model, "fallbacks": config.agents.fallback_models},
        "default": true})];
    for a in larik(&dok, "agents") { hasil.push(a.clone()); }
    hasil
}

fn cari_agen(state: &Path, config: &Config, id: &str) -> Option<Value> {
    daftar_agen_registry(state, config).into_iter()
        .find(|a| a["id"].as_str() == Some(id) || a["name"].as_str() == Some(id))
}

pub fn agents_lanjut_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    let config = Config::muat()?;
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");
    let sisa = if args.is_empty() { &[][..] } else { &args[1..] };
    match sub {
        "list" | "ls" => {
            let daftar = daftar_agen_registry(&state, &config);
            if ada_flag(sisa, "--json") {
                cetak_json(&json!({"defaultId": "main", "agents": daftar}));
                return Ok(());
            }
            for a in &daftar {
                println!("{:<16} {:<20} model {} workspace {}{}",
                    a["id"].as_str().unwrap_or("-"),
                    a["name"].as_str().unwrap_or("-"),
                    a["model"]["primary"].as_str().unwrap_or("-"),
                    a["workspace"].as_str().unwrap_or("-"),
                    if a["default"].as_bool().unwrap_or(false) { " (utama)" } else { "" });
            }
            Ok(())
        }
        "add" | "create" => {
            let nama = posisional(sisa, &["--model", "--workspace", "--id"])
                .into_iter().next()
                .ok_or("Penggunaan: monclaw agents add <nama> [--model provider/model] [--workspace <dir>]")?;
            let mut dok = muat_registry(&state);
            let dasar = nilai_flag(sisa, "--id")
                .map(|i| slug_aman(&i)).transpose()?
                .unwrap_or_else(|| slug_dari(&nama));
            let mut id = dasar.clone();
            let mut n = 2;
            while id == "main" || larik(&dok, "agents").iter()
                .any(|a| a["id"].as_str() == Some(&id)) {
                if nilai_flag(sisa, "--id").is_some() {
                    return Err(format!("Id agen sudah dipakai: {id}"));
                }
                id = format!("{dasar}-{n}"); n += 1;
            }
            let workspace = nilai_flag(sisa, "--workspace")
                .unwrap_or_else(|| state.join("agents").join(&id)
                    .join("workspace").display().to_string());
            let agen = json!({"id": id, "name": nama,
                "identity": {"name": nama}, "workspace": workspace,
                "model": {"primary": nilai_flag(sisa, "--model")
                    .unwrap_or_else(|| config.agents.model.clone()),
                    "fallbacks": []},
                "createdAtMs": sekarang_unix() * 1000});
            seksi_larik(&mut dok, "agents").push(agen);
            simpan_registry(&state, &dok)?;
            std::fs::create_dir_all(&workspace).map_err(|e| e.to_string())?;
            println!("Agen \"{nama}\" dibuat: id={id} workspace={workspace}");
            audit(&state, "agents.add", json!({"agentId": id}));
            Ok(())
        }
        "show" | "info" => {
            let id = posisional(sisa, &[]).into_iter().next()
                .ok_or("Penggunaan: monclaw agents show <id>")?;
            let agen = cari_agen(&state, &config, &id)
                .ok_or_else(|| format!("Agen tidak ditemukan: {id}"))?;
            cetak_json(&agen);
            Ok(())
        }
        "remove" | "rm" | "delete" => {
            let id = posisional(sisa, &[]).into_iter().next()
                .ok_or("Penggunaan: monclaw agents remove <id> --force")?;
            if id == "main" { return Err("Agen utama tidak bisa dihapus".into()); }
            if !ada_flag(sisa, "--force") {
                return Err("Menghapus agen (workspace dipertahankan). Ulangi dengan --force.".into());
            }
            let mut dok = muat_registry(&state);
            let sebelum = larik(&dok, "agents").len();
            seksi_larik(&mut dok, "agents").retain(|a| a["id"].as_str() != Some(&id));
            seksi_larik(&mut dok, "bindings")
                .retain(|b| b["agentId"].as_str() != Some(&id));
            if larik(&dok, "agents").len() == sebelum {
                return Err(format!("Agen tidak ditemukan: {id}"));
            }
            simpan_registry(&state, &dok)?;
            println!("Agen {id} dihapus (berkas workspace dipertahankan).");
            audit(&state, "agents.remove", json!({"agentId": id}));
            Ok(())
        }
        "bind" => {
            // agents bind <agentId> --channel telegram [--account x]
            //   [--peer id] [--group id]
            let agent_id = posisional(sisa, &["--channel", "--account", "--peer", "--group"])
                .into_iter().next()
                .ok_or("Penggunaan: monclaw agents bind <agentId> --channel <kanal> [--account <id>] [--peer <id>] [--group <id>]")?;
            let agen = cari_agen(&state, &config, &agent_id)
                .ok_or_else(|| format!("Agen tidak ditemukan: {agent_id}"))?;
            let agent_id = agen["id"].as_str().unwrap_or(&agent_id).to_string();
            let kanal = nilai_flag(sisa, "--channel")
                .ok_or("--channel wajib (mis. telegram)")?;
            if !monclaw_channels::daftar_kanal().contains(&kanal.as_str()) {
                return Err(format!("Kanal tidak dikenal: {kanal} (lihat: monclaw channels list)"));
            }
            let binding = json!({"agentId": agent_id, "channel": kanal,
                "accountId": nilai_flag(sisa, "--account"),
                "peerId": nilai_flag(sisa, "--peer"),
                "groupId": nilai_flag(sisa, "--group"),
                "createdAtMs": sekarang_unix() * 1000});
            let mut dok = muat_registry(&state);
            let sudah = larik(&dok, "bindings").iter().any(|b|
                b["agentId"] == binding["agentId"] && b["channel"] == binding["channel"]
                && b["accountId"] == binding["accountId"]
                && b["peerId"] == binding["peerId"] && b["groupId"] == binding["groupId"]);
            if sudah { println!("Binding sudah ada."); return Ok(()); }
            seksi_larik(&mut dok, "bindings").push(binding);
            simpan_registry(&state, &dok)?;
            println!("Agen {agent_id} terikat ke kanal {kanal}.");
            audit(&state, "agents.bind", json!({"agentId": agent_id, "channel": kanal}));
            Ok(())
        }
        "bindings" => {
            let dok = muat_registry(&state);
            let daftar = larik(&dok, "bindings");
            if ada_flag(sisa, "--json") {
                cetak_json(&json!({"bindings": daftar}));
                return Ok(());
            }
            if daftar.is_empty() { println!("Belum ada binding. Buat: monclaw agents bind <id> --channel telegram"); }
            for (i, b) in daftar.iter().enumerate() {
                println!("#{i} agen={} kanal={} akun={} peer={} grup={}",
                    b["agentId"].as_str().unwrap_or("-"),
                    b["channel"].as_str().unwrap_or("-"),
                    b["accountId"].as_str().unwrap_or("-"),
                    b["peerId"].as_str().unwrap_or("-"),
                    b["groupId"].as_str().unwrap_or("-"));
            }
            Ok(())
        }
        "unbind" => {
            let idx: usize = posisional(sisa, &[]).into_iter().next()
                .and_then(|v| v.parse().ok())
                .ok_or("Penggunaan: monclaw agents unbind <indeks dari agents bindings>")?;
            let mut dok = muat_registry(&state);
            let daftar = seksi_larik(&mut dok, "bindings");
            if idx >= daftar.len() { return Err(format!("Indeks binding tidak ada: {idx}")); }
            let dibuang = daftar.remove(idx);
            simpan_registry(&state, &dok)?;
            println!("Binding dihapus: agen={} kanal={}",
                dibuang["agentId"].as_str().unwrap_or("-"),
                dibuang["channel"].as_str().unwrap_or("-"));
            audit(&state, "agents.unbind", json!({"index": idx}));
            Ok(())
        }
        "team" => team_cmd(&state, &config, sisa),
        lain => Err(format!("Sub-perintah agents tidak dikenal: {lain} (list|add|show|remove|bind|bindings|unbind|team)")),
    }
}

fn team_cmd(state: &Path, config: &Config, args: &[String]) -> Hasil<()> {
    let sub = args.first().map(|s| s.as_str()).unwrap_or("list");
    let sisa = if args.is_empty() { &[][..] } else { &args[1..] };
    let mut dok = muat_registry(state);
    match sub {
        "list" | "ls" => {
            let tim = larik(&dok, "teams");
            if ada_flag(sisa, "--json") {
                cetak_json(&json!({"teams": tim}));
                return Ok(());
            }
            if tim.is_empty() { println!("Belum ada tim. Buat: monclaw agents team create <nama> <agentId...>"); }
            for t in tim {
                println!("{:<20} anggota: {}", t["name"].as_str().unwrap_or("-"),
                    t["members"].as_array().map(|a| a.iter()
                        .filter_map(|m| m.as_str()).collect::<Vec<_>>().join(", "))
                        .unwrap_or_default());
            }
            Ok(())
        }
        "create" | "add" => {
            let pos = posisional(sisa, &[]);
            let Some(nama) = pos.first() else {
                return Err("Penggunaan: monclaw agents team create <nama> <agentId...>".into());
            };
            let nama_tim = slug_aman(&slug_dari(nama))?;
            if larik(&dok, "teams").iter().any(|t| t["name"].as_str() == Some(&nama_tim)) {
                return Err(format!("Tim sudah ada: {nama_tim}"));
            }
            let mut anggota: Vec<String> = vec![];
            for id in &pos[1..] {
                let agen = cari_agen(state, config, id)
                    .ok_or_else(|| format!("Agen tidak ditemukan: {id}"))?;
                anggota.push(agen["id"].as_str().unwrap_or(id).to_string());
            }
            seksi_larik(&mut dok, "teams").push(json!({"name": nama_tim,
                "members": anggota, "createdAtMs": sekarang_unix() * 1000}));
            simpan_registry(state, &dok)?;
            println!("Tim {nama_tim} dibuat ({} anggota).", anggota.len());
            audit(state, "agents.team.create", json!({"team": nama_tim}));
            Ok(())
        }
        "add-member" | "join" => {
            let pos = posisional(sisa, &[]);
            let (Some(tim), Some(id)) = (pos.first(), pos.get(1)) else {
                return Err("Penggunaan: monclaw agents team add-member <tim> <agentId>".into());
            };
            let agen = cari_agen(state, config, id)
                .ok_or_else(|| format!("Agen tidak ditemukan: {id}"))?;
            let agent_id = agen["id"].as_str().unwrap_or(id).to_string();
            let t = seksi_larik(&mut dok, "teams").iter_mut()
                .find(|t| t["name"].as_str() == Some(tim))
                .ok_or_else(|| format!("Tim tidak ditemukan: {tim}"))?;
            let anggota = t["members"].as_array_mut()
                .ok_or("Data tim rusak")?;
            if !anggota.iter().any(|m| m.as_str() == Some(&agent_id)) {
                anggota.push(json!(agent_id));
            }
            simpan_registry(state, &dok)?;
            println!("{agent_id} masuk tim {tim}.");
            Ok(())
        }
        "remove-member" | "leave" => {
            let pos = posisional(sisa, &[]);
            let (Some(tim), Some(id)) = (pos.first(), pos.get(1)) else {
                return Err("Penggunaan: monclaw agents team remove-member <tim> <agentId>".into());
            };
            let t = seksi_larik(&mut dok, "teams").iter_mut()
                .find(|t| t["name"].as_str() == Some(tim))
                .ok_or_else(|| format!("Tim tidak ditemukan: {tim}"))?;
            if let Some(anggota) = t["members"].as_array_mut() {
                anggota.retain(|m| m.as_str() != Some(id));
            }
            simpan_registry(state, &dok)?;
            println!("{id} keluar dari tim {tim}.");
            Ok(())
        }
        "remove" | "rm" | "delete" => {
            let nama = posisional(sisa, &[]).into_iter().next()
                .ok_or("Penggunaan: monclaw agents team remove <nama> --force")?;
            if !ada_flag(sisa, "--force") {
                return Err("Menghapus tim. Ulangi dengan --force.".into());
            }
            let sebelum = larik(&dok, "teams").len();
            seksi_larik(&mut dok, "teams").retain(|t| t["name"].as_str() != Some(&nama));
            if larik(&dok, "teams").len() == sebelum {
                return Err(format!("Tim tidak ditemukan: {nama}"));
            }
            simpan_registry(state, &dok)?;
            println!("Tim {nama} dihapus.");
            Ok(())
        }
        "show" => {
            let nama = posisional(sisa, &[]).into_iter().next()
                .ok_or("Penggunaan: monclaw agents team show <nama>")?;
            let t = larik(&dok, "teams").iter()
                .find(|t| t["name"].as_str() == Some(&nama)).cloned()
                .ok_or_else(|| format!("Tim tidak ditemukan: {nama}"))?;
            cetak_json(&t);
            Ok(())
        }
        "run" => {
            // Jalankan tugas ke tiap anggota berurutan dengan model
            // agennya masing-masing; hasil anggota sebelumnya diteruskan
            // sebagai konteks. --dry-run hanya mencetak rencana.
            let pos = posisional(sisa, &[]);
            let Some(nama) = pos.first() else {
                return Err("Penggunaan: monclaw agents team run <tim> <tugas...> [--dry-run]".into());
            };
            let tugas = pos[1..].join(" ");
            if tugas.trim().is_empty() { return Err("Tugas tim kosong".into()); }
            let t = larik(&dok, "teams").iter()
                .find(|t| t["name"].as_str() == Some(nama)).cloned()
                .ok_or_else(|| format!("Tim tidak ditemukan: {nama}"))?;
            let anggota: Vec<String> = t["members"].as_array()
                .map(|a| a.iter().filter_map(|m| m.as_str().map(String::from)).collect())
                .unwrap_or_default();
            if anggota.is_empty() { return Err(format!("Tim {nama} tidak punya anggota")); }
            let mut konteks = String::new();
            for id in &anggota {
                let agen = cari_agen(state, config, id)
                    .ok_or_else(|| format!("Anggota tim tidak ditemukan: {id}"))?;
                let model = agen["model"]["primary"].as_str()
                    .unwrap_or(&config.agents.model).to_string();
                if ada_flag(sisa, "--dry-run") {
                    println!("[rencana] {id} ({model}): {tugas}");
                    continue;
                }
                println!("== {id} ({model}) ==");
                let mut cfg = config.clone();
                cfg.agents.model = model;
                if let Some(ws) = agen["workspace"].as_str() {
                    cfg.agents.workspace = Some(ws.to_string());
                }
                let prompt = if konteks.is_empty() { tugas.clone() }
                    else { format!("Tugas: {tugas}\n\nHasil anggota tim sebelumnya:\n{konteks}") };
                let h = monclaw_agent::jalankan_subagen(&cfg, state, &prompt)?;
                println!("{}", h.jawaban);
                konteks = format!("{konteks}\n[{id}] {}", h.jawaban);
            }
            if !ada_flag(sisa, "--dry-run") {
                audit(state, "agents.team.run",
                    json!({"team": nama, "members": anggota.len()}));
            }
            Ok(())
        }
        lain => Err(format!("Sub-perintah team tidak dikenal: {lain} (list|create|add-member|remove-member|remove|show|run)")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_sementara(nama: &str) -> PathBuf {
        let d = std::env::temp_dir()
            .join(format!("monclaw-cli-lanjut-{nama}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn unit_service_semua_platform() {
        let exe = Path::new("/opt/monclaw/bin/monclaw");
        let state = Path::new("/home/x/.monclaw");
        let unit = unit_systemd(exe, state);
        assert!(unit.contains("ExecStart=\"/opt/monclaw/bin/monclaw\" daemon run"));
        assert!(unit.contains("WantedBy=default.target"));
        let plist = plist_launchd(exe, state);
        assert!(plist.contains("<string>ai.monclaw.daemon</string>"));
        assert!(plist.contains("daemon</string><string>run"));
        let cmd = skrip_windows(exe, state);
        assert!(cmd.contains("daemon run"));
        let args = argumen_schtasks(Path::new("C:\\x\\monclaw-daemon.cmd"));
        assert_eq!(args[0], "/Create");
        assert!(args.iter().any(|a| a == "ONLOGON"));
    }

    #[test]
    fn klasifikasi_sumber_paket() {
        assert!(matches!(klasifikasi_sumber("npm:@scope/pkg@1.2.3", None).unwrap(),
            SumberPaket::Npm { .. }));
        assert!(matches!(klasifikasi_sumber("@scope/pkg", None).unwrap(),
            SumberPaket::Npm { .. }));
        match klasifikasi_sumber("github:owner/repo#dev", None).unwrap() {
            SumberPaket::Git { url, referensi } => {
                assert_eq!(url, "https://github.com/owner/repo.git");
                assert_eq!(referensi.as_deref(), Some("dev"));
            }
            lain => panic!("bukan git: {lain:?}"),
        }
        assert!(klasifikasi_sumber("https://user:pass@contoh.id/x.git", None).is_err());
        assert!(klasifikasi_sumber("/tidak/ada/di/sini", None).is_err());
    }

    #[test]
    fn pasang_skill_lokal_dan_tolak_env() {
        let state = state_sementara("skill");
        let sumber = state.join("sumber-skill");
        std::fs::create_dir_all(&sumber).unwrap();
        std::fs::write(sumber.join("SKILL.md"),
            "---\nname: halo-dunia\ndescription: Tes\n---\nIsi.\n").unwrap();
        std::fs::write(sumber.join(".env"), "RAHASIA=1").unwrap();
        let nama = pasang_paket(&state, JenisPaket::Skill,
            &sumber.display().to_string(), &[], None).unwrap();
        assert_eq!(nama, "halo-dunia");
        let tujuan = state.join("skills/halo-dunia");
        assert!(tujuan.join("SKILL.md").is_file());
        assert!(!tujuan.join(".env").exists(), ".env tidak boleh ikut tersalin");
        assert!(tujuan.join(".monclaw-source.json").is_file());
        // Pasang ulang tanpa --force ditolak; dengan --force (update) ok.
        assert!(pasang_paket(&state, JenisPaket::Skill,
            &sumber.display().to_string(), &[], None).is_err());
        pasang_paket(&state, JenisPaket::Skill, &sumber.display().to_string(),
            &["--force".into()], Some("halo-dunia")).unwrap();
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn pasang_plugin_lokal_validasi_manifest() {
        let state = state_sementara("plugin");
        let sumber = state.join("sumber-plugin");
        std::fs::create_dir_all(&sumber).unwrap();
        std::fs::write(sumber.join("monclaw.plugin.json"),
            r#"{"name":"cuaca","version":"1","description":"x","command":["python3","c.py"],"tools":[]}"#).unwrap();
        std::fs::write(sumber.join(".env"), "RAHASIA=1").unwrap();
        let nama = pasang_paket(&state, JenisPaket::Plugin,
            &sumber.display().to_string(), &[], None).unwrap();
        assert_eq!(nama, "cuaca");
        // Jalur resmi extensions::pasang_ekstensi: tanda terima ada,
        // provenance CLI tetap ada (untuk update), .env tidak ikut.
        let tujuan = state.join("plugins/cuaca");
        assert!(tujuan.join(monclaw_extensions::NAMA_TANDA_TERIMA).is_file());
        assert!(tujuan.join(".monclaw-source.json").is_file());
        assert!(!tujuan.join(".env").exists());
        let laporan = monclaw_extensions::temukan_ekstensi(&[state.join("plugins")]);
        assert_eq!(laporan.ekstensi.len(), 1);
        assert!(laporan.ekstensi[0].terpasang);
        // Update (--force + nama sama) lewat jalur yang sama.
        pasang_paket(&state, JenisPaket::Plugin,
            &sumber.display().to_string(), &["--force".into()], Some("cuaca")).unwrap();
        let kosong = state.join("kosong");
        std::fs::create_dir_all(&kosong).unwrap();
        assert!(pasang_paket(&state, JenisPaket::Plugin,
            &kosong.display().to_string(), &[], None).is_err());
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn pairing_approve_dan_agents_registry() {
        let state = state_sementara("pair");
        let mut dok = json!({"pendingDevices": [{
            "requestId": "pair-1", "deviceId": "dev-1", "role": "node",
            "scopes": [], "displayName": "HP"}], "pairCodes": [{
            "code": "ABCD1234", "requestId": "pair-1", "status": "pending"}]});
        simpan_registry(&state, &dok).unwrap();
        let id = putus_pairing(&state, "ABCD1234", true).unwrap();
        assert_eq!(id, "dev-1");
        dok = muat_registry(&state);
        assert_eq!(larik(&dok, "pairedDevices").len(), 1);
        assert!(larik(&dok, "pendingDevices").is_empty());
        assert!(dok["nodes"].get("dev-1").is_some());
        // Hash token ada, token mentah tidak disimpan.
        let teks = serde_json::to_string(&dok).unwrap();
        assert!(teks.contains("tokenHash"));
        let _ = std::fs::remove_dir_all(&state);
    }
}

/// Aktifkan auto-start: pasang service OS lalu mulai sekarang juga.
/// Dipakai setup wizard. Bila registrasi service gagal, berkas service
/// tetap tertulis dan start jatuh ke fallback pidfile — hasilnya
/// dilaporkan apa adanya, bukan sukses palsu.
pub fn aktifkan_autostart() -> Hasil<String> {
    let mut catatan = String::new();
    match daemon_service_cmd(&["install".into()]) {
        Some(Ok(())) => catatan.push_str("service terpasang"),
        Some(Err(e)) => {
            let ringkas = e.lines().next().unwrap_or(&e);
            catatan.push_str(&format!("registrasi service bermasalah ({ringkas}); memakai fallback"));
        }
        None => {}
    }
    match daemon_service_cmd(&["start".into()]) {
        Some(Ok(())) => Ok(format!("{catatan}, daemon jalan")),
        Some(Err(e)) => Err(format!("{catatan}, tetapi daemon gagal dimulai: {e}")),
        None => Ok(catatan),
    }
}

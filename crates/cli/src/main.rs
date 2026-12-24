//! CLI MonClaw (Rust). Bantuan Bahasa Indonesia.

use monclaw_agent::{dengan_memori, Agen};
use monclaw_core::*;
use monclaw_gateway::Gateway;
use std::io::Write;
use std::process::ExitCode;

mod setup;
mod tui;
mod ui;
mod update;
mod extra;
mod lanjut;
mod lanjut2;
mod lanjut3;

const BANTUAN: &str = "\
MonClaw — agen AI pribadi (versi Rust)

Penggunaan: monclaw <perintah> [argumen]

Perintah:
  setup | onboard | --setup           Wizard penyiapan (provider, API key, workspace, gateway, kanal)
  agent [--session <id>] <pesan...>   Kirim pesan ke agen (tanpa pesan: TUI chat)
  tui | chat                          TUI chat interaktif (panel, spinner, /help)
  daemon [run]                        Gateway + cron/heartbeat + kanal (foreground)
  daemon install|start|stop|restart|status|uninstall|logs
                                      Service auto-start systemd/launchd/Task Scheduler (fallback pidfile)
  gateway [--no-channels]             Gateway; kanal terkonfigurasi menyala otomatis bersamanya
  status                              Tampilkan status & konfigurasi ringkas
  doctor                              Periksa kesehatan instalasi
  config show|init|get|set|unset|validate|file  Konfigurasi
  dashboard|health|agents             Control UI, kesehatan gateway, agen
  sessions list|show|delete|export    Sesi agen (delete butuh --force; export [--format json|md] [--out berkas])
  logs [--lines N] [--follow]         Log berkas state (daemon.log, logs/*.log; systemd: daemon logs)
  security audit [--json]             Audit keamanan: izin berkas, bind/token gateway, exec, secret di config
  uninstall [--force] [--purge-state] Hapus service daemon; binary & workspace tidak dihapus otomatis
  backup create|reset --force         Cadangan state / reset config
  message send --channel <k> --target <id> <teks>  Kirim pesan kanal
  message send --channel <k> --target <id> --media <berkas> [--caption <teks>]
  message react|edit|delete --channel <k> --target <id> --message-id <id> [--emoji <e>|<teks>]
  models                              Daftar provider & model dikenal
  profile list [--json]               Daftar profil
  profile create <nama>               Buat profil baru
  profile clone <sumber> <target>     Klon profil (tanpa kredensial)
  profile use <nama>                  Tampilkan cara memakai profil (MONCLAW_PROFILE)
  profile delete <nama> --force       Hapus profil
  memory add <teks...>                Simpan catatan memori
  memory search <kata...>             Cari memori
  memory list                         Daftar memori
  tools                               Daftar tool agen
  channels list|test|send|daemon      Kanal telegram/discord/whatsapp/slack/signal/matrix/irc/webhook
  plugins list|discover|install|update|remove|enable|disable|info
                                      Plugin dari path lokal/git/npm:<pkg> (tanpa menjalankan skrip paket);
                                      discover [path...] memindai ekstensi + diagnostik manifest
  skills list|install|update|remove|enable|disable|info
                                      Skill (SKILL.md) dari path lokal/git/npm:<pkg>
  agents list|add|show|remove|bind|bindings|unbind|team ...
                                      Multi-agent: tambah agen, ikat ke kanal, tim agen
  nodes list|describe|rename|remove|invoke|pending
  devices list|pending|approve|reject|remove|rename
  pair list|approve|reject|code|setup Pairing perangkat/node
  qr [--url ws://...] [--access node] Setup code + QR pairing (10 menit)
  acp [info]                          Server Agent Client Protocol (JSON-RPC stdio)
  infer [--model m] [--json] <prompt> Inferensi satu kali
  capability list|show|check          Kapabilitas model/tool/kanal/gateway
  templates list|show|render          Template AGENTS/SOUL/SKILL/plugin/heartbeat
  database status|tables|check|backup SQLite state
  storage status|prune                Ukuran state & bersih log/cache lama
  hooks list|add|remove|enable|disable|run|test
  secrets list|set|unset|check        Secret .env (nilai tidak pernah dicetak)
  audit list|verify|log               Audit hash-chain
  triage [--json] [--out berkas]      Laporan diagnostik teredaksi
  cron list|add|remove|run-due        Tugas terjadwal (ekspresi cron UTC)
  mcp list|tools <server>             Server MCP di config
  migrate [berkas.db lama]            Migrasi state JSON/SQLite lama ke SQLite
  subagent <tugas...>                 Jalankan subagen sesi terpisah
  update [--check] [--no-restart]     Perbarui dari GitHub Releases; daemon direstart otomatis
  --version                           Versi
  --help                              Bantuan ini

Lingkungan: MONCLAW_HOME, MONCLAW_STATE_DIR, MONCLAW_CONFIG_PATH, MONCLAW_PROFILE
Model diatur di config agents.model, format provider/model (mis. openai/gpt-4o-mini,
ollama/llama3.1, mock/mock untuk tes tanpa API key).";

fn main() -> ExitCode {
    let argumen: Vec<String> = std::env::args().skip(1).collect();
    match jalankan(&argumen) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => { eprintln!("Error: {e}"); ExitCode::FAILURE }
    }
}

fn jalankan(args_awal: &[String]) -> Hasil<()> {
    // Flag global ala OpenClaw: --profile <nama>, --no-color, --log-level <x>
    let mut args: Vec<String> = vec![];
    let mut i = 0;
    while i < args_awal.len() {
        let a = &args_awal[i];
        if a == "--profile" { i += 1; if let Some(v) = args_awal.get(i) { std::env::set_var("MONCLAW_PROFILE", v); } }
        else if let Some(v) = a.strip_prefix("--profile=") { std::env::set_var("MONCLAW_PROFILE", v); }
        else if a == "--no-color" { std::env::set_var("NO_COLOR", "1"); }
        else if a == "--log-level" { i += 1; }
        else if a.starts_with("--log-level=") || a == "--dev" {}
        else { args.push(a.clone()); }
        i += 1;
    }
    setup::muat_env_state();
    let perintah = args.first().map(|s| s.as_str()).unwrap_or("--help");
    let sisa = &args[args.len().min(1)..];
    match perintah {
        "--help" | "-h" | "help" => { println!("{BANTUAN}"); Ok(()) }
        "--version" | "-V" | "version" => {
            println!("monclaw {} (rust)", monclaw_core::VERSI); Ok(())
        }
        "setup" | "onboard" | "configure" | "--setup" | "--onboard" => setup::setup_cmd(sisa),
        "dashboard" => extra::dashboard_cmd(),
        "health" => extra::health_cmd(),
        "sessions" => extra::sessions_cmd(sisa),
        "agents" => lanjut::agents_lanjut_cmd(sisa),
        "backup" => extra::backup_cmd(sisa),
        "reset" => extra::reset_cmd(sisa),
        "message" => extra::message_cmd(sisa),
        "logs" | "log" => lanjut3::logs_cmd(sisa),
        "security" => lanjut3::security_cmd(sisa),
        "uninstall" => lanjut3::uninstall_cmd(sisa),
        "completion" => extra::completion_cmd(sisa),
        "chat" | "tui" | "terminal" => agent_cmd(sisa),
        "docs" => { println!("Dokumentasi MonClaw: https://github.com/bromanprjkt/monclaw#readme"); println!("{BANTUAN}"); Ok(()) }
        "transcripts" => extra::transcripts_cmd(sisa),
        "update" => update::update_cmd(sisa),
        "status" => status(sisa),
        "doctor" => doctor(sisa),
        "config" => config_cmd(sisa),
        "models" => models_cmd(sisa),
        "profile" => profile_cmd(sisa),
        "memory" => memory_cmd(sisa),
        "tools" => {
            // Registri yang sama dengan agen (inti + ekstensi native),
            // bukan hanya crate tools.
            for (nama, deskripsi, _) in monclaw_agent::registri_tool_bawaan().definisi_mentah() {
                println!("{nama:<16} {deskripsi}");
            }
            Ok(())
        }
        "daemon" => match lanjut::daemon_service_cmd(sisa) {
            Some(hasil) => hasil,
            None => daemon_cmd(sisa),
        },
        "gateway" => match sisa.first().map(|s| s.as_str()) {
            Some("status") | Some("health") | Some("probe") => extra::health_cmd(),
            Some("install") | Some("start") | Some("stop") | Some("restart")
                | Some("uninstall") | Some("logs") =>
                lanjut::daemon_service_cmd(sisa).unwrap_or(Ok(())),
            _ => {
                if sisa.iter().any(|a| a == "--no-channels") {
                    std::env::set_var("MONCLAW_GATEWAY_CHANNELS", "0");
                }
                let config = Config::muat()?;
                Gateway::baru(config, direktori_state()?).jalankan()
            }
        },
        "nodes" | "node" => lanjut::nodes_cmd(sisa),
        "devices" | "device" => lanjut::devices_cmd(sisa),
        "pair" | "pairing" => lanjut::pair_cmd(sisa),
        "qr" => lanjut::qr_cmd(sisa),
        "acp" => lanjut2::acp_cmd(sisa),
        "infer" => lanjut2::infer_cmd(sisa),
        "capability" | "capabilities" => lanjut2::capability_cmd(sisa),
        "templates" | "template" => lanjut2::templates_cmd(sisa),
        "database" | "db" => lanjut2::database_cmd(sisa),
        "storage" => lanjut2::storage_cmd(sisa),
        "hooks" | "hook" => lanjut2::hooks_cmd(sisa),
        "secrets" | "secret" => lanjut2::secrets_cmd(sisa),
        "audit" => lanjut2::audit_cmd(sisa),
        "triage" => lanjut2::triage_cmd(sisa),
        "agent" => agent_cmd(sisa),
        "channels" => channels_cmd(sisa),
        "plugins" | "plugin" => lanjut::paket_cmd(true, sisa),
        "skills" | "skill" => lanjut::paket_cmd(false, sisa),
        "cron" | "automations" => cron_cmd(sisa),
        "mcp" => mcp_cmd(sisa),
        "migrate" => migrate_cmd(sisa),
        "subagent" => subagent_cmd(sisa),
        lain => Err(format!("Perintah tidak dikenal: {lain}\n\n{BANTUAN}")),
    }
}

fn status(args: &[String]) -> Hasil<()> {
    let config = Config::muat()?;
    if args.iter().any(|a| a == "--json") {
        println!("{}", serde_json::json!({"version": monclaw_core::VERSI,
            "profile": nama_profil_aktif(), "model": config.agents.model,
            "gateway": format!("http://{}:{}", config.gateway.host, config.gateway.port),
            "config": jalur_config()?.display().to_string()}));
        return Ok(());
    }
    println!("{} {}", ui::judul("🦀 MonClaw"), ui::redup(&format!("{} (rust)", monclaw_core::VERSI)));
    println!("Profil aktif : {}", nama_profil_aktif());
    println!("State dir    : {}", direktori_state()?.display());
    println!("Config       : {} ({})", jalur_config()?.display(),
        if jalur_config()?.exists() { "ada" } else { "belum ada, pakai bawaan" });
    println!("Model        : {}", config.agents.model);
    println!("Gateway      : http://{}:{}", config.gateway.host, config.gateway.port);
    println!("Tool exec    : {}", if config.tools.exec_enabled { "aktif" } else { "mati" });
    Ok(())
}

fn doctor(args: &[String]) -> Hasil<()> {
    if args.iter().any(|a| a == "--fix" || a == "--repair") {
        let state = direktori_state()?;
        std::fs::create_dir_all(&state).map_err(|e| e.to_string())?;
        if !jalur_config()?.exists() { Config::default().simpan_ke(&jalur_config()?)?; println!("[fix] Config dibuat. Jalankan monclaw setup untuk wizard."); }
    }
    if args.iter().any(|a| a == "--json") {
        let ok = Config::muat().is_ok();
        println!("{}", serde_json::json!({"ok": ok, "stateDir": direktori_state()?.display().to_string()}));
        return if ok { Ok(()) } else { Err("Config tidak valid".into()) };
    }
    let mut masalah = 0;
    let state = direktori_state()?;
    println!("[{}] State dir: {}", if state.exists() { "ok" } else { "info" }, state.display());
    match Config::muat() {
        Ok(c) => {
            println!("[ok] Config valid, model {}", c.agents.model);
            let (provider, _) = monclaw_providers::pisah_model(&c.agents.model);
            if provider != "mock" {
                let p = c.provider(&provider);
                match &p.api_key_env {
                    Some(env) if std::env::var(env).map(|v| v.trim().is_empty()).unwrap_or(true) => {
                        println!("[!] API key kosong: isi variabel {env}"); masalah += 1;
                    }
                    Some(env) => println!("[ok] API key terbaca dari {env}"),
                    None => println!("[ok] Provider {provider} tanpa API key"),
                }
            }
        }
        Err(e) => { println!("[!] {e}"); masalah += 1; }
    }
    let rumah = direktori_rumah()?;
    println!("[ok] Profil: {}", daftar_profil(&rumah).iter()
        .map(|p| p.name.clone()).collect::<Vec<_>>().join(", "));
    if masalah == 0 { println!("Sehat. Tidak ada masalah."); Ok(()) }
    else { Err(format!("{masalah} masalah ditemukan")) }
}

fn config_cmd(args: &[String]) -> Hasil<()> {
    if let Some(hasil) = extra::config_lanjut(args) { return hasil; }
    match args.first().map(|s| s.as_str()) {
        Some("show") | None => {
            println!("{}", serde_json::to_string_pretty(&Config::muat()?).unwrap());
            Ok(())
        }
        Some("init") => {
            let jalur = jalur_config()?;
            if jalur.exists() { return Err(format!("Config sudah ada di {}", jalur.display())); }
            Config::default().simpan_ke(&jalur)?;
            println!("Config dibuat: {}", jalur.display());
            Ok(())
        }
        Some(lain) => Err(format!("Sub-perintah config tidak dikenal: {lain} (pakai show|init)")),
    }
}

fn models_cmd(args: &[String]) -> Hasil<()> {
    match args.first().map(|s| s.as_str()) {
        Some("set") => {
            let model = args.get(1).ok_or("Penggunaan: monclaw models set <provider/model>")?;
            let mut c = Config::muat()?; c.agents.model = model.clone();
            c.simpan_ke(&jalur_config()?)?; println!("Model aktif: {model}"); Ok(())
        }
        Some("status") => { let c = Config::muat()?;
            if args.iter().any(|a| a == "--json") {
                println!("{}", serde_json::json!({"model": c.agents.model, "fallbacks": c.agents.fallback_models}));
            } else { println!("Model aktif: {}", c.agents.model); } Ok(()) }
        Some("list") | None => models(args.iter().any(|a| a == "--json")),
        Some(lain) => Err(format!("Sub-perintah models tidak dikenal: {lain} (list|status|set)")),
    }
}
fn models(json: bool) -> Hasil<()> {
    let config = Config::muat()?;
    // Provider bawaan + preset kompatibel + provider config pengguna
    // (mis. base_url kustom) — yang terakhir dulu tidak tampil.
    let mut daftar: Vec<String> = ["openai", "anthropic", "google", "openrouter",
        "ollama", "mock"].iter().map(|s| s.to_string()).collect();
    for (nama, _, _) in monclaw_providers::PRESET_KOMPATIBEL {
        if !daftar.iter().any(|d| d == nama) { daftar.push(nama.to_string()); }
    }
    for nama in config.models.providers.keys() {
        if !daftar.iter().any(|d| d == nama) { daftar.push(nama.clone()); }
    }
    if json {
        println!("{}", serde_json::json!({"providers": daftar, "model": config.agents.model}));
        return Ok(());
    }
    let (provider_aktif, _) = monclaw_providers::pisah_model(&config.agents.model);
    if !daftar.iter().any(|d| d == &provider_aktif) {
        daftar.push(provider_aktif);
    }
    for nama in &daftar {
        let mut p = config.provider(nama);
        if p.base_url.is_none() {
            if let Some((base, env)) = monclaw_providers::preset_kompatibel(nama) {
                p.base_url = Some(base.to_string());
                if p.api_key_env.is_none() {
                    p.api_key_env = env.map(|e| e.to_string());
                }
            }
        }
        println!("{nama}");
        if let Some(url) = &p.base_url { println!("  base_url : {url}"); }
        if let Some(api) = &p.api { println!("  api      : {api}"); }
        if let Some(env) = &p.api_key_env {
            let ada = std::env::var(env).map(|v| !v.trim().is_empty()).unwrap_or(false);
            println!("  api key  : {env} ({})", if ada { "terisi" } else { "kosong" });
        }
        for m in &p.models { println!("  model    : {nama}/{m}"); }
    }
    println!("\nModel aktif: {}", config.agents.model);
    Ok(())
}

fn profile_cmd(args: &[String]) -> Hasil<()> {
    let rumah = direktori_rumah()?;
    match args.first().map(|s| s.as_str()) {
        Some("list") | None => {
            let daftar = daftar_profil(&rumah);
            if args.iter().any(|a| a == "--json") {
                println!("{}", serde_json::to_string_pretty(&daftar).unwrap());
            } else {
                for p in daftar {
                    println!("{}{:<16} {}{}", if p.active { "* " } else { "  " }, p.name,
                        p.state_dir, if p.has_config { "" } else { " (tanpa config)" });
                }
            }
            Ok(())
        }
        Some("create") => {
            let nama = args.get(1).ok_or("Penggunaan: monclaw profile create <nama>")?;
            let p = buat_profil(nama, &rumah)?;
            println!("Profil \"{}\" dibuat di {}", p.name, p.state_dir);
            Ok(())
        }
        Some("clone") => {
            let (sumber, target) = (args.get(1), args.get(2));
            let (Some(sumber), Some(target)) = (sumber, target) else {
                return Err("Penggunaan: monclaw profile clone <sumber> <target>".into());
            };
            let p = klon_profil(sumber, target, &rumah)?;
            println!("Profil \"{sumber}\" diklon ke \"{}\" di {} (kredensial dibuang)",
                p.name, p.state_dir);
            Ok(())
        }
        Some("use") => {
            let nama = args.get(1).ok_or("Penggunaan: monclaw profile use <nama>")?;
            if !daftar_profil(&rumah).iter().any(|p| &p.name == nama) {
                return Err(format!("Profil \"{nama}\" tidak ditemukan. Buat dulu: monclaw profile create {nama}"));
            }
            println!("Jalankan dengan profil \"{nama}\":");
            println!("  MONCLAW_PROFILE={nama} monclaw <perintah>");
            Ok(())
        }
        Some("delete") => {
            let nama = args.get(1).ok_or("Penggunaan: monclaw profile delete <nama> --force")?;
            hapus_profil(nama, args.iter().any(|a| a == "--force"), &rumah)?;
            println!("Profil \"{nama}\" dihapus.");
            Ok(())
        }
        Some(lain) => Err(format!("Sub-perintah profile tidak dikenal: {lain}")),
    }
}

fn memory_cmd(args: &[String]) -> Hasil<()> {
    let memori = Memori::baru(&direktori_state()?);
    match args.first().map(|s| s.as_str()) {
        Some("add") => {
            let teks = args[1..].join(" ");
            if teks.trim().is_empty() { return Err("Penggunaan: monclaw memory add <teks...>".into()); }
            let c = memori.tambah(&teks, vec![])?;
            println!("Memori #{} tersimpan.", c.id);
            Ok(())
        }
        Some("search") => {
            let kueri = args[1..].join(" ");
            let hasil = memori.cari(&kueri);
            if hasil.is_empty() { println!("Tidak ditemukan."); }
            for c in hasil { println!("#{} {}", c.id, c.text); }
            Ok(())
        }
        Some("list") | None => {
            let semua = memori.semua();
            if semua.is_empty() { println!("Memori kosong."); }
            for c in semua { println!("#{} {}", c.id, c.text); }
            Ok(())
        }
        Some(lain) => Err(format!("Sub-perintah memory tidak dikenal: {lain}")),
    }
}

fn agent_cmd(args: &[String]) -> Hasil<()> {
    let mut id_sesi = "utama".to_string();
    let mut stream = false;
    let mut json = false;
    let mut model_timpa: Option<String> = None;
    let mut kata: Vec<String> = vec![];
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--stream" { stream = true; i += 1; }
        else if args[i] == "--json" { json = true; i += 1; }
        else if args[i] == "-m" || args[i] == "--message" {
            kata.push(args.get(i + 1).cloned().ok_or("--message butuh teks")?); i += 2;
        }
        else if args[i] == "--model" {
            model_timpa = args.get(i + 1).cloned(); i += 2;
        }
        else if args[i] == "--timeout" || args[i] == "--session-key" || args[i] == "--session-id" {
            if args[i] != "--timeout" { id_sesi = args.get(i + 1).cloned().unwrap_or(id_sesi); }
            i += 2;
        }
        else if args[i] == "--session" {
            id_sesi = args.get(i + 1).cloned().ok_or("--session butuh id")?;
            i += 2;
        } else { kata.push(args[i].clone()); i += 1; }
    }
    let mut config = Config::muat()?;
    if let Some(m) = &model_timpa { config.agents.model = m.clone(); }
    let state = direktori_state()?;
    std::fs::create_dir_all(&state).map_err(|e| e.to_string())?;
    let agen = Agen::dari_config(&config, &state)?;
    let memori = Memori::baru(&state);
    let mut sesi = Sesi::muat(&state, &id_sesi);

    if !kata.is_empty() {
        let masukan = dengan_memori(&memori, &kata.join(" "));
        if stream {
            let h = agen.putaran_stream(&mut sesi, &masukan, &mut |d| {
                print!("{d}");
                std::io::stdout().flush().ok();
            })?;
            sesi.simpan(&state)?;
            println!();
            let _ = h;
            return Ok(());
        }
        let h = agen.putaran(&mut sesi, &masukan)?;
        sesi.simpan(&state)?;
        if json { println!("{}", serde_json::json!({"reply": h.jawaban, "model": config.agents.model, "session": id_sesi})); }
        else { println!("{}", h.jawaban); }
        return Ok(());
    }
    tui::jalankan(&config, &state, &id_sesi, &agen, &memori, &mut sesi)
}

// ---------- Kanal, plugin, skill, cron, MCP, migrasi, subagen ----------

fn channels_cmd(args: &[String]) -> Hasil<()> {
    match args.first().map(|s| s.as_str()) {
        Some("list") | Some("status") | None => {
            for nama in monclaw_channels::daftar_kanal() {
                let env = monclaw_channels::env_kanal(nama);
                let status = match monclaw_channels::kanal_dari_env(nama) {
                    Ok(_) => format!("token terisi ({env}) — uji: monclaw channels test {nama}"),
                    Err(_) => format!("belum terpasang — isi {env} lewat `monclaw setup`"),
                };
                println!("{nama:<16} {status}");
            }
            println!("\nBot membalas selama gateway/daemon jalan — kanal menyala otomatis bersama gateway. Agar selalu jalan: `monclaw daemon install && monclaw daemon start`.");
            Ok(())
        }
        Some("test") => {
            let nama = args.get(1).ok_or("Penggunaan: monclaw channels test <telegram|discord|whatsapp>")?;
            let kanal = monclaw_channels::kanal_dari_env(nama).map_err(|e| {
                format!("{e} Isi lewat `monclaw setup` (tersimpan di .env state, dimuat otomatis).")
            })?;
            match kanal.uji() {
                Ok(identitas) => {
                    println!("✔ {nama} OK — {identitas}");
                    println!("Bot membalas selama gateway/daemon jalan (kanal auto-start bersama gateway); untuk selalu jalan: `monclaw daemon install && monclaw daemon start`.");
                    if nama == "telegram" {
                        println!("Buka bot di Telegram dan kirim /start dulu sebelum chat.");
                    }
                    if nama == "discord" {
                        println!("Catatan: uji ini hanya memeriksa token. Daemon Discord juga butuh intent Message Content aktif (discord.com/developers -> aplikasi Anda -> Bot -> Privileged Gateway Intents).");
                    }
                    Ok(())
                }
                Err(e) => Err(format!(
                    "✘ {nama} GAGAL — {e}{}",
                    if nama == "discord" {
                        " Untuk daemon balas-otomatis Discord, aktifkan juga intent Message Content di discord.com/developers -> Bot."
                    } else { "" }
                )),
            }
        }
        Some("send") => {
            let (Some(nama), Some(tujuan)) = (args.get(1), args.get(2)) else {
                return Err("Penggunaan: monclaw channels send <kanal> <tujuan> <teks...>".into());
            };
            let teks = args[3..].join(" ");
            if teks.trim().is_empty() { return Err("Teks pesan kosong".into()); }
            let kanal = monclaw_channels::kanal_dari_env(nama)?;
            println!("Terkirim, id: {}", kanal.kirim(tujuan, &teks)?);
            Ok(())
        }
        Some("daemon") => {
            let nama = args.get(1).ok_or("Penggunaan: monclaw channels daemon <telegram|discord|whatsapp>")?;
            kanal_daemon(nama)
        }
        Some(lain) => Err(format!("Sub-perintah channels tidak dikenal: {lain} (list|test|send|daemon)")),
    }
}

fn cron_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    std::fs::create_dir_all(&state).map_err(|e| e.to_string())?;
    match args.first().map(|s| s.as_str()) {
        Some("list") | None => {
            let tugas = monclaw_extensions::muat_tugas_cron(&state)?;
            if tugas.is_empty() { println!("Tidak ada tugas cron."); }
            for t in &tugas {
                let berikut = monclaw_extensions::berikutnya(&t.expr, sekarang_unix())
                    .map(|ts| ts.to_string()).unwrap_or_else(|| "-".into());
                println!("{} [{}] {} — {} (berikutnya unix {berikut})",
                    t.id, if t.enabled { "aktif" } else { "mati" }, t.expr, t.prompt);
            }
            Ok(())
        }
        Some("add") => {
            // cron add "<expr 5 bidang>" <prompt...>
            let expr = args.get(1).ok_or("Penggunaan: monclaw cron add \"<menit jam tgl bulan hari>\" <prompt...>")?;
            monclaw_extensions::urai_cron(expr)?;
            let prompt = args[2..].join(" ");
            if prompt.trim().is_empty() { return Err("Prompt cron kosong".into()); }
            let mut tugas = monclaw_extensions::muat_tugas_cron(&state)?;
            let id = format!("cron-{}", sekarang_unix());
            tugas.push(monclaw_extensions::TugasCron {
                id: id.clone(), expr: expr.clone(), prompt, enabled: true, last_run: None,
            });
            monclaw_extensions::simpan_tugas_cron(&state, &tugas)?;
            println!("Tugas {id} ditambahkan: {expr} (UTC)");
            Ok(())
        }
        Some("remove") | Some("rm") => {
            let id = args.get(1).ok_or("Penggunaan: monclaw cron remove <id>")?;
            let mut tugas = monclaw_extensions::muat_tugas_cron(&state)?;
            let sebelum = tugas.len();
            tugas.retain(|t| &t.id != id);
            if tugas.len() == sebelum { return Err(format!("Tugas {id} tidak ditemukan")); }
            monclaw_extensions::simpan_tugas_cron(&state, &tugas)?;
            println!("Tugas {id} dihapus.");
            Ok(())
        }
        Some("enable") | Some("disable") | Some("show") => {
            let id = args.get(1).ok_or("Penggunaan: monclaw cron enable|disable|show <id>")?;
            let mut tugas = monclaw_extensions::muat_tugas_cron(&state)?;
            let t = tugas.iter_mut().find(|t| &t.id == id)
                .ok_or_else(|| format!("Tugas {id} tidak ditemukan"))?;
            match args[0].as_str() {
                "enable" => t.enabled = true,
                "disable" => t.enabled = false,
                _ => { println!("{} [{}] {} — {}", t.id, if t.enabled {"aktif"} else {"mati"}, t.expr, t.prompt); return Ok(()); }
            }
            monclaw_extensions::simpan_tugas_cron(&state, &tugas)?;
            println!("Tugas {id} {}.", if args[0] == "enable" { "diaktifkan" } else { "dimatikan" });
            Ok(())
        }
        Some("run-due") | Some("run") => {
            // Jalankan tugas yang jatuh tempo sekarang (sekali jalan; untuk
            // daemon, panggil berkala dari gateway/systemd timer).
            let config = Config::muat()?;
            let mut tugas = monclaw_extensions::muat_tugas_cron(&state)?;
            let kini = sekarang_unix();
            let tempo = monclaw_extensions::jatuh_tempo(&tugas, kini);
            if tempo.is_empty() { println!("Tidak ada tugas jatuh tempo."); return Ok(()); }
            for t in &tempo {
                println!("[cron {}] {}", t.id, t.prompt);
                let h = monclaw_agent::jalankan_subagen(&config, &state, &t.prompt)?;
                println!("{}", h.jawaban);
            }
            for t in tugas.iter_mut() {
                if tempo.iter().any(|x| x.id == t.id) { t.last_run = Some(kini); }
            }
            monclaw_extensions::simpan_tugas_cron(&state, &tugas)?;
            Ok(())
        }
        Some(lain) => Err(format!("Sub-perintah cron tidak dikenal: {lain} (list|add|remove|run-due)")),
    }
}

fn mcp_cmd(args: &[String]) -> Hasil<()> {
    let config = Config::muat()?;
    match args.first().map(|s| s.as_str()) {
        Some("list") | None => {
            if config.mcp_servers.is_empty() {
                println!("Tidak ada server MCP di config (mcp_servers).");
            }
            for (nama, srv) in &config.mcp_servers {
                println!("{nama}: {}", srv.command.join(" "));
            }
            Ok(())
        }
        Some("add") | Some("set") => {
            let nama = args.get(1).ok_or("Penggunaan: monclaw mcp add <nama> <perintah...>")?;
            if args.len() < 3 { return Err("Perintah server MCP wajib".into()); }
            let mut c = Config::muat()?;
            c.mcp_servers.insert(nama.clone(), McpServerConfig { command: args[2..].to_vec() });
            c.simpan_ke(&jalur_config()?)?;
            println!("Server MCP {nama} disimpan."); Ok(())
        }
        Some("unset") | Some("remove") => {
            let nama = args.get(1).ok_or("Penggunaan: monclaw mcp unset <nama>")?;
            let mut c = Config::muat()?;
            if c.mcp_servers.remove(nama).is_none() { return Err(format!("Server MCP {nama} tidak ada")); }
            c.simpan_ke(&jalur_config()?)?;
            println!("Server MCP {nama} dihapus."); Ok(())
        }
        Some("show") | Some("status") => {
            let nama = args.get(1).ok_or("Penggunaan: monclaw mcp show <nama>")?;
            let srv = config.mcp_servers.get(nama).ok_or_else(|| format!("Server MCP {nama} tidak ada"))?;
            println!("{nama}: {}", srv.command.join(" ")); Ok(())
        }
        Some("tools") => {
            let nama = args.get(1).ok_or("Penggunaan: monclaw mcp tools <server>")?;
            let srv = config.mcp_servers.get(nama)
                .ok_or_else(|| format!("Server MCP \"{nama}\" tidak ada di config"))?;
            let klien = monclaw_tools::KlienMcp::baru(srv.command.clone())?;
            for t in klien.daftar_tool()? {
                println!("{:<24} {}", t.nama, t.deskripsi);
            }
            Ok(())
        }
        Some(lain) => Err(format!("Sub-perintah mcp tidak dikenal: {lain} (list|tools)")),
    }
}

fn migrate_cmd(args: &[String]) -> Hasil<()> {
    let state = direktori_state()?;
    std::fs::create_dir_all(&state).map_err(|e| e.to_string())?;
    let db = BasisData::buka(&state)?;
    let lap = db.migrasi_dari_json(&state)?;
    println!("Migrasi JSON -> {}: {} sesi, {} pesan, {} memori",
        db.jalur.display(), lap.sesi, lap.pesan, lap.memori);
    if let Some(sumber) = args.first() {
        let lap2 = db.impor_ts_sqlite(std::path::Path::new(sumber))?;
        println!("Impor SQLite TS {sumber}:\n{}", lap2.ringkasan());
    }
    let (s, p, m) = db.hitung()?;
    println!("Isi DB sekarang: {s} sesi, {p} pesan, {m} memori");
    Ok(())
}

fn subagent_cmd(args: &[String]) -> Hasil<()> {
    let tugas = args.join(" ");
    if tugas.trim().is_empty() { return Err("Penggunaan: monclaw subagent <tugas...>".into()); }
    let config = Config::muat()?;
    let state = direktori_state()?;
    std::fs::create_dir_all(&state).map_err(|e| e.to_string())?;
    let h = monclaw_agent::jalankan_subagen(&config, &state, &tugas)?;
    println!("{}", h.jawaban);
    Ok(())
}

// ---------- Daemon: gateway + cron/heartbeat + balas-otomatis kanal ----------

fn penangan_agen() -> monclaw_gateway::kanal_auto::PenanganKanal {
    monclaw_gateway::kanal_auto::PenanganKanal::muat_per_pesan()
}

fn kanal_daemon(nama: &str) -> Hasil<()> {
    let berhenti = std::sync::atomic::AtomicBool::new(false);
    let mut penangan = penangan_agen();
    match nama {
        "telegram" => {
            let tg = monclaw_channels::Telegram::dari_env()?;
            let offset = monclaw_channels::telegram::OffsetBerkas::baru(
                direktori_state()?.join("telegram-offset.json"));
            println!("[daemon] Telegram polling balas-otomatis jalan (Ctrl+C berhenti)");
            tg.jalankan_polling(&offset, &Default::default(), &berhenti, &mut penangan)?;
        }
        "discord" => {
            let klien = monclaw_channels::discord::KlienGatewayDiscord::dari_env()?;
            println!("[daemon] Discord gateway balas-otomatis jalan (Ctrl+C berhenti)");
            klien.jalankan(Default::default(), &Default::default(), &berhenti, &mut penangan)?;
        }
        "whatsapp" | "wa" => {
            let konfig = monclaw_channels::whatsapp::KonfigWebhookWhatsApp::dari_env()?;
            let pengirim = monclaw_channels::WhatsApp::dari_env().ok();
            let alamat = std::env::var("WHATSAPP_WEBHOOK_ADDR").unwrap_or_else(|_| "127.0.0.1:18790".into());
            println!("[daemon] WhatsApp webhook di http://{alamat}{} (Ctrl+C berhenti)", konfig.jalur);
            monclaw_channels::whatsapp::jalankan_server_webhook_whatsapp(
                &alamat, konfig, pengirim, &berhenti, None, &mut penangan)?;
        }
        lain => return Err(format!("Daemon kanal {lain} belum ada (telegram|discord|whatsapp)")),
    }
    Ok(())
}

fn daemon_cmd(args: &[String]) -> Hasil<()> {
    if args.iter().any(|a| a == "--no-channels") {
        std::env::set_var("MONCLAW_GATEWAY_CHANNELS", "0");
    }
    let config = Config::muat()?;
    let state = direktori_state()?;
    std::fs::create_dir_all(&state).map_err(|e| e.to_string())?;
    // Cron + heartbeat di thread latar.
    let state_cron = state.clone(); let config_cron = config.clone();
    let daemon = monclaw_extensions::DaemonCron::baru(
        monclaw_extensions::PenyimpanCron::baru(&state),
        monclaw_extensions::KonfigurasiDaemon {
            interval_tick: std::time::Duration::from_secs(30),
            interval_heartbeat: Some(std::time::Duration::from_secs(1800)),
            berkas_heartbeat: Some(state.join("workspace").join("HEARTBEAT.md")),
        },
        std::sync::Arc::new(move |tugas| {
            println!("[cron {}] {}", tugas.id, tugas.prompt);
            monclaw_agent::jalankan_subagen(&config_cron, &state_cron, &tugas.prompt)?;
            Ok(())
        }),
        Some(std::sync::Arc::new(|info| {
            if info.ada_isi { println!("[heartbeat] HEARTBEAT.md ada isi tugas"); }
        })),
    );
    daemon.mulai()?;
    println!("[daemon] cron + heartbeat jalan");
    // Kanal balas-otomatis dinyalakan Gateway::jalankan sendiri
    // (kanal_auto) — tidak ada lagi daemon kanal manual terpisah.
    println!("[daemon] gateway + kanal auto-start dimulai (Ctrl+C berhenti).");
    Gateway::baru(config, state).jalankan()
}

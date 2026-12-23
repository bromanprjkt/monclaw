//! CLI MonClaw (Rust). Bantuan Bahasa Indonesia.

use monclaw_agent::{dengan_memori, Agen};
use monclaw_core::*;
use monclaw_gateway::Gateway;
use std::io::{BufRead, Write};
use std::process::ExitCode;

const BANTUAN: &str = "\
MonClaw — agen AI pribadi (versi Rust)

Penggunaan: monclaw <perintah> [argumen]

Perintah:
  agent [--session <id>] <pesan...>   Kirim pesan ke agen (tanpa pesan: mode interaktif)
  gateway                             Jalankan gateway HTTP
  daemon                              Gateway + cron/heartbeat + balas-otomatis kanal (env token)
  status                              Tampilkan status & konfigurasi ringkas
  doctor                              Periksa kesehatan instalasi
  config show|init                    Tampilkan / buat berkas konfigurasi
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
  plugins                             Daftar plugin terpasang
  skills                              Daftar skill terpasang
  cron list|add|remove|run-due        Tugas terjadwal (ekspresi cron UTC)
  mcp list|tools <server>             Server MCP di config
  migrate [berkas.db lama]            Migrasi state JSON/SQLite lama ke SQLite
  subagent <tugas...>                 Jalankan subagen sesi terpisah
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

fn jalankan(args: &[String]) -> Hasil<()> {
    let perintah = args.first().map(|s| s.as_str()).unwrap_or("--help");
    let sisa = &args[args.len().min(1)..];
    match perintah {
        "--help" | "-h" | "help" => { println!("{BANTUAN}"); Ok(()) }
        "--version" | "-V" | "version" => {
            println!("monclaw {} (rust)", env!("CARGO_PKG_VERSION")); Ok(())
        }
        "status" => status(),
        "doctor" => doctor(),
        "config" => config_cmd(sisa),
        "models" => models(),
        "profile" => profile_cmd(sisa),
        "memory" => memory_cmd(sisa),
        "tools" => {
            for (nama, deskripsi, _) in monclaw_tools::RegistriTool::bawaan().definisi_mentah() {
                println!("{nama:<10} {deskripsi}");
            }
            Ok(())
        }
        "daemon" => daemon_cmd(),
        "gateway" => {
            let config = Config::muat()?;
            Gateway::baru(config, direktori_state()?).jalankan()
        }
        "agent" => agent_cmd(sisa),
        "channels" => channels_cmd(sisa),
        "plugins" => plugins_cmd(),
        "skills" => skills_cmd(),
        "cron" => cron_cmd(sisa),
        "mcp" => mcp_cmd(sisa),
        "migrate" => migrate_cmd(sisa),
        "subagent" => subagent_cmd(sisa),
        lain => Err(format!("Perintah tidak dikenal: {lain}\n\n{BANTUAN}")),
    }
}

fn status() -> Hasil<()> {
    let config = Config::muat()?;
    println!("MonClaw {} (rust)", env!("CARGO_PKG_VERSION"));
    println!("Profil aktif : {}", nama_profil_aktif());
    println!("State dir    : {}", direktori_state()?.display());
    println!("Config       : {} ({})", jalur_config()?.display(),
        if jalur_config()?.exists() { "ada" } else { "belum ada, pakai bawaan" });
    println!("Model        : {}", config.agents.model);
    println!("Gateway      : http://{}:{}", config.gateway.host, config.gateway.port);
    println!("Tool exec    : {}", if config.tools.exec_enabled { "aktif" } else { "mati" });
    Ok(())
}

fn doctor() -> Hasil<()> {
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

fn models() -> Hasil<()> {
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
    let mut kata: Vec<String> = vec![];
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--stream" { stream = true; i += 1; }
        else if args[i] == "--session" {
            id_sesi = args.get(i + 1).cloned().ok_or("--session butuh id")?;
            i += 2;
        } else { kata.push(args[i].clone()); i += 1; }
    }
    let config = Config::muat()?;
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
        println!("{}", h.jawaban);
        return Ok(());
    }
    println!("MonClaw interaktif (sesi {id_sesi}, model {}). Ketik /keluar untuk berhenti.",
        config.agents.model);
    let stdin = std::io::stdin();
    loop {
        print!("> ");
        std::io::stdout().flush().ok();
        let mut baris = String::new();
        if stdin.lock().read_line(&mut baris).map_err(|e| e.to_string())? == 0 { break; }
        let baris = baris.trim();
        if baris.is_empty() { continue; }
        if baris == "/keluar" || baris == "/exit" { break; }
        let masukan = dengan_memori(&memori, baris);
        match agen.putaran(&mut sesi, &masukan) {
            Ok(h) => { println!("{}", h.jawaban); sesi.simpan(&state)?; }
            Err(e) => eprintln!("Error: {e}"),
        }
    }
    Ok(())
}

// ---------- Kanal, plugin, skill, cron, MCP, migrasi, subagen ----------

fn channels_cmd(args: &[String]) -> Hasil<()> {
    match args.first().map(|s| s.as_str()) {
        Some("list") | None => {
            for nama in monclaw_channels::daftar_kanal() {
                let status = match monclaw_channels::kanal_dari_env(nama) {
                    Ok(_) => "token terisi",
                    Err(_) => "token kosong (env belum diisi)",
                };
                println!("{nama:<10} {status}");
            }
            Ok(())
        }
        Some("test") => {
            let nama = args.get(1).ok_or("Penggunaan: monclaw channels test <telegram|discord|whatsapp>")?;
            let kanal = monclaw_channels::kanal_dari_env(nama)?;
            println!("{}", kanal.uji()?);
            Ok(())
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

fn dirs_ext(state: &std::path::Path, nama: &str) -> Vec<std::path::PathBuf> {
    vec![state.join(nama), state.join("workspace").join(nama)]
}

fn plugins_cmd() -> Hasil<()> {
    let state = direktori_state()?;
    let plugins = monclaw_extensions::muat_plugin(&dirs_ext(&state, "plugins"));
    if plugins.is_empty() {
        println!("Tidak ada plugin. Taruh <state>/plugins/<nama>/monclaw.plugin.json");
    }
    for p in &plugins {
        println!("{} {} — {} (tool: {})", p.name, p.version, p.description,
            p.tools.iter().map(|t| t.name.clone()).collect::<Vec<_>>().join(", "));
    }
    for p in monclaw_extensions::temukan_plugin_ts(&dirs_ext(&state, "plugins")) {
        println!("{} {} — {} (plugin TS/JS OpenClaw: {})", p.id, p.version, p.description, p.entry.display());
    }
    Ok(())
}

fn skills_cmd() -> Hasil<()> {
    let state = direktori_state()?;
    let skills = monclaw_extensions::muat_skill(&dirs_ext(&state, "skills"));
    if skills.is_empty() {
        println!("Tidak ada skill. Taruh <state>/skills/<nama>/SKILL.md");
    }
    for s in skills { println!("{:<20} {}", s.name, s.description); }
    Ok(())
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
        Some("remove") => {
            let id = args.get(1).ok_or("Penggunaan: monclaw cron remove <id>")?;
            let mut tugas = monclaw_extensions::muat_tugas_cron(&state)?;
            let sebelum = tugas.len();
            tugas.retain(|t| &t.id != id);
            if tugas.len() == sebelum { return Err(format!("Tugas {id} tidak ditemukan")); }
            monclaw_extensions::simpan_tugas_cron(&state, &tugas)?;
            println!("Tugas {id} dihapus.");
            Ok(())
        }
        Some("run-due") => {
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

fn penangan_agen() -> impl FnMut(&monclaw_channels::PesanMasuk) -> Hasil<Option<String>> {
    move |pesan| {
        let config = Config::muat()?;
        let state = direktori_state()?;
        std::fs::create_dir_all(&state).map_err(|e| e.to_string())?;
        let agen = Agen::dari_config(&config, &state)?;
        let id: String = format!("{}-{}", pesan.kanal, pesan.chat_id)
            .chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
        let mut sesi = Sesi::muat(&state, &id);
        let h = agen.putaran(&mut sesi, &pesan.teks)?;
        sesi.simpan(&state)?;
        Ok(Some(h.jawaban))
    }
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

fn daemon_cmd() -> Hasil<()> {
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
    // Kanal yang tokennya terisi di env: thread balas-otomatis masing-masing.
    for nama in ["telegram", "discord", "whatsapp"] {
        let siap = match nama {
            "telegram" => std::env::var("TELEGRAM_BOT_TOKEN").is_ok(),
            "discord" => std::env::var("DISCORD_BOT_TOKEN").is_ok(),
            _ => std::env::var("WHATSAPP_VERIFY_TOKEN").is_ok(),
        };
        if siap {
            std::thread::spawn(move || {
                if let Err(e) = kanal_daemon(nama) { eprintln!("[daemon] kanal {nama} berhenti: {e}"); }
            });
        } else {
            println!("[daemon] kanal {nama} dilewati (token env kosong)");
        }
    }
    Gateway::baru(config, state).jalankan()
}

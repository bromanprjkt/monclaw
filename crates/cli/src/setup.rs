//! Wizard penyiapan MonClaw: `monclaw --setup`, `monclaw setup`,
//! `monclaw onboard` (interaktif atau --non-interactive).
//! Kredensial ditulis ke `<state>/.env` (mode 0600 di Unix), bukan ke
//! config JSON; config hanya menyimpan nama variabel lingkungannya.
//! Berkas .env itu dimuat otomatis saat CLI mulai (lihat muat_env_state).

use crate::ui;
use monclaw_core::*;
use serde_json::json;
use std::collections::BTreeMap;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};

pub const BANTUAN_SETUP: &str = "\
Penggunaan: monclaw setup [opsi]   (alias: monclaw onboard, monclaw --setup)

Wizard penyiapan terpandu: provider/model, API key, workspace,
gateway, dan kanal pesan. Tanpa opsi di terminal interaktif akan
bertanya satu per satu.

Opsi:
  --non-interactive          Tanpa prompt (wajib --accept-risk)
  --accept-risk              Akui agen punya akses sistem yang kuat
  --provider <id>            openai|anthropic|google|openrouter|ollama|mock|custom|<preset>
  --model <id>               ID model (atau provider/model)
  --api-key <key>            API key provider (disimpan di .env state)
  --api-key-env <nama>       Nama variabel lingkungan API key
  --custom-base-url <url>    Base URL provider kustom/kompatibel OpenAI
  --custom-api-key <key>     Alias --api-key untuk provider kustom
  --custom-model-id <id>     Alias --model untuk provider kustom
  --workspace <dir>          Direktori workspace agen
  --agent-name <nama>        Nama agen pertama
  --gateway-host <host>      Host gateway (bawaan 127.0.0.1)
  --gateway-bind <mode>      loopback|lan|tailnet (loopback=127.0.0.1, lan=0.0.0.0)
  --gateway-port <port>      Port gateway (bawaan 18789)
  --gateway-token <token>    Token gateway (disimpan di .env state)
  --telegram-token <token>   Token bot Telegram (@BotFather)
  --discord-token <token>    Token bot Discord
  --whatsapp-token <token>   Token WhatsApp Cloud API
  --whatsapp-phone-number-id <id>  ID nomor telepon WhatsApp
  --whatsapp-verify-token <token>  Token verifikasi webhook WhatsApp (wajib untuk daemon WhatsApp; bebas Anda buat, samakan di Meta)
  --skip-channels            Lewati penyiapan kanal
  --autostart                Pasang & mulai service auto-start (bot membalas tanpa daemon manual)
  --no-autostart             Jangan tawarkan auto-start
  --skip-bootstrap           Jangan buat berkas workspace awal
  --force                    Timpa config yang sudah ada tanpa bertanya
  --json                     Ringkasan hasil sebagai JSON (tanpa rahasia)
  --help                     Bantuan ini

Contoh non-interaktif:
  monclaw onboard --non-interactive --accept-risk \\
    --provider anthropic --model claude-sonnet-4-5 --api-key <key> \\
    --telegram-token <token>";

#[derive(Debug, Default, Clone)]
pub struct OpsiSetup {
    pub non_interactive: bool,
    pub accept_risk: bool,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub api_key: Option<String>,
    pub api_key_env: Option<String>,
    pub base_url: Option<String>,
    pub workspace: Option<String>,
    pub agent_name: Option<String>,
    pub gateway_host: Option<String>,
    pub gateway_port: Option<u16>,
    pub gateway_token: Option<String>,
    pub telegram_token: Option<String>,
    pub discord_token: Option<String>,
    pub whatsapp_token: Option<String>,
    pub whatsapp_phone_id: Option<String>,
    pub whatsapp_verify_token: Option<String>,
    pub skip_channels: bool,
    pub autostart: Option<bool>,
    pub skip_bootstrap: bool,
    pub force: bool,
    pub json: bool,
}

pub fn urai_opsi(args: &[String]) -> Hasil<OpsiSetup> {
    let mut o = OpsiSetup::default();
    let mut i = 0;
    let nilai = |args: &[String], i: &mut usize, flag: &str| -> Hasil<String> {
        // --flag=nilai atau --flag nilai
        if let Some(eq) = args[*i].find('=') {
            return Ok(args[*i][eq + 1..].to_string());
        }
        *i += 1;
        args.get(*i).cloned().ok_or_else(|| format!("{flag} memerlukan nilai"))
    };
    while i < args.len() {
        let a = &args[i];
        let flag = a.split('=').next().unwrap_or(a);
        match flag {
            "--non-interactive" => o.non_interactive = true,
            "--accept-risk" => o.accept_risk = true,
            "--skip-channels" => o.skip_channels = true,
            "--autostart" | "--enable-autostart" => o.autostart = Some(true),
            "--no-autostart" => o.autostart = Some(false),
            "--skip-bootstrap" => o.skip_bootstrap = true,
            "--force" | "--yes" => o.force = true,
            "--json" => o.json = true,
            "--wizard" | "--classic" => {}
            "--provider" | "--auth-choice" | "--token-provider" => o.provider = Some(nilai(args, &mut i, flag)?),
            "--model" | "--custom-model-id" => o.model = Some(nilai(args, &mut i, flag)?),
            "--api-key" | "--custom-api-key" | "--token" => o.api_key = Some(nilai(args, &mut i, flag)?),
            "--api-key-env" => o.api_key_env = Some(nilai(args, &mut i, flag)?),
            "--custom-base-url" | "--base-url" => o.base_url = Some(nilai(args, &mut i, flag)?),
            "--workspace" => o.workspace = Some(nilai(args, &mut i, flag)?),
            "--agent-name" => o.agent_name = Some(nilai(args, &mut i, flag)?),
            "--gateway-host" => o.gateway_host = Some(nilai(args, &mut i, flag)?),
            "--gateway-bind" => {
                let m = nilai(args, &mut i, flag)?;
                o.gateway_host = Some(match m.as_str() {
                    "loopback" | "local" => "127.0.0.1".into(),
                    "lan" | "all" | "0.0.0.0" => "0.0.0.0".into(),
                    "tailnet" => "127.0.0.1".into(),
                    lain => lain.to_string(),
                });
            }
            "--gateway-port" => {
                let v = nilai(args, &mut i, flag)?;
                o.gateway_port = Some(v.parse().map_err(|_| format!("Port tidak valid: {v}"))?);
            }
            "--gateway-token" => o.gateway_token = Some(nilai(args, &mut i, flag)?),
            "--telegram-token" => o.telegram_token = Some(nilai(args, &mut i, flag)?),
            "--discord-token" => o.discord_token = Some(nilai(args, &mut i, flag)?),
            "--whatsapp-token" => o.whatsapp_token = Some(nilai(args, &mut i, flag)?),
            "--whatsapp-phone-number-id" => o.whatsapp_phone_id = Some(nilai(args, &mut i, flag)?),
            "--whatsapp-verify-token" => o.whatsapp_verify_token = Some(nilai(args, &mut i, flag)?),
            "--help" | "-h" => return Err("__HELP__".into()),
            lain => return Err(format!("Opsi setup tidak dikenal: {lain}\n\n{BANTUAN_SETUP}")),
        }
        i += 1;
    }
    Ok(o)
}

/// (provider, model bawaan, env API key bawaan, base_url bawaan)
pub fn bawaan_provider(provider: &str) -> (String, Option<&'static str>, Option<&'static str>) {
    match provider {
        "openai" => ("gpt-4o-mini".into(), Some("OPENAI_API_KEY"), Some("https://api.openai.com/v1")),
        "anthropic" => ("claude-sonnet-4-5".into(), Some("ANTHROPIC_API_KEY"), Some("https://api.anthropic.com/v1")),
        "google" | "gemini" => ("gemini-2.5-flash".into(), Some("GEMINI_API_KEY"), Some("https://generativelanguage.googleapis.com/v1beta")),
        "openrouter" => ("openai/gpt-4o-mini".into(), Some("OPENROUTER_API_KEY"), Some("https://openrouter.ai/api/v1")),
        "ollama" => ("llama3.1".into(), None, Some("http://127.0.0.1:11434/v1")),
        "mock" => ("mock".into(), None, None),
        lain => match monclaw_providers::preset_kompatibel(lain) {
            Some((base, env)) => (String::new(), env, Some(base)),
            None => (String::new(), None, None),
        },
    }
}


fn ya_tidak(pertanyaan: &str, bawaan: bool) -> Hasil<bool> { ui::ya_tidak(pertanyaan, bawaan) }

/// Di mana pengguna mendapatkan API key tiap provider.
pub fn info_kunci(provider: &str) -> (&'static str, &'static str) {
    match provider {
        "anthropic" => ("Anthropic Console", "https://console.anthropic.com/settings/keys"),
        "openai" => ("OpenAI Platform", "https://platform.openai.com/api-keys"),
        "google" | "gemini" => ("Google AI Studio", "https://aistudio.google.com/apikey"),
        "openrouter" => ("OpenRouter", "https://openrouter.ai/keys"),
        "ollama" => ("Ollama lokal", "https://ollama.com/download"),
        "custom" => ("dashboard provider kustom Anda", ""),
        _ => ("dashboard provider", ""),
    }
}

/// Langkah API key yang eksplisit: panel menjelaskan DI MANA key
/// dimasukkan, dari mana didapat, dan ke mana disimpan; prompt
/// tersamar ••••; konfirmasi hanya 4 karakter terakhir.
fn langkah_api_key(o: &mut OpsiSetup, provider: &str, env: &str) -> Hasil<()> {
    let (sumber, url) = info_kunci(provider);
    let state = direktori_state().map(|d| d.display().to_string()).unwrap_or_else(|_| "~/.monclaw".into());
    let mut isi = vec![
        format!("Di sinilah API key {provider} dimasukkan."),
        format!("Ambil key dari {sumber}{}", if url.is_empty() { String::new() } else { format!(": {url}") }),
        "Tempel (paste) key pada prompt 🔑 di bawah lalu tekan Enter.".into(),
        "Ketikan disamarkan sebagai •••• agar tidak terlihat di layar.".into(),
        format!("Key disimpan di {state}/.env sebagai {env} (mode 0600),"),
        "BUKAN di config JSON dan tidak ikut ter-commit ke git.".into(),
    ];
    if let Ok(ada) = std::env::var(env) {
        if !ada.trim().is_empty() {
            isi.push(format!("{env} sudah terisi di lingkungan ({}) — boleh dipakai apa adanya.", ui::samarkan(&ada)));
            ui::panel("API key", &isi);
            let idx = ui::pilih("API key yang sudah ada?", &[
                ("Pakai yang sudah ada", "tidak perlu menempel ulang"),
                ("Ganti dengan key baru", "tempel key baru di prompt berikutnya"),
            ], 0)?;
            if idx == 0 { ui::ok(&format!("Memakai {env} yang sudah ada ({})", ui::samarkan(&ada))); return Ok(()); }
        }
    }
    ui::panel("API key", &isi);
    loop {
        let k = ui::tanya_rahasia(&format!("Tempel API key {provider} di sini"))?;
        if !k.is_empty() {
            ui::ok(&format!("API key diterima ({}) — akan disimpan sebagai {env}", ui::samarkan(&k)));
            o.api_key = Some(k);
            return Ok(());
        }
        let idx = ui::pilih("API key masih kosong. Bagaimana?", &[
            ("Coba tempel lagi", "kembali ke prompt 🔑"),
            ("Lewati dulu", &format!("isi {env} nanti, agen belum bisa jalan tanpanya")),
        ], 0)?;
        if idx == 1 {
            ui::info(&format!("Dilewati. Nanti isi {env} di {state}/.env lalu jalankan monclaw doctor."));
            return Ok(());
        }
    }
}

fn interaktif(o: &mut OpsiSetup) -> Hasil<()> {
    ui::banner("wizard penyiapan — provider, API key, workspace, gateway, kanal");
    ui::panel("Keamanan", &[
        "Agen ini dapat membaca/menulis berkas dan menjalankan perintah".into(),
        "di mesin ini atas nama Anda. Lanjutkan hanya bila Anda paham.".into(),
    ]);
    if !o.accept_risk && !ya_tidak("Lanjutkan penyiapan?", true)? {
        return Err("Penyiapan dibatalkan.".into());
    }
    o.accept_risk = true;

    // Langkah 1 — provider (daftar pilihan panah ala OpenClaw)
    ui::langkah(1, 6, "Provider model");
    if o.provider.is_none() {
        let opsi: [(&str, &str); 7] = [
            ("anthropic", "Claude — API key dari console.anthropic.com"),
            ("openai", "GPT — API key dari platform.openai.com"),
            ("google", "Gemini — API key dari aistudio.google.com"),
            ("openrouter", "banyak model satu key — openrouter.ai"),
            ("ollama", "model lokal, TANPA API key"),
            ("custom", "endpoint kompatibel OpenAI (base URL + key)"),
            ("mock", "tes saja, TANPA API key, jawaban contoh"),
        ];
        let idx = ui::pilih("Pilih provider", &opsi, 0)?;
        o.provider = Some(opsi[idx].0.to_string());
    }
    let provider = o.provider.clone().unwrap();
    ui::ok(&format!("Provider: {provider}"));

    // Langkah 2 — model / base URL
    ui::langkah(2, 6, "Model");
    if provider == "custom" && o.base_url.is_none() {
        ui::petunjuk("Contoh: https://api.example.com/v1");
        o.base_url = Some(ui::tanya("Base URL provider kustom", Some("https://api.openai.com/v1"))?);
    }
    let (model_bawaan, env_bawaan, _) = bawaan_provider(&provider);
    if o.model.is_none() {
        let m = ui::tanya("ID model", if model_bawaan.is_empty() { None } else { Some(&model_bawaan) })?;
        if !m.is_empty() { o.model = Some(m); }
    }
    ui::ok(&format!("Model: {provider}/{}", o.model.clone().unwrap_or_else(|| model_bawaan.clone())));

    // Langkah 3 — API key (inti keluhan: harus jelas di mana)
    ui::langkah(3, 6, "API key");
    let env_key = o.api_key_env.clone()
        .or_else(|| env_bawaan.map(|e| e.to_string()))
        .or_else(|| if provider == "custom" { Some("CUSTOM_API_KEY".into()) } else { None });
    match &env_key {
        Some(env) if o.api_key.is_none() => langkah_api_key(o, &provider, env)?,
        Some(env) => ui::ok(&format!("API key sudah diberikan lewat --api-key ({}) → {env}",
            ui::samarkan(o.api_key.as_deref().unwrap_or("")))),
        None => ui::panel("API key", &[
            format!("Provider {provider} tidak butuh API key."),
            if provider == "ollama" { "Pastikan Ollama berjalan lokal (ollama serve).".into() }
            else { "Mock hanya untuk tes; ganti provider untuk pemakaian asli.".into() },
        ]),
    }

    // Langkah 4 — workspace
    ui::langkah(4, 6, "Workspace agen");
    if o.workspace.is_none() {
        let bawaan = direktori_state()?.join("workspace");
        ui::petunjuk("Folder kerja agen: AGENTS.md, SOUL.md, IDENTITY.md, USER.md, BOOTSTRAP.md, MEMORY.md, HEARTBEAT.md dibuat di sini (yang belum ada saja).");
        o.workspace = Some(ui::tanya("Workspace agen", Some(&bawaan.display().to_string()))?);
    }
    ui::ok(&format!("Workspace: {}", o.workspace.clone().unwrap_or_default()));

    // Langkah 5 — gateway
    ui::langkah(5, 6, "Gateway");
    if o.gateway_port.is_none() {
        let p = ui::tanya("Port gateway", Some("18789"))?;
        o.gateway_port = Some(p.parse().map_err(|_| format!("Port tidak valid: {p}"))?);
    }
    if o.gateway_host.is_none() && ya_tidak("Gateway dapat diakses dari jaringan lokal (LAN)?", false)? {
        o.gateway_host = Some("0.0.0.0".into());
    }
    ui::ok(&format!("Gateway: http://{}:{}",
        o.gateway_host.clone().unwrap_or_else(|| "127.0.0.1".into()),
        o.gateway_port.unwrap_or(18789)));

    // Langkah 6 — kanal (token juga tersamar, jelas sumbernya)
    ui::langkah(6, 6, "Kanal pesan (opsional)");
    if o.skip_channels {
        ui::petunjuk("Kanal dilewati (--skip-channels).");
    } else {
        // Token kosong = TIDAK disimpan; beri tahu jelas, jangan diam saja
        // (dulu pengguna mengira bot sudah terpasang padahal tidak).
        let terima_token = |nama: &str, t: String| -> Option<String> {
            if t.trim().is_empty() {
                ui::info(&format!("⚠ Token {nama} kosong — kanal {nama} TIDAK disimpan dan bot tidak akan jalan. Jalankan `monclaw setup` lagi untuk mengisinya."));
                None
            } else {
                ui::ok(&format!("Token {nama} diterima ({})", ui::samarkan(&t)));
                Some(t)
            }
        };
        if o.telegram_token.is_none() && ya_tidak("Siapkan kanal Telegram?", false)? {
            ui::petunjuk("Buat bot lewat @BotFather di Telegram, salin tokennya, tempel di bawah.");
            let t = ui::tanya_rahasia("Tempel token bot Telegram di sini")?;
            o.telegram_token = terima_token("Telegram", t);
        }
        if o.discord_token.is_none() && ya_tidak("Siapkan kanal Discord?", false)? {
            ui::petunjuk("Token dari discord.com/developers → aplikasi Anda → Bot → Reset Token. Aktifkan juga intent Message Content di halaman Bot.");
            let t = ui::tanya_rahasia("Tempel token bot Discord di sini")?;
            o.discord_token = terima_token("Discord", t);
        }
        if o.whatsapp_token.is_none() && ya_tidak("Siapkan kanal WhatsApp Cloud API?", false)? {
            ui::petunjuk("Token dari Meta for Developers → WhatsApp → API Setup.");
            let t = ui::tanya_rahasia("Tempel token WhatsApp di sini")?;
            o.whatsapp_token = terima_token("WhatsApp", t);
            let id = ui::tanya("ID nomor telepon WhatsApp", None)?;
            if id.trim().is_empty() {
                ui::info("⚠ ID nomor telepon WhatsApp kosong — kanal WhatsApp tidak bisa dipakai sampai WHATSAPP_PHONE_NUMBER_ID diisi.");
            } else { o.whatsapp_phone_id = Some(id); }
            // Daemon webhook WhatsApp mewajibkan WHATSAPP_VERIFY_TOKEN;
            // dulu setup tidak pernah menulisnya sehingga daemon selalu
            // melewati WhatsApp tanpa penjelasan.
            ui::petunjuk("Token verifikasi webhook: buat kata rahasia bebas, samakan persis di Meta for Developers → WhatsApp → Configuration → Verify token.");
            let v = ui::tanya_rahasia("Token verifikasi webhook WhatsApp (buat bebas)")?;
            if v.trim().is_empty() {
                ui::info("⚠ Token verifikasi WhatsApp kosong — TIDAK disimpan; daemon WhatsApp akan dilewati sampai WHATSAPP_VERIFY_TOKEN diisi (monclaw setup --whatsapp-verify-token <token>).");
            } else {
                ui::ok(&format!("Token verifikasi WhatsApp diterima ({})", ui::samarkan(&v)));
                o.whatsapp_verify_token = Some(v);
            }
        }
    }

    // Ringkasan sebelum diterapkan
    ui::panel("Ringkasan — periksa sebelum disimpan", &[
        format!("Model      {provider}/{}", o.model.clone().unwrap_or_else(|| model_bawaan.clone())),
        format!("API key    {}", match (&o.api_key, &env_key) {
            (Some(k), Some(e)) => format!("{} → {e} di .env state", ui::samarkan(k)),
            (None, Some(e)) => format!("belum diisi — isi {e} nanti"),
            _ => "tidak dibutuhkan".into(),
        }),
        format!("Workspace  {}", o.workspace.clone().unwrap_or_default()),
        format!("Gateway    http://{}:{}",
            o.gateway_host.clone().unwrap_or_else(|| "127.0.0.1".into()), o.gateway_port.unwrap_or(18789)),
        format!("Kanal      {}", {
            let mut k = vec![];
            if o.telegram_token.is_some() { k.push("telegram"); }
            if o.discord_token.is_some() { k.push("discord"); }
            if o.whatsapp_token.is_some() { k.push("whatsapp"); }
            if k.is_empty() { "tidak ada".to_string() } else { k.join(", ") }
        }),
    ]);
    if !ya_tidak("Simpan penyiapan ini?", true)? {
        return Err("Penyiapan dibatalkan, tidak ada yang disimpan.".into());
    }
    Ok(())
}

/// Tulis/gabung berkas .env state; nilai baru menimpa kunci yang sama.
pub fn tulis_env(jalur: &Path, pasangan: &BTreeMap<String, String>) -> Hasil<()> {
    let mut peta: BTreeMap<String, String> = BTreeMap::new();
    if let Ok(isi) = std::fs::read_to_string(jalur) {
        for (k, v) in urai_env(&isi) { peta.insert(k, v); }
    }
    for (k, v) in pasangan { peta.insert(k.clone(), v.clone()); }
    let mut isi = String::from("# Kredensial MonClaw — jangan dibagikan.\n");
    for (k, v) in &peta { isi.push_str(&format!("{k}={}\n", kutip_env(v))); }
    if let Some(induk) = jalur.parent() { std::fs::create_dir_all(induk).map_err(|e| e.to_string())?; }
    tulis_aman(jalur, &isi)
}

fn kutip_env(v: &str) -> String {
    if v.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:@".contains(c)) && !v.is_empty() {
        v.to_string()
    } else {
        format!("\"{}\"", v.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

pub fn urai_env(isi: &str) -> Vec<(String, String)> {
    // .env yang disimpan editor Windows (Notepad) sering berawalan BOM;
    // tanpa dibuang, kunci pertama jadi "\u{feff}TELEGRAM_BOT_TOKEN" dan
    // token seolah hilang.
    let isi = isi.strip_prefix('\u{feff}').unwrap_or(isi);
    let mut hasil = Vec::new();
    for baris in isi.lines() {
        let b = baris.trim();
        if b.is_empty() || b.starts_with('#') { continue; }
        let b = b.strip_prefix("export ").unwrap_or(b);
        if let Some((k, v)) = b.split_once('=') {
            let k = k.trim();
            if k.is_empty() || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') { continue; }
            let mut v = v.trim().to_string();
            if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
                v = v[1..v.len() - 1].replace("\\\"", "\"").replace("\\\\", "\\");
            } else if v.len() >= 2 && v.starts_with('\'') && v.ends_with('\'') {
                v = v[1..v.len() - 1].to_string();
            }
            hasil.push((k.to_string(), v));
        }
    }
    hasil
}

/// Muat `<state>/.env` ke lingkungan proses (yang sudah ada tidak ditimpa).
pub fn muat_env_state() {
    if let Ok(state) = direktori_state() {
        if let Ok(isi) = std::fs::read_to_string(state.join(".env")) {
            for (k, v) in urai_env(&isi) {
                // Variabel yang sudah ada tapi KOSONG (mis. `set X=` di
                // Windows / export kosong) tidak boleh memblokir .env.
                let kosong = std::env::var(&k).map(|lama| lama.trim().is_empty()).unwrap_or(true);
                if kosong && !v.trim().is_empty() { std::env::set_var(k, v); }
            }
        }
    }
}

pub struct HasilSetup {
    pub config_path: PathBuf,
    pub env_path: PathBuf,
    pub model: String,
    pub workspace: PathBuf,
    pub gateway: String,
    pub kanal: Vec<String>,
    /// Peringatan yang wajib ditampilkan (mis. token kosong tidak disimpan).
    pub peringatan: Vec<String>,
}

pub fn terapkan(o: &OpsiSetup, state: &Path, jalur_cfg: &Path) -> Hasil<HasilSetup> {
    let mut provider = o.provider.clone().unwrap_or_else(|| "anthropic".into());
    let mut model = o.model.clone().unwrap_or_default();
    // --model provider/model
    if let Some((p, m)) = model.split_once('/') {
        if o.provider.is_none() && !m.is_empty() { provider = p.to_string(); model = m.to_string(); }
        else if provider == "openrouter" { /* id model openrouter mengandung / */ }
        else if p == provider { model = m.to_string(); }
    }
    if provider == "gemini" { provider = "google".into(); }
    let (model_bawaan, env_bawaan, base_bawaan) = bawaan_provider(&provider);
    if model.is_empty() { model = model_bawaan; }
    if model.is_empty() {
        return Err(format!("Model wajib untuk provider {provider}: pakai --model <id>"));
    }
    let workspace = o.workspace.clone().map(PathBuf::from)
        .unwrap_or_else(|| state.join("workspace"));
    std::fs::create_dir_all(state).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&workspace).map_err(|e| e.to_string())?;
    if !o.skip_bootstrap {
        // Template workspace penuh ala OpenClaw (satu sumber di crate
        // agent, yang juga menyusun prompt dari berkas ini). Hanya
        // berkas yang belum ada; punya pengguna tidak ditimpa.
        for (nama, isi) in monclaw_agent::TEMPLATE_WORKSPACE {
            let p = workspace.join(nama);
            if !p.exists() { std::fs::write(&p, isi).map_err(|e| e.to_string())?; }
        }
    }

    let mut config = if jalur_cfg.exists() { Config::muat_dari(jalur_cfg)? } else { Config::default() };
    config.agents.model = format!("{provider}/{model}");
    config.agents.workspace = Some(workspace.display().to_string());
    if let Some(nama) = &o.agent_name {
        config.lain.insert("agent_name".into(), json!(nama));
    }
    let env_key = o.api_key_env.clone()
        .or_else(|| env_bawaan.map(|e| e.to_string()))
        .or_else(|| if provider == "custom" { Some("CUSTOM_API_KEY".into()) } else { None });
    {
        let entri = config.models.providers.entry(provider.clone()).or_default();
        if let Some(base) = o.base_url.clone().or_else(|| base_bawaan.map(|b| b.to_string())) {
            entri.base_url = Some(base);
        }
        if entri.api_key_env.is_none() { entri.api_key_env = env_key.clone(); }
        if !entri.models.iter().any(|m| m == &model) { entri.models.push(model.clone()); }
    }
    if let Some(host) = &o.gateway_host { config.gateway.host = host.clone(); }
    if let Some(port) = o.gateway_port { config.gateway.port = port; }
    if o.gateway_token.is_some() { config.gateway.token_env = Some("MONCLAW_GATEWAY_TOKEN".into()); }

    let mut env: BTreeMap<String, String> = BTreeMap::new();
    if let (Some(key), Some(env_nama)) = (&o.api_key, &env_key) {
        env.insert(env_nama.clone(), key.clone());
    }
    let mut kanal: Vec<String> = Vec::new();
    let mut peringatan: Vec<String> = Vec::new();
    let mut kanal_cfg = serde_json::Map::new();
    // Token yang diberikan tapi kosong/spasi saja: JANGAN disimpan diam-
    // diam; catat peringatan jelas supaya setup_cmd menampilkannya.
    let catat_kanal = |nama: &str, token: &Option<String>, env_nama: &str,
                           env: &mut BTreeMap<String, String>, kanal: &mut Vec<String>,
                           kanal_cfg: &mut serde_json::Map<String, serde_json::Value>,
                           peringatan: &mut Vec<String>| {
        if let Some(t) = token {
            if t.trim().is_empty() {
                peringatan.push(format!(
                    "Token {nama} kosong — kanal {nama} TIDAK disimpan ({env_nama} tidak ditulis) dan bot tidak akan jalan. Jalankan `monclaw setup` lagi dengan token yang benar."));
                return;
            }
            env.insert(env_nama.into(), t.trim().to_string());
            kanal.push(nama.into());
            kanal_cfg.insert(nama.into(), json!({"enabled": true, "token_env": env_nama}));
        }
    };
    if !o.skip_channels {
        catat_kanal("telegram", &o.telegram_token, "TELEGRAM_BOT_TOKEN", &mut env, &mut kanal, &mut kanal_cfg, &mut peringatan);
        catat_kanal("discord", &o.discord_token, "DISCORD_BOT_TOKEN", &mut env, &mut kanal, &mut kanal_cfg, &mut peringatan);
        catat_kanal("whatsapp", &o.whatsapp_token, "WHATSAPP_TOKEN", &mut env, &mut kanal, &mut kanal_cfg, &mut peringatan);
        if let Some(id) = &o.whatsapp_phone_id {
            if id.trim().is_empty() {
                peringatan.push("ID nomor telepon WhatsApp kosong — WHATSAPP_PHONE_NUMBER_ID tidak ditulis; kanal WhatsApp belum bisa dipakai.".into());
            } else {
                env.insert("WHATSAPP_PHONE_NUMBER_ID".into(), id.trim().to_string());
                if let Some(w) = kanal_cfg.get_mut("whatsapp") { w["phone_number_id_env"] = json!("WHATSAPP_PHONE_NUMBER_ID"); }
            }
        }
        if let Some(v) = &o.whatsapp_verify_token {
            if v.trim().is_empty() {
                peringatan.push("Token verifikasi WhatsApp kosong — WHATSAPP_VERIFY_TOKEN tidak ditulis; daemon WhatsApp akan dilewati.".into());
            } else {
                env.insert("WHATSAPP_VERIFY_TOKEN".into(), v.trim().to_string());
                if let Some(w) = kanal_cfg.get_mut("whatsapp") { w["verify_token_env"] = json!("WHATSAPP_VERIFY_TOKEN"); }
            }
        } else if kanal.iter().any(|k| k == "whatsapp") {
            peringatan.push("WhatsApp terpasang tanpa token verifikasi webhook: daemon WhatsApp butuh WHATSAPP_VERIFY_TOKEN. Isi lewat `monclaw setup --whatsapp-verify-token <token>` (samakan di Meta for Developers).".into());
        }
    }
    if let Some(t) = &o.gateway_token { env.insert("MONCLAW_GATEWAY_TOKEN".into(), t.clone()); }
    if !kanal_cfg.is_empty() {
        config.lain.insert("channels".into(), serde_json::Value::Object(kanal_cfg));
    }
    config.lain.insert("setup".into(), json!({"completed_at_unix": sekarang_unix(), "version": 1}));
    config.simpan_ke(jalur_cfg)?;
    let env_path = state.join(".env");
    if !env.is_empty() || env_path.exists() { tulis_env(&env_path, &env)?; }
    Ok(HasilSetup {
        config_path: jalur_cfg.to_path_buf(),
        env_path,
        model: config.agents.model.clone(),
        workspace,
        gateway: format!("http://{}:{}", config.gateway.host, config.gateway.port),
        kanal,
        peringatan,
    })
}

/// Uji kanal yang baru dikonfigurasi (token dibaca ulang dari .env yang
/// baru ditulis, bukan dari lingkungan lama). Mengembalikan baris hasil
/// "OK ..."/"GAGAL ... + petunjuk" per kanal; tidak pernah menggagalkan
/// setup — token salah harus terlihat SEKARANG, bukan saat bot diam.
pub fn uji_kanal_terpasang(kanal: &[String], env_path: &Path) -> Vec<String> {
    // Muat nilai .env terbaru ke proses ini (timpa yang kosong/lama untuk
    // kunci kanal) supaya uji memakai token yang baru disimpan.
    if let Ok(isi) = std::fs::read_to_string(env_path) {
        for (k, v) in urai_env(&isi) {
            if !v.trim().is_empty() { std::env::set_var(k, v); }
        }
    }
    let mut baris = Vec::new();
    for nama in kanal {
        let hasil = monclaw_channels::kanal_dari_env(nama).and_then(|k| k.uji());
        match hasil {
            Ok(identitas) => baris.push(format!("✔ {nama}: OK — {identitas}")),
            Err(e) => baris.push(format!("✘ {nama}: GAGAL — {e}")),
        }
    }
    baris
}

pub fn setup_cmd(args: &[String]) -> Hasil<()> {
    let mut o = match urai_opsi(args) {
        Ok(o) => o,
        Err(e) if e == "__HELP__" => { println!("{BANTUAN_SETUP}"); return Ok(()); }
        Err(e) => return Err(e),
    };
    let interaktif_tty = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    if o.non_interactive {
        if !o.accept_risk {
            return Err("Mode non-interaktif wajib --accept-risk (agen punya akses sistem yang kuat).".into());
        }
    } else if interaktif_tty {
        interaktif(&mut o)?;
    } else if !o.accept_risk {
        return Err("Bukan terminal interaktif: pakai --non-interactive --accept-risk beserta opsi provider/model.".into());
    }
    let state = direktori_state()?;
    let jalur_cfg = jalur_config()?;
    if jalur_cfg.exists() && !o.force && !o.non_interactive && interaktif_tty
        && !ya_tidak(&format!("Config sudah ada di {}. Perbarui?", jalur_cfg.display()), true)? {
        return Err("Penyiapan dibatalkan.".into());
    }
    let hasil = terapkan(&o, &state, &jalur_cfg)?;
    for p in &hasil.peringatan {
        eprintln!("⚠ {p}");
    }
    // Uji otomatis kanal yang terpasang supaya token salah ketahuan
    // sekarang, bukan setelah bot diam berjam-jam.
    let hasil_uji = if hasil.kanal.is_empty() {
        Vec::new()
    } else {
        uji_kanal_terpasang(&hasil.kanal, &hasil.env_path)
    };
    // Tawarkan auto-start: tanpa ini bot hanya membalas selama daemon
    // dijalankan manual — penyebab klasik kanal "diam" setelah reboot.
    let mau_autostart = match o.autostart {
        Some(v) => v,
        None => !o.non_interactive && interaktif_tty && ya_tidak(
            "Aktifkan auto-start? MonClaw dipasang sebagai service sistem dan langsung jalan, jadi bot membalas tanpa menjalankan daemon manual (termasuk setelah reboot)",
            true)?,
    };
    let hasil_autostart: Option<Result<String, String>> = if mau_autostart {
        Some(crate::lanjut::aktifkan_autostart())
    } else { None };
    if o.json {
        println!("{}", json!({
            "ok": true, "model": hasil.model,
            "config": hasil.config_path.display().to_string(),
            "env": hasil.env_path.display().to_string(),
            "workspace": hasil.workspace.display().to_string(),
            "gateway": hasil.gateway, "channels": hasil.kanal,
            "warnings": hasil.peringatan,
            "channel_tests": hasil_uji,
            "autostart": match &hasil_autostart {
                Some(Ok(d)) => json!({"enabled": true, "detail": d}),
                Some(Err(e)) => json!({"enabled": false, "error": e}),
                None => json!({"enabled": false}),
            },
        }));
    } else {
        let mut isi = vec![
            format!("Model      {}", hasil.model),
            format!("Config     {}", hasil.config_path.display()),
            format!("API key    {} (dimuat otomatis tiap monclaw jalan)", hasil.env_path.display()),
            format!("Workspace  {}", hasil.workspace.display()),
            format!("Gateway    {}", hasil.gateway),
        ];
        if !hasil.kanal.is_empty() { isi.push(format!("Kanal      {}", hasil.kanal.join(", "))); }
        for p in &hasil.peringatan { isi.push(format!("⚠ {p}")); }
        ui::panel("✔ Penyiapan selesai", &isi);
        if !hasil_uji.is_empty() {
            ui::panel("Uji kanal otomatis", &hasil_uji);
        }
        match &hasil_autostart {
            Some(Ok(d)) => ui::panel("Auto-start aktif", &[
                format!("✔ {d}."),
                "Bot membalas sendiri tanpa daemon manual, termasuk setelah reboot.".into(),
                "Kelola: monclaw daemon status | stop | logs".into(),
            ]),
            Some(Err(e)) => ui::panel("Auto-start gagal", &[
                format!("✘ {e}"),
                "Coba manual: monclaw daemon install && monclaw daemon start".into(),
            ]),
            None => {}
        }
        let mut langkah = vec![
            "monclaw doctor     periksa API key & kesehatan".into(),
            "monclaw tui        chat interaktif".into(),
        ];
        if matches!(hasil_autostart, Some(Ok(_))) {
            langkah.push("Auto-start aktif: bot sudah jalan sebagai service, tidak perlu daemon manual.".into());
        } else if hasil.kanal.is_empty() {
            langkah.push("monclaw gateway    gateway + kanal balas-otomatis (auto-start)".into());
            langkah.push("monclaw daemon install && monclaw daemon start   auto-start sebagai service".into());
        } else {
            langkah.push("Bot membalas selama gateway/daemon jalan (kanal menyala otomatis bersama gateway).".into());
            langkah.push("  monclaw gateway".into());
            langkah.push("Agar selalu jalan termasuk setelah reboot: monclaw daemon install && monclaw daemon start".into());
            for nama in &hasil.kanal {
                langkah.push(format!("  (atau khusus {nama}: monclaw channels daemon {nama})"));
            }
            if hasil.kanal.iter().any(|k| k == "telegram") {
                langkah.push("Lalu buka bot Telegram Anda dan kirim /start dulu, baru chat seperti biasa.".into());
            }
            if hasil.kanal.iter().any(|k| k == "discord") {
                langkah.push("Discord: pastikan intent Message Content aktif (Developer Portal -> Bot) dan bot sudah diundang ke server.".into());
            }
            if hasil.kanal.iter().any(|k| k == "whatsapp") {
                langkah.push("WhatsApp: arahkan webhook Meta ke daemon dan samakan Verify token dengan WHATSAPP_VERIFY_TOKEN.".into());
            }
        }
        ui::panel("Langkah berikutnya", &langkah);
    }
    Ok(())
}

#[cfg(test)]
mod tes {
    use super::*;

    #[test]
    fn urai_flag_non_interaktif() {
        let args: Vec<String> = "--non-interactive --accept-risk --provider anthropic --model claude-sonnet-4-5 --gateway-port=19000 --skip-channels"
            .split(' ').map(|s| s.to_string()).collect();
        let o = urai_opsi(&args).unwrap();
        assert!(o.non_interactive && o.accept_risk && o.skip_channels);
        assert_eq!(o.provider.as_deref(), Some("anthropic"));
        assert_eq!(o.gateway_port, Some(19000));
        assert!(urai_opsi(&["--ngawur".into()]).is_err());
    }

    #[test]
    fn terapkan_menulis_config_dan_env_tanpa_rahasia_di_config() {
        let dir = std::env::temp_dir().join(format!("monclaw-setup-tes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let o = OpsiSetup {
            non_interactive: true, accept_risk: true,
            provider: Some("anthropic".into()), model: Some("claude-sonnet-4-5".into()),
            api_key: Some("kunci-rahasia-tes".into()),
            telegram_token: Some("token-telegram-tes".into()),
            gateway_port: Some(19001), ..Default::default()
        };
        let hasil = terapkan(&o, &dir, &dir.join("monclaw.json")).unwrap();
        assert_eq!(hasil.model, "anthropic/claude-sonnet-4-5");
        assert_eq!(hasil.kanal, vec!["telegram"]);
        let cfg = std::fs::read_to_string(dir.join("monclaw.json")).unwrap();
        assert!(!cfg.contains("kunci-rahasia-tes") && !cfg.contains("token-telegram-tes"));
        assert!(cfg.contains("ANTHROPIC_API_KEY"));
        let env = std::fs::read_to_string(dir.join(".env")).unwrap();
        assert!(env.contains("ANTHROPIC_API_KEY=kunci-rahasia-tes"));
        assert!(env.contains("TELEGRAM_BOT_TOKEN=token-telegram-tes"));
        for berkas in ["AGENTS.md", "SOUL.md", "IDENTITY.md", "USER.md",
                       "BOOTSTRAP.md", "MEMORY.md", "HEARTBEAT.md"] {
            assert!(dir.join("workspace").join(berkas).exists(), "{berkas} belum dibuat");
        }
        assert!(std::fs::read_to_string(dir.join("workspace/SOUL.md")).unwrap()
            .contains("Kamu bukan chatbot"));
        // Gabung .env mempertahankan kunci lama.
        tulis_env(&dir.join(".env"), &BTreeMap::from([("BARU".into(), "1".into())])).unwrap();
        let env2 = std::fs::read_to_string(dir.join(".env")).unwrap();
        assert!(env2.contains("ANTHROPIC_API_KEY=") && env2.contains("BARU=1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn info_kunci_jelas_sumbernya() {
        assert!(info_kunci("anthropic").1.contains("console.anthropic.com"));
        assert!(info_kunci("openai").1.contains("platform.openai.com"));
        assert!(info_kunci("google").1.contains("aistudio.google.com"));
    }

    #[test]
    fn token_kosong_diperingatkan_dan_whatsapp_verify_tersimpan() {
        let dir = std::env::temp_dir().join(format!("monclaw-setup-kosong-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let o = OpsiSetup {
            non_interactive: true, accept_risk: true,
            provider: Some("mock".into()),
            telegram_token: Some("   ".into()),
            whatsapp_token: Some("wa-token-tes".into()),
            whatsapp_phone_id: Some("12345".into()),
            whatsapp_verify_token: Some("verify-tes".into()),
            ..Default::default()
        };
        let hasil = terapkan(&o, &dir, &dir.join("monclaw.json")).unwrap();
        assert_eq!(hasil.kanal, vec!["whatsapp"]);
        assert!(hasil.peringatan.iter().any(|p| p.contains("telegram") && p.contains("TIDAK disimpan")), "{:?}", hasil.peringatan);
        let env = std::fs::read_to_string(dir.join(".env")).unwrap();
        assert!(!env.contains("TELEGRAM_BOT_TOKEN"), "{env}");
        assert!(env.contains("WHATSAPP_VERIFY_TOKEN=verify-tes"), "{env}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn env_bom_dibuang() {
        let pasangan = urai_env("\u{feff}TELEGRAM_BOT_TOKEN=abc\nDISCORD_BOT_TOKEN=def\n");
        assert_eq!(pasangan[0], ("TELEGRAM_BOT_TOKEN".into(), "abc".into()));
        assert_eq!(pasangan.len(), 2);
    }

    #[test]
    fn env_kutip_dan_urai() {
        let pasangan = urai_env("# komentar\nexport A=1\nB=\"a b\\\"c\"\nC='x y'\nRUSAK\n");
        assert_eq!(pasangan, vec![
            ("A".into(), "1".into()), ("B".into(), "a b\"c".into()), ("C".into(), "x y".into())]);
    }
}

//! Auto-start kanal balas-otomatis saat gateway jalan.
//!
//! Dulu kanal hanya membalas selama `monclaw daemon` dijalankan manual
//! terpisah — penyebab klasik "bot diam": gateway jalan, daemon kanal
//! tidak. Sekarang `Gateway::jalankan` menyalakan sendiri kanal yang
//! tokennya terisi (Telegram polling, Discord gateway, WhatsApp
//! webhook) di thread latar, dengan restart backoff bila koneksi
//! kanal putus. Matikan dengan `MONCLAW_GATEWAY_CHANNELS=0`
//! (atau `monclaw gateway --no-channels`).

use monclaw_agent::Agen;
use monclaw_core::{Config, Hasil, Sesi};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

/// Rencana kanal: (nama, siap, alasan bila tidak siap).
/// Murni dari pembaca env supaya bisa diuji tanpa env sungguhan.
pub fn rencana_kanal(ambil: impl Fn(&str) -> Option<String>)
    -> Vec<(&'static str, bool, &'static str)>
{
    let terisi = |nama: &str| ambil(nama)
        .map(|v| !v.trim().is_empty()).unwrap_or(false);
    if matches!(ambil("MONCLAW_GATEWAY_CHANNELS").as_deref(),
        Some("0") | Some("false") | Some("off")) {
        return vec![];
    }
    vec![
        ("telegram", terisi("TELEGRAM_BOT_TOKEN"),
            "TELEGRAM_BOT_TOKEN kosong — isi lewat `monclaw setup` (token dari @BotFather)"),
        ("discord", terisi("DISCORD_BOT_TOKEN"),
            "DISCORD_BOT_TOKEN kosong — isi lewat `monclaw setup`"),
        ("whatsapp",
            terisi("WHATSAPP_VERIFY_TOKEN") && terisi("WHATSAPP_TOKEN")
                && terisi("WHATSAPP_PHONE_NUMBER_ID"),
            "WHATSAPP_VERIFY_TOKEN/WHATSAPP_TOKEN/WHATSAPP_PHONE_NUMBER_ID belum lengkap — isi lewat `monclaw setup`"),
    ]
}

/// Id sesi per chat kanal: "telegram-99", "discord-333", dst.
pub fn id_sesi_kanal(pesan: &monclaw_channels::PesanMasuk) -> String {
    format!("{}-{}", pesan.kanal, pesan.chat_id)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect()
}

/// Tangani perintah bot (`/start`, `/help`, `/status`, `/model`,
/// `/reset`, `/new`, `/ping`) tanpa memanggil LLM. Mengembalikan:
/// - `Ok(Some(teks))` balasan perintah,
/// - `Ok(None)` perintah tak dikenal yang disebut untuk bot lain
///   (`/foo@botlain` di grup) — diam saja,
/// - `Err(..)` bukan perintah; pemanggil lanjut ke agen seperti biasa.
///
/// `/model provider/model` mengganti model di config (tersimpan ke
/// berkas config) dan berlaku untuk pesan berikutnya.
pub fn tangani_perintah_bot(
    pesan: &monclaw_channels::PesanMasuk,
    config: &Config,
    state: &PathBuf,
) -> Hasil<Option<String>> {
    let perintah = monclaw_channels::urai_perintah_bot(&pesan.teks)
        .ok_or_else(|| "bukan perintah".to_string())?;
    let id_sesi = id_sesi_kanal(pesan);
    let balasan = match perintah.nama.as_str() {
        "start" => format!(
            "Halo {}! Saya MonClaw, agen AI pribadimu. Kirim pesan apa saja, atau ketik /help untuk daftar perintah.",
            pesan.pengirim
        ),
        "help" => monclaw_channels::teks_bantuan_bot(),
        "ping" => "pong 🏓".to_string(),
        "status" => {
            let sesi = Sesi::muat(state, &id_sesi);
            format!(
                "MonClaw v{} jalan.\nKanal: {}\nModel: {}\nSesi: {} ({} pesan)",
                monclaw_core::VERSI,
                pesan.kanal,
                config.agents.model,
                id_sesi,
                sesi.messages.len()
            )
        }
        "model" => {
            if perintah.argumen.is_empty() {
                let mut teks = format!("Model aktif: {}", config.agents.model);
                let dikenal: Vec<String> = config
                    .models
                    .providers
                    .iter()
                    .flat_map(|(provider, p)| {
                        p.models.iter().map(move |m| format!("{provider}/{m}"))
                    })
                    .collect();
                if !dikenal.is_empty() {
                    teks.push_str(&format!("\nModel dikenal: {}", dikenal.join(", ")));
                }
                teks.push_str("\nGanti dengan /model provider/model, mis. /model openai/gpt-4o");
                teks
            } else {
                let baru = perintah.argumen.trim();
                if !baru.contains('/') || baru.chars().any(char::is_whitespace) {
                    format!("Format model harus provider/model, mis. /model openai/gpt-4o (bukan {baru:?}).")
                } else {
                    let mut config_baru = config.clone();
                    config_baru.agents.model = baru.to_string();
                    match monclaw_core::jalur_config()
                        .and_then(|jalur| config_baru.simpan_ke(&jalur))
                    {
                        Ok(()) => format!("Model diganti ke {baru}. Berlaku mulai pesan berikutnya."),
                        Err(e) => format!("Gagal menyimpan model baru: {e}"),
                    }
                }
            }
        }
        "reset" | "new" => {
            let jalur = Sesi::jalur(state, &id_sesi);
            match std::fs::remove_file(&jalur) {
                Ok(()) => "Sesi direset. Kita mulai dari awal ya.".to_string(),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    "Sesi memang masih kosong. Kita mulai dari awal ya.".to_string()
                }
                Err(e) => format!("Gagal mereset sesi: {e}"),
            }
        }
        lain => {
            if perintah.disebut {
                // /perintah@botlain di grup: bukan untuk kita.
                return Ok(None);
            }
            format!("Perintah /{lain} tidak dikenal. Ketik /help untuk daftar perintah.")
        }
    };
    Ok(Some(balasan))
}

/// Penangan pesan kanal: perintah bot tanpa LLM, selain itu putaran
/// agen dengan laporan progres tool (kartu aktivitas Telegram).
/// `config`/`state` None = muat dari disk per pesan (CLI daemon).
pub struct PenanganKanal {
    config: Option<Config>,
    state: Option<PathBuf>,
}

impl PenanganKanal {
    pub fn baru(config: Config, state: PathBuf) -> Self {
        Self { config: Some(config), state: Some(state) }
    }

    /// Muat config + state dari disk tiap pesan.
    pub fn muat_per_pesan() -> Self {
        Self { config: None, state: None }
    }

    fn proses(
        &mut self,
        pesan: &monclaw_channels::PesanMasuk,
        progres: &mut dyn FnMut(&monclaw_core::PeristiwaTool),
    ) -> Hasil<Option<String>> {
        // Muat ulang config per pesan supaya /model langsung berlaku.
        let config = Config::muat()
            .unwrap_or_else(|_| self.config.clone().unwrap_or_default());
        let state = match &self.state {
            Some(s) => s.clone(),
            None => monclaw_core::direktori_state()?,
        };
        std::fs::create_dir_all(&state).map_err(|e| e.to_string())?;
        if monclaw_channels::urai_perintah_bot(&pesan.teks).is_some() {
            return tangani_perintah_bot(pesan, &config, &state);
        }
        let agen = Agen::dari_config(&config, &state)?;
        let id = id_sesi_kanal(pesan);
        let mut sesi = Sesi::muat(&state, &id);
        let h = agen.putaran_dengan_progres(&mut sesi, &pesan.teks, progres)?;
        sesi.simpan(&state)?;
        Ok(Some(h.jawaban))
    }
}

impl monclaw_channels::PenanganPesan for PenanganKanal {
    fn tangani(
        &mut self,
        pesan: &monclaw_channels::PesanMasuk,
    ) -> Hasil<Option<String>> {
        self.proses(pesan, &mut |_| {})
    }

    fn tangani_dengan_progres(
        &mut self,
        pesan: &monclaw_channels::PesanMasuk,
        progres: &mut dyn FnMut(&monclaw_core::PeristiwaTool),
    ) -> Hasil<Option<String>> {
        self.proses(pesan, progres)
    }
}

fn penangan(config: Config, state: PathBuf) -> PenanganKanal {
    PenanganKanal::baru(config, state)
}

fn jalankan_satu_kanal(nama: &str, config: &Config, state: &PathBuf) -> Hasil<()> {
    let berhenti = AtomicBool::new(false);
    let mut tangani = penangan(config.clone(), state.clone());
    match nama {
        "telegram" => {
            let tg = monclaw_channels::Telegram::dari_env()?;
            let offset = monclaw_channels::telegram::OffsetBerkas::baru(
                state.join("telegram-offset.json"));
            tg.jalankan_polling(&offset, &Default::default(), &berhenti, &mut tangani).map(|_| ())
        }
        "discord" => {
            let klien = monclaw_channels::discord::KlienGatewayDiscord::dari_env()?;
            klien.jalankan(Default::default(), &Default::default(), &berhenti, &mut tangani).map(|_| ())
        }
        "whatsapp" => {
            let konfig = monclaw_channels::whatsapp::KonfigWebhookWhatsApp::dari_env()?;
            let pengirim = monclaw_channels::WhatsApp::dari_env().ok();
            let alamat = std::env::var("WHATSAPP_WEBHOOK_ADDR")
                .unwrap_or_else(|_| "127.0.0.1:18790".into());
            println!("[gateway] WhatsApp webhook di http://{alamat}{}", konfig.jalur);
            monclaw_channels::whatsapp::jalankan_server_webhook_whatsapp(
                &alamat, konfig, pengirim, &berhenti, None, &mut tangani).map(|_| ())
        }
        lain => Err(format!("Kanal auto-start tidak dikenal: {lain}")),
    }
}

/// Nyalakan kanal siap di thread latar (restart backoff 5→60 dtk).
/// Mengembalikan nama kanal yang dimulai. Kanal belum siap dilaporkan
/// alasannya ke stdout gateway, bukan diam-diam dilewati.
pub fn mulai_kanal_otomatis(config: &Config, state: &PathBuf) -> Vec<&'static str> {
    let rencana = rencana_kanal(|n| std::env::var(n).ok());
    if rencana.is_empty() {
        println!("[gateway] auto-start kanal dimatikan (MONCLAW_GATEWAY_CHANNELS=0)");
        return vec![];
    }
    let mut dimulai = vec![];
    for (nama, siap, alasan) in rencana {
        if !siap {
            println!("[gateway] kanal {nama} dilewati: {alasan}");
            continue;
        }
        println!("[gateway] kanal {nama} balas-otomatis dimulai (auto-start)");
        dimulai.push(nama);
        let config = config.clone();
        let state = state.clone();
        std::thread::spawn(move || {
            let mut jeda = Duration::from_secs(5);
            loop {
                let mulai = Instant::now();
                match jalankan_satu_kanal(nama, &config, &state) {
                    Ok(()) => eprintln!("[gateway] kanal {nama} berhenti; restart dalam {} dtk", jeda.as_secs()),
                    Err(e) => eprintln!("[gateway] kanal {nama} berhenti: {e}; restart dalam {} dtk", jeda.as_secs()),
                }
                if mulai.elapsed() > Duration::from_secs(60) {
                    jeda = Duration::from_secs(5);
                }
                std::thread::sleep(jeda);
                jeda = (jeda * 2).min(Duration::from_secs(60));
            }
        });
    }
    if !dimulai.is_empty() {
        println!("[gateway] bot membalas selama gateway ini jalan. Telegram: kirim /start ke bot dulu.");
    }
    dimulai
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn rencana(pasangan: &[(&str, &str)]) -> Vec<(&'static str, bool, &'static str)> {
        let peta: HashMap<String, String> = pasangan.iter()
            .map(|(k, v)| (k.to_string(), v.to_string())).collect();
        rencana_kanal(|n| peta.get(n).cloned())
    }

    #[test]
    fn telegram_siap_saat_token_terisi() {
        let r = rencana(&[("TELEGRAM_BOT_TOKEN", "123:abc")]);
        assert!(r.iter().find(|(n, _, _)| *n == "telegram").unwrap().1);
        assert!(!r.iter().find(|(n, _, _)| *n == "discord").unwrap().1);
    }

    #[test]
    fn whatsapp_butuh_tiga_env() {
        let r = rencana(&[("WHATSAPP_TOKEN", "x"),
            ("WHATSAPP_PHONE_NUMBER_ID", "1")]);
        assert!(!r.iter().find(|(n, _, _)| *n == "whatsapp").unwrap().1);
        let r = rencana(&[("WHATSAPP_TOKEN", "x"),
            ("WHATSAPP_PHONE_NUMBER_ID", "1"),
            ("WHATSAPP_VERIFY_TOKEN", "v")]);
        assert!(r.iter().find(|(n, _, _)| *n == "whatsapp").unwrap().1);
    }

    #[test]
    fn opt_out_mematikan_semua() {
        assert!(rencana(&[("MONCLAW_GATEWAY_CHANNELS", "0"),
            ("TELEGRAM_BOT_TOKEN", "x")]).is_empty());
    }

#[test]
    fn perintah_bot_start_help_status_model_reset() {
        let state = std::env::temp_dir()
            .join(format!("monclaw-perintah-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&state);
        std::fs::create_dir_all(&state).unwrap();
        let config = Config::default();
        let pesan = |teks: &str| monclaw_channels::PesanMasuk {
            kanal: "telegram".into(),
            pengirim: "emman".into(),
            chat_id: "99".into(),
            teks: teks.into(),
            id: "1".into(),
            lampiran: Vec::new(),
        };
        let jawab = |teks: &str| {
            tangani_perintah_bot(&pesan(teks), &config, &state)
                .unwrap()
                .unwrap()
        };
        assert!(jawab("/start").contains("Halo emman"));
        assert!(jawab("/help").contains("/status"));
        assert!(jawab("/ping").contains("pong"));
        let status = jawab("/status");
        assert!(status.contains("telegram") && status.contains(&config.agents.model), "{status}");
        assert!(jawab("/model").contains(&config.agents.model));
        assert!(jawab("/model tanpa-garis").contains("provider/model"));
        assert!(jawab("/aneh").contains("tidak dikenal"));
        // Perintah bot lain di grup: diam.
        assert_eq!(
            tangani_perintah_bot(&pesan("/aneh@botlain"), &config, &state).unwrap(),
            None
        );
        // Bukan perintah: galat, pemanggil lanjut ke agen.
        assert!(tangani_perintah_bot(&pesan("halo mon"), &config, &state).is_err());
        // /reset menghapus berkas sesi.
        let sesi = Sesi::baru("telegram-99");
        sesi.simpan(&state).unwrap();
        assert!(Sesi::jalur(&state, "telegram-99").exists());
        assert!(jawab("/reset").contains("direset"));
        assert!(!Sesi::jalur(&state, "telegram-99").exists());
        assert!(jawab("/new").contains("mulai dari awal"));
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn token_spasi_dianggap_kosong() {
        let r = rencana(&[("TELEGRAM_BOT_TOKEN", "   ")]);
        assert!(!r.iter().find(|(n, _, _)| *n == "telegram").unwrap().1);
    }
}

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

fn penangan(config: Config, state: PathBuf)
    -> impl FnMut(&monclaw_channels::PesanMasuk) -> Hasil<Option<String>>
{
    move |pesan| {
        let agen = Agen::dari_config(&config, &state)?;
        let id: String = format!("{}-{}", pesan.kanal, pesan.chat_id)
            .chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
            .collect();
        let mut sesi = Sesi::muat(&state, &id);
        let h = agen.putaran(&mut sesi, &pesan.teks)?;
        sesi.simpan(&state)?;
        Ok(Some(h.jawaban))
    }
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
    fn token_spasi_dianggap_kosong() {
        let r = rencana(&[("TELEGRAM_BOT_TOKEN", "   ")]);
        assert!(!r.iter().find(|(n, _, _)| *n == "telegram").unwrap().1);
    }
}

//! Kanal pesan MonClaw: Telegram, Discord, WhatsApp (Cloud API), Slack,
//! Signal (signal-cli REST), Matrix, IRC, webhook generik, LINE,
//! Mattermost, Google Chat, Feishu/Lark, iMessage (bridge Mac, stub
//! jujur), Microsoft Teams, Nextcloud Talk, Synology Chat, Twitch,
//! Zalo OA, SMS (Twilio), Nostr, Buzz, X, A2A, ClickClack, QA channel
//! (bus loopback), Raft (wake bridge CLI), Tlon/Urbit, dan Reef
//! (E2E Ed25519/X25519 + friendship/pinning + guard model wajib,
//! lihat `reef.rs` untuk batasannya). zalouser (sesi Zalo pribadi
//! tidak resmi, risiko ToS) sengaja tidak diimplementasikan.
//! Daemon langganan persisten: Telegram/Discord/IRC/webhook dan
//! sekarang Nostr/Buzz (REQ relay), Tlon (SSE), ClickClack
//! (backlog + WebSocket), Reef (polling) — lihat `daemon.rs`.
//!
//! Semua kanal memakai trait [`Kanal`] yang sama: kirim teks ke satu tujuan
//! dan uji kredensial. Telegram/Discord/WhatsApp juga mendukung media
//! masuk (`PesanMasuk::lampiran`) + `kirim_media`, reaksi, dan (selain
//! WhatsApp, yang Cloud API-nya tidak menyediakan) sunting/hapus pesan;
//! kanal lain mewarisi galat jujur dari trait. Token dibaca dari
//! variabel lingkungan, tidak pernah
//! disimpan di config dan tidak pernah dicantumkan di pesan galat.
//! Fungsi `buat_payload_*` dan `urai_*` di tiap modul bersifat murni
//! (tanpa jaringan) supaya bisa diuji dengan fixture JSON.

pub mod a2a;
pub(crate) mod aes;
pub mod buzz;
pub mod clickclack;
pub mod daemon;
pub mod discord;
pub mod ekstra;
pub mod feishu;
pub mod format;
pub mod google_chat;
pub mod imessage;
pub mod irc;
pub mod line;
pub mod mattermost;
pub mod nostr;
pub mod qa_channel;
pub mod raft;
pub mod reef;
pub mod matrix;
pub mod secp256k1;
pub mod server_http;
pub mod signal;
pub mod slack;
pub mod telegram;
pub mod tlon;
pub mod webhook;
pub mod whatsapp;
pub mod x;

pub use a2a::A2a;
pub use buzz::Buzz;
pub use clickclack::ClickClack;
pub use discord::Discord;
pub use ekstra::{MsTeams, NextcloudTalk, Sms, SynologyChat, Twitch, Zalo};
pub use feishu::Feishu;
pub use google_chat::GoogleChat;
pub use imessage::IMessage;
pub use irc::Irc;
pub use line::Line;
pub use mattermost::Mattermost;
pub use nostr::Nostr;
pub use qa_channel::QaChannel;
pub use raft::Raft;
pub use reef::Reef;
pub use matrix::Matrix;
pub use signal::Signal;
pub use slack::Slack;
pub use telegram::Telegram;
pub use tlon::Tlon;
pub use webhook::Webhook;
pub use whatsapp::WhatsApp;
pub use x::X;

use monclaw_core::Hasil;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

/// Satu lampiran media pada pesan masuk. Bentuknya diseragamkan antar
/// kanal: `id` adalah file_id Telegram / media id WhatsApp / attachment
/// id Discord (untuk diunduh lewat API kanal asal), `url` terisi bila
/// kanal memberi tautan langsung (Discord). Semua selain `jenis`
/// opsional karena tiap kanal menyediakan metadata yang berbeda.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lampiran {
    /// Jenis media: "photo"/"image", "voice", "audio", "video",
    /// "document"/"file" (nama mengikuti kanal asal).
    pub jenis: String,
    /// Id berkas menurut kanal asal (file_id/media id/attachment id).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Tautan unduh langsung bila kanal menyediakannya.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nama_berkas: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    /// Ukuran berkas dalam byte bila diketahui.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ukuran: Option<u64>,
    /// Caption yang menyertai media ini, bila ada (juga muncul di
    /// `PesanMasuk::teks` supaya penangan teks tetap melihatnya).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
}

impl Lampiran {
    pub fn baru(jenis: impl Into<String>) -> Self {
        Self {
            jenis: jenis.into(),
            ..Default::default()
        }
    }
}

/// Satu pesan yang masuk dari kanal mana pun, bentuknya diseragamkan.
/// Pesan media tanpa caption punya `teks` kosong dan `lampiran` terisi.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PesanMasuk {
    /// Nama kanal asal, mis. "telegram", "line", "googlechat".
    pub kanal: String,
    /// Nama/username pengirim untuk ditampilkan (bukan selalu bisa dibalas).
    pub pengirim: String,
    /// Tujuan balasan: chat_id Telegram, channel_id Discord, nomor WhatsApp.
    pub chat_id: String,
    /// Isi teks, atau caption media bila pesan berupa media bercaption.
    pub teks: String,
    /// Id pesan menurut kanal asal.
    pub id: String,
    /// Lampiran media (kosong untuk pesan teks biasa). `serde(default)`
    /// supaya JSON lama tanpa field ini tetap bisa dibaca.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lampiran: Vec<Lampiran>,
}

pub trait Kanal: Send + Sync {
    fn nama(&self) -> &str;
    /// Kirim teks ke `tujuan` (chat_id/channel_id/nomor sesuai kanal).
    /// Hasilnya id pesan yang terkirim menurut kanal tersebut.
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String>;
    /// Uji kredensial ke API kanal. Hasilnya deskripsi identitas
    /// bot/nomor (tanpa token), atau galat jujur bila gagal.
    fn uji(&self) -> Hasil<String>;

    /// Kirim berkas media lokal ke `tujuan` dengan caption opsional.
    /// Hasilnya id pesan terkirim. Bawaan: galat jujur — kanal yang
    /// mendukung media (Telegram/Discord/WhatsApp) menimpanya.
    fn kirim_media(
        &self,
        _tujuan: &str,
        _path: &std::path::Path,
        _caption: Option<&str>,
    ) -> Hasil<String> {
        Err(format!(
            "Kanal {} belum mendukung kirim media; kirim sebagai teks atau pakai kanal telegram/discord/whatsapp.",
            self.nama()
        ))
    }

    /// Beri reaksi emoji ke pesan `id_pesan` di `tujuan`. Emoji kosong
    /// berarti cabut reaksi sendiri (bila API kanal mendukungnya).
    /// Bawaan: galat jujur.
    fn reaksi(&self, _tujuan: &str, _id_pesan: &str, _emoji: &str) -> Hasil<()> {
        Err(format!(
            "Kanal {} belum mendukung reaksi emoji.",
            self.nama()
        ))
    }

    /// Sunting teks pesan sendiri `id_pesan` di `tujuan` menjadi
    /// `teks_baru`. Bawaan: galat jujur.
    fn sunting(&self, _tujuan: &str, _id_pesan: &str, _teks_baru: &str) -> Hasil<()> {
        Err(format!(
            "Kanal {} belum mendukung menyunting pesan terkirim.",
            self.nama()
        ))
    }

    /// Hapus pesan sendiri `id_pesan` di `tujuan`. Bawaan: galat jujur.
    fn hapus(&self, _tujuan: &str, _id_pesan: &str) -> Hasil<()> {
        Err(format!(
            "Kanal {} belum mendukung menghapus pesan terkirim.",
            self.nama()
        ))
    }
}

/// Penangan pesan masuk untuk daemon balas-otomatis. Kembalikan
/// `Ok(Some(teks))` untuk membalas ke `pesan.chat_id` lewat kanal yang
/// sama, `Ok(None)` untuk diam, atau `Err(..)` bila penanganan gagal
/// (loop pemanggil menentukan apakah galat menghentikan atau dilewati).
/// Closure `FnMut(&PesanMasuk) -> Hasil<Option<String>>` otomatis
/// memenuhi trait ini.
pub trait PenanganPesan {
    fn tangani(&mut self, pesan: &PesanMasuk) -> Hasil<Option<String>>;

    /// Seperti `tangani`, tapi penangan boleh melaporkan peristiwa
    /// eksekusi tool ke `progres` untuk kartu aktivitas kanal
    /// (Telegram mengedit satu pesan kartu selama tool jalan).
    /// Bawaan: abaikan progres, tangani biasa.
    fn tangani_dengan_progres(
        &mut self,
        pesan: &PesanMasuk,
        _progres: &mut dyn FnMut(&monclaw_core::PeristiwaTool),
    ) -> Hasil<Option<String>> {
        self.tangani(pesan)
    }
}

impl<F> PenanganPesan for F
where
    F: FnMut(&PesanMasuk) -> Hasil<Option<String>>,
{
    fn tangani(&mut self, pesan: &PesanMasuk) -> Hasil<Option<String>> {
        self(pesan)
    }
}

/// Penjaga indikator "sedang mengetik" selama penangan memproses pesan.
/// Indikator tiap kanal kedaluwarsa sendiri (Telegram ~5 detik, Discord
/// ~10 detik, WhatsApp ~25 detik), jadi selama penjaga ini hidup ia
/// dikirim ulang berkala di utas latar. Drop = berhenti + tunggu utas
/// selesai, jadi tidak ada kiriman mengetik yang menyusul setelah
/// balasan terkirim.
pub struct PenjagaMengetik {
    berhenti: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pegangan: Option<std::thread::JoinHandle<()>>,
}

impl Drop for PenjagaMengetik {
    fn drop(&mut self) {
        self.berhenti
            .store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(pegangan) = self.pegangan.take() {
            let _ = pegangan.join();
        }
    }
}

/// Mulai indikator mengetik: kiriman pertama dilakukan sinkron supaya
/// status langsung terlihat begitu pesan diterima (dan urutannya pasti
/// sebelum balasan), lalu diulang tiap `interval` di utas latar sampai
/// penjaga di-drop. Kegagalan mengetik tidak pernah menggagalkan
/// balasan: dicatat sekali ke stderr, lalu penjaga berhenti mencoba
/// (mis. bot tidak punya izin di chat itu — mengulanginya hanya spam).
pub fn mulai_mengetik<F>(label: &'static str, interval: Duration, kirim: F) -> PenjagaMengetik
where
    F: Fn() -> Hasil<()> + Send + 'static,
{
    let berhenti = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    if let Err(e) = kirim() {
        eprintln!("[{label}] indikator mengetik gagal: {e} — balasan tetap diproses.");
        return PenjagaMengetik {
            berhenti,
            pegangan: None,
        };
    }
    let berhenti_utas = berhenti.clone();
    let pegangan = std::thread::spawn(move || loop {
        // Tidur sepotong-sepotong supaya Drop cepat terasa.
        let mut sisa = interval;
        while !sisa.is_zero() {
            if berhenti_utas.load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }
            let potong = sisa.min(Duration::from_millis(100));
            std::thread::sleep(potong);
            sisa -= potong;
        }
        if berhenti_utas.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        if let Err(e) = kirim() {
            eprintln!("[{label}] indikator mengetik gagal diulang: {e} — berhenti mencoba.");
            return;
        }
    });
    PenjagaMengetik {
        berhenti,
        pegangan: Some(pegangan),
    }
}

/// Daftar perintah bot yang didaftarkan ke menu Telegram
/// (setMyCommands) dan slash command Discord. Nama tanpa garis miring,
/// huruf kecil; deskripsi singkat Bahasa Indonesia.
pub const DAFTAR_PERINTAH_BOT: &[(&str, &str)] = &[
    ("start", "Mulai dan sapa MonClaw"),
    ("help", "Lihat daftar perintah"),
    ("status", "Status bot, model, dan sesi ini"),
    ("model", "Lihat atau ganti model AI"),
    ("reset", "Hapus riwayat sesi ini, mulai baru"),
    ("new", "Mulai sesi baru (sama seperti /reset)"),
    ("ping", "Cek bot hidup"),
];

/// Satu perintah bot yang terurai dari teks pesan, mis. `/model
/// openai/gpt-4o` atau `/status@monclaw_bot`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerintahBot {
    /// Nama perintah huruf kecil tanpa garis miring, mis. "status".
    pub nama: String,
    /// Sisa teks setelah perintah (boleh kosong).
    pub argumen: String,
    /// True bila ditulis `/perintah@namabot` (penyebutan eksplisit,
    /// lazim di grup Telegram). Perintah tak dikenal yang disebut
    /// begini kemungkinan milik bot lain: abaikan, jangan dibalas.
    pub disebut: bool,
}

/// Urai teks pesan menjadi perintah bot. None bila bukan perintah
/// (tidak diawali `/` atau nama perintah tidak valid).
pub fn urai_perintah_bot(teks: &str) -> Option<PerintahBot> {
    let teks = teks.trim();
    let sisa = teks.strip_prefix('/')?;
    let (kata, argumen) = match sisa.split_once(char::is_whitespace) {
        Some((k, a)) => (k, a.trim()),
        None => (sisa, ""),
    };
    let (nama, disebut) = match kata.split_once('@') {
        Some((n, bot)) if !bot.is_empty() => (n, true),
        _ => (kata, false),
    };
    let nama = nama.to_ascii_lowercase();
    if nama.is_empty()
        || !nama
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return None;
    }
    Some(PerintahBot {
        nama,
        argumen: argumen.to_string(),
        disebut,
    })
}

/// True bila nama perintah dikenal MonClaw.
pub fn perintah_bot_dikenal(nama: &str) -> bool {
    DAFTAR_PERINTAH_BOT.iter().any(|(n, _)| *n == nama)
}

/// Teks bantuan `/help`: daftar perintah dari registry yang sama
/// dengan yang didaftarkan ke menu kanal.
pub fn teks_bantuan_bot() -> String {
    let mut teks = String::from("Perintah yang bisa dipakai:\n");
    for (nama, deskripsi) in DAFTAR_PERINTAH_BOT {
        teks.push_str(&format!("/{nama} — {deskripsi}\n"));
    }
    teks.push_str("\nSelain perintah, kirim saja pesan biasa dan saya jawab.");
    teks
}

/// Nama kanal yang dikenal, untuk bantuan CLI dan pesan galat.
pub fn daftar_kanal() -> [&'static str; 28] {
    [
        "telegram",
        "discord",
        "whatsapp",
        "slack",
        "signal",
        "matrix",
        "irc",
        "webhook",
        "line",
        "mattermost",
        "googlechat",
        "feishu",
        "imessage",
        "msteams",
        "nextcloud-talk",
        "synology-chat",
        "twitch",
        "zalo",
        "sms",
        "nostr",
        "buzz",
        "x",
        "a2a",
        "clickclack",
        "qa-channel",
        "raft",
        "tlon",
        "reef",
    ]
}

/// Nama variabel lingkungan token utama tiap kanal (untuk pesan
/// "isi variabel X" di `channels list`). Kosong bila tidak dikenal.
pub fn env_kanal(nama: &str) -> &'static str {
    match nama.trim().to_ascii_lowercase().as_str() {
        "telegram" => "TELEGRAM_BOT_TOKEN",
        "discord" => "DISCORD_BOT_TOKEN",
        "whatsapp" | "wa" => "WHATSAPP_TOKEN + WHATSAPP_PHONE_NUMBER_ID (+ WHATSAPP_VERIFY_TOKEN untuk daemon webhook)",
        "slack" => "SLACK_BOT_TOKEN",
        "signal" => "SIGNAL_NUMBER",
        "matrix" => "MATRIX_ACCESS_TOKEN",
        "irc" => "IRC_HOST + IRC_NICK",
        "webhook" => "WEBHOOK_URL",
        "line" => "LINE_CHANNEL_ACCESS_TOKEN",
        "mattermost" => "MATTERMOST_BASE_URL + MATTERMOST_BOT_TOKEN",
        "googlechat" => "GOOGLE_CHAT_WEBHOOK_URL / GOOGLE_CHAT_ACCESS_TOKEN",
        "feishu" => "FEISHU_APP_ID + FEISHU_APP_SECRET",
        "imessage" => "IMESSAGE_BRIDGE_URL",
        "msteams" => "MSTEAMS_WEBHOOK_URL",
        "nextcloud-talk" => "NEXTCLOUD_BASE_URL + NEXTCLOUD_USER + NEXTCLOUD_APP_PASSWORD",
        "synology-chat" => "SYNOLOGY_CHAT_BASE_URL + SYNOLOGY_CHAT_TOKEN",
        "twitch" => "TWITCH_CLIENT_ID + TWITCH_ACCESS_TOKEN + TWITCH_SENDER_ID",
        "zalo" => "ZALO_OA_ACCESS_TOKEN",
        "sms" => "TWILIO_ACCOUNT_SID + TWILIO_AUTH_TOKEN + TWILIO_FROM_NUMBER",
        "nostr" => "NOSTR_PRIVATE_KEY",
        "buzz" => "BUZZ_RELAY_URL + BUZZ_PRIVATE_KEY",
        "x" => "X_ACCESS_TOKEN / X_BEARER_TOKEN",
        "a2a" => "A2A_PEER_URL / A2A_INBOUND_TOKEN",
        "clickclack" => "CLICKCLACK_BASE_URL + CLICKCLACK_BOT_TOKEN",
        "qa-channel" => "QA_CHANNEL_BASE_URL",
        "raft" => "RAFT_PROFILE",
        "tlon" => "TLON_URL + TLON_SHIP + TLON_CODE",
        "reef" => "REEF_HANDLE + REEF_SIGNING_SECRET_KEY + REEF_ENCRYPTION_SECRET_KEY",
        _ => "",
    }
}

/// Buat kanal dari namanya, token dibaca dari variabel lingkungan
/// (per kanal didokumentasikan di modulnya): TELEGRAM_BOT_TOKEN,
/// DISCORD_BOT_TOKEN, WHATSAPP_TOKEN + WHATSAPP_PHONE_NUMBER_ID,
/// SLACK_BOT_TOKEN, SIGNAL_NUMBER, MATRIX_ACCESS_TOKEN, IRC_HOST +
/// IRC_NICK, WEBHOOK_URL, LINE_CHANNEL_ACCESS_TOKEN,
/// MATTERMOST_BASE_URL + MATTERMOST_BOT_TOKEN,
/// GOOGLE_CHAT_WEBHOOK_URL / GOOGLE_CHAT_ACCESS_TOKEN,
/// FEISHU_APP_ID + FEISHU_APP_SECRET, IMESSAGE_BRIDGE_URL,
/// MSTEAMS_WEBHOOK_URL, NEXTCLOUD_BASE_URL + NEXTCLOUD_USER +
/// NEXTCLOUD_APP_PASSWORD, SYNOLOGY_CHAT_BASE_URL + SYNOLOGY_CHAT_TOKEN,
/// TWITCH_CLIENT_ID + TWITCH_ACCESS_TOKEN + TWITCH_SENDER_ID,
/// ZALO_OA_ACCESS_TOKEN, TWILIO_ACCOUNT_SID + TWILIO_AUTH_TOKEN +
/// TWILIO_FROM_NUMBER, NOSTR_PRIVATE_KEY (+ NOSTR_RELAYS),
/// BUZZ_RELAY_URL + BUZZ_PRIVATE_KEY, X_ACCESS_TOKEN/X_BEARER_TOKEN,
/// A2A_PEER_URL / A2A_INBOUND_TOKEN, CLICKCLACK_BASE_URL +
/// CLICKCLACK_BOT_TOKEN, QA_CHANNEL_BASE_URL, RAFT_PROFILE,
/// TLON_URL + TLON_SHIP + TLON_CODE, REEF_HANDLE +
/// REEF_SIGNING_SECRET_KEY + REEF_ENCRYPTION_SECRET_KEY +
/// REEF_GUARD_PROVIDER + REEF_GUARD_MODEL + kunci guard (lihat reef.rs).
pub fn kanal_dari_env(nama: &str) -> Hasil<Box<dyn Kanal>> {
    match nama.trim().to_ascii_lowercase().as_str() {
        "telegram" => Ok(Box::new(Telegram::dari_env()?)),
        "discord" => Ok(Box::new(Discord::dari_env()?)),
        "whatsapp" | "wa" => Ok(Box::new(WhatsApp::dari_env()?)),
        "slack" => Ok(Box::new(Slack::dari_env()?)),
        "signal" => Ok(Box::new(Signal::dari_env()?)),
        "matrix" => Ok(Box::new(Matrix::dari_env()?)),
        "irc" => Ok(Box::new(Irc::dari_env()?)),
        "webhook" => Ok(Box::new(Webhook::dari_env()?)),
        "line" => Ok(Box::new(Line::dari_env()?)),
        "mattermost" => Ok(Box::new(Mattermost::dari_env()?)),
        "googlechat" | "google-chat" | "google_chat" => {
            Ok(Box::new(GoogleChat::dari_env()?))
        }
        "feishu" | "lark" => Ok(Box::new(Feishu::dari_env()?)),
        "imessage" => Ok(Box::new(IMessage::dari_env()?)),
        "msteams" | "teams" | "microsoft-teams" => Ok(Box::new(MsTeams::dari_env()?)),
        "nextcloud-talk" | "nextcloud" => Ok(Box::new(NextcloudTalk::dari_env()?)),
        "synology-chat" | "synology" => Ok(Box::new(SynologyChat::dari_env()?)),
        "twitch" => Ok(Box::new(Twitch::dari_env()?)),
        "zalo" => Ok(Box::new(Zalo::dari_env()?)),
        "sms" | "twilio" => Ok(Box::new(Sms::dari_env()?)),
        "nostr" => Ok(Box::new(Nostr::dari_env()?)),
        "buzz" => Ok(Box::new(Buzz::dari_env()?)),
        "x" | "twitter" => Ok(Box::new(X::dari_env()?)),
        "a2a" => Ok(Box::new(A2a::dari_env()?)),
        "clickclack" => Ok(Box::new(ClickClack::dari_env()?)),
        "qa-channel" | "qa" => Ok(Box::new(QaChannel::dari_env()?)),
        "raft" => Ok(Box::new(Raft::dari_env()?)),
        "tlon" | "urbit" => Ok(Box::new(Tlon::dari_env()?)),
        "reef" => Ok(Box::new(Reef::dari_env()?)),
        "zalouser" => Err(
            "Kanal \"zalouser\" sengaja tidak diimplementasikan: sesi Zalo pribadi              tidak resmi berisiko ToS/keamanan. Pakai kanal \"zalo\" (Official Account)."
                .into(),
        ),
        lain => Err(format!(
            "Kanal \"{lain}\" tidak dikenal. Pilihan: {}.",
            daftar_kanal().join(", ")
        )),
    }
}

// ---------- Pembantu bersama ----------

pub(crate) fn env_wajib(nama: &str) -> Hasil<String> {
    std::env::var(nama)
        .map(|v| v.trim().to_string())
        .ok()
        .filter(|v| !v.is_empty())
        .ok_or_else(|| format!("Variabel {nama} belum diisi; kanal ini butuh token dari {nama}."))
}

pub(crate) fn env_opsional(nama: &str) -> Option<String> {
    std::env::var(nama)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

pub(crate) fn pastikan_token(layanan: &str, token: &str) -> Hasil<String> {
    let t = token.trim();
    if t.is_empty() {
        return Err(format!("Token {layanan} kosong."));
    }
    Ok(t.to_string())
}

pub(crate) fn pastikan_teks(layanan: &str, teks: &str, maks_karakter: usize) -> Hasil<()> {
    if teks.trim().is_empty() {
        return Err(format!("Teks untuk {layanan} kosong, tidak ada yang dikirim."));
    }
    let jumlah = teks.chars().count();
    if jumlah > maks_karakter {
        return Err(format!(
            "Teks untuk {layanan} terlalu panjang: {jumlah} karakter, batasnya {maks_karakter}. Pecah jadi beberapa pesan."
        ));
    }
    Ok(())
}

/// Id numerik (channel Discord, phone number id WhatsApp): hanya angka.
pub(crate) fn pastikan_id_numerik(layanan: &str, label: &str, nilai: &str) -> Hasil<String> {
    let v = nilai.trim();
    if v.is_empty() || !v.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("{label} {layanan} tidak valid: {nilai:?} (harus angka)."));
    }
    Ok(v.to_string())
}

/// Ganti kemunculan rahasia (mis. token di URL Telegram) dengan "***".
pub(crate) fn samarkan(teks: &str, rahasia: Option<&str>) -> String {
    match rahasia {
        Some(r) if !r.is_empty() => teks.replace(r, "***"),
        _ => teks.to_string(),
    }
}

/// Id dari JSON yang bisa berupa angka atau string.
pub(crate) fn id_ke_string(v: &Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        if !s.is_empty() {
            return Some(s.to_string());
        }
        return None;
    }
    if let Some(n) = v.as_i64() {
        return Some(n.to_string());
    }
    v.as_u64().map(|n| n.to_string())
}

/// Perbandingan waktu-konstan untuk token/tanda tangan (panjang beda
/// langsung false; isi dibandingkan tanpa berhenti di beda pertama).
pub(crate) fn banding_konstan(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// HMAC-SHA256 sebagai heksadesimal huruf kecil, untuk tanda tangan
/// webhook WhatsApp (X-Hub-Signature-256), Slack (v0=...), dan webhook
/// generik MonClaw.
pub fn hmac_sha256_hex(rahasia: &[u8], data: &[u8]) -> String {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    let mut mac = Hmac::<Sha256>::new_from_slice(rahasia)
        .expect("HMAC menerima kunci sepanjang apa pun");
    mac.update(data);
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// HMAC-SHA256 mentah, untuk tanda tangan base64 (LINE, Teams).
pub fn hmac_sha256_bytes(rahasia: &[u8], data: &[u8]) -> Vec<u8> {
    use hmac::{Hmac, Mac};
    use sha2::Sha256;
    let mut mac = Hmac::<Sha256>::new_from_slice(rahasia)
        .expect("HMAC menerima kunci sepanjang apa pun");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

/// HMAC-SHA1 mentah, untuk X-Twilio-Signature (base64 di pemanggil).
pub fn hmac_sha1_bytes(rahasia: &[u8], data: &[u8]) -> Vec<u8> {
    use hmac::{Hmac, Mac};
    use sha1::Sha1;
    let mut mac = Hmac::<Sha1>::new_from_slice(rahasia)
        .expect("HMAC menerima kunci sepanjang apa pun");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

const ABJAD_BASE64: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Base64 standar dengan padding (tanda tangan LINE/Teams, Basic auth).
pub fn base64_encode(data: &[u8]) -> String {
    let mut hasil = String::new();
    for potongan in data.chunks(3) {
        let b = [
            potongan[0],
            *potongan.get(1).unwrap_or(&0),
            *potongan.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        hasil.push(ABJAD_BASE64[(n >> 18) as usize & 63] as char);
        hasil.push(ABJAD_BASE64[(n >> 12) as usize & 63] as char);
        hasil.push(if potongan.len() > 1 {
            ABJAD_BASE64[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        hasil.push(if potongan.len() > 2 {
            ABJAD_BASE64[n as usize & 63] as char
        } else {
            '='
        });
    }
    hasil
}

/// Base64 standar (padding opsional); None bila ada karakter asing.
pub fn base64_decode(teks: &str) -> Option<Vec<u8>> {
    let bersih: Vec<u8> = teks.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut hasil = Vec::new();
    let mut penyangga: u32 = 0;
    let mut bit = 0u32;
    for b in bersih {
        if b == b'=' {
            break;
        }
        let nilai = ABJAD_BASE64.iter().position(|&c| c == b)? as u32;
        penyangga = (penyangga << 6) | nilai;
        bit += 6;
        if bit >= 8 {
            bit -= 8;
            hasil.push((penyangga >> bit) as u8);
        }
    }
    Some(hasil)
}

/// Encode pasangan kunci/nilai sebagai application/x-www-form-urlencoded.
pub(crate) fn form_encode(pasangan: &[(&str, &str)]) -> String {
    pasangan
        .iter()
        .map(|(k, v)| format!("{}={}", persen_encode(k), persen_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Urai badan application/x-www-form-urlencoded.
pub(crate) fn urai_form(badan: &str) -> Vec<(String, String)> {
    badan
        .split('&')
        .filter(|b| !b.is_empty())
        .map(|pasangan| match pasangan.split_once('=') {
            Some((k, v)) => (persen_decode(k), persen_decode(v)),
            None => (persen_decode(pasangan), String::new()),
        })
        .collect()
}

/// Persen-encode untuk segmen jalur URL (room id Matrix, nomor Signal).
pub(crate) fn persen_encode(s: &str) -> String {
    let mut hasil = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                hasil.push(b as char)
            }
            _ => hasil.push_str(&format!("%{b:02X}")),
        }
    }
    hasil
}

pub(crate) fn persen_decode(s: &str) -> String {
    let byte = s.as_bytes();
    let mut hasil: Vec<u8> = Vec::with_capacity(byte.len());
    let mut i = 0;
    while i < byte.len() {
        match byte[i] {
            b'+' => {
                hasil.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < byte.len() => {
                let heks = std::str::from_utf8(&byte[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(heks, 16) {
                    Ok(b) => {
                        hasil.push(b);
                        i += 3;
                    }
                    Err(_) => {
                        hasil.push(byte[i]);
                        i += 1;
                    }
                }
            }
            b => {
                hasil.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&hasil).into_owned()
}

/// Byte acak dari /dev/urandom (IV NIP-04, aux BIP-340, id pesan).
/// Gagal baca = panik jujur: melanjutkan dengan keacakan lemah untuk
/// kripto lebih buruk daripada berhenti.
pub(crate) fn acak_bytes(jumlah: usize) -> Vec<u8> {
    use std::io::Read;
    let mut hasil = vec![0u8; jumlah];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut hasil))
        .expect("/dev/urandom harus bisa dibaca untuk keacakan kripto");
    hasil
}

pub(crate) fn agen_waktu_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Base64url tanpa padding (JWT, kunci Reef/Google).
pub fn base64url_encode(data: &[u8]) -> String {
    base64_encode(data)
        .trim_end_matches('=')
        .replace('+', "-")
        .replace('/', "_")
}

pub fn base64url_decode(teks: &str) -> Option<Vec<u8>> {
    let mut standar = teks.trim().replace('-', "+").replace('_', "/");
    while standar.len() % 4 != 0 {
        standar.push('=');
    }
    base64_decode(&standar)
}

pub(crate) fn agen(url: &str) -> ureq::Agent {
    monclaw_core::agen_http(url, Some(Duration::from_secs(30)))
}

/// Sambung WebSocket ws/wss menghormati proxy lingkungan: TCP lewat
/// HTTP CONNECT bila HTTPS_PROXY/ALL_PROXY berlaku (dan host tidak di
/// NO_PROXY), TLS rustls akar webpki+native (CA proxy ikut). Tanpa ini
/// Discord Gateway/Nostr gagal total di belakang egress proxy wajib.
pub(crate) fn sambung_websocket(url: &str)
    -> Hasil<(tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>,
              tungstenite::handshake::client::Response)>
{
    sambung_websocket_dengan_header(url, &[])
}

/// Sama seperti [`sambung_websocket`] plus header handshake tambahan
/// (mis. Authorization ClickClack realtime).
pub(crate) fn sambung_websocket_dengan_header(
    url: &str,
    kepala: &[(&str, &str)],
) -> Hasil<(tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>,
              tungstenite::handshake::client::Response)>
{
    let host = monclaw_core::host_dari_url(url)
        .ok_or_else(|| format!("URL WebSocket tidak valid: {url}"))?;
    let skema = url.split_once("://").map(|(s, _)| s.to_ascii_lowercase())
        .unwrap_or_default();
    // Port eksplisit di otoritas URL, kalau ada.
    let otoritas = url.split_once("://").map(|(_, s)| s).unwrap_or(url)
        .split(['/', '?', '#']).next().unwrap_or("");
    let port = otoritas.rsplit('@').next().unwrap_or("")
        .rsplit_once(':').and_then(|(_, p)| p.parse::<u16>().ok())
        .unwrap_or(if skema == "wss" { 443 } else { 80 });
    let aliran = monclaw_core::sambung_tcp_untuk_url(url, &host, port)?;
    let _ = aliran.set_nodelay(true);
    if kepala.is_empty() {
        return tungstenite::client_tls(url, aliran)
            .map_err(|e| format!("Gagal handshake WebSocket ke {host}: {e}"));
    }
    use tungstenite::client::IntoClientRequest;
    let mut permintaan = url
        .into_client_request()
        .map_err(|e| format!("Permintaan handshake WebSocket tidak valid: {e}"))?;
    for (nama, nilai) in kepala {
        let nama_header = tungstenite::http::HeaderName::from_bytes(nama.as_bytes())
            .map_err(|e| format!("Nama header WebSocket tidak valid: {e}"))?;
        let nilai_header = tungstenite::http::HeaderValue::from_str(nilai)
            .map_err(|e| format!("Nilai header WebSocket tidak valid: {e}"))?;
        permintaan.headers_mut().insert(nama_header, nilai_header);
    }
    tungstenite::client_tls(permintaan, aliran)
        .map_err(|e| format!("Gagal handshake WebSocket ke {host}: {e}"))
}

/// Ambil pesan galat dari badan JSON API bila bentuknya dikenal:
/// Telegram {description, error_code}, Discord {message, code},
/// WhatsApp {error: {message, code}}.
fn pesan_galat_api(v: &Value) -> Option<String> {
    if let Some(d) = v.get("description").and_then(|x| x.as_str()) {
        return Some(match v.get("error_code").and_then(|x| x.as_i64()) {
            Some(kode) => format!("{d} (kode {kode})"),
            None => d.to_string(),
        });
    }
    if let Some(e) = v.get("error") {
        if let Some(m) = e.get("message").and_then(|x| x.as_str()) {
            return Some(match e.get("code").and_then(|x| x.as_i64()) {
                Some(kode) => format!("{m} (kode {kode})"),
                None => m.to_string(),
            });
        }
    }
    if let (Some(m), Some(kode)) = (
        v.get("message").and_then(|x| x.as_str()),
        v.get("code").and_then(|x| x.as_i64()),
    ) {
        return Some(format!("{m} (kode {kode})"));
    }
    // Slack: {ok:false, error:"channel_not_found"}.
    // Matrix: {errcode:"M_FORBIDDEN", error:"..."}.
    if let Some(e) = v.get("error").and_then(|x| x.as_str()) {
        return Some(match v.get("errcode").and_then(|x| x.as_str()) {
            Some(kode) => format!("{e} ({kode})"),
            None => e.to_string(),
        });
    }
    None
}

pub(crate) fn galat_status(layanan: &str, kode: u16, badan: &str, rahasia: Option<&str>) -> String {
    let detail = serde_json::from_str::<Value>(badan)
        .ok()
        .and_then(|v| pesan_galat_api(&v))
        .unwrap_or_else(|| badan.chars().take(300).collect::<String>().trim().to_string());
    let detail = samarkan(&detail, rahasia);
    // Petunjuk perbaikan untuk galat yang paling sering bikin bot diam.
    let petunjuk = match (layanan, kode) {
        ("Telegram", k) => crate::telegram::petunjuk_galat_telegram(k as i64),
        ("Discord", 401) => " Petunjuk: token bot Discord salah/sudah direset. Ambil token baru di discord.com/developers -> aplikasi Anda -> Bot -> Reset Token, lalu `monclaw setup` lagi. Untuk daemon balas-otomatis, aktifkan juga intent Message Content di halaman Bot yang sama.",
        ("Discord", 403) => " Petunjuk: bot tidak punya izin di channel/server itu, atau intent Message Content belum aktif (discord.com/developers -> Bot -> Privileged Gateway Intents). Undang ulang bot dengan izin Send Messages + Read Message History.",
        ("WhatsApp", 401) => " Petunjuk: token WhatsApp kedaluwarsa/salah. Buat token baru di Meta for Developers -> WhatsApp -> API Setup, lalu `monclaw setup` lagi.",
        _ => "",
    };
    if detail.is_empty() {
        format!("{layanan} menolak permintaan: HTTP {kode}.{petunjuk}")
    } else {
        format!("{layanan} menolak permintaan: HTTP {kode}: {detail}{petunjuk}")
    }
}

/// Ubah hasil panggilan ureq menjadi JSON, dengan galat berbahasa Indonesia
/// dan rahasia tersamar. Status non-2xx ureq laporkan sebagai Error::Status.
pub(crate) fn tangani_respons(
    layanan: &str,
    hasil: Result<ureq::Response, ureq::Error>,
    rahasia: Option<&str>,
) -> Hasil<Value> {
    match hasil {
        Ok(resp) => {
            let v: Value = resp
                .into_json()
                .map_err(|e| format!("Respons {layanan} bukan JSON yang valid: {e}"))?;
            Ok(v)
        }
        Err(ureq::Error::Status(kode, resp)) => Err(galat_status(
            layanan,
            kode,
            &resp.into_string().unwrap_or_default(),
            rahasia,
        )),
        Err(lain) => Err(format!(
            "{layanan} gagal dihubungi: {}",
            samarkan(&lain.to_string(), rahasia)
        )),
    }
}

// ---------- Media bersama (multipart, mime, baca berkas) ----------

/// Klasifikasi berkas untuk memilih metode kirim tiap kanal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JenisMedia {
    Gambar,
    /// Pesan suara (ogg/opus) — Telegram sendVoice, WhatsApp audio.
    Suara,
    Audio,
    Video,
    Dokumen,
}

/// MIME dari ekstensi nama berkas; tak dikenal = application/octet-stream.
pub fn mime_dari_nama(nama: &str) -> &'static str {
    let ekstensi = nama
        .rsplit('.')
        .next()
        .filter(|e| *e != nama)
        .unwrap_or("")
        .to_ascii_lowercase();
    match ekstensi.as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "ogg" | "opus" => "audio/ogg",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "amr" => "audio/amr",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "3gp" => "video/3gpp",
        "pdf" => "application/pdf",
        "txt" | "md" | "log" => "text/plain",
        "json" => "application/json",
        "zip" => "application/zip",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
}

/// Klasifikasi dari MIME: ogg/opus dianggap pesan suara, audio lain
/// audio biasa, sisanya dokumen.
pub fn jenis_media_dari_mime(mime: &str) -> JenisMedia {
    let mime = mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    if mime == "audio/ogg" {
        JenisMedia::Suara
    } else if mime.starts_with("image/") {
        JenisMedia::Gambar
    } else if mime.starts_with("audio/") {
        JenisMedia::Audio
    } else if mime.starts_with("video/") {
        JenisMedia::Video
    } else {
        JenisMedia::Dokumen
    }
}

pub fn jenis_media_dari_path(path: &std::path::Path) -> JenisMedia {
    let nama = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    jenis_media_dari_mime(mime_dari_nama(nama))
}

/// Baca berkas media lokal: (nama berkas, isi, mime). Galat jujur
/// untuk path tidak ada/bukan berkas/kosong — sebelum jaringan disentuh.
pub fn baca_berkas_media(
    layanan: &str,
    path: &std::path::Path,
) -> Hasil<(String, Vec<u8>, &'static str)> {
    let nama = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .ok_or_else(|| format!("Path media untuk {layanan} tidak punya nama berkas: {}", path.display()))?
        .to_string();
    let isi = std::fs::read(path).map_err(|e| {
        format!("Gagal membaca berkas media {} untuk {layanan}: {e}", path.display())
    })?;
    if isi.is_empty() {
        return Err(format!(
            "Berkas media {} untuk {layanan} kosong (0 byte), tidak ada yang dikirim.",
            path.display()
        ));
    }
    let mime = mime_dari_nama(&nama);
    Ok((nama, isi, mime))
}

/// Boundary multipart acak (tidak ditebak dari isi berkas).
pub(crate) fn boundary_multipart() -> String {
    let acak: String = acak_bytes(12).iter().map(|b| format!("{b:02x}")).collect();
    format!("----monclaw-{acak}")
}

/// Nama field/filename aman untuk header multipart: kutip dan CRLF
/// dibuang supaya tidak bisa menyuntik part/header lain.
fn aman_header_multipart(nilai: &str) -> String {
    nilai
        .chars()
        .filter(|c| !matches!(c, '"' | '\r' | '\n'))
        .collect()
}

/// Bangun badan multipart/form-data (murni, untuk diuji): field teks
/// berurutan lalu satu part berkas. Kembalikan (content_type, badan).
pub fn buat_multipart(
    boundary: &str,
    field_teks: &[(&str, &str)],
    field_berkas: &str,
    nama_berkas: &str,
    mime: &str,
    isi_berkas: &[u8],
) -> (String, Vec<u8>) {
    let mut badan = Vec::new();
    for (nama, nilai) in field_teks {
        badan.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{}\r\n",
                aman_header_multipart(nama),
                nilai
            )
            .as_bytes(),
        );
    }
    badan.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: {}\r\n\r\n",
            aman_header_multipart(field_berkas),
            aman_header_multipart(nama_berkas),
            aman_header_multipart(mime)
        )
        .as_bytes(),
    );
    badan.extend_from_slice(isi_berkas);
    badan.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (
        format!("multipart/form-data; boundary={boundary}"),
        badan,
    )
}

/// Seperti [`tangani_respons`] untuk endpoint sukses tanpa badan JSON
/// (204 Discord react/delete, hasil `true` Telegram ditangani pemanggil).
pub(crate) fn tangani_respons_kosong(
    layanan: &str,
    hasil: Result<ureq::Response, ureq::Error>,
    rahasia: Option<&str>,
) -> Hasil<()> {
    match hasil {
        Ok(_) => Ok(()),
        Err(ureq::Error::Status(kode, resp)) => Err(galat_status(
            layanan,
            kode,
            &resp.into_string().unwrap_or_default(),
            rahasia,
        )),
        Err(lain) => Err(format!(
            "{layanan} gagal dihubungi: {}",
            samarkan(&lain.to_string(), rahasia)
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct KanalPalsu;
    impl Kanal for KanalPalsu {
        fn nama(&self) -> &str {
            "palsu"
        }
        fn kirim(&self, _tujuan: &str, teks: &str) -> Hasil<String> {
            Ok(format!("id-{}", teks.len()))
        }
        fn uji(&self) -> Hasil<String> {
            Ok("palsu siap".into())
        }
    }

#[test]
    fn urai_perintah_bot_dan_bantuan() {
        let p = urai_perintah_bot("/status").unwrap();
        assert_eq!(p.nama, "status");
        assert_eq!(p.argumen, "");
        assert!(!p.disebut);
        let p = urai_perintah_bot("  /Model openai/gpt-4o  ").unwrap();
        assert_eq!(p.nama, "model");
        assert_eq!(p.argumen, "openai/gpt-4o");
        let p = urai_perintah_bot("/reset@monclaw_bot").unwrap();
        assert_eq!(p.nama, "reset");
        assert!(p.disebut);
        assert!(urai_perintah_bot("halo mon").is_none());
        assert!(urai_perintah_bot("/").is_none());
        assert!(urai_perintah_bot("/halo dunia!").is_some());
        assert!(perintah_bot_dikenal("start"));
        assert!(!perintah_bot_dikenal("halo"));
        let bantuan = teks_bantuan_bot();
        for (nama, _) in DAFTAR_PERINTAH_BOT {
            assert!(bantuan.contains(&format!("/{nama}")), "{bantuan}");
        }
    }

    #[test]
    fn penjaga_mengetik_mengulang_lalu_berhenti_saat_drop() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let hitung = std::sync::Arc::new(AtomicUsize::new(0));
        let h = hitung.clone();
        {
            let _penjaga = mulai_mengetik("uji", Duration::from_millis(30), move || {
                h.fetch_add(1, Ordering::Relaxed);
                Ok(())
            });
            // Kiriman pertama sinkron: langsung terlihat.
            assert_eq!(hitung.load(Ordering::Relaxed), 1);
            std::thread::sleep(Duration::from_millis(110));
            assert!(hitung.load(Ordering::Relaxed) >= 3, "harus mengulang berkala");
        }
        let sesudah_drop = hitung.load(Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(hitung.load(Ordering::Relaxed), sesudah_drop, "drop harus menghentikan");
    }

    #[test]
    fn penjaga_mengetik_gagal_tidak_mengulang() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let hitung = std::sync::Arc::new(AtomicUsize::new(0));
        let h = hitung.clone();
        let _penjaga = mulai_mengetik("uji", Duration::from_millis(20), move || {
            h.fetch_add(1, Ordering::Relaxed);
            Err("izin ditolak".to_string())
        });
        std::thread::sleep(Duration::from_millis(70));
        assert_eq!(hitung.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn trait_bisa_jadi_objek() {
        let k: Box<dyn Kanal> = Box::new(KanalPalsu);
        assert_eq!(k.nama(), "palsu");
        assert_eq!(k.kirim("1", "halo").unwrap(), "id-4");
        assert_eq!(k.uji().unwrap(), "palsu siap");
        assert_eq!(daftar_kanal().len(), 28);
        assert!(daftar_kanal().contains(&"slack"));
    }

    #[test]
    fn bawaan_media_reaksi_sunting_hapus_galat_jujur() {
        let k: Box<dyn Kanal> = Box::new(KanalPalsu);
        let e = k
            .kirim_media("1", std::path::Path::new("x.png"), Some("cap"))
            .unwrap_err();
        assert!(e.contains("palsu") && e.contains("belum mendukung kirim media"), "{e}");
        assert!(k.reaksi("1", "2", "👍").unwrap_err().contains("reaksi"));
        assert!(k.sunting("1", "2", "baru").unwrap_err().contains("menyunting"));
        assert!(k.hapus("1", "2").unwrap_err().contains("menghapus"));
    }

    #[test]
    fn lampiran_serde_default_dan_multipart_murni() {
        // JSON lama tanpa lampiran tetap terbaca; kosong tidak ditulis.
        let lama: PesanMasuk = serde_json::from_str(
            r#"{"kanal":"telegram","pengirim":"e","chat_id":"1","teks":"halo","id":"2"}"#,
        )
        .unwrap();
        assert!(lama.lampiran.is_empty());
        assert!(!serde_json::to_string(&lama).unwrap().contains("lampiran"));
        let mut media = lama.clone();
        media.lampiran.push(Lampiran {
            jenis: "photo".into(),
            id: Some("file-1".into()),
            caption: Some("cap".into()),
            ..Default::default()
        });
        let pulang: PesanMasuk =
            serde_json::from_str(&serde_json::to_string(&media).unwrap()).unwrap();
        assert_eq!(pulang, media);

        assert_eq!(mime_dari_nama("Foto.JPG"), "image/jpeg");
        assert_eq!(mime_dari_nama("suara.opus"), "audio/ogg");
        assert_eq!(mime_dari_nama("aneh.xyz"), "application/octet-stream");
        assert_eq!(jenis_media_dari_mime("audio/ogg; codecs=opus"), JenisMedia::Suara);
        assert_eq!(jenis_media_dari_mime("video/mp4"), JenisMedia::Video);
        assert_eq!(jenis_media_dari_mime("application/pdf"), JenisMedia::Dokumen);

        let (ct, badan) = buat_multipart(
            "BATAS",
            &[("chat_id", "99"), ("caption", "halo")],
            "photo",
            "a\"b\r\n.png",
            "image/png",
            b"PNGDATA",
        );
        assert_eq!(ct, "multipart/form-data; boundary=BATAS");
        let teks = String::from_utf8(badan).unwrap();
        assert!(teks.contains("name=\"chat_id\"\r\n\r\n99\r\n"), "{teks}");
        assert!(teks.contains("name=\"caption\"\r\n\r\nhalo\r\n"), "{teks}");
        // Kutip/CRLF di nama berkas dibuang: tidak bisa menyuntik header.
        assert!(teks.contains("filename=\"ab.png\""), "{teks}");
        assert!(teks.contains("Content-Type: image/png\r\n\r\nPNGDATA\r\n--BATAS--\r\n"), "{teks}");
    }

    #[test]
    fn kanal_tidak_dikenal_ditolak_tanpa_env() {
        let e = kanal_dari_env("kanal-asing").err().unwrap();
        assert!(e.contains("tidak dikenal"), "{e}");
        assert!(e.contains("telegram"), "{e}");
        // Reef kini native tapi tanpa env kunci/guard ditolak jujur;
        // zalouser tetap ditolak dengan alasan ToS.
        assert!(kanal_dari_env("reef").is_err());
        assert!(kanal_dari_env("zalouser").err().unwrap().contains("ToS"));
    }

    #[test]
    fn samarkan_dan_galat_status() {
        assert_eq!(samarkan("url/botRAHASIA/getMe", Some("RAHASIA")), "url/bot***/getMe");
        assert_eq!(samarkan("biasa", None), "biasa");
        let e = galat_status(
            "Telegram",
            401,
            r#"{"ok":false,"error_code":401,"description":"Unauthorized"}"#,
            None,
        );
        assert!(e.contains("HTTP 401") && e.contains("Unauthorized"), "{e}");
        let e = galat_status("Discord", 403, r#"{"message":"Missing Access","code":50001}"#, None);
        assert!(e.contains("Missing Access") && e.contains("50001"), "{e}");
        let e = galat_status(
            "WhatsApp",
            400,
            r#"{"error":{"message":"Invalid parameter","code":100}}"#,
            None,
        );
        assert!(e.contains("Invalid parameter"), "{e}");
        // Badan bukan JSON: dipotong, rahasia tetap tersamar.
        let e = galat_status("Telegram", 502, "gagal botRAHASIA", Some("RAHASIA"));
        assert!(!e.contains("RAHASIA"), "{e}");
    }

    #[test]
    fn validasi_teks_dan_id() {
        assert!(pastikan_teks("Discord", "  ", 2000).is_err());
        assert!(pastikan_teks("Discord", &"a".repeat(2001), 2000).is_err());
        assert!(pastikan_teks("Discord", &"a".repeat(2000), 2000).is_ok());
        assert_eq!(pastikan_id_numerik("Discord", "Channel id", " 123 ").unwrap(), "123");
        assert!(pastikan_id_numerik("Discord", "Channel id", "12a").is_err());
        assert!(pastikan_id_numerik("Discord", "Channel id", "").is_err());
    }
    #[test]
    fn hmac_sha256_vektor_uji_dikenal() {
        // Vektor RFC 4231 kasus 2.
        assert_eq!(
            hmac_sha256_hex(b"Jefe", b"what do ya want for nothing?"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        assert!(banding_konstan(b"abc", b"abc"));
        assert!(!banding_konstan(b"abc", b"abd"));
        assert!(!banding_konstan(b"abc", b"abcd"));
        assert_eq!(persen_encode("!ruang:matrix.org"), "%21ruang%3Amatrix.org");
        assert_eq!(persen_decode("a+b%20c"), "a b c");
    }

    #[test]
    fn closure_jadi_penangan_pesan() {
        let mut penangan = |p: &PesanMasuk| Ok(Some(format!("balas: {}", p.teks)));
        let pesan = PesanMasuk {
            kanal: "telegram".into(),
            pengirim: "emman".into(),
            chat_id: "1".into(),
            teks: "halo".into(),
            id: "1".into(),

            lampiran: Vec::new(),
        };
        assert_eq!(
            penangan.tangani(&pesan).unwrap(),
            Some("balas: halo".to_string())
        );
    }
}

/// Server HTTP mock untuk pengujian kanal: menerima tepat `jumlah`
/// koneksi, menyerahkan teks permintaan mentah ke penangan yang
/// mengembalikan (status, badan JSON), dan mengumpulkan semua permintaan
/// untuk diperiksa sesudahnya. Mengembalikan (base_url, pegangan utas).
#[cfg(test)]
pub(crate) fn server_mock<F>(
    jumlah: usize,
    mut penangan: F,
) -> (String, std::thread::JoinHandle<Vec<String>>)
where
    F: FnMut(&str) -> (u16, String) + Send + 'static,
{
    use std::io::{Read, Write};
    let pendengar = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let alamat = pendengar.local_addr().unwrap();
    let pegangan = std::thread::spawn(move || {
        let mut permintaan = Vec::new();
        for _ in 0..jumlah {
            let (mut aliran, _) = pendengar.accept().unwrap();
            let _ = aliran.set_read_timeout(Some(Duration::from_secs(10)));
            let mut penyangga = Vec::new();
            let mut potongan = [0u8; 4096];
            // Baca kepala, lalu badan sesuai Content-Length.
            let mut panjang_badan = 0usize;
            let mut akhir_kepala = None;
            loop {
                let n = aliran.read(&mut potongan).unwrap_or(0);
                if n == 0 {
                    break;
                }
                penyangga.extend_from_slice(&potongan[..n]);
                if akhir_kepala.is_none() {
                    if let Some(p) = penyangga
                        .windows(4)
                        .position(|j| j == b"\r\n\r\n")
                    {
                        akhir_kepala = Some(p + 4);
                        let kepala = String::from_utf8_lossy(&penyangga[..p]).to_lowercase();
                        for baris in kepala.lines() {
                            if let Some(v) = baris.strip_prefix("content-length:") {
                                panjang_badan = v.trim().parse().unwrap_or(0);
                            }
                        }
                    }
                }
                if let Some(awal) = akhir_kepala {
                    if penyangga.len() >= awal + panjang_badan {
                        break;
                    }
                }
            }
            let teks = String::from_utf8_lossy(&penyangga).into_owned();
            let (status, badan) = penangan(&teks);
            permintaan.push(teks);
            let respons = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{badan}",
                badan.len()
            );
            let _ = aliran.write_all(respons.as_bytes());
            let _ = aliran.flush();
        }
        permintaan
    });
    (format!("http://{alamat}"), pegangan)
}

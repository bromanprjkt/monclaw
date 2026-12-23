//! Kanal Buzz: ruang grup di atas relay bergaya Nostr (ekstensi TS
//! memakai nostr-tools; pesan normal kind 9 dengan tag `h` = UUID
//! ruang, balasan thread lewat tag `e` root/reply, AUTH relay NIP-42).
//!
//! Env: BUZZ_RELAY_URL (ws/wss), BUZZ_PRIVATE_KEY (heks/nsec kunci bot
//! khusus — jangan pakai kunci pribadi manusia), BUZZ_ROOM_ID opsional
//! sebagai tujuan bawaan.
//!
//! Batasan jujur: bot harus sudah diberi peran Bot di ruang oleh
//! owner/admin Buzz (dan anggota relay bila relay tertutup) — tanpa
//! itu relay menolak event dan galatnya diteruskan apa adanya. DM,
//! media, reaksi, pembuatan ruang, dan penemuan ruang tidak
//! diimplementasikan (sama seperti batasan yang dicatat ekstensi TS
//! untuk DM/media/reaksi).

use crate::nostr::{buat_event_ditandatangani, terbitkan_ke_relay, verifikasi_event};
use crate::secp256k1::{bytes_ke_heks, kunci_publik_xonly, urai_kunci_rahasia};
use crate::{agen_waktu_unix, env_opsional, env_wajib, pastikan_teks, Kanal, PesanMasuk};
use monclaw_core::Hasil;
use serde_json::Value;
use std::fmt;

pub const KIND_PESAN_BUZZ: u64 = 9;

pub struct Buzz {
    rahasia: [u8; 32],
    publik: [u8; 32],
    relay_url: String,
    room_bawaan: Option<String>,
}

impl fmt::Debug for Buzz {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Buzz")
            .field("rahasia", &"***")
            .field("publik", &bytes_ke_heks(&self.publik))
            .field("relay_url", &self.relay_url)
            .field("room_bawaan", &self.room_bawaan)
            .finish()
    }
}

impl Buzz {
    pub fn baru(relay_url: impl Into<String>, rahasia: &str) -> Hasil<Self> {
        let relay_url = relay_url.into().trim().trim_end_matches('/').to_string();
        if !relay_url.starts_with("ws://") && !relay_url.starts_with("wss://") {
            return Err(format!(
                "BUZZ_RELAY_URL tidak valid: {relay_url:?} (harus ws:// atau wss://; pakai wss:// di luar lokal)."
            ));
        }
        let rahasia = urai_kunci_rahasia(rahasia)?;
        Ok(Self {
            publik: kunci_publik_xonly(&rahasia)?,
            rahasia,
            relay_url,
            room_bawaan: None,
        })
    }
    pub fn dari_env() -> Hasil<Self> {
        let mut buzz = Self::baru(env_wajib("BUZZ_RELAY_URL")?, &env_wajib("BUZZ_PRIVATE_KEY")?)?;
        buzz.room_bawaan = env_opsional("BUZZ_ROOM_ID");
        Ok(buzz)
    }
    pub fn dengan_room_bawaan(mut self, room: impl Into<String>) -> Self {
        self.room_bawaan = Some(room.into());
        self
    }
    pub fn kunci_publik_heks(&self) -> String {
        bytes_ke_heks(&self.publik)
    }
}

impl Kanal for Buzz {
    fn nama(&self) -> &str {
        "buzz"
    }
    /// `tujuan` adalah UUID ruang Buzz (atau kosong bila BUZZ_ROOM_ID
    /// terisi). Balasan thread: tujuan `ruang|thread:<id>` atau
    /// `ruang|reply:<id>` — bentuk sederhana di atas tag e TS.
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        pastikan_teks("Buzz", teks, 65536)?;
        let (ruang, thread, reply) = urai_tujuan_buzz(tujuan, self.room_bawaan.as_deref())?;
        let tags = buat_tag_buzz(&ruang, thread.as_deref(), reply.as_deref());
        let event = buat_event_ditandatangani(
            &self.rahasia,
            KIND_PESAN_BUZZ,
            tags,
            teks,
            agen_waktu_unix(),
        )?;
        terbitkan_ke_relay(&self.relay_url, &event, &self.rahasia)?;
        Ok(event.get("id").and_then(Value::as_str).unwrap_or_default().to_string())
    }
    fn uji(&self) -> Hasil<String> {
        Ok(format!(
            "Buzz siap sebagai pubkey {} di {} (peran Bot di ruang harus diberikan admin)",
            self.kunci_publik_heks(),
            self.relay_url
        ))
    }
}

pub fn urai_tujuan_buzz(
    tujuan: &str,
    bawaan: Option<&str>,
) -> Hasil<(String, Option<String>, Option<String>)> {
    let tujuan = tujuan.trim().strip_prefix("buzz:").unwrap_or(tujuan.trim());
    let mut bagian = tujuan.split('|');
    let ruang = bagian.next().unwrap_or_default().trim();
    let ruang = if ruang.is_empty() {
        bawaan.unwrap_or_default().trim()
    } else {
        ruang
    };
    if ruang.is_empty() || ruang.chars().any(char::is_whitespace) {
        return Err("Tujuan Buzz harus UUID ruang (atau isi BUZZ_ROOM_ID).".into());
    }
    let mut thread = None;
    let mut reply = None;
    for ekstra in bagian {
        if let Some(id) = ekstra.trim().strip_prefix("thread:") {
            thread = Some(id.trim().to_string());
        } else if let Some(id) = ekstra.trim().strip_prefix("reply:") {
            reply = Some(id.trim().to_string());
        } else if !ekstra.trim().is_empty() {
            return Err(format!("Bagian tujuan Buzz tidak dikenal: {ekstra:?} (pakai thread:<id> / reply:<id>)."));
        }
    }
    Ok((ruang.to_string(), thread, reply))
}

/// Tag pesan Buzz persis pola TS `buildBuzzMessageTags`.
pub fn buat_tag_buzz(ruang: &str, thread: Option<&str>, reply: Option<&str>) -> Vec<Vec<String>> {
    let mut tags = vec![vec!["h".to_string(), ruang.to_string()]];
    let induk = reply.or(thread);
    if let (Some(t), Some(p)) = (thread, induk) {
        if p != t {
            tags.push(vec!["e".into(), t.into(), "".into(), "root".into()]);
        }
    }
    if let Some(p) = induk {
        tags.push(vec!["e".into(), p.into(), "".into(), "reply".into()]);
    }
    tags
}

/// Urai event masuk Buzz (kind 9 normal; 40002 rich & 40008 diff juga
/// diterima TS — di sini teks content-nya saja yang diambil).
/// Tanda tangan diverifikasi; chat_id = UUID ruang dari tag h.
pub fn urai_event_buzz(event: &Value) -> Hasil<Option<PesanMasuk>> {
    if !verifikasi_event(event) {
        return Err("Event Buzz gagal verifikasi id/tanda tangan; ditolak.".into());
    }
    let kind = event.get("kind").and_then(Value::as_u64).unwrap_or(0);
    if !matches!(kind, 9 | 40002 | 40008) {
        return Ok(None);
    }
    let tags = event.get("tags").and_then(Value::as_array).cloned().unwrap_or_default();
    let tag = |nama: &str| {
        tags.iter()
            .find(|t| t.get(0).and_then(Value::as_str) == Some(nama))
            .and_then(|t| t.get(1))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let teks = event.get("content").and_then(Value::as_str).unwrap_or_default();
    if teks.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(PesanMasuk {
        kanal: "buzz".into(),
        pengirim: event.get("pubkey").and_then(Value::as_str).unwrap_or_default().to_string(),
        chat_id: tag("h").unwrap_or_default(),
        teks: teks.to_string(),
        id: event.get("id").and_then(Value::as_str).unwrap_or_default().to_string(),

        lampiran: Vec::new(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secp256k1::bytes_ke_heks as heks;

    #[test]
    fn tag_dan_urai_event_buzz() {
        assert_eq!(
            buat_tag_buzz("ruang-1", Some("root1"), Some("reply1")),
            vec![
                vec!["h", "ruang-1"],
                vec!["e", "root1", "", "root"],
                vec!["e", "reply1", "", "reply"],
            ]
        );
        let mut kunci = [0u8; 32];
        kunci[31] = 5;
        let event = buat_event_ditandatangani(
            &kunci,
            9,
            buat_tag_buzz("ruang-1", None, None),
            "halo buzz",
            1_700_000_000,
        )
        .unwrap();
        let pesan = urai_event_buzz(&event).unwrap().unwrap();
        assert_eq!(pesan.chat_id, "ruang-1");
        assert_eq!(pesan.teks, "halo buzz");
        assert_eq!(urai_tujuan_buzz("", Some("ruang-9")).unwrap().0, "ruang-9");
        assert!(urai_tujuan_buzz("", None).is_err());
        let buzz = Buzz::baru("wss://relay.contoh", &heks(&kunci)).unwrap();
        assert!(!format!("{buzz:?}").contains(&heks(&kunci)));
    }

    #[test]
    fn kirim_buzz_lewat_relay_mock() {
        let pendengar = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let alamat = pendengar.local_addr().unwrap();
        let pegangan = std::thread::spawn(move || {
            let (aliran, _) = pendengar.accept().unwrap();
            let mut soket = tungstenite::accept(aliran).unwrap();
            let teks = soket.read().unwrap().into_text().unwrap();
            let v: Value = serde_json::from_str(&teks).unwrap();
            soket
                .send(tungstenite::Message::Text(
                    serde_json::json!(["OK", v[1]["id"], true, ""]).to_string(),
                ))
                .unwrap();
            teks
        });
        let mut kunci = [0u8; 32];
        kunci[31] = 5;
        let buzz = Buzz::baru(format!("ws://{alamat}"), &heks(&kunci)).unwrap();
        let id = buzz.kirim("ruang-uuid-1", "halo ruang").unwrap();
        assert_eq!(id.len(), 64);
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan.contains("\"kind\":9"), "{permintaan}");
        assert!(permintaan.contains("\"h\",\"ruang-uuid-1\""), "{permintaan}");
    }
}

// ---------- Daemon langganan relay ----------

impl Buzz {
    /// Daemon persisten: berlangganan pesan ruang (kind 9/40002/40008,
    /// tag `h`) ke relay Buzz, serahkan ke penangan, balas ke ruang
    /// yang sama. `ruang` None memakai BUZZ_ROOM_ID/room bawaan.
    /// Pesan dari kunci sendiri dilewati.
    pub fn jalankan_langganan(
        &self,
        ruang: Option<&str>,
        opsi: &crate::daemon::OpsiLangganan,
        berhenti: &std::sync::atomic::AtomicBool,
        penangan: &mut dyn crate::PenanganPesan,
    ) -> Hasil<usize> {
        let ruang = ruang
            .map(str::to_string)
            .or_else(|| self.room_bawaan.clone())
            .ok_or_else(|| {
                "Daemon Buzz butuh UUID ruang (argumen ruang atau BUZZ_ROOM_ID).".to_string()
            })?;
        let sejak = opsi.sejak_unix.unwrap_or_else(crate::agen_waktu_unix);
        let publik_sendiri = self.kunci_publik_heks();
        let mut dedup = crate::daemon::DedupPesan::baru(4096);
        crate::daemon::jalankan_dengan_sambung_ulang("Buzz", opsi, berhenti, |sudah| {
            let filter = serde_json::json!({
                "kinds": [9, 40002, 40008],
                "#h": [ruang],
                "since": sejak
            });
            crate::daemon::satu_koneksi_relay_nostr(
                &self.relay_url,
                &self.rahasia,
                filter,
                opsi,
                berhenti,
                sudah,
                &mut dedup,
                &mut |event| {
                    if event.get("pubkey").and_then(Value::as_str)
                        == Some(publik_sendiri.as_str())
                    {
                        return Ok(None);
                    }
                    urai_event_buzz(event)
                },
                &mut |pesan, balasan| self.kirim(&pesan.chat_id, balasan).map(|_| ()),
                penangan,
            )
        })
    }
}

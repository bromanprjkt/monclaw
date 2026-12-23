//! Kanal Telegram lewat Bot API (https://api.telegram.org).
//! Token dari variabel TELEGRAM_BOT_TOKEN (dari @BotFather).

use crate::{
    agen, env_wajib, id_ke_string, pastikan_teks, pastikan_token, tangani_respons, Kanal,
    PesanMasuk,
};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fmt;

const LAYANAN: &str = "Telegram";
const BATAS_TEKS: usize = 4096;

pub struct Telegram {
    token: String,
    base_url: String,
}

impl fmt::Debug for Telegram {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Telegram")
            .field("token", &"***")
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl Telegram {
    pub fn baru(token: impl Into<String>) -> Hasil<Self> {
        Ok(Self {
            token: pastikan_token(LAYANAN, &token.into())?,
            base_url: "https://api.telegram.org".into(),
        })
    }

    pub fn dari_env() -> Hasil<Self> {
        Self::baru(env_wajib("TELEGRAM_BOT_TOKEN")?)
    }

    /// Ganti base URL (mis. server Bot API lokal). Tanpa garis miring akhir.
    pub fn dengan_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }

    fn url(&self, metode: &str) -> String {
        format!("{}/bot{}/{}", self.base_url, self.token, metode)
    }

    /// Ambil pesan masuk lewat getUpdates (polling, tanpa long-poll).
    /// Kembalikan pesan teks beserta offset berikutnya untuk panggilan
    /// selanjutnya, supaya update yang sama tidak dibaca dua kali.
    /// Catatan: getUpdates tidak jalan bila webhook bot sedang aktif.
    pub fn ambil_pesan_masuk(
        &self,
        offset: Option<i64>,
    ) -> Hasil<(Vec<PesanMasuk>, Option<i64>)> {
        let mut req = agen(&self.url("getUpdates")).get(&self.url("getUpdates")).query("timeout", "0");
        if let Some(o) = offset {
            req = req.query("offset", &o.to_string());
        }
        let v = tangani_respons(LAYANAN, req.call(), Some(&self.token))?;
        Ok((urai_pembaruan_telegram(&v)?, offset_berikutnya_telegram(&v)))
    }
}

impl Kanal for Telegram {
    fn nama(&self) -> &str {
        "telegram"
    }

    /// `tujuan` adalah chat_id (angka, bisa negatif untuk grup)
    /// atau @username kanal publik.
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        let payload = buat_payload_kirim_telegram(tujuan, teks)?;
        let v = tangani_respons(
            LAYANAN,
            agen(&self.url("sendMessage")).post(&self.url("sendMessage")).send_json(payload),
            Some(&self.token),
        )?;
        urai_kirim_telegram(&v)
    }

    fn uji(&self) -> Hasil<String> {
        let v = tangani_respons(
            LAYANAN,
            agen(&self.url("getMe")).get(&self.url("getMe")).call(),
            Some(&self.token),
        )?;
        urai_get_me_telegram(&v)
    }
}

// ---------- Fungsi murni (tanpa jaringan) ----------

pub fn buat_payload_kirim_telegram(chat_id: &str, teks: &str) -> Hasil<Value> {
    pastikan_teks(LAYANAN, teks, BATAS_TEKS)?;
    let tujuan = chat_id.trim();
    let nilai = if let Ok(n) = tujuan.parse::<i64>() {
        json!(n)
    } else if tujuan.len() > 1
        && tujuan.starts_with('@')
        && tujuan[1..].chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        json!(tujuan)
    } else {
        return Err(format!(
            "chat_id Telegram tidak valid: {chat_id:?} (harus angka atau @username)."
        ));
    };
    Ok(json!({ "chat_id": nilai, "text": teks }))
}

/// Periksa amplop {ok, result} Bot API; kembalikan isi `result`.
fn hasil_telegram(v: &Value) -> Hasil<&Value> {
    if v.get("ok").and_then(|x| x.as_bool()) == Some(true) {
        return v
            .get("result")
            .ok_or_else(|| "Respons Telegram ok tapi tanpa result.".to_string());
    }
    let deskripsi = v
        .get("description")
        .and_then(|x| x.as_str())
        .unwrap_or("tanpa keterangan");
    Err(match v.get("error_code").and_then(|x| x.as_i64()) {
        Some(kode) => format!("Telegram menolak permintaan: {deskripsi} (kode {kode})"),
        None => format!("Telegram menolak permintaan: {deskripsi}"),
    })
}

pub fn urai_get_me_telegram(v: &Value) -> Hasil<String> {
    let r = hasil_telegram(v)?;
    let id = r.get("id").and_then(id_ke_string).unwrap_or_default();
    if let Some(u) = r.get("username").and_then(|x| x.as_str()) {
        return Ok(format!("@{u} (id {id})"));
    }
    let nama = r
        .get("first_name")
        .and_then(|x| x.as_str())
        .unwrap_or("bot Telegram");
    Ok(format!("{nama} (id {id})"))
}

pub fn urai_kirim_telegram(v: &Value) -> Hasil<String> {
    let r = hasil_telegram(v)?;
    r.get("message_id")
        .and_then(id_ke_string)
        .ok_or_else(|| {
            "Respons Telegram tanpa message_id; pesan mungkin sudah terkirim, periksa chat tujuan sebelum mengirim ulang."
                .to_string()
        })
}

/// Urai respons getUpdates menjadi pesan teks. Update tanpa teks
/// (foto, stiker, callback, dll.) dan tanpa chat dilewati.
pub fn urai_pembaruan_telegram(v: &Value) -> Hasil<Vec<PesanMasuk>> {
    let daftar = hasil_telegram(v)?
        .as_array()
        .ok_or_else(|| "Respons getUpdates Telegram bukan daftar update.".to_string())?;
    let mut hasil = Vec::new();
    for update in daftar {
        let pesan = match update.get("message").or_else(|| update.get("channel_post")) {
            Some(p) => p,
            None => continue,
        };
        let teks = match pesan.get("text").and_then(|x| x.as_str()) {
            Some(t) if !t.is_empty() => t,
            _ => continue,
        };
        let chat_id = match pesan.get("chat").and_then(|c| c.get("id")).and_then(id_ke_string) {
            Some(id) => id,
            None => continue,
        };
        let pengirim = nama_pengirim_telegram(pesan);
        hasil.push(PesanMasuk {
            kanal: "telegram".into(),
            pengirim,
            chat_id,
            teks: teks.to_string(),
            id: pesan
                .get("message_id")
                .and_then(id_ke_string)
                .unwrap_or_default(),
        });
    }
    Ok(hasil)
}

fn nama_pengirim_telegram(pesan: &Value) -> String {
    if let Some(dari) = pesan.get("from") {
        if let Some(u) = dari.get("username").and_then(|x| x.as_str()) {
            return u.to_string();
        }
        if let Some(n) = dari.get("first_name").and_then(|x| x.as_str()) {
            return n.to_string();
        }
        if let Some(id) = dari.get("id").and_then(id_ke_string) {
            return id;
        }
    }
    // channel_post tidak punya `from`; pakai judul chat bila ada.
    pesan
        .get("chat")
        .and_then(|c| c.get("title"))
        .and_then(|x| x.as_str())
        .unwrap_or("tidak diketahui")
        .to_string()
}

/// Offset untuk getUpdates berikutnya: update_id terbesar + 1.
/// None bila tidak ada update atau responsnya galat.
pub fn offset_berikutnya_telegram(v: &Value) -> Option<i64> {
    let daftar = hasil_telegram(v).ok()?.as_array()?;
    daftar
        .iter()
        .filter_map(|u| u.get("update_id").and_then(|x| x.as_i64()))
        .max()
        .map(|terbesar| terbesar + 1)
}

// ---------- Long-polling untuk daemon balas-otomatis ----------

use crate::PenanganPesan;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Penyimpanan offset getUpdates di berkas teks (satu angka), ditulis
/// atomik lewat berkas sementara + rename supaya daemon yang mati di
/// tengah penulisan tidak meninggalkan offset rusak.
#[derive(Debug, Clone)]
pub struct OffsetBerkas {
    jalur: PathBuf,
}

impl OffsetBerkas {
    pub fn baru(jalur: impl Into<PathBuf>) -> Self {
        Self {
            jalur: jalur.into(),
        }
    }

    pub fn jalur(&self) -> &Path {
        &self.jalur
    }

    /// Offset tersimpan, atau None bila berkas belum ada. Berkas berisi
    /// bukan angka adalah galat jujur (jangan diam-diam mulai dari awal
    /// dan membalas ulang pesan lama).
    pub fn muat(&self) -> Hasil<Option<i64>> {
        match std::fs::read_to_string(&self.jalur) {
            Ok(isi) => {
                let isi = isi.trim();
                if isi.is_empty() {
                    return Ok(None);
                }
                isi.parse::<i64>().map(Some).map_err(|_| {
                    format!(
                        "Berkas offset Telegram {} berisi bukan angka: {isi:?}. Hapus berkas itu untuk mulai dari awal.",
                        self.jalur.display()
                    )
                })
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!(
                "Gagal membaca berkas offset Telegram {}: {e}",
                self.jalur.display()
            )),
        }
    }

    pub fn simpan(&self, offset: i64) -> Hasil<()> {
        if let Some(induk) = self.jalur.parent() {
            if !induk.as_os_str().is_empty() {
                std::fs::create_dir_all(induk).map_err(|e| {
                    format!("Gagal membuat direktori offset Telegram {}: {e}", induk.display())
                })?;
            }
        }
        let sementara = self.jalur.with_extension("tmp");
        std::fs::write(&sementara, format!("{offset}\n")).map_err(|e| {
            format!("Gagal menulis offset Telegram {}: {e}", sementara.display())
        })?;
        std::fs::rename(&sementara, &self.jalur).map_err(|e| {
            format!("Gagal menyimpan offset Telegram {}: {e}", self.jalur.display())
        })
    }
}

/// Pengaturan loop long-polling Telegram.
#[derive(Debug, Clone)]
pub struct OpsiPollingTelegram {
    /// Berapa lama server menahan getUpdates menunggu update (detik).
    /// Telegram menerima 0..=50; di luar itu dijepit.
    pub timeout_detik: u64,
    /// Jeda sebelum mencoba lagi setelah galat jaringan/API.
    pub jeda_galat: Duration,
    /// Batas jumlah putaran getUpdates (None = jalan terus untuk daemon;
    /// diisi pada pengujian dan mode sekali-jalan).
    pub maks_putaran: Option<usize>,
}

impl Default for OpsiPollingTelegram {
    fn default() -> Self {
        Self {
            timeout_detik: 25,
            jeda_galat: Duration::from_secs(5),
            maks_putaran: None,
        }
    }
}

impl Telegram {
    /// Satu putaran long-polling getUpdates: server menahan permintaan
    /// sampai ada update atau `timeout_detik` lewat.
    pub fn ambil_pesan_long_poll(
        &self,
        offset: Option<i64>,
        timeout_detik: u64,
    ) -> Hasil<(Vec<PesanMasuk>, Option<i64>)> {
        let timeout_detik = timeout_detik.min(50);
        let agen = monclaw_core::agen_http(
            &self.base_url, Some(Duration::from_secs(timeout_detik + 15)));
        let mut req = agen
            .get(&self.url("getUpdates"))
            .query("timeout", &timeout_detik.to_string())
            .query("allowed_updates", "[\"message\",\"channel_post\"]");
        if let Some(o) = offset {
            req = req.query("offset", &o.to_string());
        }
        let v = tangani_respons(LAYANAN, req.call(), Some(&self.token))?;
        Ok((urai_pembaruan_telegram(&v)?, offset_berikutnya_telegram(&v)))
    }

    /// Loop daemon: long-poll getUpdates, serahkan tiap pesan teks ke
    /// penangan, kirim balasannya (bila ada) ke chat asal, lalu simpan
    /// offset berikutnya ke berkas. Offset hanya maju setelah satu batch
    /// selesai ditangani, jadi pesan yang belum tertangani akan datang
    /// lagi setelah daemon restart (balasan bisa terkirim dua kali bila
    /// daemon mati tepat setelah mengirim tapi sebelum menyimpan offset —
    /// sifat at-least-once, bukan exactly-once).
    ///
    /// Galat jaringan/API tidak menghentikan loop: tunggu `jeda_galat`
    /// lalu coba lagi, kecuali `maks_putaran` sudah tercapai. Galat dari
    /// penangan menghentikan loop dan dikembalikan (offset batch itu
    /// tidak dimajukan). Berhenti rapi bila `berhenti` menjadi true —
    /// diperiksa di antara putaran, jadi paling lama menunggu satu
    /// long-poll selesai. Mengembalikan jumlah pesan yang ditangani.
    pub fn jalankan_polling(
        &self,
        offset_berkas: &OffsetBerkas,
        opsi: &OpsiPollingTelegram,
        berhenti: &AtomicBool,
        penangan: &mut dyn PenanganPesan,
    ) -> Hasil<usize> {
        let mut offset = offset_berkas.muat()?;
        let mut tertangani = 0usize;
        let mut putaran = 0usize;
        loop {
            if berhenti.load(Ordering::Relaxed) {
                return Ok(tertangani);
            }
            if opsi.maks_putaran.map(|m| putaran >= m).unwrap_or(false) {
                return Ok(tertangani);
            }
            putaran += 1;
            match self.ambil_pesan_long_poll(offset, opsi.timeout_detik) {
                Ok((pesan_daftar, offset_baru)) => {
                    for pesan in &pesan_daftar {
                        if let Some(balasan) = penangan.tangani(pesan)? {
                            self.kirim(&pesan.chat_id, &balasan)?;
                        }
                        tertangani += 1;
                    }
                    if let Some(o) = offset_baru {
                        offset = Some(o);
                        offset_berkas.simpan(o)?;
                    }
                }
                Err(galat) => {
                    if opsi.maks_putaran.map(|m| putaran >= m).unwrap_or(false) {
                        return Err(galat);
                    }
                    // Tidur sepotong-sepotong supaya berhenti cepat terasa.
                    let mut sisa = opsi.jeda_galat;
                    while !sisa.is_zero() && !berhenti.load(Ordering::Relaxed) {
                        let potong = sisa.min(Duration::from_millis(100));
                        std::thread::sleep(potong);
                        sisa -= potong;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_kirim_angka_dan_username() {
        let p = buat_payload_kirim_telegram("-100123", "halo").unwrap();
        assert_eq!(p, json!({ "chat_id": -100123, "text": "halo" }));
        let p = buat_payload_kirim_telegram("@kanalku", "halo").unwrap();
        assert_eq!(p["chat_id"], "@kanalku");
        assert!(buat_payload_kirim_telegram("bukan id", "halo").is_err());
        assert!(buat_payload_kirim_telegram("123", "  ").is_err());
        assert!(buat_payload_kirim_telegram("123", &"a".repeat(4097)).is_err());
    }

    #[test]
    fn urai_get_me_dan_kirim() {
        let v = json!({"ok": true, "result": {"id": 42, "is_bot": true,
            "first_name": "MonClaw", "username": "monclaw_bot"}});
        assert_eq!(urai_get_me_telegram(&v).unwrap(), "@monclaw_bot (id 42)");
        let v = json!({"ok": true, "result": {"message_id": 7, "chat": {"id": 99}, "text": "halo"}});
        assert_eq!(urai_kirim_telegram(&v).unwrap(), "7");
        let galat = json!({"ok": false, "error_code": 401, "description": "Unauthorized"});
        let e = urai_get_me_telegram(&galat).unwrap_err();
        assert!(e.contains("Unauthorized") && e.contains("401"), "{e}");
        assert!(urai_kirim_telegram(&json!({"ok": true, "result": {}})).is_err());
    }

    #[test]
    fn urai_pembaruan_lewati_non_teks() {
        let v = json!({"ok": true, "result": [
            {"update_id": 10, "message": {"message_id": 1, "text": "halo mon",
                "from": {"id": 99, "first_name": "Emman", "username": "emman"},
                "chat": {"id": 99, "type": "private"}}},
            {"update_id": 11, "message": {"message_id": 2,
                "photo": [{"file_id": "x"}],
                "from": {"id": 99}, "chat": {"id": 99, "type": "private"}}},
            {"update_id": 12, "channel_post": {"message_id": 3, "text": "pengumuman",
                "chat": {"id": -1001, "type": "channel", "title": "Kanal Saya"}}},
            {"update_id": 13, "callback_query": {"id": "abc"}}
        ]});
        let pesan = urai_pembaruan_telegram(&v).unwrap();
        assert_eq!(pesan.len(), 2);
        assert_eq!(
            pesan[0],
            PesanMasuk {
                kanal: "telegram".into(),
                pengirim: "emman".into(),
                chat_id: "99".into(),
                teks: "halo mon".into(),
                id: "1".into(),
            }
        );
        assert_eq!(pesan[1].pengirim, "Kanal Saya");
        assert_eq!(pesan[1].chat_id, "-1001");
        assert_eq!(offset_berikutnya_telegram(&v), Some(14));
        assert_eq!(offset_berikutnya_telegram(&json!({"ok": true, "result": []})), None);
        assert!(urai_pembaruan_telegram(&json!({"ok": false, "description": "Conflict"})).is_err());
    }

    #[test]
    fn token_kosong_ditolak_dan_debug_tersamar() {
        assert!(Telegram::baru("  ").is_err());
        let t = Telegram::baru("rahasia123").unwrap();
        assert!(!format!("{t:?}").contains("rahasia123"));
        assert_eq!(t.nama(), "telegram");
    }
    #[test]
    fn offset_berkas_simpan_muat_dan_rusak() {
        let dir = std::env::temp_dir().join(format!("monclaw-tg-offset-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let berkas = OffsetBerkas::baru(dir.join("sub/offset.txt"));
        assert_eq!(berkas.muat().unwrap(), None);
        berkas.simpan(12345).unwrap();
        assert_eq!(berkas.muat().unwrap(), Some(12345));
        berkas.simpan(12346).unwrap();
        assert_eq!(berkas.muat().unwrap(), Some(12346));
        std::fs::write(berkas.jalur(), "bukan angka").unwrap();
        let e = berkas.muat().unwrap_err();
        assert!(e.contains("bukan angka"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn polling_loop_mock_balas_dan_simpan_offset() {
        use std::sync::atomic::AtomicBool;
        // Putaran 1: getUpdates berisi satu pesan; lalu sendMessage balasan.
        // Putaran 2: getUpdates kosong. Total 3 permintaan HTTP.
        let (base, pegangan) = crate::server_mock(3, |permintaan| {
            if permintaan.contains("/getUpdates") && permintaan.contains("offset=14") {
                (200, r#"{"ok":true,"result":[]}"#.to_string())
            } else if permintaan.contains("/getUpdates") {
                (
                    200,
                    r#"{"ok":true,"result":[{"update_id":13,"message":{"message_id":5,"text":"halo mon","from":{"id":99,"username":"emman"},"chat":{"id":99,"type":"private"}}}]}"#
                        .to_string(),
                )
            } else if permintaan.contains("/sendMessage") {
                (200, r#"{"ok":true,"result":{"message_id":6}}"#.to_string())
            } else {
                (404, r#"{"ok":false,"description":"tidak dikenal"}"#.to_string())
            }
        });
        let dir = std::env::temp_dir().join(format!("monclaw-tg-poll-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let berkas = OffsetBerkas::baru(dir.join("offset.txt"));
        let tg = Telegram::baru("token-uji").unwrap().dengan_base_url(base);
        let opsi = OpsiPollingTelegram {
            timeout_detik: 1,
            jeda_galat: Duration::from_millis(10),
            maks_putaran: Some(2),
        };
        let berhenti = AtomicBool::new(false);
        let mut diterima: Vec<String> = Vec::new();
        let jumlah = {
            let mut penangan = |p: &PesanMasuk| {
                diterima.push(p.teks.clone());
                Ok(Some(format!("halo juga, {}", p.pengirim)))
            };
            tg.jalankan_polling(&berkas, &opsi, &berhenti, &mut penangan)
                .unwrap()
        };
        assert_eq!(jumlah, 1);
        assert_eq!(diterima, ["halo mon"]);
        assert_eq!(berkas.muat().unwrap(), Some(14));
        let permintaan = pegangan.join().unwrap();
        assert_eq!(permintaan.len(), 3);
        assert!(permintaan[0].contains("timeout=1"), "{}", permintaan[0]);
        assert!(permintaan[1].contains("/sendMessage"), "{}", permintaan[1]);
        assert!(permintaan[1].contains("halo juga, emman"), "{}", permintaan[1]);
        // Putaran kedua memakai offset tersimpan.
        assert!(permintaan[2].contains("offset=14"), "{}", permintaan[2]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn polling_galat_penangan_menghentikan_tanpa_majukan_offset() {
        use std::sync::atomic::AtomicBool;
        let (base, pegangan) = crate::server_mock(1, |_| {
            (
                200,
                r#"{"ok":true,"result":[{"update_id":1,"message":{"message_id":1,"text":"x","chat":{"id":1}}}]}"#
                    .to_string(),
            )
        });
        let dir = std::env::temp_dir().join(format!("monclaw-tg-galat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let berkas = OffsetBerkas::baru(dir.join("offset.txt"));
        let tg = Telegram::baru("token-uji").unwrap().dengan_base_url(base);
        let opsi = OpsiPollingTelegram {
            timeout_detik: 0,
            jeda_galat: Duration::from_millis(1),
            maks_putaran: Some(3),
        };
        let berhenti = AtomicBool::new(false);
        let mut penangan = |_: &PesanMasuk| Err("penangan gagal".to_string());
        let e = tg
            .jalankan_polling(&berkas, &opsi, &berhenti, &mut penangan)
            .unwrap_err();
        assert!(e.contains("penangan gagal"), "{e}");
        assert_eq!(berkas.muat().unwrap(), None);
        let _ = pegangan.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

}

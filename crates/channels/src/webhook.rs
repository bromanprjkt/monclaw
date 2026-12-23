//! Kanal webhook generik: kirim POST JSON ke URL pilihan sendiri
//! (WEBHOOK_URL) dan terima POST JSON dari sistem lain lewat server
//! webhook mini crate ini. Rahasia bersama opsional dari WEBHOOK_SECRET:
//! kiriman ditandatangani header X-MonClaw-Signature: sha256=<hmac>,
//! dan kiriman masuk dengan header yang sama diverifikasi bila rahasia
//! diatur.
//!
//! Bentuk JSON masuk yang diterima (semua opsional kecuali teks):
//! {"pengirim"|"from": "...", "chat_id"|"channel"|"tujuan": "...",
//!  "teks"|"text"|"message": "...", "id": "..."}
//! Balasan penangan dikembalikan sebagai {"balasan": "..."} pada respons
//! 200, jadi pengirim bisa langsung memakainya tanpa kanal terpisah.

use crate::server_http::{
    jalankan_server_http, jalankan_server_http_pada, PermintaanHttp, ResponsHttp,
};
use crate::{
    agen, banding_konstan, env_wajib, hmac_sha256_hex, id_ke_string, pastikan_teks, Kanal,
    PenanganPesan, PesanMasuk,
};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fmt;
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;

const LAYANAN: &str = "Webhook";
const BATAS_TEKS: usize = 10000;

#[derive(Clone)]
pub struct Webhook {
    url_kirim: Option<String>,
    rahasia: Option<String>,
    jalur: String,
}

impl fmt::Debug for Webhook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Webhook")
            .field("url_kirim", &self.url_kirim)
            .field("rahasia", &self.rahasia.as_ref().map(|_| "***"))
            .field("jalur", &self.jalur)
            .finish()
    }
}

impl Webhook {
    pub fn baru(url_kirim: Option<String>, rahasia: Option<String>) -> Hasil<Self> {
        if let Some(url) = &url_kirim {
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err(format!(
                    "WEBHOOK_URL tidak valid: {url:?} (harus diawali http:// atau https://)."
                ));
            }
        }
        Ok(Self {
            url_kirim,
            rahasia: rahasia.filter(|r| !r.is_empty()),
            jalur: "/webhook".into(),
        })
    }

    pub fn dari_env() -> Hasil<Self> {
        Self::baru(
            Some(env_wajib("WEBHOOK_URL")?),
            std::env::var("WEBHOOK_SECRET")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty()),
        )
    }

    /// Hanya menerima (tanpa URL kirim), rahasia dari WEBHOOK_SECRET
    /// bila ada. Untuk daemon yang membalas lewat badan respons.
    pub fn penerima_dari_env() -> Hasil<Self> {
        Self::baru(
            std::env::var("WEBHOOK_URL")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty()),
            std::env::var("WEBHOOK_SECRET")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty()),
        )
    }

    pub fn dengan_jalur(mut self, jalur: impl Into<String>) -> Self {
        self.jalur = jalur.into();
        self
    }
}

impl Kanal for Webhook {
    fn nama(&self) -> &str {
        "webhook"
    }

    /// POST {"kanal":"webhook","tujuan":...,"teks":...} ke WEBHOOK_URL.
    /// Id hasil dari field "id" respons JSON bila ada, selain itu
    /// "webhook:<tujuan>".
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        pastikan_teks(LAYANAN, teks, BATAS_TEKS)?;
        let url = self.url_kirim.as_deref().ok_or_else(|| {
            "WEBHOOK_URL belum diatur; kanal webhook ini hanya bisa menerima.".to_string()
        })?;
        let payload = buat_payload_kirim_webhook(tujuan, teks);
        let badan = payload.to_string();
        let mut req = agen(url)
            .post(url)
            .set("Content-Type", "application/json");
        if let Some(rahasia) = &self.rahasia {
            req = req.set(
                "X-MonClaw-Signature",
                &format!("sha256={}", hmac_sha256_hex(rahasia.as_bytes(), badan.as_bytes())),
            );
        }
        // Respons penerima generik belum tentu JSON; tangani sendiri
        // supaya 200 teks polos tetap dianggap terkirim.
        match req.send_string(&badan) {
            Ok(resp) => {
                let isi = resp.into_string().unwrap_or_default();
                Ok(serde_json::from_str::<Value>(&isi)
                    .ok()
                    .and_then(|v| v.get("id").and_then(id_ke_string))
                    .unwrap_or_else(|| format!("webhook:{tujuan}")))
            }
            Err(ureq::Error::Status(kode, resp)) => Err(crate::galat_status(
                LAYANAN,
                kode,
                &resp.into_string().unwrap_or_default(),
                self.rahasia.as_deref(),
            )),
            Err(lain) => Err(format!("Webhook gagal dihubungi: {lain}")),
        }
    }

    /// Uji konfigurasi saja, tanpa jaringan: meng-GET URL penerima bisa
    /// memicu aksi di sistem lain, jadi tidak dilakukan diam-diam.
    fn uji(&self) -> Hasil<String> {
        match &self.url_kirim {
            Some(url) => Ok(format!(
                "webhook siap kirim ke {url}{}",
                if self.rahasia.is_some() {
                    " (bertanda tangan)"
                } else {
                    " (tanpa tanda tangan; atur WEBHOOK_SECRET)"
                }
            )),
            None => Ok("webhook hanya menerima (WEBHOOK_URL belum diatur)".into()),
        }
    }
}

// ---------- Fungsi murni (tanpa jaringan) ----------

pub fn buat_payload_kirim_webhook(tujuan: &str, teks: &str) -> Value {
    json!({ "kanal": "webhook", "tujuan": tujuan, "teks": teks })
}

/// Urai payload webhook masuk generik (lihat bentuk di dokumentasi modul).
pub fn urai_payload_webhook(v: &Value) -> Hasil<PesanMasuk> {
    let ambil = |kunci: &[&str]| {
        kunci
            .iter()
            .find_map(|k| v.get(k).and_then(|x| x.as_str()))
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
    };
    let teks = ambil(&["teks", "text", "message"]).ok_or_else(|| {
        "Payload webhook tanpa teks (field teks/text/message).".to_string()
    })?;
    Ok(PesanMasuk {
        kanal: "webhook".into(),
        pengirim: ambil(&["pengirim", "from", "sender"])
            .unwrap_or_else(|| "tidak diketahui".into()),
        chat_id: ambil(&["chat_id", "channel", "tujuan"]).unwrap_or_default(),
        teks,
        id: v.get("id").and_then(id_ke_string).unwrap_or_default(),

        lampiran: Vec::new(),
    })
}

/// Verifikasi X-MonClaw-Signature: sha256=<hmac rahasia atas badan>.
pub fn verifikasi_tanda_tangan_webhook(
    rahasia: &str,
    badan: &[u8],
    header_tanda_tangan: Option<&str>,
) -> Hasil<()> {
    if rahasia.is_empty() {
        return Err("Rahasia webhook kosong; tanda tangan tidak bisa diverifikasi.".into());
    }
    let header = header_tanda_tangan
        .ok_or_else(|| "Webhook masuk tanpa header X-MonClaw-Signature.".to_string())?;
    let heks = header.strip_prefix("sha256=").ok_or_else(|| {
        "Header X-MonClaw-Signature harus berawalan \"sha256=\".".to_string()
    })?;
    let diharapkan = hmac_sha256_hex(rahasia.as_bytes(), badan);
    if banding_konstan(
        heks.trim().to_ascii_lowercase().as_bytes(),
        diharapkan.as_bytes(),
    ) {
        Ok(())
    } else {
        Err("Tanda tangan webhook tidak cocok; permintaan ditolak.".into())
    }
}

/// Tangani satu permintaan webhook masuk. Balasan penangan menjadi
/// {"balasan": "..."}; tanpa balasan {"ok": true}.
pub fn tangani_permintaan_webhook(
    webhook: &Webhook,
    permintaan: &PermintaanHttp,
    penangan: &mut dyn PenanganPesan,
) -> ResponsHttp {
    if permintaan.jalur != webhook.jalur {
        return ResponsHttp::teks(404, "jalur tidak dikenal");
    }
    if permintaan.metode != "POST" {
        return ResponsHttp::teks(405, "webhook generik hanya menerima POST");
    }
    if let Some(rahasia) = &webhook.rahasia {
        if let Err(pesan) = verifikasi_tanda_tangan_webhook(
            rahasia,
            &permintaan.badan,
            permintaan.header("x-monclaw-signature"),
        ) {
            return ResponsHttp::teks(403, pesan);
        }
    }
    let v: Value = match serde_json::from_slice(&permintaan.badan) {
        Ok(v) => v,
        Err(e) => return ResponsHttp::teks(400, format!("Badan webhook bukan JSON: {e}")),
    };
    let pesan = match urai_payload_webhook(&v) {
        Ok(p) => p,
        Err(pesan) => return ResponsHttp::teks(400, pesan),
    };
    match penangan.tangani(&pesan) {
        Ok(Some(balasan)) => ResponsHttp::json(200, json!({ "balasan": balasan }).to_string()),
        Ok(None) => ResponsHttp::json(200, json!({ "ok": true }).to_string()),
        Err(e) => ResponsHttp::teks(500, e),
    }
}

/// Jalankan server webhook generik pada `alamat` (HTTP polos; taruh di
/// belakang proxy TLS untuk pemakaian dari internet).
pub fn jalankan_server_webhook(
    alamat: &str,
    webhook: Webhook,
    berhenti: &AtomicBool,
    maks_permintaan: Option<usize>,
    penangan: &mut dyn PenanganPesan,
) -> Hasil<usize> {
    let penangan = penangan;
    jalankan_server_http(alamat, berhenti, maks_permintaan, move |permintaan| {
        tangani_permintaan_webhook(&webhook, permintaan, &mut *penangan)
    })
}

pub fn jalankan_server_webhook_pada(
    pendengar: TcpListener,
    webhook: Webhook,
    berhenti: &AtomicBool,
    maks_permintaan: Option<usize>,
    penangan: &mut dyn PenanganPesan,
) -> Hasil<usize> {
    let penangan = penangan;
    jalankan_server_http_pada(pendengar, berhenti, maks_permintaan, move |permintaan| {
        tangani_permintaan_webhook(&webhook, permintaan, &mut *penangan)
    })
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urai_payload_varian_field() {
        let p = urai_payload_webhook(&json!({
            "pengirim": "emman", "chat_id": "ruang-1", "teks": "halo", "id": 7
        }))
        .unwrap();
        assert_eq!(p.kanal, "webhook");
        assert_eq!(p.pengirim, "emman");
        assert_eq!(p.chat_id, "ruang-1");
        assert_eq!(p.id, "7");
        let p = urai_payload_webhook(&json!({"from": "sistem", "message": "ping"})).unwrap();
        assert_eq!(p.teks, "ping");
        assert_eq!(p.chat_id, "");
        assert!(urai_payload_webhook(&json!({"pengirim": "x"})).is_err());
        assert_eq!(
            buat_payload_kirim_webhook("ruang-1", "halo"),
            json!({"kanal": "webhook", "tujuan": "ruang-1", "teks": "halo"})
        );
    }

    #[test]
    fn kirim_bertanda_tangan_lewat_mock() {
        let (base, pegangan) = crate::server_mock(1, |_| {
            (200, r#"{"id":"wh-1"}"#.to_string())
        });
        let webhook = Webhook::baru(Some(format!("{base}/terima")), Some("rahasia-uji".into()))
            .unwrap();
        assert_eq!(webhook.kirim("ruang-1", "halo").unwrap(), "wh-1");
        assert!(webhook.uji().unwrap().contains("bertanda tangan"));
        let permintaan = pegangan.join().unwrap();
        let badan = permintaan[0].split("\r\n\r\n").nth(1).unwrap_or_default();
        let nilai: Value = serde_json::from_str(badan).unwrap();
        assert_eq!(nilai["tujuan"], "ruang-1");
        assert_eq!(nilai["teks"], "halo");
        let tanda = hmac_sha256_hex(b"rahasia-uji", badan.as_bytes());
        assert!(
            permintaan[0].to_lowercase().contains(&format!("x-monclaw-signature: sha256={tanda}")),
            "{}",
            permintaan[0]
        );
        assert!(!format!("{webhook:?}").contains("rahasia-uji"));
        // Tanpa URL kirim: galat jujur, uji tetap menjelaskan.
        let penerima = Webhook::baru(None, None).unwrap();
        assert!(penerima.kirim("x", "halo").is_err());
        assert!(penerima.uji().unwrap().contains("hanya menerima"));
        assert!(Webhook::baru(Some("ftp://x".into()), None).is_err());
    }

    #[test]
    fn server_webhook_balas_dan_tolak_tanda_salah() {
        use crate::server_http::kirim_http_polos;
        let pendengar = TcpListener::bind("127.0.0.1:0").unwrap();
        let alamat = pendengar.local_addr().unwrap().to_string();
        let webhook = Webhook::baru(None, Some("rahasia-uji".into())).unwrap();
        let berhenti = AtomicBool::new(false);
        let utas = std::thread::spawn(move || {
            let mut penangan = |p: &PesanMasuk| Ok(Some(format!("balas: {}", p.teks)));
            jalankan_server_webhook_pada(pendengar, webhook, &berhenti, Some(2), &mut penangan)
        });
        let badan = r#"{"pengirim":"emman","chat_id":"r1","teks":"halo mon"}"#;
        let tanda = hmac_sha256_hex(b"rahasia-uji", badan.as_bytes());
        let r = kirim_http_polos(
            &alamat,
            &format!(
                "POST /webhook HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nX-MonClaw-Signature: sha256={tanda}\r\nContent-Length: {}\r\n\r\n{badan}",
                badan.len()
            ),
        )
        .unwrap();
        assert!(r.contains("200 OK") && r.contains(r#"{"balasan":"balas: halo mon"}"#), "{r}");
        let r = kirim_http_polos(
            &alamat,
            &format!(
                "POST /webhook HTTP/1.1\r\nHost: x\r\nX-MonClaw-Signature: sha256=0000\r\nContent-Length: {}\r\n\r\n{badan}",
                badan.len()
            ),
        )
        .unwrap();
        assert!(r.contains("403"), "{r}");
        assert_eq!(utas.join().unwrap().unwrap(), 2);
    }
}

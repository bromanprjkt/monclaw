//! Kanal Signal lewat signal-cli REST API
//! (https://github.com/bbernhard/signal-cli-rest-api), yang berjalan
//! sebagai layanan lokal terpisah — Signal tidak punya Bot API resmi.
//! Nomor pengirim dari SIGNAL_NUMBER (format internasional, mis.
//! +6281234567890), alamat layanan dari SIGNAL_API_URL
//! (bawaan http://localhost:8080).
//!
//! Catatan jujur: nomor harus sudah terdaftar/tertaut di signal-cli;
//! menerima pesan di sini memakai GET /v1/receive (polling). Mode
//! WebSocket /v1/receive dan lampiran belum didukung.

use crate::{
    agen, env_wajib, id_ke_string, pastikan_teks, persen_encode, tangani_respons, Kanal,
    PesanMasuk,
};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fmt;

const LAYANAN: &str = "Signal";
const BATAS_TEKS: usize = 10000;

pub struct Signal {
    nomor: String,
    base_url: String,
}

impl fmt::Debug for Signal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Signal")
            .field("nomor", &self.nomor)
            .field("base_url", &self.base_url)
            .finish()
    }
}

/// Normalisasi nomor Signal ke +<digit> format internasional.
pub fn normalisasi_nomor_signal(nomor: &str) -> Hasil<String> {
    let bersih: String = nomor
        .trim()
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '(' | ')' | '.'))
        .collect();
    let digit = bersih.strip_prefix('+').unwrap_or(&bersih);
    if digit.is_empty() || !digit.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!(
            "Nomor Signal tidak valid: {nomor:?} (format internasional, mis. +6281234567890)."
        ));
    }
    if digit.starts_with('0') {
        return Err(format!(
            "Nomor Signal {nomor:?} berawalan 0; pakai kode negara, mis. +62 untuk Indonesia."
        ));
    }
    if !(7..=15).contains(&digit.len()) {
        return Err(format!(
            "Nomor Signal {nomor:?} panjangnya {} digit; nomor internasional 7-15 digit.",
            digit.len()
        ));
    }
    Ok(format!("+{digit}"))
}

impl Signal {
    pub fn baru(nomor: impl Into<String>, base_url: impl Into<String>) -> Hasil<Self> {
        let base_url = base_url.into();
        let base_url = base_url.trim().trim_end_matches('/').to_string();
        if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
            return Err(format!(
                "SIGNAL_API_URL tidak valid: {base_url:?} (harus diawali http:// atau https://)."
            ));
        }
        Ok(Self {
            nomor: normalisasi_nomor_signal(&nomor.into())?,
            base_url,
        })
    }

    pub fn dari_env() -> Hasil<Self> {
        let base = std::env::var("SIGNAL_API_URL")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "http://localhost:8080".into());
        Self::baru(env_wajib("SIGNAL_NUMBER")?, base)
    }

    pub fn nomor(&self) -> &str {
        &self.nomor
    }

    /// Ambil pesan masuk yang menunggu (GET /v1/receive/{nomor}).
    /// Bergantung mode signal-cli, panggilan ini bisa langsung kembali
    /// dengan daftar kosong; panggil berkala dari daemon.
    pub fn ambil_pesan_masuk(&self) -> Hasil<Vec<PesanMasuk>> {
        let url = format!(
            "{}/v1/receive/{}",
            self.base_url,
            persen_encode(&self.nomor)
        );
        let v = tangani_respons(LAYANAN, agen(&url).get(&url).call(), None)?;
        urai_terima_signal(&v)
    }
}

impl Kanal for Signal {
    fn nama(&self) -> &str {
        "signal"
    }

    /// `tujuan` adalah nomor penerima format internasional, atau id grup
    /// Signal (base64, diawali "group." pada signal-cli REST versi baru —
    /// diteruskan apa adanya).
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        let payload = buat_payload_kirim_signal(&self.nomor, tujuan, teks)?;
        let url = format!("{}/v2/send", self.base_url);
        let v = tangani_respons(LAYANAN, agen(&url).post(&url).send_json(payload), None)?;
        urai_kirim_signal(&v)
    }

    fn uji(&self) -> Hasil<String> {
        let url = format!("{}/v1/about", self.base_url);
        let v = tangani_respons(LAYANAN, agen(&url).get(&url).call(), None)?;
        urai_tentang_signal(&v, &self.nomor)
    }
}

// ---------- Fungsi murni (tanpa jaringan) ----------

pub fn buat_payload_kirim_signal(pengirim: &str, tujuan: &str, teks: &str) -> Hasil<Value> {
    pastikan_teks(LAYANAN, teks, BATAS_TEKS)?;
    let pengirim = normalisasi_nomor_signal(pengirim)?;
    let tujuan = tujuan.trim();
    let penerima = if tujuan.starts_with("group.") {
        if tujuan.len() <= "group.".len() {
            return Err("Id grup Signal kosong setelah awalan \"group.\".".into());
        }
        tujuan.to_string()
    } else {
        normalisasi_nomor_signal(tujuan)?
    };
    Ok(json!({
        "message": teks,
        "number": pengirim,
        "recipients": [penerima]
    }))
}

pub fn urai_kirim_signal(v: &Value) -> Hasil<String> {
    if let Some(galat) = v.get("error").and_then(|x| x.as_str()) {
        return Err(format!("Signal menolak permintaan: {galat}"));
    }
    // signal-cli REST mengembalikan {"timestamp": "1700000000000"}.
    v.get("timestamp")
        .and_then(id_ke_string)
        .ok_or_else(|| {
            "Respons Signal tanpa timestamp; pesan mungkin sudah terkirim, periksa penerima sebelum mengirim ulang."
                .to_string()
        })
}

pub fn urai_tentang_signal(v: &Value, nomor: &str) -> Hasil<String> {
    if let Some(galat) = v.get("error").and_then(|x| x.as_str()) {
        return Err(format!("Signal menolak permintaan: {galat}"));
    }
    let versi = v
        .get("versions")
        .and_then(|x| x.as_array())
        .and_then(|a| a.first())
        .and_then(|x| x.as_str());
    match versi {
        Some(versi) => Ok(format!(
            "signal-cli REST API {versi}, nomor pengirim {nomor}"
        )),
        None => Ok(format!("signal-cli REST API, nomor pengirim {nomor}")),
    }
}

/// Urai respons GET /v1/receive: daftar envelope. Hanya dataMessage
/// berteks dari orang lain yang diambil; syncMessage (pesan sendiri dari
/// perangkat lain), typing, dan receipt dilewati. Untuk pesan grup,
/// chat_id adalah "group.<id>" supaya bisa dibalas ke grup yang sama.
pub fn urai_terima_signal(v: &Value) -> Hasil<Vec<PesanMasuk>> {
    if let Some(galat) = v.get("error").and_then(|x| x.as_str()) {
        return Err(format!("Signal menolak permintaan: {galat}"));
    }
    let daftar = v
        .as_array()
        .ok_or_else(|| "Respons terima Signal bukan daftar envelope.".to_string())?;
    let mut hasil = Vec::new();
    for item in daftar {
        let envelope = match item.get("envelope") {
            Some(e) => e,
            None => continue,
        };
        let data = match envelope.get("dataMessage") {
            Some(d) => d,
            None => continue,
        };
        let teks = match data.get("message").and_then(|x| x.as_str()) {
            Some(t) if !t.is_empty() => t,
            _ => continue,
        };
        let sumber = envelope
            .get("sourceNumber")
            .and_then(|x| x.as_str())
            .or_else(|| envelope.get("source").and_then(|x| x.as_str()))
            .unwrap_or_default();
        if sumber.is_empty() {
            continue;
        }
        let chat_id = match data
            .get("groupInfo")
            .and_then(|g| g.get("groupId"))
            .and_then(|x| x.as_str())
        {
            Some(grup) if !grup.is_empty() => format!("group.{grup}"),
            _ => sumber.to_string(),
        };
        let pengirim = envelope
            .get("sourceName")
            .and_then(|x| x.as_str())
            .filter(|n| !n.is_empty())
            .unwrap_or(sumber)
            .to_string();
        hasil.push(PesanMasuk {
            kanal: "signal".into(),
            pengirim,
            chat_id,
            teks: teks.to_string(),
            id: envelope
                .get("timestamp")
                .and_then(id_ke_string)
                .unwrap_or_default(),

            lampiran: Vec::new(),
        });
    }
    Ok(hasil)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalisasi_dan_payload() {
        assert_eq!(
            normalisasi_nomor_signal("62 812-3456-7890").unwrap(),
            "+6281234567890"
        );
        assert_eq!(
            normalisasi_nomor_signal("+6281234567890").unwrap(),
            "+6281234567890"
        );
        assert!(normalisasi_nomor_signal("081234567890").is_err());
        assert!(normalisasi_nomor_signal("halo").is_err());

        let p = buat_payload_kirim_signal("+6281200000000", "+62 812-3456-7890", "halo").unwrap();
        assert_eq!(
            p,
            json!({
                "message": "halo",
                "number": "+6281200000000",
                "recipients": ["+6281234567890"]
            })
        );
        let p = buat_payload_kirim_signal("+6281200000000", "group.ABC123=", "halo grup").unwrap();
        assert_eq!(p["recipients"][0], "group.ABC123=");
        assert!(buat_payload_kirim_signal("+6281200000000", "group.", "halo").is_err());
        assert!(buat_payload_kirim_signal("+6281200000000", "+6281234567890", " ").is_err());
    }

    #[test]
    fn urai_kirim_tentang_dan_terima() {
        assert_eq!(
            urai_kirim_signal(&json!({"timestamp": "1700000000000"})).unwrap(),
            "1700000000000"
        );
        assert!(urai_kirim_signal(&json!({"error": "nomor tidak terdaftar"})).is_err());
        let v = json!({"versions": ["v2"], "mode": "normal"});
        assert_eq!(
            urai_tentang_signal(&v, "+6281200000000").unwrap(),
            "signal-cli REST API v2, nomor pengirim +6281200000000"
        );

        let v = json!([
            {"envelope": {"source": "+6281234567890", "sourceNumber": "+6281234567890",
                          "sourceName": "Emman", "timestamp": 1700000000000i64,
                          "dataMessage": {"timestamp": 1700000000000i64, "message": "halo mon"}}},
            {"envelope": {"sourceNumber": "+6281234567890", "timestamp": 1700000001000i64,
                          "syncMessage": {"sentMessage": {"message": "pesanku sendiri"}}}},
            {"envelope": {"sourceNumber": "+6289999999999", "timestamp": 1700000002000i64,
                          "dataMessage": {"message": "halo grup",
                                          "groupInfo": {"groupId": "ABC123=", "type": "DELIVER"}}}},
            {"envelope": {"sourceNumber": "+6281234567890",
                          "typingMessage": {"action": "STARTED"}}}
        ]);
        let pesan = urai_terima_signal(&v).unwrap();
        assert_eq!(pesan.len(), 2);
        assert_eq!(pesan[0].kanal, "signal");
        assert_eq!(pesan[0].pengirim, "Emman");
        assert_eq!(pesan[0].chat_id, "+6281234567890");
        assert_eq!(pesan[0].id, "1700000000000");
        assert_eq!(pesan[1].chat_id, "group.ABC123=");
        assert!(urai_terima_signal(&json!({"error": "gagal"})).is_err());
        assert!(urai_terima_signal(&json!({"bukan": "array"})).is_err());
    }

    #[test]
    fn kirim_uji_terima_lewat_mock() {
        let (base, pegangan) = crate::server_mock(3, |permintaan| {
            if permintaan.contains("/v2/send") {
                (200, r#"{"timestamp":"1700000000000"}"#.to_string())
            } else if permintaan.contains("/v1/about") {
                (200, r#"{"versions":["v2"],"mode":"normal"}"#.to_string())
            } else if permintaan.contains("/v1/receive/") {
                (
                    200,
                    r#"[{"envelope":{"sourceNumber":"+6281234567890","timestamp":1,"dataMessage":{"message":"halo"}}}]"#
                        .to_string(),
                )
            } else {
                (404, r#"{"error":"tidak dikenal"}"#.to_string())
            }
        });
        let signal = Signal::baru("+6281200000000", base).unwrap();
        assert_eq!(signal.kirim("+6281234567890", "halo").unwrap(), "1700000000000");
        assert!(signal.uji().unwrap().contains("v2"));
        let masuk = signal.ambil_pesan_masuk().unwrap();
        assert_eq!(masuk.len(), 1);
        assert_eq!(masuk[0].teks, "halo");
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[0].contains(r#""recipients":["+6281234567890"]"#), "{}", permintaan[0]);
        // Nomor pengirim ter-encode persen di jalur receive.
        assert!(permintaan[2].contains("/v1/receive/%2B6281200000000"), "{}", permintaan[2]);
        assert!(Signal::baru("+6281200000000", "localhost:8080").is_err());
        assert!(Signal::baru("0812", "http://localhost:8080").is_err());
    }
}

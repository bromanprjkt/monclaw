//! Kanal QA (qa-channel): bus HTTP lokal untuk pengujian ujung-ke-ujung,
//! pola ekstensi TS `bus-client.ts` — POST /v1/outbound/message,
//! POST /v1/poll, GET /v1/state. Bukan kanal produksi: base URL wajib
//! loopback (127.0.0.1/localhost/::1) supaya bus QA tidak terekspos.
//!
//! Env: QA_CHANNEL_BASE_URL (mis. http://127.0.0.1:18790),
//! QA_CHANNEL_ACCOUNT_ID opsional (bawaan "default").

use crate::{agen, env_opsional, env_wajib, id_ke_string, pastikan_teks, tangani_respons, Kanal, PesanMasuk};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fmt;

const LAYANAN: &str = "QA channel";

pub struct QaChannel {
    base_url: String,
    account_id: String,
}

impl fmt::Debug for QaChannel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QaChannel")
            .field("base_url", &self.base_url)
            .field("account_id", &self.account_id)
            .finish()
    }
}

pub fn url_loopback_valid(url: &str) -> bool {
    let url = url.trim().trim_end_matches('/');
    let Some(sisa) = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://")) else {
        return false;
    };
    let host = sisa
        .split(['/', ':', '?', '#'])
        .next()
        .unwrap_or_default()
        .trim_matches(['[', ']']);
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

impl QaChannel {
    pub fn baru(base_url: impl Into<String>) -> Hasil<Self> {
        let base_url = base_url.into().trim().trim_end_matches('/').to_string();
        if !url_loopback_valid(&base_url) {
            return Err(format!(
                "QA_CHANNEL_BASE_URL harus loopback lokal (127.0.0.1/localhost), bukan {base_url:?}; kanal QA tidak untuk produksi."
            ));
        }
        Ok(Self { base_url, account_id: "default".into() })
    }
    pub fn dari_env() -> Hasil<Self> {
        let mut qa = Self::baru(env_wajib("QA_CHANNEL_BASE_URL")?)?;
        if let Some(account) = env_opsional("QA_CHANNEL_ACCOUNT_ID") {
            qa.account_id = account;
        }
        Ok(qa)
    }
    pub fn dengan_account_id(mut self, account_id: impl Into<String>) -> Self {
        self.account_id = account_id.into();
        self
    }

    fn post(&self, jalur: &str, payload: Value) -> Hasil<Value> {
        let hasil = agen(&self.base_url)
            .post(&format!("{}{jalur}", self.base_url))
            .set("Content-Type", "application/json")
            .send_json(payload);
        tangani_respons(LAYANAN, hasil, None)
    }

    /// Polling peristiwa bus sesudah kursor; kembalikan (pesan, kursor baru).
    pub fn poll(&self, kursor: u64) -> Hasil<(Vec<PesanMasuk>, u64)> {
        let v = self.post(
            "/v1/poll",
            json!({
                "accountId": self.account_id,
                "cursor": kursor,
                "timeoutMs": 0,
            }),
        )?;
        Ok(urai_poll_qa(&v))
    }
}

impl Kanal for QaChannel {
    fn nama(&self) -> &str {
        "qa-channel"
    }
    /// `tujuan` adalah conversation id bus QA (awalan channel:/dm:
    /// diterima dan dipertahankan sebagai target bus).
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        pastikan_teks(LAYANAN, teks, 65536)?;
        let tujuan = tujuan.trim();
        if tujuan.is_empty() {
            return Err("Tujuan QA channel kosong (pakai conversation id bus).".into());
        }
        let v = self.post(
            "/v1/outbound/message",
            json!({
                "accountId": self.account_id,
                "to": tujuan,
                "text": teks,
                "senderId": "monclaw-bot",
                "senderName": "MonClaw",
            }),
        )?;
        v.get("message")
            .and_then(|m| m.get("id"))
            .and_then(id_ke_string)
            .ok_or_else(|| "Respons bus QA tanpa message.id.".to_string())
    }
    fn uji(&self) -> Hasil<String> {
        let hasil = agen(&self.base_url).get(&format!("{}/v1/state", self.base_url)).call();
        let _v = tangani_respons(LAYANAN, hasil, None)?;
        Ok(format!("Bus QA menjawab di {} (akun {})", self.base_url, self.account_id))
    }
}

/// Urai hasil /v1/poll: {cursor, events:[{cursor, kind, message}]}.
/// Hanya kind "inbound-message" yang jadi PesanMasuk.
pub fn urai_poll_qa(v: &Value) -> (Vec<PesanMasuk>, u64) {
    let kursor = v.get("cursor").and_then(Value::as_u64).unwrap_or(0);
    let mut hasil = Vec::new();
    if let Some(events) = v.get("events").and_then(Value::as_array) {
        for event in events {
            if event.get("kind").and_then(Value::as_str) != Some("inbound-message") {
                continue;
            }
            let Some(message) = event.get("message") else { continue };
            let teks = message.get("text").and_then(Value::as_str).unwrap_or_default();
            if teks.trim().is_empty() {
                continue;
            }
            let pengirim = message
                .get("senderName")
                .or_else(|| message.get("senderId"))
                .and_then(Value::as_str)
                .unwrap_or("tidak diketahui")
                .to_string();
            hasil.push(PesanMasuk {
                kanal: "qa-channel".into(),
                pengirim,
                chat_id: message
                    .get("conversationId")
                    .and_then(id_ke_string)
                    .unwrap_or_default(),
                teks: teks.to_string(),
                id: message.get("id").and_then(id_ke_string).unwrap_or_default(),

                lampiran: Vec::new(),
            });
        }
    }
    (hasil, kursor)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_mock;

    #[test]
    fn loopback_dan_urai_poll() {
        assert!(url_loopback_valid("http://127.0.0.1:18790"));
        assert!(url_loopback_valid("http://localhost:9"));
        assert!(!url_loopback_valid("https://contoh.com"));
        assert!(QaChannel::baru("https://contoh.com").is_err());

        let (pesan, kursor) = urai_poll_qa(&json!({
            "cursor": 7,
            "events": [
                {"cursor":6,"kind":"inbound-message","message":{
                    "id":"m1","conversationId":"conv1","senderName":"Penguji","text":"halo qa"}},
                {"cursor":7,"kind":"lainnya","message":{"id":"m2","text":"abaikan"}}
            ]
        }));
        assert_eq!(kursor, 7);
        assert_eq!(pesan.len(), 1);
        assert_eq!(pesan[0].chat_id, "conv1");
    }

    #[test]
    fn kirim_dan_poll_lewat_mock() {
        let (base, pegangan) = server_mock(2, |permintaan| {
            if permintaan.contains("/v1/poll") {
                (
                    200,
                    r#"{"cursor":3,"events":[{"cursor":3,"kind":"inbound-message","message":{"id":"m1","conversationId":"conv1","senderName":"Penguji","text":"masuk"}}]}"#
                        .to_string(),
                )
            } else {
                (200, r#"{"message":{"id":"qa9"}}"#.to_string())
            }
        });
        let qa = QaChannel::baru(base).unwrap();
        assert_eq!(qa.kirim("conv1", "halo").unwrap(), "qa9");
        let (pesan, kursor) = qa.poll(0).unwrap();
        assert_eq!(kursor, 3);
        assert_eq!(pesan[0].teks, "masuk");
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[0].contains("/v1/outbound/message"));
        assert!(permintaan[0].contains(r#""to":"conv1""#));
    }
}

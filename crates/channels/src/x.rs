//! Kanal X (Twitter) lewat API v2: posting (`POST /2/tweets`) dan DM
//! (`POST /2/dm_conversations/with/:participant_id/messages`).
//!
//! Env: X_ACCESS_TOKEN (OAuth 2.0 user context — wajib untuk posting
//! atas nama akun & DM) atau X_BEARER_TOKEN (app-only; banyak endpoint
//! tulis menolaknya, galat API diteruskan jujur). X_API_BASE_URL
//! opsional untuk pengujian/proksi. X_CONSUMER_SECRET opsional untuk
//! CRC webhook Account Activity.
//!
//! Batasan jujur: API X berbayar/berkuota menurut tier akun pemanggil;
//! refresh OAuth tidak diurus; batas 280 dihitung karakter biasa
//! (bobot URL/CJK X tidak ditiru persis); media, streaming/activity
//! subscription, dan thread multi-posting tidak diimplementasikan.

use crate::{
    agen, base64_encode, env_opsional, hmac_sha256_bytes, id_ke_string,
    pastikan_teks, pastikan_token, persen_encode, tangani_respons, Kanal, PesanMasuk,
};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fmt;

const LAYANAN: &str = "X";

pub struct X {
    token: String,
    consumer_secret: Option<String>,
    base_url: String,
}

impl fmt::Debug for X {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("X")
            .field("token", &"***")
            .field("consumer_secret", &self.consumer_secret.as_ref().map(|_| "***"))
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl X {
    pub fn baru(token: impl Into<String>) -> Hasil<Self> {
        Ok(Self {
            token: pastikan_token(LAYANAN, &token.into())?,
            consumer_secret: None,
            base_url: "https://api.x.com".into(),
        })
    }
    pub fn dari_env() -> Hasil<Self> {
        let token = match env_opsional("X_ACCESS_TOKEN").or_else(|| env_opsional("X_BEARER_TOKEN")) {
            Some(t) => t,
            None => {
                return Err(
                    "Isi X_ACCESS_TOKEN (OAuth2 user) atau X_BEARER_TOKEN untuk kanal X.".into(),
                )
            }
        };
        let mut x = Self::baru(token)?;
        x.consumer_secret = env_opsional("X_CONSUMER_SECRET");
        if let Some(base) = env_opsional("X_API_BASE_URL") {
            x = x.dengan_base_url(base);
        }
        Ok(x)
    }
    pub fn dengan_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }
    pub fn dengan_consumer_secret(mut self, secret: impl Into<String>) -> Self {
        self.consumer_secret = Some(secret.into());
        self
    }

    fn post(&self, jalur: &str, payload: Value) -> Hasil<Value> {
        let hasil = agen(&self.base_url)
            .post(&format!("{}{jalur}", self.base_url))
            .set("Authorization", &format!("Bearer {}", self.token))
            .set("Content-Type", "application/json")
            .send_json(payload);
        tangani_respons(LAYANAN, hasil, Some(&self.token))
    }

    /// Posting publik; balas-tweet bila `balas_ke` terisi.
    pub fn posting(&self, teks: &str, balas_ke: Option<&str>) -> Hasil<String> {
        let payload = buat_payload_posting_x(teks, balas_ke)?;
        let v = self.post("/2/tweets", payload)?;
        urai_id_x(&v)
    }

    /// DM ke user id numerik X.
    pub fn kirim_dm(&self, participant_id: &str, teks: &str) -> Hasil<String> {
        pastikan_teks(LAYANAN, teks, 10000)?;
        let id = participant_id.trim();
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
            return Err(format!(
                "participant_id X tidak valid: {participant_id:?} (harus user id numerik)."
            ));
        }
        let v = self.post(
            &format!("/2/dm_conversations/with/{}/messages", persen_encode(id)),
            json!({ "text": teks }),
        )?;
        // Respons DM: {data:{dm_conversation_id, dm_event_id}}.
        v.get("data")
            .and_then(|d| d.get("dm_event_id").or_else(|| d.get("id")))
            .and_then(id_ke_string)
            .ok_or_else(|| "Respons DM X tanpa dm_event_id.".to_string())
    }
}

impl Kanal for X {
    fn nama(&self) -> &str {
        "x"
    }
    /// `tujuan` kosong/"post" = posting publik; "reply:<tweet_id>" =
    /// balasan; "dm:<user_id>" atau user id numerik = DM.
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        let tujuan = tujuan.trim();
        if tujuan.is_empty() || tujuan.eq_ignore_ascii_case("post") {
            self.posting(teks, None)
        } else if let Some(id) = tujuan.strip_prefix("reply:") {
            self.posting(teks, Some(id.trim()))
        } else if let Some(id) = tujuan.strip_prefix("dm:") {
            self.kirim_dm(id, teks)
        } else {
            self.kirim_dm(tujuan, teks)
        }
    }
    fn uji(&self) -> Hasil<String> {
        let hasil = agen(&self.base_url)
            .get(&format!("{}/2/users/me", self.base_url))
            .set("Authorization", &format!("Bearer {}", self.token))
            .call();
        let v = tangani_respons(LAYANAN, hasil, Some(&self.token))?;
        match v.get("data").and_then(|d| d.get("username")).and_then(Value::as_str) {
            Some(username) => Ok(format!("X sebagai @{username}")),
            None => Err("Respons /2/users/me X tanpa username (token app-only?).".into()),
        }
    }
}

pub fn buat_payload_posting_x(teks: &str, balas_ke: Option<&str>) -> Hasil<Value> {
    pastikan_teks(LAYANAN, teks, 280)?;
    let mut payload = json!({ "text": teks });
    if let Some(id) = balas_ke {
        let id = id.trim();
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
            return Err(format!("tweet id balasan X tidak valid: {id:?} (harus angka)."));
        }
        payload["reply"] = json!({ "in_reply_to_tweet_id": id });
    }
    Ok(payload)
}

pub fn urai_id_x(v: &Value) -> Hasil<String> {
    v.get("data")
        .and_then(|d| d.get("id"))
        .and_then(id_ke_string)
        .ok_or_else(|| "Respons X tanpa data.id.".to_string())
}

/// Respons tantangan CRC webhook X: `sha256=` + base64(HMAC-SHA256(
/// consumer_secret, crc_token)).
pub fn respons_crc_x(consumer_secret: &str, crc_token: &str) -> String {
    format!(
        "sha256={}",
        base64_encode(&hmac_sha256_bytes(consumer_secret.as_bytes(), crc_token.as_bytes()))
    )
}

/// Urai event Account Activity sederhana: DM masuk
/// (`direct_message_events`) atau mention (`tweet_create_events`).
/// Bentuk lain menghasilkan None. Ini pengurai saja; langganan
/// activity berbayar tidak diurus di sini.
pub fn urai_event_x(v: &Value) -> Hasil<Option<PesanMasuk>> {
    if let Some(events) = v.get("direct_message_events").and_then(Value::as_array) {
        for event in events {
            if event.get("type").and_then(Value::as_str) != Some("message_create") {
                continue;
            }
            let create = event.get("message_create");
            let teks = create
                .and_then(|c| c.get("message_data"))
                .and_then(|m| m.get("text"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            if teks.is_empty() {
                continue;
            }
            let pengirim = create
                .and_then(|c| c.get("sender_id"))
                .and_then(id_ke_string)
                .unwrap_or_default();
            return Ok(Some(PesanMasuk {
                kanal: "x".into(),
                chat_id: format!("dm:{pengirim}"),
                pengirim,
                teks: teks.to_string(),
                id: event.get("id").and_then(id_ke_string).unwrap_or_default(),

                lampiran: Vec::new(),
            }));
        }
        return Ok(None);
    }
    if let Some(tweets) = v.get("tweet_create_events").and_then(Value::as_array) {
        if let Some(tweet) = tweets.first() {
            let teks = tweet.get("text").and_then(Value::as_str).unwrap_or_default();
            if teks.is_empty() {
                return Ok(None);
            }
            let pengirim = tweet
                .get("user")
                .and_then(|u| u.get("screen_name").or_else(|| u.get("id_str")))
                .and_then(Value::as_str)
                .unwrap_or("tidak diketahui")
                .to_string();
            return Ok(Some(PesanMasuk {
                kanal: "x".into(),
                chat_id: format!(
                    "reply:{}",
                    tweet.get("id_str").and_then(Value::as_str).unwrap_or_default()
                ),
                pengirim,
                teks: teks.to_string(),
                id: tweet.get("id_str").and_then(Value::as_str).unwrap_or_default().to_string(),

                lampiran: Vec::new(),
            }));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_mock;

    #[test]
    fn payload_crc_dan_urai_event_x() {
        let p = buat_payload_posting_x("halo x", Some("123")).unwrap();
        assert_eq!(p["reply"]["in_reply_to_tweet_id"], "123");
        assert!(buat_payload_posting_x(&"a".repeat(281), None).is_err());
        assert!(respons_crc_x("rahasia", "token-crc").starts_with("sha256="));

        let dm = urai_event_x(&json!({"direct_message_events":[
            {"type":"message_create","id":"9","message_create":{
                "sender_id":"42","message_data":{"text":"hai dm"}}}]}))
        .unwrap()
        .unwrap();
        assert_eq!(dm.chat_id, "dm:42");
        assert_eq!(dm.teks, "hai dm");
    }

    #[test]
    fn posting_dan_dm_lewat_mock() {
        let (base, pegangan) = server_mock(2, |permintaan| {
            if permintaan.contains("/2/dm_conversations/") {
                (201, r#"{"data":{"dm_conversation_id":"1-2","dm_event_id":"dm9"}}"#.to_string())
            } else {
                (201, r#"{"data":{"id":"t9","text":"halo"}}"#.to_string())
            }
        });
        let x = X::baru("token-uji").unwrap().dengan_base_url(base);
        assert_eq!(x.kirim("", "halo x").unwrap(), "t9");
        assert_eq!(x.kirim("dm:42", "hai").unwrap(), "dm9");
        assert!(x.kirim("dm:bukan-angka", "hai").is_err());
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[0].contains("/2/tweets"), "{}", permintaan[0]);
        assert!(permintaan[0].contains(&format!("Bearer {}", "token-uji")), "{}", permintaan[0]);
        assert!(permintaan[1].contains("/2/dm_conversations/with/42/messages"));
        assert!(!format!("{x:?}").contains("token-uji"));
    }
}

//! Kanal Mattermost lewat REST API v4 dan outgoing webhook.
//! MATTERMOST_BASE_URL (mis. https://chat.contoh.id) +
//! MATTERMOST_BOT_TOKEN; token outgoing webhook opsional dari
//! MATTERMOST_WEBHOOK_TOKEN untuk verifikasi kiriman masuk.
//!
//! Catatan jujur: menerima pesan butuh outgoing webhook / slash command
//! Mattermost yang menunjuk ke URL publik server ini; WebSocket event
//! stream Mattermost tidak diimplementasikan.

use crate::server_http::{PermintaanHttp, ResponsHttp};
use crate::{
    agen, banding_konstan, env_opsional, env_wajib, pastikan_teks, pastikan_token,
    tangani_respons, urai_form, Kanal, PenanganPesan, PesanMasuk,
};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fmt;

const LAYANAN: &str = "Mattermost";
const BATAS_TEKS: usize = 16383;

pub struct Mattermost {
    base_url: String,
    token: String,
    webhook_token: Option<String>,
}

impl fmt::Debug for Mattermost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Mattermost")
            .field("base_url", &self.base_url)
            .field("token", &"***")
            .field("webhook_token", &self.webhook_token.as_ref().map(|_| "***"))
            .finish()
    }
}

impl Mattermost {
    pub fn baru(base_url: impl Into<String>, token: impl Into<String>) -> Hasil<Self> {
        let base_url = base_url.into();
        let base_url = base_url.trim().trim_end_matches('/').to_string();
        if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
            return Err(format!(
                "MATTERMOST_BASE_URL tidak valid: {base_url:?} (harus diawali http:// atau https://)."
            ));
        }
        Ok(Self {
            base_url,
            token: pastikan_token(LAYANAN, &token.into())?,
            webhook_token: None,
        })
    }

    pub fn dari_env() -> Hasil<Self> {
        let mut mm = Self::baru(env_wajib("MATTERMOST_BASE_URL")?, env_wajib("MATTERMOST_BOT_TOKEN")?)?;
        mm.webhook_token = env_opsional("MATTERMOST_WEBHOOK_TOKEN");
        Ok(mm)
    }

    pub fn dengan_webhook_token(mut self, token: impl Into<String>) -> Self {
        self.webhook_token = Some(token.into()).filter(|t| !t.is_empty());
        self
    }
}

impl Kanal for Mattermost {
    fn nama(&self) -> &str {
        "mattermost"
    }

    /// `tujuan` adalah channel_id Mattermost.
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        let payload = buat_payload_kirim_mattermost(tujuan, teks)?;
        let hasil = agen(&self.base_url)
            .post(&format!("{}/api/v4/posts", self.base_url))
            .set("Authorization", &format!("Bearer {}", self.token))
            .set("Content-Type", "application/json")
            .send_json(payload);
        let v = tangani_respons(LAYANAN, hasil, Some(&self.token))?;
        v.get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| "Respons Mattermost tanpa id post.".to_string())
    }

    fn uji(&self) -> Hasil<String> {
        let hasil = agen(&self.base_url)
            .get(&format!("{}/api/v4/users/me", self.base_url))
            .set("Authorization", &format!("Bearer {}", self.token))
            .call();
        let v = tangani_respons(LAYANAN, hasil, Some(&self.token))?;
        match v.get("username").and_then(Value::as_str) {
            Some(u) => Ok(format!("bot Mattermost @{u} di {}", self.base_url)),
            None => Err("Respons /users/me Mattermost tanpa username.".into()),
        }
    }
}

// ---------- Fungsi murni ----------

pub fn buat_payload_kirim_mattermost(channel_id: &str, teks: &str) -> Hasil<Value> {
    pastikan_teks(LAYANAN, teks, BATAS_TEKS)?;
    let channel_id = channel_id.trim();
    if channel_id.is_empty() || channel_id.chars().any(char::is_whitespace) {
        return Err(format!(
            "Channel id Mattermost tidak valid: {channel_id:?}."
        ));
    }
    Ok(json!({ "channel_id": channel_id, "message": teks }))
}

/// Urai outgoing webhook Mattermost (form-encoded atau JSON):
/// token, user_name/user_id, channel_id, text, post_id.
pub fn urai_webhook_mattermost(badan: &[u8]) -> Hasil<PesanMasuk> {
    let ambil_json = |v: &Value, kunci: &str| {
        v.get(kunci).and_then(Value::as_str).unwrap_or_default().to_string()
    };
    let (token, pengirim, chat_id, teks, id) =
        if let Ok(v) = serde_json::from_slice::<Value>(badan) {
            (
                ambil_json(&v, "token"),
                ambil_json(&v, "user_name"),
                ambil_json(&v, "channel_id"),
                ambil_json(&v, "text"),
                ambil_json(&v, "post_id"),
            )
        } else {
            let form = urai_form(&String::from_utf8_lossy(badan));
            let ambil = |kunci: &str| {
                form.iter()
                    .find(|(k, _)| k == kunci)
                    .map(|(_, v)| v.clone())
                    .unwrap_or_default()
            };
            (
                ambil("token"),
                ambil("user_name"),
                ambil("channel_id"),
                ambil("text"),
                ambil("post_id"),
            )
        };
    let _ = token; // diverifikasi pemanggil lewat verifikasi_token_mattermost
    if teks.trim().is_empty() {
        return Err("Payload outgoing webhook Mattermost tanpa text.".into());
    }
    Ok(PesanMasuk {
        kanal: "mattermost".into(),
        pengirim: if pengirim.is_empty() {
            "tidak diketahui".into()
        } else {
            pengirim
        },
        chat_id,
        teks,
        id,

        lampiran: Vec::new(),
    })
}

/// Token outgoing webhook Mattermost ada di field `token` payload.
pub fn verifikasi_token_mattermost(diharapkan: &str, badan: &[u8]) -> Hasil<()> {
    if diharapkan.is_empty() {
        return Err("Token webhook Mattermost kosong.".into());
    }
    let token = if let Ok(v) = serde_json::from_slice::<Value>(badan) {
        v.get("token").and_then(Value::as_str).unwrap_or_default().to_string()
    } else {
        urai_form(&String::from_utf8_lossy(badan))
            .into_iter()
            .find(|(k, _)| k == "token")
            .map(|(_, v)| v)
            .unwrap_or_default()
    };
    if banding_konstan(token.as_bytes(), diharapkan.as_bytes()) {
        Ok(())
    } else {
        Err("Token outgoing webhook Mattermost tidak cocok; permintaan ditolak.".into())
    }
}

/// Tangani outgoing webhook: balasan penangan dikembalikan sebagai
/// `{"text": ...}` (Mattermost menampilkannya di channel yang sama).
pub fn tangani_permintaan_webhook_mattermost(
    permintaan: &PermintaanHttp,
    kanal: Option<&Mattermost>,
    penangan: &mut dyn PenanganPesan,
) -> ResponsHttp {
    if permintaan.metode != "POST" {
        return ResponsHttp::teks(405, "POST saja");
    }
    if let Some(token) = kanal.and_then(|k| k.webhook_token.as_deref()) {
        if let Err(e) = verifikasi_token_mattermost(token, &permintaan.badan) {
            return ResponsHttp::teks(401, e);
        }
    }
    match urai_webhook_mattermost(&permintaan.badan) {
        Ok(pesan) => match penangan.tangani(&pesan) {
            Ok(Some(balasan)) => ResponsHttp::json(200, json!({ "text": balasan }).to_string()),
            Ok(None) => ResponsHttp::json(200, "{}"),
            Err(e) => ResponsHttp::teks(500, e),
        },
        Err(e) => ResponsHttp::teks(400, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_mock;

    #[test]
    fn payload_dan_webhook_mattermost() {
        let p = buat_payload_kirim_mattermost("chan1", "halo").unwrap();
        assert_eq!(p["channel_id"], "chan1");
        assert!(buat_payload_kirim_mattermost("", "halo").is_err());

        let form = b"token=abc&user_name=emman&channel_id=chan1&text=halo+bot&post_id=p1";
        let pesan = urai_webhook_mattermost(form).unwrap();
        assert_eq!(pesan.pengirim, "emman");
        assert_eq!(pesan.teks, "halo bot");
        assert_eq!(pesan.id, "p1");
        assert!(verifikasi_token_mattermost("abc", form).is_ok());
        assert!(verifikasi_token_mattermost("xyz", form).is_err());

        let pesan = urai_webhook_mattermost(
            br#"{"user_name":"emman","channel_id":"c2","text":"json"}"#,
        )
        .unwrap();
        assert_eq!(pesan.chat_id, "c2");
    }

    #[test]
    fn kirim_mattermost_lewat_mock() {
        let (base, pegangan) = server_mock(1, |_| (201, r#"{"id":"post-1"}"#.to_string()));
        let mm = Mattermost::baru(base, "token-uji").unwrap();
        assert_eq!(mm.kirim("chan1", "halo").unwrap(), "post-1");
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[0].contains("/api/v4/posts"));
        assert!(permintaan[0].contains(r#""channel_id":"chan1""#));
    }
}

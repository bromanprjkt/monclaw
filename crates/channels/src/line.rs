//! Kanal LINE lewat Messaging API (push/reply) dan webhook.
//! Token dari LINE_CHANNEL_ACCESS_TOKEN, channel secret untuk verifikasi
//! webhook dari LINE_CHANNEL_SECRET.
//!
//! Catatan jujur: menerima pesan butuh webhook HTTPS publik yang
//! menunjuk ke server ini (di belakang proxy TLS); rich message
//! (Flex/template), media, dan profil pengguna tidak diimplementasikan
//! di sini — teks saja.

use crate::server_http::{PermintaanHttp, ResponsHttp};
use crate::{
    agen, banding_konstan, base64_encode, env_opsional, env_wajib, hmac_sha256_bytes,
    pastikan_teks, pastikan_token, tangani_respons, Kanal, PenanganPesan, PesanMasuk,
};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fmt;

const LAYANAN: &str = "LINE";
/// Batas teks satu pesan LINE.
const BATAS_TEKS: usize = 5000;

pub struct Line {
    token: String,
    channel_secret: Option<String>,
    base_url: String,
}

impl fmt::Debug for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Line")
            .field("token", &"***")
            .field(
                "channel_secret",
                &self.channel_secret.as_ref().map(|_| "***"),
            )
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl Line {
    pub fn baru(token: impl Into<String>) -> Hasil<Self> {
        Ok(Self {
            token: pastikan_token(LAYANAN, &token.into())?,
            channel_secret: None,
            base_url: "https://api.line.me".into(),
        })
    }

    pub fn dari_env() -> Hasil<Self> {
        let mut line = Self::baru(env_wajib("LINE_CHANNEL_ACCESS_TOKEN")?)?;
        line.channel_secret = env_opsional("LINE_CHANNEL_SECRET");
        Ok(line)
    }

    pub fn dengan_channel_secret(mut self, secret: impl Into<String>) -> Self {
        self.channel_secret = Some(secret.into()).filter(|s| !s.is_empty());
        self
    }

    pub fn dengan_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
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

    /// Balas memakai replyToken dari webhook (gratis, sekali pakai,
    /// kedaluwarsa cepat) alih-alih push berbayar kuota.
    pub fn balas(&self, reply_token: &str, teks: &str) -> Hasil<String> {
        let payload = buat_payload_balas_line(reply_token, teks)?;
        let v = self.post("/v2/bot/message/reply", payload)?;
        Ok(urai_kirim_line(&v, reply_token))
    }
}

impl Kanal for Line {
    fn nama(&self) -> &str {
        "line"
    }

    /// `tujuan` adalah userId/groupId/roomId LINE (push message).
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        let payload = buat_payload_kirim_line(tujuan, teks)?;
        let v = self.post("/v2/bot/message/push", payload)?;
        Ok(urai_kirim_line(&v, tujuan))
    }

    fn uji(&self) -> Hasil<String> {
        let hasil = agen(&self.base_url)
            .get(&format!("{}/v2/bot/info", self.base_url))
            .set("Authorization", &format!("Bearer {}", self.token))
            .call();
        let v = tangani_respons(LAYANAN, hasil, Some(&self.token))?;
        match v.get("displayName").and_then(Value::as_str) {
            Some(nama) => Ok(format!("bot LINE {nama}")),
            None => Err("Respons /v2/bot/info LINE tanpa displayName.".into()),
        }
    }
}

// ---------- Fungsi murni (tanpa jaringan) ----------

fn pesan_teks(teks: &str) -> Hasil<Value> {
    pastikan_teks(LAYANAN, teks, BATAS_TEKS)?;
    Ok(json!([{ "type": "text", "text": teks }]))
}

pub fn buat_payload_kirim_line(tujuan: &str, teks: &str) -> Hasil<Value> {
    let tujuan = tujuan.trim();
    if tujuan.is_empty() || tujuan.chars().any(char::is_whitespace) {
        return Err(format!(
            "Tujuan LINE tidak valid: {tujuan:?} (pakai userId/groupId dari webhook)."
        ));
    }
    Ok(json!({ "to": tujuan, "messages": pesan_teks(teks)? }))
}

pub fn buat_payload_balas_line(reply_token: &str, teks: &str) -> Hasil<Value> {
    let reply_token = reply_token.trim();
    if reply_token.is_empty() {
        return Err("replyToken LINE kosong.".into());
    }
    Ok(json!({ "replyToken": reply_token, "messages": pesan_teks(teks)? }))
}

/// Push/reply LINE membalas `{}` atau `{sentMessages:[{id}]}`.
pub fn urai_kirim_line(v: &Value, tujuan: &str) -> String {
    v.get("sentMessages")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|m| m.get("id"))
        .and_then(crate::id_ke_string)
        .unwrap_or_else(|| format!("line:{tujuan}"))
}

/// Verifikasi header X-Line-Signature: base64(HMAC-SHA256(channelSecret, badan)).
pub fn verifikasi_tanda_tangan_line(
    channel_secret: &str,
    badan: &[u8],
    header: Option<&str>,
) -> Hasil<()> {
    if channel_secret.is_empty() {
        return Err("Channel secret LINE kosong; tanda tangan tidak bisa diverifikasi.".into());
    }
    let header = header.ok_or_else(|| "Permintaan LINE tanpa header X-Line-Signature.".to_string())?;
    let diharapkan = base64_encode(&hmac_sha256_bytes(channel_secret.as_bytes(), badan));
    if banding_konstan(header.trim().as_bytes(), diharapkan.as_bytes()) {
        Ok(())
    } else {
        Err("Tanda tangan webhook LINE tidak cocok; permintaan ditolak.".into())
    }
}

/// Urai webhook LINE: hanya event message teks yang jadi PesanMasuk;
/// event lain (follow, join, sticker, ...) dilewati. chat_id adalah
/// groupId/roomId bila ada, selain itu userId pengirim.
pub fn urai_webhook_line(v: &Value) -> Hasil<Vec<PesanMasuk>> {
    let events = v
        .get("events")
        .and_then(Value::as_array)
        .ok_or_else(|| "Payload webhook LINE tanpa array events.".to_string())?;
    let mut hasil = Vec::new();
    for event in events {
        if event.get("type").and_then(Value::as_str) != Some("message") {
            continue;
        }
        let message = match event.get("message") {
            Some(m) if m.get("type").and_then(Value::as_str) == Some("text") => m,
            _ => continue,
        };
        let teks = match message.get("text").and_then(Value::as_str) {
            Some(t) if !t.is_empty() => t.to_string(),
            _ => continue,
        };
        let source = event.get("source");
        let ambil = |kunci: &str| {
            source
                .and_then(|s| s.get(kunci))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let user_id = ambil("userId");
        let chat_id = [ambil("groupId"), ambil("roomId"), user_id.clone()]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or_default();
        hasil.push(PesanMasuk {
            kanal: "line".into(),
            pengirim: if user_id.is_empty() {
                "tidak diketahui".into()
            } else {
                user_id
            },
            chat_id,
            teks,
            id: message
                .get("id")
                .and_then(crate::id_ke_string)
                .unwrap_or_default(),

            lampiran: Vec::new(),
        });
    }
    Ok(hasil)
}

/// Tangani satu permintaan webhook LINE di server HTTP mini crate ini.
/// Balasan penangan dikirim sebagai push ke chat_id asal (butuh kanal
/// berkredensial); tanpa kanal, balasan hanya dicatat di respons.
pub fn tangani_permintaan_webhook_line(
    permintaan: &PermintaanHttp,
    kanal: Option<&Line>,
    penangan: &mut dyn PenanganPesan,
) -> ResponsHttp {
    if permintaan.metode != "POST" {
        return ResponsHttp::teks(405, "POST saja");
    }
    if let Some(secret) = kanal.and_then(|k| k.channel_secret.as_deref()) {
        if let Err(e) = verifikasi_tanda_tangan_line(
            secret,
            &permintaan.badan,
            permintaan.header("x-line-signature"),
        ) {
            return ResponsHttp::teks(401, e);
        }
    }
    let v: Value = match serde_json::from_slice(&permintaan.badan) {
        Ok(v) => v,
        Err(e) => return ResponsHttp::teks(400, format!("JSON LINE tidak valid: {e}")),
    };
    match urai_webhook_line(&v) {
        Ok(pesan_list) => {
            for pesan in &pesan_list {
                match penangan.tangani(pesan) {
                    Ok(Some(balasan)) => {
                        if let Some(k) = kanal {
                            if let Err(e) = k.kirim(&pesan.chat_id, &balasan) {
                                return ResponsHttp::teks(502, e);
                            }
                        }
                    }
                    Ok(None) => {}
                    Err(e) => return ResponsHttp::teks(500, e),
                }
            }
            ResponsHttp::json(200, "{}")
        }
        Err(e) => ResponsHttp::teks(400, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_mock;

    #[test]
    fn payload_dan_urai_webhook_line() {
        let p = buat_payload_kirim_line("U123", "halo").unwrap();
        assert_eq!(p["to"], "U123");
        assert_eq!(p["messages"][0]["text"], "halo");
        assert!(buat_payload_kirim_line(" ", "halo").is_err());
        assert!(buat_payload_kirim_line("U1", " ").is_err());

        let v = json!({"destination":"Ubot","events":[
            {"type":"message","replyToken":"r1","source":{"type":"group","groupId":"C9","userId":"U1"},
             "message":{"id":"42","type":"text","text":"halo bot"}},
            {"type":"follow","source":{"type":"user","userId":"U2"}},
            {"type":"message","source":{"type":"user","userId":"U3"},
             "message":{"id":"43","type":"sticker","packageId":"1"}}
        ]});
        let pesan = urai_webhook_line(&v).unwrap();
        assert_eq!(pesan.len(), 1);
        assert_eq!(pesan[0].chat_id, "C9");
        assert_eq!(pesan[0].pengirim, "U1");
        assert_eq!(pesan[0].id, "42");
    }

    #[test]
    fn tanda_tangan_line_base64_hmac() {
        let badan = br#"{"events":[]}"#;
        let tanda = base64_encode(&hmac_sha256_bytes(b"rahasia", badan));
        assert!(verifikasi_tanda_tangan_line("rahasia", badan, Some(&tanda)).is_ok());
        assert!(verifikasi_tanda_tangan_line("rahasia", badan, Some("salah")).is_err());
        assert!(verifikasi_tanda_tangan_line("rahasia", badan, None).is_err());
    }

    #[test]
    fn kirim_line_lewat_mock() {
        let (base, pegangan) = server_mock(1, |_| {
            (200, r#"{"sentMessages":[{"id":"m-1"}]}"#.to_string())
        });
        let line = Line::baru("token-uji").unwrap().dengan_base_url(base);
        assert_eq!(line.kirim("U123", "halo").unwrap(), "m-1");
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[0].contains("/v2/bot/message/push"), "{}", permintaan[0]);
        assert!(permintaan[0].contains("Bearer token-uji"));
        assert!(permintaan[0].contains(r#""to":"U123""#));
    }
}

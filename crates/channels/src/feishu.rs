//! Kanal Feishu/Lark lewat Open API: tenant_access_token dari
//! FEISHU_APP_ID + FEISHU_APP_SECRET, kirim teks ke chat_id, dan urai
//! event webhook `im.message.receive_v1`.
//! FEISHU_BASE_URL mengganti host (Lark: https://open.larksuite.com),
//! FEISHU_VERIFICATION_TOKEN memverifikasi event masuk.
//!
//! Catatan jujur: event terenkripsi (field `encrypt`) TIDAK didukung —
//! matikan enkripsi event di konsol Feishu atau taruh dekriptor di
//! depan; tool Bitable/Doc/Drive Feishu dari ekstensi TS juga tidak
//! diimplementasikan di sini, teks saja. Token tenant diambil per
//! kiriman (tanpa cache) supaya tidak menyimpan kredensial turunan.

use crate::server_http::{PermintaanHttp, ResponsHttp};
use crate::{
    agen, banding_konstan, env_opsional, env_wajib, pastikan_teks, tangani_respons, Kanal,
    PenanganPesan, PesanMasuk,
};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fmt;

const LAYANAN: &str = "Feishu";
const BATAS_TEKS: usize = 30000;

pub struct Feishu {
    app_id: String,
    app_secret: String,
    verification_token: Option<String>,
    base_url: String,
}

impl fmt::Debug for Feishu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Feishu")
            .field("app_id", &self.app_id)
            .field("app_secret", &"***")
            .field(
                "verification_token",
                &self.verification_token.as_ref().map(|_| "***"),
            )
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl Feishu {
    pub fn baru(app_id: impl Into<String>, app_secret: impl Into<String>) -> Hasil<Self> {
        let app_id = app_id.into();
        let app_secret = app_secret.into();
        if app_id.trim().is_empty() || app_secret.trim().is_empty() {
            return Err("FEISHU_APP_ID / FEISHU_APP_SECRET kosong.".into());
        }
        Ok(Self {
            app_id: app_id.trim().to_string(),
            app_secret: app_secret.trim().to_string(),
            verification_token: None,
            base_url: "https://open.feishu.cn".into(),
        })
    }

    pub fn dari_env() -> Hasil<Self> {
        let mut feishu = Self::baru(env_wajib("FEISHU_APP_ID")?, env_wajib("FEISHU_APP_SECRET")?)?;
        feishu.verification_token = env_opsional("FEISHU_VERIFICATION_TOKEN");
        if let Some(base) = env_opsional("FEISHU_BASE_URL") {
            feishu = feishu.dengan_base_url(base);
        }
        Ok(feishu)
    }

    pub fn dengan_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }

    pub fn dengan_verification_token(mut self, token: impl Into<String>) -> Self {
        self.verification_token = Some(token.into()).filter(|t| !t.is_empty());
        self
    }

    fn tenant_token(&self) -> Hasil<String> {
        let hasil = agen(&self.base_url)
            .post(&format!(
                "{}/open-apis/auth/v3/tenant_access_token/internal",
                self.base_url
            ))
            .set("Content-Type", "application/json")
            .send_json(json!({ "app_id": self.app_id, "app_secret": self.app_secret }));
        let v = tangani_respons(LAYANAN, hasil, Some(&self.app_secret))?;
        periksa_kode_feishu(&v)?;
        v.get("tenant_access_token")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| "Respons auth Feishu tanpa tenant_access_token.".to_string())
    }
}

impl Kanal for Feishu {
    fn nama(&self) -> &str {
        "feishu"
    }

    /// `tujuan` adalah chat_id Feishu (oc_...).
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        let payload = buat_payload_kirim_feishu(tujuan, teks)?;
        let token = self.tenant_token()?;
        let hasil = agen(&self.base_url)
            .post(&format!(
                "{}/open-apis/im/v1/messages?receive_id_type=chat_id",
                self.base_url
            ))
            .set("Authorization", &format!("Bearer {token}"))
            .set("Content-Type", "application/json")
            .send_json(payload);
        let v = tangani_respons(LAYANAN, hasil, Some(&token))?;
        periksa_kode_feishu(&v)?;
        Ok(v.get("data")
            .and_then(|d| d.get("message_id"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("feishu:{tujuan}")))
    }

    fn uji(&self) -> Hasil<String> {
        self.tenant_token()?;
        Ok(format!(
            "aplikasi Feishu {} bisa mengambil tenant_access_token",
            self.app_id
        ))
    }
}

// ---------- Fungsi murni ----------

/// Feishu selalu HTTP 200; kegagalan ditandai code != 0.
pub fn periksa_kode_feishu(v: &Value) -> Hasil<()> {
    match v.get("code").and_then(Value::as_i64) {
        Some(0) | None => Ok(()),
        Some(kode) => Err(format!(
            "Feishu menolak permintaan: {} (kode {kode})",
            v.get("msg").and_then(Value::as_str).unwrap_or("tanpa pesan")
        )),
    }
}

pub fn buat_payload_kirim_feishu(chat_id: &str, teks: &str) -> Hasil<Value> {
    pastikan_teks(LAYANAN, teks, BATAS_TEKS)?;
    let chat_id = chat_id.trim();
    if chat_id.is_empty() || chat_id.chars().any(char::is_whitespace) {
        return Err(format!("chat_id Feishu tidak valid: {chat_id:?} (pakai oc_...)."));
    }
    Ok(json!({
        "receive_id": chat_id,
        "msg_type": "text",
        // content adalah string JSON, bukan objek — kekhasan API Feishu.
        "content": json!({ "text": teks }).to_string(),
    }))
}

/// Hasil mengurai event Feishu.
#[derive(Debug, Clone, PartialEq)]
pub enum PeristiwaFeishu {
    /// url_verification: kembalikan challenge apa adanya.
    Tantangan(String),
    Pesan(PesanMasuk),
    Abaikan,
}

/// Urai event Feishu v2. `verification_token` bila diisi harus cocok
/// dengan header.token. Event terenkripsi ditolak dengan jujur.
pub fn urai_event_feishu(v: &Value, verification_token: Option<&str>) -> Hasil<PeristiwaFeishu> {
    if v.get("encrypt").is_some() {
        return Err(
            "Event Feishu terenkripsi tidak didukung; matikan enkripsi event \
             di konsol Feishu atau dekripsi di proxy depan."
                .into(),
        );
    }
    if v.get("type").and_then(Value::as_str) == Some("url_verification") {
        if let Some(token) = verification_token {
            let cocok = v
                .get("token")
                .and_then(Value::as_str)
                .map(|t| banding_konstan(t.as_bytes(), token.as_bytes()))
                .unwrap_or(false);
            if !cocok {
                return Err("Verification token Feishu tidak cocok.".into());
            }
        }
        return v
            .get("challenge")
            .and_then(Value::as_str)
            .map(|c| PeristiwaFeishu::Tantangan(c.to_string()))
            .ok_or_else(|| "url_verification Feishu tanpa challenge.".to_string());
    }
    let header = v.get("header");
    if let Some(token) = verification_token {
        let cocok = header
            .and_then(|h| h.get("token"))
            .and_then(Value::as_str)
            .map(|t| banding_konstan(t.as_bytes(), token.as_bytes()))
            .unwrap_or(false);
        if !cocok {
            return Err("Verification token Feishu tidak cocok; event ditolak.".into());
        }
    }
    if header.and_then(|h| h.get("event_type")).and_then(Value::as_str)
        != Some("im.message.receive_v1")
    {
        return Ok(PeristiwaFeishu::Abaikan);
    }
    let event = match v.get("event") {
        Some(e) => e,
        None => return Ok(PeristiwaFeishu::Abaikan),
    };
    let message = match event.get("message") {
        Some(m) if m.get("message_type").and_then(Value::as_str) == Some("text") => m,
        _ => return Ok(PeristiwaFeishu::Abaikan),
    };
    // content pesan masuk juga string JSON {"text":"..."}; mention bot
    // tampil sebagai @_user_1 dan dibiarkan apa adanya untuk pemanggil.
    let teks = message
        .get("content")
        .and_then(Value::as_str)
        .and_then(|c| serde_json::from_str::<Value>(c).ok())
        .and_then(|c| c.get("text").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_default();
    if teks.trim().is_empty() {
        return Ok(PeristiwaFeishu::Abaikan);
    }
    let pengirim = event
        .get("sender")
        .and_then(|s| s.get("sender_id"))
        .and_then(|id| id.get("open_id").or_else(|| id.get("user_id")))
        .and_then(Value::as_str)
        .unwrap_or("tidak diketahui")
        .to_string();
    Ok(PeristiwaFeishu::Pesan(PesanMasuk {
        kanal: "feishu".into(),
        pengirim,
        chat_id: message
            .get("chat_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        teks,
        id: message
            .get("message_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),

        lampiran: Vec::new(),
    }))
}

/// Tangani event masuk; balasan penangan dikirim balik lewat API
/// (butuh kanal berkredensial), challenge dijawab sinkron.
pub fn tangani_permintaan_feishu(
    permintaan: &PermintaanHttp,
    kanal: Option<&Feishu>,
    penangan: &mut dyn PenanganPesan,
) -> ResponsHttp {
    if permintaan.metode != "POST" {
        return ResponsHttp::teks(405, "POST saja");
    }
    let v: Value = match serde_json::from_slice(&permintaan.badan) {
        Ok(v) => v,
        Err(e) => return ResponsHttp::teks(400, format!("JSON Feishu tidak valid: {e}")),
    };
    let token = kanal.and_then(|k| k.verification_token.as_deref());
    match urai_event_feishu(&v, token) {
        Ok(PeristiwaFeishu::Tantangan(challenge)) => {
            ResponsHttp::json(200, json!({ "challenge": challenge }).to_string())
        }
        Ok(PeristiwaFeishu::Pesan(pesan)) => match penangan.tangani(&pesan) {
            Ok(Some(balasan)) => match kanal {
                Some(k) => match k.kirim(&pesan.chat_id, &balasan) {
                    Ok(_) => ResponsHttp::json(200, "{}"),
                    Err(e) => ResponsHttp::teks(502, e),
                },
                None => ResponsHttp::json(200, "{}"),
            },
            Ok(None) => ResponsHttp::json(200, "{}"),
            Err(e) => ResponsHttp::teks(500, e),
        },
        Ok(PeristiwaFeishu::Abaikan) => ResponsHttp::json(200, "{}"),
        Err(e) => ResponsHttp::teks(401, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_mock;

    #[test]
    fn payload_dan_event_feishu() {
        let p = buat_payload_kirim_feishu("oc_123", "halo").unwrap();
        assert_eq!(p["receive_id"], "oc_123");
        assert_eq!(p["content"], r#"{"text":"halo"}"#);

        let tantangan = json!({"type":"url_verification","challenge":"abc","token":"vt"});
        assert_eq!(
            urai_event_feishu(&tantangan, Some("vt")).unwrap(),
            PeristiwaFeishu::Tantangan("abc".into())
        );
        assert!(urai_event_feishu(&tantangan, Some("salah")).is_err());
        assert!(urai_event_feishu(&json!({"encrypt":"xxx"}), None).is_err());

        let event = json!({
            "header":{"event_type":"im.message.receive_v1","token":"vt"},
            "event":{
                "sender":{"sender_id":{"open_id":"ou_1"}},
                "message":{"message_id":"om_1","chat_id":"oc_123","message_type":"text",
                           "content":"{\"text\":\"halo bot\"}"}
            }});
        match urai_event_feishu(&event, Some("vt")).unwrap() {
            PeristiwaFeishu::Pesan(pesan) => {
                assert_eq!(pesan.chat_id, "oc_123");
                assert_eq!(pesan.teks, "halo bot");
                assert_eq!(pesan.pengirim, "ou_1");
            }
            lain => panic!("bukan pesan: {lain:?}"),
        }
    }

    #[test]
    fn kirim_feishu_dua_langkah_lewat_mock() {
        let (base, pegangan) = server_mock(2, |permintaan| {
            if permintaan.contains("tenant_access_token") {
                (200, r#"{"code":0,"tenant_access_token":"t-uji","expire":7200}"#.to_string())
            } else {
                (200, r#"{"code":0,"data":{"message_id":"om_9"}}"#.to_string())
            }
        });
        let feishu = Feishu::baru("cli_uji", "secret-uji")
            .unwrap()
            .dengan_base_url(base);
        assert_eq!(feishu.kirim("oc_123", "halo").unwrap(), "om_9");
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[1].contains("receive_id_type=chat_id"));
        assert!(permintaan[1].contains("Bearer t-uji"));
    }
}

//! Kanal tambahan generik yang layak diimplementasikan dengan HTTP
//! polos: Microsoft Teams (incoming webhook), Nextcloud Talk (OCS),
//! Synology Chat (incoming webhook), Twitch (Helix + EventSub), Zalo
//! Official Account, dan SMS lewat Twilio.
//!
//! Batasan jujur per kanal ada di dokumentasi tiap struct. Kanal gap
//! lain ada di modulnya masing-masing (a2a, buzz, clickclack, nostr,
//! qa_channel, raft, tlon, x); reef & zalouser sengaja dilewati —
//! lihat docs/GAP-INVENTORY.md.

use crate::{
    agen, banding_konstan, base64_encode, env_opsional, env_wajib, form_encode,
    hmac_sha1_bytes, hmac_sha256_bytes, hmac_sha256_hex, id_ke_string, pastikan_teks,
    pastikan_token,
    persen_encode, tangani_respons, urai_form, Kanal, PesanMasuk,
};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fmt;

fn url_valid(nama_env: &str, url: &str) -> Hasil<String> {
    let url = url.trim().trim_end_matches('/').to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(format!(
            "{nama_env} tidak valid: {url:?} (harus diawali http:// atau https://)."
        ));
    }
    Ok(url)
}

fn post_json(
    layanan: &str,
    url: &str,
    header: &[(&str, String)],
    payload: Value,
    rahasia: Option<&str>,
) -> Hasil<Value> {
    let mut req = agen(url).post(url).set("Content-Type", "application/json");
    for (nama, nilai) in header {
        req = req.set(nama, nilai);
    }
    tangani_respons(layanan, req.send_json(payload), rahasia)
}

// ================= Microsoft Teams =================

/// Teams lewat incoming webhook (Workflows/connector) untuk kirim;
/// urai outgoing webhook untuk terima. Bot Framework penuh (Azure Bot,
/// token OAuth, kartu adaptif) tidak diimplementasikan.
pub struct MsTeams {
    webhook_url: String,
    /// Rahasia HMAC outgoing webhook Teams (base64), opsional.
    hmac_secret: Option<String>,
}

impl fmt::Debug for MsTeams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MsTeams")
            .field("webhook_url", &"***")
            .field("hmac_secret", &self.hmac_secret.as_ref().map(|_| "***"))
            .finish()
    }
}

impl MsTeams {
    pub fn baru(webhook_url: impl Into<String>) -> Hasil<Self> {
        Ok(Self {
            webhook_url: url_valid("MSTEAMS_WEBHOOK_URL", &webhook_url.into())?,
            hmac_secret: None,
        })
    }
    pub fn dari_env() -> Hasil<Self> {
        let mut teams = Self::baru(env_wajib("MSTEAMS_WEBHOOK_URL")?)?;
        teams.hmac_secret = env_opsional("MSTEAMS_HMAC_SECRET");
        Ok(teams)
    }
    pub fn dengan_hmac_secret(mut self, secret: impl Into<String>) -> Self {
        self.hmac_secret = Some(secret.into()).filter(|s| !s.is_empty());
        self
    }
}

impl Kanal for MsTeams {
    fn nama(&self) -> &str {
        "msteams"
    }
    /// `tujuan` diabaikan: channel ditentukan URL webhook.
    fn kirim(&self, _tujuan: &str, teks: &str) -> Hasil<String> {
        pastikan_teks("Microsoft Teams", teks, 28000)?;
        // Webhook Teams membalas teks polos "1", bukan JSON: tangani sendiri.
        match agen(&self.webhook_url)
            .post(&self.webhook_url)
            .set("Content-Type", "application/json")
            .send_json(json!({ "text": teks }))
        {
            Ok(_) => Ok("msteams:terkirim".into()),
            Err(ureq::Error::Status(kode, resp)) => Err(crate::galat_status(
                "Microsoft Teams",
                kode,
                &resp.into_string().unwrap_or_default(),
                None,
            )),
            Err(lain) => Err(format!("Microsoft Teams gagal dihubungi: {lain}")),
        }
    }
    fn uji(&self) -> Hasil<String> {
        Ok("Microsoft Teams siap kirim lewat incoming webhook".into())
    }
}

/// Urai outgoing webhook Teams: {text, from:{name}, conversation:{id}, id}.
/// Mention `<at>Bot</at>` di awal teks dibiarkan untuk pemanggil.
pub fn urai_webhook_msteams(v: &Value) -> Hasil<PesanMasuk> {
    let teks = v
        .get("text")
        .and_then(Value::as_str)
        .filter(|t| !t.trim().is_empty())
        .ok_or_else(|| "Payload outgoing webhook Teams tanpa text.".to_string())?;
    Ok(PesanMasuk {
        kanal: "msteams".into(),
        pengirim: v
            .get("from")
            .and_then(|f| f.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("tidak diketahui")
            .to_string(),
        chat_id: v
            .get("conversation")
            .and_then(|c| c.get("id"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        teks: teks.to_string(),
        id: v.get("id").and_then(id_ke_string).unwrap_or_default(),

        lampiran: Vec::new(),
    })
}

/// Verifikasi header Authorization outgoing webhook Teams:
/// `HMAC <base64(HMAC-SHA256(base64decode(secret), badan))>`.
/// Secret yang bukan base64 valid diperlakukan sebagai byte mentah.
pub fn verifikasi_hmac_msteams(secret: &str, badan: &[u8], header: Option<&str>) -> Hasil<()> {
    let header = header.ok_or_else(|| "Permintaan Teams tanpa header Authorization.".to_string())?;
    let kunci = crate::base64_decode(secret).unwrap_or_else(|| secret.as_bytes().to_vec());
    let diharapkan = format!("HMAC {}", base64_encode(&hmac_sha256_bytes(&kunci, badan)));
    if banding_konstan(header.trim().as_bytes(), diharapkan.as_bytes()) {
        Ok(())
    } else {
        Err("Tanda tangan outgoing webhook Teams tidak cocok; permintaan ditolak.".into())
    }
}

// ================= Nextcloud Talk =================

/// Nextcloud Talk lewat OCS API dengan app password:
/// NEXTCLOUD_BASE_URL + NEXTCLOUD_USER + NEXTCLOUD_APP_PASSWORD.
/// Tujuan kirim adalah token percakapan Talk. Bot webhook Talk
/// diverifikasi dengan NEXTCLOUD_BOT_SECRET bila terisi
/// (`verifikasi_tanda_tangan_nextcloud_talk`).
pub struct NextcloudTalk {
    base_url: String,
    user: String,
    app_password: String,
    bot_secret: Option<String>,
}

impl fmt::Debug for NextcloudTalk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NextcloudTalk")
            .field("base_url", &self.base_url)
            .field("user", &self.user)
            .field("app_password", &"***")
            .field("bot_secret", &self.bot_secret.as_ref().map(|_| "***"))
            .finish()
    }
}

impl NextcloudTalk {
    pub fn baru(
        base_url: impl Into<String>,
        user: impl Into<String>,
        app_password: impl Into<String>,
    ) -> Hasil<Self> {
        Ok(Self {
            base_url: url_valid("NEXTCLOUD_BASE_URL", &base_url.into())?,
            user: user.into(),
            app_password: pastikan_token("Nextcloud Talk", &app_password.into())?,
            bot_secret: None,
        })
    }
    pub fn dari_env() -> Hasil<Self> {
        let mut talk = Self::baru(
            env_wajib("NEXTCLOUD_BASE_URL")?,
            env_wajib("NEXTCLOUD_USER")?,
            env_wajib("NEXTCLOUD_APP_PASSWORD")?,
        )?;
        talk.bot_secret = env_opsional("NEXTCLOUD_BOT_SECRET");
        Ok(talk)
    }
    pub fn dengan_bot_secret(mut self, secret: impl Into<String>) -> Self {
        self.bot_secret = Some(secret.into());
        self
    }
    pub fn bot_secret(&self) -> Option<&str> {
        self.bot_secret.as_deref()
    }
    fn auth(&self) -> String {
        format!(
            "Basic {}",
            base64_encode(format!("{}:{}", self.user, self.app_password).as_bytes())
        )
    }
}

impl Kanal for NextcloudTalk {
    fn nama(&self) -> &str {
        "nextcloud-talk"
    }
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        pastikan_teks("Nextcloud Talk", teks, 32000)?;
        let token = tujuan.trim();
        if token.is_empty() || token.chars().any(char::is_whitespace) {
            return Err(format!("Token percakapan Talk tidak valid: {tujuan:?}."));
        }
        let hasil = agen(&self.base_url)
            .post(&format!(
                "{}/ocs/v2.php/apps/spreed/api/v1/chat/{}",
                self.base_url,
                persen_encode(token)
            ))
            .set("Authorization", &self.auth())
            .set("OCS-APIRequest", "true")
            .set("Accept", "application/json")
            .send_form(&[("message", teks)]);
        let v = tangani_respons("Nextcloud Talk", hasil, Some(&self.app_password))?;
        Ok(v.get("ocs")
            .and_then(|o| o.get("data"))
            .and_then(|d| d.get("id"))
            .and_then(id_ke_string)
            .unwrap_or_else(|| format!("nextcloud-talk:{token}")))
    }
    fn uji(&self) -> Hasil<String> {
        let hasil = agen(&self.base_url)
            .get(&format!(
                "{}/ocs/v2.php/cloud/user?format=json",
                self.base_url
            ))
            .set("Authorization", &self.auth())
            .set("OCS-APIRequest", "true")
            .call();
        let v = tangani_respons("Nextcloud Talk", hasil, Some(&self.app_password))?;
        let nama = v
            .get("ocs")
            .and_then(|o| o.get("data"))
            .and_then(|d| d.get("id"))
            .and_then(Value::as_str)
            .unwrap_or(&self.user);
        Ok(format!("Nextcloud Talk sebagai {nama} di {}", self.base_url))
    }
}

/// Urai payload bot webhook Talk (bentuk ActivityStreams-ish):
/// {type:"Create", actor:{name}, object:{content, id}, target:{id}}.
pub fn urai_webhook_nextcloud_talk(v: &Value) -> Hasil<Option<PesanMasuk>> {
    let object = match v.get("object") {
        Some(o) => o,
        None => return Ok(None),
    };
    // content bisa string JSON {"message":"..."} atau teks polos.
    let mentah = object.get("content").and_then(Value::as_str).unwrap_or_default();
    let teks = serde_json::from_str::<Value>(mentah)
        .ok()
        .and_then(|c| c.get("message").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_else(|| mentah.to_string());
    if teks.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(PesanMasuk {
        kanal: "nextcloud-talk".into(),
        pengirim: v
            .get("actor")
            .and_then(|a| a.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("tidak diketahui")
            .to_string(),
        chat_id: v
            .get("target")
            .and_then(|t| t.get("id"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        teks,
        id: object.get("id").and_then(id_ke_string).unwrap_or_default(),

        lampiran: Vec::new(),
    }))
}

/// Verifikasi tanda tangan bot webhook Talk: header
/// X-Nextcloud-Talk-Signature = heks HMAC-SHA256(secret, random+badan),
/// X-Nextcloud-Talk-Random = random-nya (pola TS signature.ts).
pub fn verifikasi_tanda_tangan_nextcloud_talk(
    secret: &str,
    random: Option<&str>,
    badan: &[u8],
    header: Option<&str>,
) -> Hasil<()> {
    if secret.is_empty() {
        return Err("Bot secret Nextcloud Talk kosong; tanda tangan tidak bisa diverifikasi.".into());
    }
    let random = random.ok_or_else(|| "Permintaan Talk tanpa header X-Nextcloud-Talk-Random.".to_string())?;
    let header = header.ok_or_else(|| "Permintaan Talk tanpa header X-Nextcloud-Talk-Signature.".to_string())?;
    let mut data = random.as_bytes().to_vec();
    data.extend_from_slice(badan);
    let diharapkan = hmac_sha256_hex(secret.as_bytes(), &data);
    if banding_konstan(header.trim().to_ascii_lowercase().as_bytes(), diharapkan.as_bytes()) {
        Ok(())
    } else {
        Err("Tanda tangan bot Nextcloud Talk tidak cocok; permintaan ditolak.".into())
    }
}

// ================= Synology Chat =================

/// Synology Chat lewat incoming webhook bot:
/// SYNOLOGY_CHAT_BASE_URL (mis. https://nas.contoh:5001) +
/// SYNOLOGY_CHAT_TOKEN. Tujuan diabaikan (channel dari konfigurasi bot).
pub struct SynologyChat {
    base_url: String,
    token: String,
}

impl fmt::Debug for SynologyChat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SynologyChat")
            .field("base_url", &self.base_url)
            .field("token", &"***")
            .finish()
    }
}

impl SynologyChat {
    pub fn baru(base_url: impl Into<String>, token: impl Into<String>) -> Hasil<Self> {
        Ok(Self {
            base_url: url_valid("SYNOLOGY_CHAT_BASE_URL", &base_url.into())?,
            token: pastikan_token("Synology Chat", &token.into())?,
        })
    }
    pub fn dari_env() -> Hasil<Self> {
        Self::baru(
            env_wajib("SYNOLOGY_CHAT_BASE_URL")?,
            env_wajib("SYNOLOGY_CHAT_TOKEN")?,
        )
    }
}

impl Kanal for SynologyChat {
    fn nama(&self) -> &str {
        "synology-chat"
    }
    fn kirim(&self, _tujuan: &str, teks: &str) -> Hasil<String> {
        pastikan_teks("Synology Chat", teks, 10000)?;
        let url = format!(
            "{}/webapi/entry.cgi?api=SYNO.Chat.External&method=incoming&version=2&token={}",
            self.base_url,
            persen_encode(&self.token)
        );
        let payload = form_encode(&[("payload", &json!({ "text": teks }).to_string())]);
        let hasil = agen(&url)
            .post(&url)
            .set("Content-Type", "application/x-www-form-urlencoded")
            .send_string(&payload);
        let v = tangani_respons("Synology Chat", hasil, Some(&self.token))?;
        if v.get("success").and_then(Value::as_bool) == Some(false) {
            return Err(format!(
                "Synology Chat menolak permintaan: {}",
                v.get("error")
                    .map(|e| e.to_string())
                    .unwrap_or_else(|| "tanpa keterangan".into())
            ));
        }
        Ok("synology-chat:terkirim".into())
    }
    fn uji(&self) -> Hasil<String> {
        Ok(format!(
            "Synology Chat siap kirim ke {} (tanpa kirim uji)",
            self.base_url
        ))
    }
}

/// Urai outgoing webhook Synology Chat (form): user_name, text, channel_id.
pub fn urai_webhook_synology_chat(badan: &[u8]) -> Hasil<PesanMasuk> {
    let form = urai_form(&String::from_utf8_lossy(badan));
    let ambil = |kunci: &str| {
        form.iter()
            .find(|(k, _)| k == kunci)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let teks = ambil("text");
    if teks.trim().is_empty() {
        return Err("Payload outgoing webhook Synology Chat tanpa text.".into());
    }
    Ok(PesanMasuk {
        kanal: "synology-chat".into(),
        pengirim: {
            let u = ambil("user_name");
            if u.is_empty() { "tidak diketahui".into() } else { u }
        },
        chat_id: ambil("channel_id"),
        teks,
        id: ambil("post_id"),

        lampiran: Vec::new(),
    })
}

// ================= Twitch =================

/// Twitch lewat Helix Send Chat Message:
/// TWITCH_CLIENT_ID + TWITCH_ACCESS_TOKEN + TWITCH_SENDER_ID;
/// tujuan kirim adalah broadcaster_id. Terima lewat EventSub webhook
/// `channel.chat.message` (verifikasi tanda tangan didukung);
/// koneksi chat IRC/WebSocket Twitch tidak diimplementasikan.
pub struct Twitch {
    client_id: String,
    access_token: String,
    sender_id: String,
    base_url: String,
}

impl fmt::Debug for Twitch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Twitch")
            .field("client_id", &self.client_id)
            .field("access_token", &"***")
            .field("sender_id", &self.sender_id)
            .finish()
    }
}

impl Twitch {
    pub fn baru(
        client_id: impl Into<String>,
        access_token: impl Into<String>,
        sender_id: impl Into<String>,
    ) -> Hasil<Self> {
        Ok(Self {
            client_id: client_id.into(),
            access_token: pastikan_token("Twitch", &access_token.into())?,
            sender_id: sender_id.into(),
            base_url: "https://api.twitch.tv".into(),
        })
    }
    pub fn dari_env() -> Hasil<Self> {
        Self::baru(
            env_wajib("TWITCH_CLIENT_ID")?,
            env_wajib("TWITCH_ACCESS_TOKEN")?,
            env_wajib("TWITCH_SENDER_ID")?,
        )
    }
    pub fn dengan_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }
}

impl Kanal for Twitch {
    fn nama(&self) -> &str {
        "twitch"
    }
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        pastikan_teks("Twitch", teks, 500)?;
        let broadcaster = tujuan.trim();
        if broadcaster.is_empty() || !broadcaster.chars().all(|c| c.is_ascii_digit()) {
            return Err(format!(
                "broadcaster_id Twitch tidak valid: {tujuan:?} (harus angka)."
            ));
        }
        let v = post_json(
            "Twitch",
            &format!("{}/helix/chat/messages", self.base_url),
            &[
                ("Client-Id", self.client_id.clone()),
                ("Authorization", format!("Bearer {}", self.access_token)),
            ],
            json!({
                "broadcaster_id": broadcaster,
                "sender_id": self.sender_id,
                "message": teks,
            }),
            Some(&self.access_token),
        )?;
        let data = v
            .get("data")
            .and_then(Value::as_array)
            .and_then(|a| a.first());
        if let Some(drop) = data.and_then(|d| d.get("drop_reason")) {
            if !drop.is_null() {
                return Err(format!("Twitch membuang pesan chat: {drop}"));
            }
        }
        Ok(data
            .and_then(|d| d.get("message_id"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| format!("twitch:{broadcaster}")))
    }
    fn uji(&self) -> Hasil<String> {
        Ok(format!(
            "Twitch siap kirim sebagai sender {} (token tidak diuji ke API)",
            self.sender_id
        ))
    }
}

/// Verifikasi tanda tangan EventSub: header Twitch-Eventsub-Message-Signature
/// = "sha256=" + HMAC(secret, message_id + timestamp + badan).
pub fn verifikasi_tanda_tangan_twitch(
    secret: &str,
    message_id: Option<&str>,
    timestamp: Option<&str>,
    badan: &[u8],
    header: Option<&str>,
) -> Hasil<()> {
    let (id, ts, header) = match (message_id, timestamp, header) {
        (Some(i), Some(t), Some(h)) => (i, t, h),
        _ => return Err("Header EventSub Twitch tidak lengkap.".into()),
    };
    let mut data = format!("{id}{ts}").into_bytes();
    data.extend_from_slice(badan);
    let diharapkan = format!("sha256={}", hmac_sha256_hex(secret.as_bytes(), &data));
    if banding_konstan(header.trim().as_bytes(), diharapkan.as_bytes()) {
        Ok(())
    } else {
        Err("Tanda tangan EventSub Twitch tidak cocok; permintaan ditolak.".into())
    }
}

/// Urai EventSub: challenge verifikasi atau channel.chat.message.
#[derive(Debug, Clone, PartialEq)]
pub enum PeristiwaTwitch {
    Tantangan(String),
    Pesan(PesanMasuk),
    Abaikan,
}

pub fn urai_event_twitch(v: &Value) -> Hasil<PeristiwaTwitch> {
    if let Some(challenge) = v.get("challenge").and_then(Value::as_str) {
        return Ok(PeristiwaTwitch::Tantangan(challenge.to_string()));
    }
    let event = match v.get("event") {
        Some(e) => e,
        None => return Ok(PeristiwaTwitch::Abaikan),
    };
    let teks = event
        .get("message")
        .and_then(|m| m.get("text"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    if teks.is_empty() {
        return Ok(PeristiwaTwitch::Abaikan);
    }
    Ok(PeristiwaTwitch::Pesan(PesanMasuk {
        kanal: "twitch".into(),
        pengirim: event
            .get("chatter_user_name")
            .and_then(Value::as_str)
            .unwrap_or("tidak diketahui")
            .to_string(),
        chat_id: event
            .get("broadcaster_user_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        teks: teks.to_string(),
        id: event
            .get("message_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),

        lampiran: Vec::new(),
    }))
}

// ================= Zalo =================

/// Zalo Official Account: ZALO_OA_ACCESS_TOKEN, tujuan = user_id OA.
/// Refresh token OA tidak diurus di sini. Zalo user (zalouser, sesi
/// pribadi tidak resmi) TIDAK diimplementasikan.
pub struct Zalo {
    access_token: String,
    base_url: String,
}

impl fmt::Debug for Zalo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Zalo")
            .field("access_token", &"***")
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl Zalo {
    pub fn baru(access_token: impl Into<String>) -> Hasil<Self> {
        Ok(Self {
            access_token: pastikan_token("Zalo", &access_token.into())?,
            base_url: "https://openapi.zalo.me".into(),
        })
    }
    pub fn dari_env() -> Hasil<Self> {
        Self::baru(env_wajib("ZALO_OA_ACCESS_TOKEN")?)
    }
    pub fn dengan_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }
}

impl Kanal for Zalo {
    fn nama(&self) -> &str {
        "zalo"
    }
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        pastikan_teks("Zalo", teks, 2000)?;
        if tujuan.trim().is_empty() {
            return Err("user_id Zalo kosong.".into());
        }
        let v = post_json(
            "Zalo",
            &format!("{}/v3.0/oa/message/cs", self.base_url),
            &[("access_token", self.access_token.clone())],
            json!({
                "recipient": { "user_id": tujuan.trim() },
                "message": { "text": teks },
            }),
            Some(&self.access_token),
        )?;
        if let Some(kode) = v.get("error").and_then(Value::as_i64) {
            if kode != 0 {
                return Err(format!(
                    "Zalo menolak permintaan: {} (kode {kode})",
                    v.get("message").and_then(Value::as_str).unwrap_or("")
                ));
            }
        }
        Ok(v.get("data")
            .and_then(|d| d.get("message_id"))
            .and_then(id_ke_string)
            .unwrap_or_else(|| format!("zalo:{tujuan}")))
    }
    fn uji(&self) -> Hasil<String> {
        Ok("Zalo OA siap kirim (access token terisi, tidak diuji ke API)".into())
    }
}

/// Urai webhook Zalo OA event user_send_text.
pub fn urai_webhook_zalo(v: &Value) -> Hasil<Option<PesanMasuk>> {
    if v.get("event_name").and_then(Value::as_str) != Some("user_send_text") {
        return Ok(None);
    }
    let teks = v
        .get("message")
        .and_then(|m| m.get("text"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    if teks.is_empty() {
        return Ok(None);
    }
    let pengirim = v
        .get("sender")
        .and_then(|s| s.get("id"))
        .and_then(id_ke_string)
        .unwrap_or_default();
    Ok(Some(PesanMasuk {
        kanal: "zalo".into(),
        chat_id: pengirim.clone(),
        pengirim,
        teks: teks.to_string(),
        id: v
            .get("message")
            .and_then(|m| m.get("msg_id"))
            .and_then(id_ke_string)
            .unwrap_or_default(),

        lampiran: Vec::new(),
    }))
}

// ================= SMS (Twilio) =================

/// SMS lewat Twilio: TWILIO_ACCOUNT_SID + TWILIO_AUTH_TOKEN +
/// TWILIO_FROM_NUMBER. Penyedia SMS lain tidak diimplementasikan;
/// biaya per SMS ditanggung akun Twilio pemanggil.
pub struct Sms {
    account_sid: String,
    auth_token: String,
    from_number: String,
    base_url: String,
}

impl fmt::Debug for Sms {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sms")
            .field("account_sid", &self.account_sid)
            .field("auth_token", &"***")
            .field("from_number", &self.from_number)
            .finish()
    }
}

impl Sms {
    pub fn baru(
        account_sid: impl Into<String>,
        auth_token: impl Into<String>,
        from_number: impl Into<String>,
    ) -> Hasil<Self> {
        Ok(Self {
            account_sid: account_sid.into(),
            auth_token: pastikan_token("SMS/Twilio", &auth_token.into())?,
            from_number: from_number.into(),
            base_url: "https://api.twilio.com".into(),
        })
    }
    pub fn dari_env() -> Hasil<Self> {
        Self::baru(
            env_wajib("TWILIO_ACCOUNT_SID")?,
            env_wajib("TWILIO_AUTH_TOKEN")?,
            env_wajib("TWILIO_FROM_NUMBER")?,
        )
    }
    pub fn dengan_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }
}

impl Kanal for Sms {
    fn nama(&self) -> &str {
        "sms"
    }
    /// `tujuan` nomor E.164, mis. +62812...
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        pastikan_teks("SMS", teks, 1600)?;
        let tujuan = tujuan.trim();
        if !tujuan.starts_with('+') || !tujuan[1..].chars().all(|c| c.is_ascii_digit()) {
            return Err(format!(
                "Nomor tujuan SMS tidak valid: {tujuan:?} (pakai E.164, mis. +62812...)."
            ));
        }
        let auth = format!(
            "Basic {}",
            base64_encode(format!("{}:{}", self.account_sid, self.auth_token).as_bytes())
        );
        let hasil = agen(&self.base_url)
            .post(&format!(
                "{}/2010-04-01/Accounts/{}/Messages.json",
                self.base_url,
                persen_encode(&self.account_sid)
            ))
            .set("Authorization", &auth)
            .send_form(&[("To", tujuan), ("From", &self.from_number), ("Body", teks)]);
        let v = tangani_respons("SMS/Twilio", hasil, Some(&self.auth_token))?;
        v.get("sid")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| "Respons Twilio tanpa sid pesan.".to_string())
    }
    fn uji(&self) -> Hasil<String> {
        Ok(format!(
            "SMS/Twilio siap kirim dari {} (tidak mengirim SMS uji)",
            self.from_number
        ))
    }
}

/// Urai webhook SMS Twilio (form): From, Body, MessageSid.
/// Validasi tanda tangan: `verifikasi_tanda_tangan_twilio`.
pub fn urai_webhook_sms(badan: &[u8]) -> Hasil<PesanMasuk> {
    let form = urai_form(&String::from_utf8_lossy(badan));
    let ambil = |kunci: &str| {
        form.iter()
            .find(|(k, _)| k == kunci)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let teks = ambil("Body");
    if teks.trim().is_empty() {
        return Err("Payload webhook SMS tanpa Body.".into());
    }
    let pengirim = ambil("From");
    Ok(PesanMasuk {
        kanal: "sms".into(),
        chat_id: pengirim.clone(),
        pengirim,
        teks,
        id: ambil("MessageSid"),

        lampiran: Vec::new(),
    })
}

/// Verifikasi X-Twilio-Signature: base64(HMAC-SHA1(auth_token,
/// url + pasangan form terurut kunci sebagai kunci+nilai)).
/// `url` harus URL publik persis yang didaftarkan di Twilio
/// (termasuk query bila ada), sama seperti pola TS sms/twilio.ts.
pub fn verifikasi_tanda_tangan_twilio(
    auth_token: &str,
    url: &str,
    form: &[(String, String)],
    header: Option<&str>,
) -> Hasil<()> {
    if auth_token.is_empty() || url.is_empty() {
        return Err("Auth token/URL Twilio kosong; tanda tangan tidak bisa diverifikasi.".into());
    }
    let header = header.ok_or_else(|| "Permintaan Twilio tanpa header X-Twilio-Signature.".to_string())?;
    let mut terurut: Vec<&(String, String)> = form.iter().collect();
    terurut.sort_by(|a, b| a.0.cmp(&b.0));
    let mut data = url.to_string();
    for (kunci, nilai) in terurut {
        data.push_str(kunci);
        data.push_str(nilai);
    }
    let diharapkan = base64_encode(&hmac_sha1_bytes(auth_token.as_bytes(), data.as_bytes()));
    if banding_konstan(header.trim().as_bytes(), diharapkan.as_bytes()) {
        Ok(())
    } else {
        Err("Tanda tangan X-Twilio-Signature tidak cocok; permintaan ditolak.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_mock;

    #[test]
    fn urai_webhook_ekstra() {
        let teams = urai_webhook_msteams(&json!({
            "text":"halo","from":{"name":"Emman"},
            "conversation":{"id":"conv1"},"id":"m1"})).unwrap();
        assert_eq!(teams.chat_id, "conv1");

        let talk = urai_webhook_nextcloud_talk(&json!({
            "actor":{"name":"Emman"},"target":{"id":"tok1"},
            "object":{"id":7,"content":"{\"message\":\"halo talk\"}"}}))
        .unwrap()
        .unwrap();
        assert_eq!(talk.teks, "halo talk");
        assert_eq!(talk.chat_id, "tok1");

        let syno = urai_webhook_synology_chat(b"user_name=emman&text=halo&channel_id=3").unwrap();
        assert_eq!(syno.pengirim, "emman");

        let zalo = urai_webhook_zalo(&json!({
            "event_name":"user_send_text","sender":{"id":"u1"},
            "message":{"text":"halo","msg_id":"z1"}}))
        .unwrap()
        .unwrap();
        assert_eq!(zalo.chat_id, "u1");
        assert!(urai_webhook_zalo(&json!({"event_name":"follow"})).unwrap().is_none());

        let sms = urai_webhook_sms(b"From=%2B62812&Body=halo&MessageSid=SM1").unwrap();
        assert_eq!(sms.pengirim, "+62812");
        assert_eq!(sms.id, "SM1");
    }

    #[test]
    fn tanda_tangan_twitch_dan_teams() {
        let badan = br#"{"event":{}}"#;
        let tanda = format!(
            "sha256={}",
            hmac_sha256_hex(b"rahasia", &[b"id1ts1".as_slice(), badan].concat())
        );
        assert!(verifikasi_tanda_tangan_twitch(
            "rahasia",
            Some("id1"),
            Some("ts1"),
            badan,
            Some(&tanda)
        )
        .is_ok());
        assert!(verifikasi_tanda_tangan_twitch(
            "rahasia",
            Some("id1"),
            Some("ts1"),
            badan,
            Some("sha256=salah")
        )
        .is_err());

        // Secret Teams base64 dari "rahasia".
        let secret_b64 = base64_encode(b"rahasia");
        let header = format!(
            "HMAC {}",
            base64_encode(&hmac_sha256_bytes(b"rahasia", badan))
        );
        assert!(verifikasi_hmac_msteams(&secret_b64, badan, Some(&header)).is_ok());
        assert!(verifikasi_hmac_msteams(&secret_b64, badan, Some("HMAC salah")).is_err());
    }

    #[test]
    fn kirim_ekstra_lewat_mock() {
        // Twitch
        let (base, pegangan) = server_mock(1, |_| {
            (200, r#"{"data":[{"message_id":"tm1","is_sent":true}]}"#.to_string())
        });
        let twitch = Twitch::baru("cid", "token", "111")
            .unwrap()
            .dengan_base_url(base);
        assert_eq!(twitch.kirim("222", "halo").unwrap(), "tm1");
        assert!(twitch.kirim("bukan-angka", "halo").is_err());
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[0].contains("/helix/chat/messages"));
        assert!(permintaan[0].contains("Client-Id: cid"));

        // Zalo
        let (base, pegangan) = server_mock(1, |_| {
            (200, r#"{"error":0,"data":{"message_id":"z9"}}"#.to_string())
        });
        let zalo = Zalo::baru("token").unwrap().dengan_base_url(base);
        assert_eq!(zalo.kirim("u1", "halo").unwrap(), "z9");
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[0].contains("/v3.0/oa/message/cs"));

        // SMS/Twilio
        let (base, pegangan) = server_mock(1, |_| {
            (201, r#"{"sid":"SM9"}"#.to_string())
        });
        let sms = Sms::baru("AC1", "token", "+15550001")
            .unwrap()
            .dengan_base_url(base);
        assert_eq!(sms.kirim("+62812", "halo").unwrap(), "SM9");
        assert!(sms.kirim("0812", "halo").is_err());
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[0].contains("/Accounts/AC1/Messages.json"));
    }

    #[test]
    fn tanda_tangan_nextcloud_dan_twilio() {
        let badan = br#"{"type":"Create"}"#;
        let tanda = hmac_sha256_hex(b"bot-secret", &[b"acak123".as_slice(), badan].concat());
        assert!(verifikasi_tanda_tangan_nextcloud_talk(
            "bot-secret", Some("acak123"), badan, Some(&tanda)
        )
        .is_ok());
        assert!(verifikasi_tanda_tangan_nextcloud_talk(
            "bot-secret", Some("acak123"), badan, Some("salah")
        )
        .is_err());
        assert!(verifikasi_tanda_tangan_nextcloud_talk(
            "bot-secret", None, badan, Some(&tanda)
        )
        .is_err());

        let form = vec![
            ("From".to_string(), "+62812".to_string()),
            ("Body".to_string(), "halo".to_string()),
        ];
        let url = "https://contoh.id/webhook/sms";
        // Urutan form tidak penting; yang ditandatangani urutan kunci.
        let data = format!("{url}BodyhaloFrom+62812");
        let tanda = base64_encode(&hmac_sha1_bytes(b"auth-token", data.as_bytes()));
        assert!(verifikasi_tanda_tangan_twilio("auth-token", url, &form, Some(&tanda)).is_ok());
        assert!(verifikasi_tanda_tangan_twilio("auth-token", url, &form, Some("salah")).is_err());
        assert!(verifikasi_tanda_tangan_twilio("auth-token", url, &form, None).is_err());
    }
}

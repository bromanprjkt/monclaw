//! Kanal Slack lewat Web API (https://slack.com/api) dan Events API.
//! Token bot dari SLACK_BOT_TOKEN (xoxb-...), signing secret untuk
//! verifikasi Events API dari SLACK_SIGNING_SECRET.
//!
//! Catatan jujur: menerima pesan butuh Events API yang menunjuk ke URL
//! HTTPS publik (atau Socket Mode, yang belum didukung di sini);
//! [`tangani_permintaan_events_slack`] melayani bentuk HTTP-nya di atas
//! server webhook mini crate ini, jadi taruh di belakang proxy TLS.

use crate::server_http::{PermintaanHttp, ResponsHttp};
use crate::{
    agen, banding_konstan, env_wajib, hmac_sha256_hex, pastikan_teks, pastikan_token,
    tangani_respons, Kanal, PenanganPesan, PesanMasuk,
};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fmt;

const LAYANAN: &str = "Slack";
/// Batas praktis chat.postMessage (Slack memotong sekitar 40 ribu).
const BATAS_TEKS: usize = 40000;

pub struct Slack {
    token: String,
    signing_secret: Option<String>,
    base_url: String,
}

impl fmt::Debug for Slack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Slack")
            .field("token", &"***")
            .field("signing_secret", &self.signing_secret.as_ref().map(|_| "***"))
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl Slack {
    pub fn baru(token: impl Into<String>) -> Hasil<Self> {
        Ok(Self {
            token: pastikan_token(LAYANAN, &token.into())?,
            signing_secret: None,
            base_url: "https://slack.com/api".into(),
        })
    }

    pub fn dari_env() -> Hasil<Self> {
        let mut slack = Self::baru(env_wajib("SLACK_BOT_TOKEN")?)?;
        slack.signing_secret = std::env::var("SLACK_SIGNING_SECRET")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        Ok(slack)
    }

    pub fn dengan_signing_secret(mut self, secret: impl Into<String>) -> Self {
        self.signing_secret = Some(secret.into());
        self
    }

    pub fn dengan_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }

    fn panggil(&self, metode: &str, payload: Option<Value>) -> Hasil<Value> {
        let url = format!("{}/{metode}", self.base_url);
        let req = agen(&url)
            .post(&url)
            .set("Authorization", &format!("Bearer {}", self.token));
        let hasil = match payload {
            Some(p) => req
                .set("Content-Type", "application/json; charset=utf-8")
                .send_json(p),
            None => req.call(),
        };
        let v = tangani_respons(LAYANAN, hasil, Some(&self.token))?;
        periksa_galat_slack(&v)?;
        Ok(v)
    }
}

impl Kanal for Slack {
    fn nama(&self) -> &str {
        "slack"
    }

    /// `tujuan` adalah channel id Slack (mis. "C0123ABC") atau user id
    /// untuk DM bila bot boleh membuka percakapan.
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        let payload = buat_payload_kirim_slack(tujuan, teks)?;
        let v = self.panggil("chat.postMessage", Some(payload))?;
        urai_kirim_slack(&v)
    }

    fn uji(&self) -> Hasil<String> {
        let v = self.panggil("auth.test", None)?;
        urai_auth_test_slack(&v)
    }
}

// ---------- Fungsi murni (tanpa jaringan) ----------

pub fn buat_payload_kirim_slack(channel: &str, teks: &str) -> Hasil<Value> {
    pastikan_teks(LAYANAN, teks, BATAS_TEKS)?;
    let channel = channel.trim();
    if channel.is_empty() || channel.chars().any(|c| c.is_whitespace()) {
        return Err(format!(
            "Channel Slack tidak valid: {channel:?} (pakai channel id, mis. C0123ABC)."
        ));
    }
    Ok(json!({ "channel": channel, "text": teks }))
}

/// Slack selalu HTTP 200; kegagalan ditandai {ok:false, error:"..."}.
fn periksa_galat_slack(v: &Value) -> Hasil<()> {
    if v.get("ok").and_then(|x| x.as_bool()) == Some(false) {
        let galat = v
            .get("error")
            .and_then(|x| x.as_str())
            .unwrap_or("tanpa keterangan");
        return Err(format!("Slack menolak permintaan: {galat}"));
    }
    Ok(())
}

pub fn urai_kirim_slack(v: &Value) -> Hasil<String> {
    periksa_galat_slack(v)?;
    v.get("ts")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| {
            "Respons Slack tanpa ts pesan; pesan mungkin sudah terkirim, periksa channel tujuan sebelum mengirim ulang."
                .to_string()
        })
}

pub fn urai_auth_test_slack(v: &Value) -> Hasil<String> {
    periksa_galat_slack(v)?;
    let pengguna = v.get("user").and_then(|x| x.as_str());
    let tim = v.get("team").and_then(|x| x.as_str());
    match (pengguna, tim) {
        (Some(u), Some(t)) => Ok(format!("{u} di workspace {t}")),
        (Some(u), None) => Ok(u.to_string()),
        _ => Err("Respons auth.test Slack tanpa user/team.".into()),
    }
}

/// Verifikasi tanda tangan Events API: header X-Slack-Signature berisi
/// "v0=" + HMAC-SHA256(signing_secret, "v0:{timestamp}:{badan}"), dan
/// X-Slack-Request-Timestamp tidak boleh lebih dari 5 menit dari
/// `sekarang_unix` (anti replay).
pub fn verifikasi_tanda_tangan_slack(
    signing_secret: &str,
    timestamp: Option<&str>,
    badan: &[u8],
    header_tanda_tangan: Option<&str>,
    sekarang_unix: u64,
) -> Hasil<()> {
    if signing_secret.is_empty() {
        return Err("Signing secret Slack kosong; tanda tangan tidak bisa diverifikasi.".into());
    }
    let timestamp = timestamp
        .ok_or_else(|| "Permintaan Slack tanpa header X-Slack-Request-Timestamp.".to_string())?;
    let ts: u64 = timestamp.trim().parse().map_err(|_| {
        format!("X-Slack-Request-Timestamp Slack tidak valid: {timestamp:?}")
    })?;
    if sekarang_unix.abs_diff(ts) > 300 {
        return Err(
            "Timestamp permintaan Slack lebih dari 5 menit dari sekarang; ditolak (anti replay)."
                .into(),
        );
    }
    let header = header_tanda_tangan
        .ok_or_else(|| "Permintaan Slack tanpa header X-Slack-Signature.".to_string())?;
    let mut data = format!("v0:{timestamp}:").into_bytes();
    data.extend_from_slice(badan);
    let diharapkan = format!("v0={}", hmac_sha256_hex(signing_secret.as_bytes(), &data));
    if banding_konstan(
        header.trim().to_ascii_lowercase().as_bytes(),
        diharapkan.as_bytes(),
    ) {
        Ok(())
    } else {
        Err("Tanda tangan permintaan Slack tidak cocok; permintaan ditolak.".into())
    }
}

/// Hasil mengurai payload Events API.
#[derive(Debug, Clone, PartialEq)]
pub enum PeristiwaSlack {
    /// url_verification: kembalikan challenge apa adanya.
    Tantangan(String),
    Pesan(PesanMasuk),
    /// Event lain / pesan bot / subtype yang dilewati.
    Abaikan,
}

/// Urai payload Events API. Pesan dari bot (bot_id terisi, termasuk bot
/// sendiri) dan subtype selain kosong (edit, join, dll.) dilewati supaya
/// daemon tidak membalas dirinya sendiri.
pub fn urai_peristiwa_slack(v: &Value) -> Hasil<PeristiwaSlack> {
    match v.get("type").and_then(|x| x.as_str()) {
        Some("url_verification") => v
            .get("challenge")
            .and_then(|x| x.as_str())
            .map(|c| PeristiwaSlack::Tantangan(c.to_string()))
            .ok_or_else(|| "url_verification Slack tanpa challenge.".to_string()),
        Some("event_callback") => {
            let event = match v.get("event") {
                Some(e) => e,
                None => return Ok(PeristiwaSlack::Abaikan),
            };
            let jenis = event.get("type").and_then(|x| x.as_str()).unwrap_or("");
            if !matches!(jenis, "message" | "app_mention") {
                return Ok(PeristiwaSlack::Abaikan);
            }
            if event.get("bot_id").is_some() {
                return Ok(PeristiwaSlack::Abaikan);
            }
            if let Some(sub) = event.get("subtype").and_then(|x| x.as_str()) {
                if !sub.is_empty() {
                    return Ok(PeristiwaSlack::Abaikan);
                }
            }
            let teks = match event.get("text").and_then(|x| x.as_str()) {
                Some(t) if !t.is_empty() => t,
                _ => return Ok(PeristiwaSlack::Abaikan),
            };
            let channel = match event.get("channel").and_then(|x| x.as_str()) {
                Some(c) if !c.is_empty() => c,
                _ => return Ok(PeristiwaSlack::Abaikan),
            };
            Ok(PeristiwaSlack::Pesan(PesanMasuk {
                kanal: "slack".into(),
                pengirim: event
                    .get("user")
                    .and_then(|x| x.as_str())
                    .unwrap_or("tidak diketahui")
                    .to_string(),
                chat_id: channel.to_string(),
                teks: teks.to_string(),
                id: event
                    .get("ts")
                    .and_then(|x| x.as_str())
                    .unwrap_or_default()
                    .to_string(),

                lampiran: Vec::new(),
            }))
        }
        Some(lain) => Err(format!("Tipe payload Events API Slack tidak dikenal: {lain:?}")),
        None => Err("Payload Events API Slack tanpa type.".into()),
    }
}

/// Tangani satu permintaan HTTP Events API: verifikasi tanda tangan bila
/// signing secret diatur, jawab challenge, serahkan pesan ke penangan,
/// kirim balasan lewat chat.postMessage bila penangan memberi balasan.
pub fn tangani_permintaan_events_slack(
    slack: &Slack,
    permintaan: &PermintaanHttp,
    sekarang_unix: u64,
    penangan: &mut dyn PenanganPesan,
) -> ResponsHttp {
    if permintaan.metode != "POST" {
        return ResponsHttp::teks(405, "Events API Slack hanya menerima POST");
    }
    if let Some(secret) = &slack.signing_secret {
        if let Err(pesan) = verifikasi_tanda_tangan_slack(
            secret,
            permintaan.header("x-slack-request-timestamp"),
            &permintaan.badan,
            permintaan.header("x-slack-signature"),
            sekarang_unix,
        ) {
            return ResponsHttp::teks(403, pesan);
        }
    }
    let v: Value = match serde_json::from_slice(&permintaan.badan) {
        Ok(v) => v,
        Err(e) => return ResponsHttp::teks(400, format!("Badan Events API Slack bukan JSON: {e}")),
    };
    match urai_peristiwa_slack(&v) {
        Ok(PeristiwaSlack::Tantangan(challenge)) => {
            ResponsHttp::json(200, json!({ "challenge": challenge }).to_string())
        }
        Ok(PeristiwaSlack::Pesan(pesan)) => match penangan.tangani(&pesan) {
            Ok(Some(balasan)) => match slack.kirim(&pesan.chat_id, &balasan) {
                Ok(_) => ResponsHttp::kosong(200),
                Err(e) => ResponsHttp::teks(500, e),
            },
            Ok(None) => ResponsHttp::kosong(200),
            Err(e) => ResponsHttp::teks(500, e),
        },
        Ok(PeristiwaSlack::Abaikan) => ResponsHttp::kosong(200),
        Err(pesan) => ResponsHttp::teks(400, pesan),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_dan_urai_kirim_auth() {
        let p = buat_payload_kirim_slack("C0123ABC", "halo").unwrap();
        assert_eq!(p, json!({"channel": "C0123ABC", "text": "halo"}));
        assert!(buat_payload_kirim_slack("", "halo").is_err());
        assert!(buat_payload_kirim_slack("C 1", "halo").is_err());
        assert!(buat_payload_kirim_slack("C1", " ").is_err());

        let v = json!({"ok": true, "channel": "C1", "ts": "1700000000.000100"});
        assert_eq!(urai_kirim_slack(&v).unwrap(), "1700000000.000100");
        let galat = json!({"ok": false, "error": "channel_not_found"});
        let e = urai_kirim_slack(&galat).unwrap_err();
        assert!(e.contains("channel_not_found"), "{e}");

        let v = json!({"ok": true, "team": "MonClaw HQ", "user": "monclaw",
                       "team_id": "T1", "user_id": "U1"});
        assert_eq!(urai_auth_test_slack(&v).unwrap(), "monclaw di workspace MonClaw HQ");
        assert!(urai_auth_test_slack(&galat).is_err());
    }

    #[test]
    fn kirim_dan_uji_lewat_mock() {
        let (base, pegangan) = crate::server_mock(2, |permintaan| {
            if permintaan.contains("/chat.postMessage") {
                (200, r#"{"ok":true,"ts":"1700000000.000200"}"#.to_string())
            } else {
                (
                    200,
                    r#"{"ok":true,"team":"HQ","user":"monclaw"}"#.to_string(),
                )
            }
        });
        let slack = Slack::baru("xoxb-uji").unwrap().dengan_base_url(base);
        assert_eq!(slack.kirim("C0123ABC", "halo").unwrap(), "1700000000.000200");
        assert_eq!(slack.uji().unwrap(), "monclaw di workspace HQ");
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[0].contains("Bearer xoxb-uji"), "{}", permintaan[0]);
        assert!(permintaan[0].contains(r#""channel":"C0123ABC""#), "{}", permintaan[0]);
        assert!(permintaan[1].contains("/auth.test"), "{}", permintaan[1]);
        assert!(!format!("{slack:?}").contains("xoxb-uji"));
    }

    #[test]
    fn tanda_tangan_events() {
        let badan = br#"{"type":"event_callback"}"#;
        let ts = "1700000000";
        let mut data = format!("v0:{ts}:").into_bytes();
        data.extend_from_slice(badan);
        let tanda = format!("v0={}", hmac_sha256_hex(b"signing-secret", &data));
        assert!(verifikasi_tanda_tangan_slack(
            "signing-secret",
            Some(ts),
            badan,
            Some(&tanda),
            1700000100
        )
        .is_ok());
        // Replay lama ditolak walau tanda tangan benar.
        assert!(verifikasi_tanda_tangan_slack(
            "signing-secret",
            Some(ts),
            badan,
            Some(&tanda),
            1700001000
        )
        .is_err());
        assert!(verifikasi_tanda_tangan_slack(
            "salah",
            Some(ts),
            badan,
            Some(&tanda),
            1700000100
        )
        .is_err());
        assert!(verifikasi_tanda_tangan_slack("signing-secret", None, badan, Some(&tanda), 0).is_err());
    }

    #[test]
    fn urai_peristiwa_challenge_pesan_bot() {
        let v = json!({"type": "url_verification", "challenge": "abc123"});
        assert_eq!(
            urai_peristiwa_slack(&v).unwrap(),
            PeristiwaSlack::Tantangan("abc123".into())
        );
        let v = json!({
            "type": "event_callback", "event_id": "Ev1",
            "event": {"type": "message", "user": "U9", "channel": "C1",
                      "text": "halo mon", "ts": "1700000000.000100"}
        });
        match urai_peristiwa_slack(&v).unwrap() {
            PeristiwaSlack::Pesan(p) => {
                assert_eq!(p.kanal, "slack");
                assert_eq!(p.chat_id, "C1");
                assert_eq!(p.pengirim, "U9");
                assert_eq!(p.teks, "halo mon");
            }
            lain => panic!("harusnya pesan, dapat {lain:?}"),
        }
        // Pesan bot sendiri dan subtype edit dilewati.
        let v = json!({"type": "event_callback",
                       "event": {"type": "message", "bot_id": "B1", "channel": "C1",
                                 "text": "balasanku", "ts": "1"}});
        assert_eq!(urai_peristiwa_slack(&v).unwrap(), PeristiwaSlack::Abaikan);
        let v = json!({"type": "event_callback",
                       "event": {"type": "message", "subtype": "message_changed",
                                 "channel": "C1", "text": "x", "ts": "1"}});
        assert_eq!(urai_peristiwa_slack(&v).unwrap(), PeristiwaSlack::Abaikan);
        assert!(urai_peristiwa_slack(&json!({"type": "aneh"})).is_err());
    }

    #[test]
    fn tangani_permintaan_events_challenge_dan_tanda_salah() {
        let slack = Slack::baru("xoxb-uji")
            .unwrap()
            .dengan_signing_secret("signing-secret");
        let badan = r#"{"type":"url_verification","challenge":"xyz"}"#;
        let ts = "1700000000";
        let mut data = format!("v0:{ts}:").into_bytes();
        data.extend_from_slice(badan.as_bytes());
        let tanda = format!("v0={}", hmac_sha256_hex(b"signing-secret", &data));
        let permintaan = PermintaanHttp {
            metode: "POST".into(),
            jalur: "/slack/events".into(),
            kueri: String::new(),
            header: vec![
                ("x-slack-request-timestamp".into(), ts.into()),
                ("x-slack-signature".into(), tanda),
            ],
            badan: badan.as_bytes().to_vec(),
        };
        let mut penangan = |_: &PesanMasuk| Ok(None);
        let respons =
            tangani_permintaan_events_slack(&slack, &permintaan, 1700000000, &mut penangan);
        assert_eq!(respons.status, 200);
        assert!(String::from_utf8_lossy(&respons.badan).contains("xyz"));

        let mut rusak = permintaan.clone();
        rusak.header[1].1 = "v0=0000".into();
        let respons = tangani_permintaan_events_slack(&slack, &rusak, 1700000000, &mut penangan);
        assert_eq!(respons.status, 403);
    }
}

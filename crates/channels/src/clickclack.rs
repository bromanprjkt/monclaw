//! Kanal ClickClack lewat REST API bot (pola ekstensi TS
//! `http-client.ts`): `Authorization: Bearer token`,
//! POST /api/channels/:id/messages, POST /api/dms/:id/messages,
//! balasan thread POST /api/messages/:id/thread/replies, uji
//! GET /api/me, peristiwa GET /api/realtime/events.
//!
//! Env: CLICKCLACK_BASE_URL, CLICKCLACK_BOT_TOKEN (atau
//! CLICKCLACK_TOKEN), CLICKCLACK_WORKSPACE opsional (id/slug untuk
//! daftar channel & peristiwa).
//!
//! Menerima pesan: daemon persisten ([`ClickClack::jalankan_langganan`],
//! backlog REST + WebSocket realtime seperti gateway.ts) atau polling
//! peristiwa (`ambil_peristiwa`).
//! Batasan jujur: unggahan lampiran, menu perintah, dan discussions
//! terkelola tidak diimplementasikan.

use crate::{
    agen, env_opsional, env_wajib, id_ke_string, pastikan_teks, pastikan_token, persen_encode,
    tangani_respons, Kanal, PesanMasuk,
};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fmt;

const LAYANAN: &str = "ClickClack";

pub struct ClickClack {
    base_url: String,
    token: String,
    workspace: Option<String>,
}

impl fmt::Debug for ClickClack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClickClack")
            .field("base_url", &self.base_url)
            .field("token", &"***")
            .field("workspace", &self.workspace)
            .finish()
    }
}

impl ClickClack {
    pub fn baru(base_url: impl Into<String>, token: impl Into<String>) -> Hasil<Self> {
        let base_url = base_url.into().trim().trim_end_matches('/').to_string();
        if !base_url.starts_with("http://") && !base_url.starts_with("https://") {
            return Err(format!(
                "CLICKCLACK_BASE_URL tidak valid: {base_url:?} (harus http:// atau https://)."
            ));
        }
        Ok(Self {
            base_url,
            token: pastikan_token(LAYANAN, &token.into())?,
            workspace: None,
        })
    }
    pub fn dari_env() -> Hasil<Self> {
        let token = match env_opsional("CLICKCLACK_BOT_TOKEN").or_else(|| env_opsional("CLICKCLACK_TOKEN")) {
            Some(t) => t,
            None => return Err("Isi CLICKCLACK_BOT_TOKEN untuk kanal ClickClack.".into()),
        };
        let mut cc = Self::baru(env_wajib("CLICKCLACK_BASE_URL")?, token)?;
        cc.workspace = env_opsional("CLICKCLACK_WORKSPACE");
        Ok(cc)
    }
    pub fn dengan_workspace(mut self, workspace: impl Into<String>) -> Self {
        self.workspace = Some(workspace.into());
        self
    }

    fn minta(&self, metode: &str, jalur: &str, payload: Option<Value>) -> Hasil<Value> {
        let url = format!("{}{jalur}", self.base_url);
        let req = match metode {
            "GET" => agen(&url).get(&url),
            "PUT" => agen(&url).put(&url),
            _ => agen(&url).post(&url),
        }
        .set("Authorization", &format!("Bearer {}", self.token))
        .set("Accept", "application/json");
        let hasil = match payload {
            Some(p) => req.set("Content-Type", "application/json").send_json(p),
            None => req.call(),
        };
        tangani_respons(LAYANAN, hasil, Some(&self.token))
    }

    /// Daftar channel workspace (butuh workspace terisi).
    pub fn daftar_channel(&self) -> Hasil<Vec<(String, String)>> {
        let workspace = self
            .workspace
            .as_deref()
            .ok_or_else(|| "CLICKCLACK_WORKSPACE belum diisi.".to_string())?;
        let v = self.minta(
            "GET",
            &format!("/api/workspaces/{}/channels", persen_encode(workspace)),
            None,
        )?;
        Ok(v.get("channels")
            .and_then(Value::as_array)
            .map(|daftar| {
                daftar
                    .iter()
                    .filter_map(|c| {
                        Some((
                            c.get("id").and_then(id_ke_string)?,
                            c.get("name").and_then(Value::as_str).unwrap_or_default().to_string(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default())
    }

    /// Polling peristiwa realtime sesudah kursor (pengganti WS).
    pub fn ambil_peristiwa(&self, setelah_kursor: Option<&str>) -> Hasil<Vec<PesanMasuk>> {
        let workspace = self
            .workspace
            .as_deref()
            .ok_or_else(|| "CLICKCLACK_WORKSPACE belum diisi.".to_string())?;
        let mut jalur = format!(
            "/api/realtime/events?workspace_id={}",
            persen_encode(workspace)
        );
        if let Some(kursor) = setelah_kursor {
            jalur.push_str(&format!("&after_cursor={}", persen_encode(kursor)));
        }
        let v = self.minta("GET", &jalur, None)?;
        let mut hasil = Vec::new();
        if let Some(events) = v.get("events").and_then(Value::as_array) {
            for event in events {
                if let Some(pesan) = urai_event_clickclack(event)? {
                    hasil.push(pesan);
                }
            }
        }
        Ok(hasil)
    }
}

impl Kanal for ClickClack {
    fn nama(&self) -> &str {
        "clickclack"
    }
    /// `tujuan`: channel id, atau `channel:<id>`, `dm:<conversation_id>`,
    /// `thread:<message_id>`.
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        pastikan_teks(LAYANAN, teks, 32768)?;
        let jalur = jalur_kirim_clickclack(tujuan)?;
        let v = self.minta("POST", &jalur, Some(json!({ "body": teks })))?;
        v.get("message")
            .and_then(|m| m.get("id"))
            .and_then(id_ke_string)
            .ok_or_else(|| "Respons ClickClack tanpa message.id.".to_string())
    }
    fn uji(&self) -> Hasil<String> {
        let v = self.minta("GET", "/api/me", None)?;
        let user = v.get("user").unwrap_or(&v);
        let nama = user
            .get("display_name")
            .or_else(|| user.get("handle"))
            .or_else(|| user.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("bot");
        Ok(format!("ClickClack sebagai {nama} di {}", self.base_url))
    }
}

pub fn jalur_kirim_clickclack(tujuan: &str) -> Hasil<String> {
    let tujuan = tujuan.trim();
    let (jenis, id) = match tujuan.split_once(':') {
        Some(("channel", id)) => ("channels", id),
        Some(("dm", id)) => ("dms", id),
        Some(("thread", id)) => {
            let id = id.trim();
            if id.is_empty() || id.chars().any(char::is_whitespace) {
                return Err(format!("message id thread ClickClack tidak valid: {tujuan:?}."));
            }
            return Ok(format!("/api/messages/{}/thread/replies", persen_encode(id)));
        }
        _ => ("channels", tujuan),
    };
    let id = id.trim();
    if id.is_empty() || id.chars().any(char::is_whitespace) {
        return Err(format!(
            "Tujuan ClickClack tidak valid: {tujuan:?} (pakai channel id, dm:<id>, atau thread:<id>)."
        ));
    }
    Ok(format!("/api/{jenis}/{}/messages", persen_encode(id)))
}

/// Urai satu peristiwa realtime ClickClack. Pesan bisa berada di
/// `payload.message` atau langsung `payload` (bentuk pesan TS:
/// id, channel_id/direct_conversation_id, author_id, body).
pub fn urai_event_clickclack(event: &Value) -> Hasil<Option<PesanMasuk>> {
    let payload = event.get("payload").unwrap_or(event);
    let message = payload.get("message").unwrap_or(payload);
    let teks = message.get("body").and_then(Value::as_str).unwrap_or_default();
    if teks.trim().is_empty() {
        return Ok(None);
    }
    let channel_id = message.get("channel_id").and_then(id_ke_string);
    let dm_id = message.get("direct_conversation_id").and_then(id_ke_string);
    let chat_id = match (channel_id, dm_id) {
        (Some(id), _) => id,
        (None, Some(id)) => format!("dm:{id}"),
        _ => event.get("channel_id").and_then(id_ke_string).unwrap_or_default(),
    };
    let pengirim = message
        .get("author")
        .and_then(|a| a.get("display_name").or_else(|| a.get("handle")))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| message.get("author_id").and_then(id_ke_string))
        .unwrap_or_else(|| "tidak diketahui".into());
    Ok(Some(PesanMasuk {
        kanal: "clickclack".into(),
        pengirim,
        chat_id,
        teks: teks.to_string(),
        id: message.get("id").and_then(id_ke_string).unwrap_or_default(),

        lampiran: Vec::new(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_mock;

    #[test]
    fn jalur_dan_urai_event_clickclack() {
        assert_eq!(jalur_kirim_clickclack("chan1").unwrap(), "/api/channels/chan1/messages");
        assert_eq!(jalur_kirim_clickclack("dm:conv1").unwrap(), "/api/dms/conv1/messages");
        assert_eq!(
            jalur_kirim_clickclack("thread:msg1").unwrap(),
            "/api/messages/msg1/thread/replies"
        );
        assert!(jalur_kirim_clickclack(" ").is_err());

        let pesan = urai_event_clickclack(&json!({
            "id":"ev1","type":"message.created","channel_id":"chan1",
            "payload":{"message":{"id":"m1","channel_id":"chan1","author_id":"u1",
                "author":{"display_name":"Emman"},"body":"halo cc"}}
        }))
        .unwrap()
        .unwrap();
        assert_eq!(pesan.chat_id, "chan1");
        assert_eq!(pesan.pengirim, "Emman");
        assert_eq!(pesan.teks, "halo cc");
    }

    #[test]
    fn kirim_dan_uji_lewat_mock() {
        let (base, pegangan) = server_mock(2, |permintaan| {
            if permintaan.contains("/api/me") {
                (200, r#"{"user":{"id":"u9","display_name":"BotMon"}}"#.to_string())
            } else {
                (201, r#"{"message":{"id":"m9","body":"halo"}}"#.to_string())
            }
        });
        let cc = ClickClack::baru(base, "token-uji").unwrap();
        assert_eq!(cc.kirim("chan1", "halo").unwrap(), "m9");
        assert!(cc.uji().unwrap().contains("BotMon"));
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[0].contains("/api/channels/chan1/messages"));
        assert!(permintaan[0].contains(&format!("Bearer {}", "token-uji")), "{}", permintaan[0]);
        assert!(permintaan[0].contains(r#""body":"halo""#));
        assert!(!format!("{cc:?}").contains("token-uji"));
    }
}

// ---------- Daemon langganan realtime ----------

impl ClickClack {
    /// Satu halaman peristiwa mentah + kursor ekor (eventPage TS).
    pub fn ambil_halaman_peristiwa(
        &self,
        setelah_kursor: Option<&str>,
        batas: Option<usize>,
        sertakan_ekor: bool,
    ) -> Hasil<(Vec<Value>, Option<String>)> {
        let workspace = self
            .workspace
            .as_deref()
            .ok_or_else(|| "CLICKCLACK_WORKSPACE belum diisi.".to_string())?;
        let mut jalur = format!(
            "/api/realtime/events?workspace_id={}",
            persen_encode(workspace)
        );
        if let Some(kursor) = setelah_kursor.filter(|k| !k.is_empty()) {
            jalur.push_str(&format!("&after_cursor={}", persen_encode(kursor)));
        }
        if let Some(batas) = batas {
            jalur.push_str(&format!("&limit={batas}"));
        }
        if sertakan_ekor {
            jalur.push_str("&include_tail=true");
        }
        let v = self.minta("GET", &jalur, None)?;
        let peristiwa = v
            .get("events")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let ekor = v
            .get("tail_cursor")
            .and_then(Value::as_str)
            .map(str::to_string);
        Ok((peristiwa, ekor))
    }

    fn id_sendiri(&self) -> Option<String> {
        let v = self.minta("GET", "/api/me", None).ok()?;
        let user = v.get("user").unwrap_or(&v);
        user.get("id").and_then(id_ke_string)
    }

    /// Daemon persisten seperti gateway.ts: mulai dari kursor ekor
    /// (backlog lama dilewati), kuras backlog sesudah kursor, lalu
    /// WebSocket `/api/realtime/ws`; putus = sambung ulang dengan
    /// kuras backlog dulu. Balasan penangan dikirim ke channel/DM asal.
    /// Pesan dari bot sendiri dilewati.
    pub fn jalankan_langganan(
        &self,
        opsi: &crate::daemon::OpsiLangganan,
        berhenti: &std::sync::atomic::AtomicBool,
        penangan: &mut dyn crate::PenanganPesan,
    ) -> Hasil<usize> {
        let workspace = self
            .workspace
            .clone()
            .ok_or_else(|| "CLICKCLACK_WORKSPACE belum diisi.".to_string())?;
        let id_sendiri = self.id_sendiri();
        // Kursor awal = ekor, supaya daemon tidak memutar ulang sejarah.
        let (_, ekor) = self.ambil_halaman_peristiwa(None, None, true)?;
        let mut kursor = ekor.unwrap_or_default();
        let mut dedup = crate::daemon::DedupPesan::baru(4096);
        crate::daemon::jalankan_dengan_sambung_ulang("ClickClack", opsi, berhenti, |sudah| {
            let mut tertangani = 0usize;
            // 1) Kuras backlog sesudah kursor.
            loop {
                if crate::daemon::selesai(opsi, berhenti, sudah + tertangani) {
                    return Ok(tertangani);
                }
                let (peristiwa, _) =
                    self.ambil_halaman_peristiwa(Some(&kursor), Some(500), false)?;
                if peristiwa.is_empty() {
                    break;
                }
                for event in &peristiwa {
                    let kursor_event = event
                        .get("cursor")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    if kursor_event.is_empty() || kursor_event == kursor {
                        return Err(
                            "Backlog ClickClack memberi kursor tidak maju.".into()
                        );
                    }
                    if let Some(pesan) =
                        self.proses_peristiwa(event, id_sendiri.as_deref(), &mut dedup)?
                    {
                        if let Some(balasan) = penangan.tangani(&pesan)? {
                            self.kirim(&pesan.chat_id, &balasan)?;
                        }
                        tertangani += 1;
                    }
                    kursor = kursor_event.to_string();
                }
            }
            if crate::daemon::selesai(opsi, berhenti, sudah + tertangani) {
                return Ok(tertangani);
            }
            // 2) WebSocket realtime dari kursor terakhir.
            let dasar_ws = if let Some(sisa) = self.base_url.strip_prefix("https://") {
                format!("wss://{sisa}")
            } else if let Some(sisa) = self.base_url.strip_prefix("http://") {
                format!("ws://{sisa}")
            } else {
                self.base_url.clone()
            };
            let mut url = format!(
                "{dasar_ws}/api/realtime/ws?workspace_id={}",
                persen_encode(&workspace)
            );
            if !kursor.is_empty() {
                url.push_str(&format!("&after_cursor={}", persen_encode(&kursor)));
            }
            let (mut soket, _respons) = crate::sambung_websocket_dengan_header(
                &url,
                &[("Authorization", &format!("Bearer {}", self.token))],
            )
            .map_err(|e| crate::samarkan(&e, Some(&self.token)))?;
            crate::daemon::atur_timeout_ws(&mut soket, std::time::Duration::from_millis(500));
            loop {
                if crate::daemon::selesai(opsi, berhenti, sudah + tertangani) {
                    let _ = soket.close(None);
                    return Ok(tertangani);
                }
                let Some(teks) = crate::daemon::baca_frame_ws(&mut soket)? else {
                    continue;
                };
                let Ok(event) = serde_json::from_str::<Value>(&teks) else {
                    continue; // peristiwa rusak dilewati (gateway.ts)
                };
                if let Some(pesan) =
                    self.proses_peristiwa(&event, id_sendiri.as_deref(), &mut dedup)?
                {
                    if let Some(balasan) = penangan.tangani(&pesan)? {
                        self.kirim(&pesan.chat_id, &balasan)?;
                    }
                    tertangani += 1;
                }
                if let Some(k) = event.get("cursor").and_then(Value::as_str) {
                    if !k.is_empty() {
                        kursor = k.to_string();
                    }
                }
            }
        })
    }

    fn proses_peristiwa(
        &self,
        event: &Value,
        id_sendiri: Option<&str>,
        dedup: &mut crate::daemon::DedupPesan,
    ) -> Hasil<Option<PesanMasuk>> {
        let payload = event.get("payload").unwrap_or(event);
        let message = payload.get("message").unwrap_or(payload);
        if let (Some(sendiri), Some(penulis)) = (
            id_sendiri,
            message.get("author_id").and_then(id_ke_string),
        ) {
            if penulis == sendiri {
                return Ok(None);
            }
        }
        let Some(pesan) = urai_event_clickclack(event)? else {
            return Ok(None);
        };
        if !dedup.catat_bila_baru(&pesan.id) {
            return Ok(None);
        }
        Ok(Some(pesan))
    }
}

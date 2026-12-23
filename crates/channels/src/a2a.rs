//! Kanal A2A (Agent2Agent 1.0 JSON-RPC), pola ekstensi TS:
//! agent card publik di `/.well-known/agent-card.json`, RPC di
//! `POST /a2a/v1` dengan Bearer token per peer, metode `SendMessage`
//! (alias lama `message/send`) dan `GetTask` (alias `tasks/get`).
//! Streaming, push notification, pembatalan, dan kelanjutan task
//! tidak didukung — dibalas galat protokol yang sama seperti TS
//! (-32004/-32003), bukan diam-diam sukses.
//!
//! Env keluar: A2A_PEER_URL (endpoint RPC peer), A2A_PEER_TOKEN
//! opsional. Env masuk: A2A_INBOUND_TOKEN, A2A_ADVERTISED_URL,
//! A2A_NAME opsional.

use crate::server_http::{PermintaanHttp, ResponsHttp};
use crate::{
    acak_bytes, agen, banding_konstan, env_opsional, pastikan_teks, tangani_respons, Kanal,
    PenanganPesan, PesanMasuk,
};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;

const LAYANAN: &str = "A2A";

fn id_acak() -> String {
    let b = acak_bytes(16);
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-4{:01x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6] & 0x0f, b[7], (b[8] & 0x3f) | 0x80, b[9],
        b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

pub struct A2a {
    peer_url: Option<String>,
    peer_token: Option<String>,
    advertised_url: Option<String>,
    inbound_token: Option<String>,
    nama_agen: String,
}

impl fmt::Debug for A2a {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("A2a")
            .field("peer_url", &self.peer_url)
            .field("peer_token", &self.peer_token.as_ref().map(|_| "***"))
            .field("advertised_url", &self.advertised_url)
            .field("inbound_token", &self.inbound_token.as_ref().map(|_| "***"))
            .field("nama_agen", &self.nama_agen)
            .finish()
    }
}

impl A2a {
    pub fn baru(peer_url: impl Into<String>) -> Hasil<Self> {
        let peer_url = peer_url.into().trim().trim_end_matches('/').to_string();
        if !peer_url.starts_with("http://") && !peer_url.starts_with("https://") {
            return Err(format!("A2A_PEER_URL tidak valid: {peer_url:?}."));
        }
        Ok(Self {
            peer_url: Some(peer_url),
            peer_token: None,
            advertised_url: None,
            inbound_token: None,
            nama_agen: "MonClaw".into(),
        })
    }
    pub fn dari_env() -> Hasil<Self> {
        let mut a2a = match env_opsional("A2A_PEER_URL") {
            Some(url) => Self::baru(url)?,
            None => Self {
                peer_url: None,
                peer_token: None,
                advertised_url: None,
                inbound_token: None,
                nama_agen: "MonClaw".into(),
            },
        };
        a2a.peer_token = env_opsional("A2A_PEER_TOKEN");
        a2a.advertised_url = env_opsional("A2A_ADVERTISED_URL");
        a2a.inbound_token = env_opsional("A2A_INBOUND_TOKEN");
        if let Some(nama) = env_opsional("A2A_NAME") {
            a2a.nama_agen = nama;
        }
        if a2a.peer_url.is_none() && a2a.inbound_token.is_none() && a2a.advertised_url.is_none() {
            return Err(
                "Isi A2A_PEER_URL (keluar) dan/atau A2A_INBOUND_TOKEN + A2A_ADVERTISED_URL (masuk) untuk kanal A2A."
                    .into(),
            );
        }
        Ok(a2a)
    }
    pub fn dengan_peer_token(mut self, token: impl Into<String>) -> Self {
        self.peer_token = Some(token.into());
        self
    }
    pub fn dengan_inbound(mut self, advertised_url: impl Into<String>, token: impl Into<String>) -> Self {
        self.advertised_url = Some(advertised_url.into().trim_end_matches('/').to_string());
        self.inbound_token = Some(token.into());
        self
    }

    pub fn agent_card(&self) -> Value {
        buat_agent_card_a2a(
            &self.nama_agen,
            self.advertised_url.as_deref().unwrap_or("http://127.0.0.1"),
            &["main"],
        )
    }

    /// Ambil agent card peer dari origin A2A_PEER_URL.
    pub fn ambil_agent_card_peer(&self) -> Hasil<Value> {
        let peer = self
            .peer_url
            .as_deref()
            .ok_or_else(|| "A2A_PEER_URL belum diisi.".to_string())?;
        let origin = origin_url(peer);
        let hasil = agen(&origin)
            .get(&format!("{origin}/.well-known/agent-card.json"))
            .call();
        tangani_respons(LAYANAN, hasil, self.peer_token.as_deref())
    }
}

fn origin_url(url: &str) -> String {
    let (skema, sisa) = url.split_once("://").unwrap_or(("http", url));
    let host = sisa.split('/').next().unwrap_or_default();
    format!("{skema}://{host}")
}

impl Kanal for A2a {
    fn nama(&self) -> &str {
        "a2a"
    }
    /// `tujuan` adalah nama peer/konteks (dipakai sebagai contextId
    /// `ctx-oc-<tujuan>`, pola TS); endpoint dari A2A_PEER_URL.
    fn kirim(&self, tujuan: &str, teks: &str) -> Hasil<String> {
        pastikan_teks(LAYANAN, teks, 65536)?;
        let peer = self
            .peer_url
            .as_deref()
            .ok_or_else(|| "A2A_PEER_URL belum diisi; tidak ada peer untuk dikirimi.".to_string())?;
        let peer_nama = tujuan.trim().strip_prefix("a2a:").unwrap_or(tujuan.trim());
        let peer_nama = if peer_nama.is_empty() { "peer" } else { peer_nama };
        let mut payload = buat_payload_kirim_a2a(peer_nama, teks, &id_acak(), &id_acak());
        // Coba metode kanonis; peer lama yang menolak -32601 dicoba
        // sekali dengan alias message/send (persis TS).
        for percobaan in 0..2 {
            let mut req = agen(peer)
                .post(peer)
                .set("Content-Type", "application/json");
            if let Some(token) = self.peer_token.as_deref() {
                req = req.set("Authorization", &format!("Bearer {token}"));
            }
            let v = tangani_respons(LAYANAN, req.send_json(payload.clone()), self.peer_token.as_deref())?;
            if let Some(galat) = v.get("error") {
                let kode = galat.get("code").and_then(Value::as_i64).unwrap_or(0);
                if percobaan == 0 && kode == -32601 {
                    payload["method"] = json!("message/send");
                    continue;
                }
                return Err(format!(
                    "Peer A2A menolak: {} (kode {kode})",
                    galat.get("message").and_then(Value::as_str).unwrap_or("tanpa pesan")
                ));
            }
            return Ok(v
                .get("result")
                .and_then(|r| r.get("task"))
                .and_then(|t| t.get("id"))
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("a2a:{peer_nama}")));
        }
        Err("Peer A2A menolak metode kanonis dan alias lama.".into())
    }
    fn uji(&self) -> Hasil<String> {
        match self.ambil_agent_card_peer() {
            Ok(card) => Ok(format!(
                "Peer A2A {} (agent card terbaca)",
                card.get("name").and_then(Value::as_str).unwrap_or("tanpa nama")
            )),
            Err(_e) if self.peer_url.is_none() => Ok(format!(
                "A2A siap menerima di {} (tanpa peer keluar)",
                self.advertised_url.as_deref().unwrap_or("-")
            )),
            Err(e) => Err(e),
        }
    }
}

// ---------- Fungsi murni ----------

pub fn buat_agent_card_a2a(nama: &str, advertised_origin: &str, agen_ids: &[&str]) -> Value {
    json!({
        "name": nama,
        "description": "MonClaw agent gateway using the Agent2Agent protocol.",
        "supportedInterfaces": [{
            "url": format!("{}/a2a/v1", advertised_origin.trim_end_matches('/')),
            "protocolBinding": "JSONRPC",
            "protocolVersion": "1.0",
        }],
        "version": monclaw_core::VERSI,
        "capabilities": { "streaming": false, "pushNotifications": false },
        "defaultInputModes": ["text/plain"],
        "defaultOutputModes": ["text/plain"],
        "skills": agen_ids.iter().map(|id| json!({
            "id": id,
            "name": id,
            "description": format!("MonClaw agent {id}."),
            "tags": ["monclaw"],
        })).collect::<Vec<_>>(),
    })
}

pub fn buat_payload_kirim_a2a(peer_nama: &str, teks: &str, message_id: &str, request_id: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": request_id,
        "method": "SendMessage",
        "params": {
            "message": {
                "messageId": message_id,
                "role": "ROLE_USER",
                "contextId": format!("ctx-oc-{peer_nama}"),
                "parts": [{ "text": teks }],
            },
            "configuration": { "returnImmediately": true },
        }
    })
}

/// Ekstrak teks dari parts A2A (text, atau data sebagai JSON).
pub fn ekstrak_teks_a2a(parts: &Value) -> Option<String> {
    let mut potongan = Vec::new();
    for part in parts.as_array()? {
        if let Some(teks) = part.get("text").and_then(Value::as_str) {
            potongan.push(teks.to_string());
        } else if let Some(data) = part.get("data") {
            if !data.is_null() {
                potongan.push(data.to_string());
            }
        }
    }
    let teks = potongan.join("\n");
    if teks.trim().is_empty() {
        None
    } else {
        Some(teks)
    }
}

fn galat_rpc(id: &Value, kode: i64, pesan: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": kode, "message": pesan } })
}

fn buat_task_a2a(id: &str, context_id: &str, state: &str, balasan: Option<&str>) -> Value {
    let mut task = json!({
        "id": id,
        "contextId": context_id,
        "status": { "state": state, "timestamp": format!("{}", crate::agen_waktu_unix()) },
        "artifacts": [],
        "history": [],
    });
    if let Some(teks) = balasan {
        task["artifacts"] = json!([{
            "artifactId": id_acak(),
            "name": "reply",
            "parts": [{ "text": teks }],
        }]);
        task["status"]["message"] = json!({
            "messageId": id_acak(),
            "contextId": context_id,
            "taskId": id,
            "role": "ROLE_AGENT",
            "parts": [{ "text": teks }],
        });
    }
    task
}

/// Server A2A masuk sederhana dengan penyimpanan task di memori.
pub struct ServerA2a {
    pub a2a: A2a,
    tasks: Mutex<HashMap<String, Value>>,
}

impl ServerA2a {
    pub fn baru(a2a: A2a) -> Self {
        Self { a2a, tasks: Mutex::new(HashMap::new()) }
    }

    pub fn tangani(&self, permintaan: &PermintaanHttp, penangan: &mut dyn PenanganPesan) -> ResponsHttp {
        if permintaan.metode == "GET"
            && matches!(
                permintaan.jalur.as_str(),
                "/.well-known/agent-card.json" | "/.well-known/agent.json"
            )
        {
            return ResponsHttp::json(200, self.a2a.agent_card().to_string());
        }
        if permintaan.metode != "POST" || permintaan.jalur != "/a2a/v1" {
            return ResponsHttp::json(404, "{\"error\":\"Not found\"}");
        }
        if let Some(token) = self.a2a.inbound_token.as_deref() {
            let cocok = permintaan
                .header("authorization")
                .and_then(|h| h.strip_prefix("Bearer "))
                .map(|diberikan| banding_konstan(diberikan.trim().as_bytes(), token.as_bytes()))
                .unwrap_or(false);
            if !cocok {
                return ResponsHttp::json(
                    401,
                    "{\"error\":\"Unauthorized; configure A2A_INBOUND_TOKEN with a matching Bearer token\"}",
                );
            }
        }
        let v: Value = match serde_json::from_slice(&permintaan.badan) {
            Ok(v) => v,
            Err(_) => {
                return ResponsHttp::json(200, galat_rpc(&Value::Null, -32700, "Parse error").to_string())
            }
        };
        let id = v.get("id").cloned().unwrap_or(Value::Null);
        let notifikasi = v.get("id").is_none();
        let balas = |nilai: Value| {
            if notifikasi {
                ResponsHttp::json(200, "{}")
            } else {
                ResponsHttp::json(200, nilai.to_string())
            }
        };
        if v.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
            || v.get("method").and_then(Value::as_str).is_none()
        {
            return balas(galat_rpc(&id, -32600, "Invalid JSON-RPC request"));
        }
        let metode = v.get("method").and_then(Value::as_str).unwrap_or_default();
        match metode {
            "SendMessage" | "message/send" => {
                let message = v.get("params").and_then(|p| p.get("message"));
                let Some(message) = message else {
                    return balas(galat_rpc(&id, -32602, "Invalid SendMessage params: message and parts required"));
                };
                if message.get("taskId").is_some() {
                    return balas(galat_rpc(
                        &id,
                        -32004,
                        "Task continuation is not supported; omit taskId and reuse contextId to start a new task",
                    ));
                }
                let Some(teks) = message.get("parts").and_then(ekstrak_teks_a2a) else {
                    return balas(galat_rpc(&id, -32602, "Message must contain at least one usable text part"));
                };
                let context_id = message
                    .get("contextId")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("ctx-{}", id_acak()));
                let task_id = id_acak();
                let pesan = PesanMasuk {
                    kanal: "a2a".into(),
                    pengirim: "a2a-peer".into(),
                    chat_id: context_id.clone(),
                    teks,
                    id: message
                        .get("messageId")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),

                    lampiran: Vec::new(),
                };
                let task = match penangan.tangani(&pesan) {
                    Ok(balasan) => buat_task_a2a(
                        &task_id,
                        &context_id,
                        "TASK_STATE_COMPLETED",
                        balasan.as_deref(),
                    ),
                    Err(_) => buat_task_a2a(&task_id, &context_id, "TASK_STATE_FAILED", None),
                };
                self.tasks.lock().unwrap().insert(task_id, task.clone());
                balas(json!({ "jsonrpc": "2.0", "id": id, "result": { "task": task } }))
            }
            "GetTask" | "tasks/get" => {
                let task_id = v
                    .get("params")
                    .and_then(|p| p.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if task_id.is_empty() {
                    return balas(galat_rpc(&id, -32602, "Invalid task params: id is required"));
                }
                match self.tasks.lock().unwrap().get(task_id) {
                    Some(task) => balas(json!({ "jsonrpc": "2.0", "id": id, "result": task })),
                    None => balas(galat_rpc(&id, -32001, "Task not found")),
                }
            }
            "CancelTask" | "tasks/cancel" | "ListTasks" | "SendStreamingMessage"
            | "SubscribeToTask" | "GetExtendedAgentCard" => balas(galat_rpc(
                &id,
                -32004,
                "Unsupported operation; supported methods are SendMessage and GetTask",
            )),
            metode if metode.contains("PushNotification") => {
                balas(galat_rpc(&id, -32003, "Push notifications are not supported"))
            }
            lain => balas(galat_rpc(&id, -32601, &format!("Method not found: {lain}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server_mock;

    #[test]
    fn agent_card_dan_payload() {
        let card = buat_agent_card_a2a("MonClaw", "https://contoh.id/", &["main"]);
        assert_eq!(card["supportedInterfaces"][0]["url"], "https://contoh.id/a2a/v1");
        assert_eq!(card["capabilities"]["streaming"], false);
        let payload = buat_payload_kirim_a2a("peer1", "halo", "m1", "r1");
        assert_eq!(payload["method"], "SendMessage");
        assert_eq!(payload["params"]["message"]["contextId"], "ctx-oc-peer1");
    }

    #[test]
    fn kirim_a2a_dengan_fallback_alias() {
        let (base, pegangan) = server_mock(2, |permintaan| {
            if permintaan.contains("message/send") {
                (200, r#"{"jsonrpc":"2.0","id":"r","result":{"task":{"id":"task-42"}}}"#.to_string())
            } else {
                (200, r#"{"jsonrpc":"2.0","id":"r","error":{"code":-32601,"message":"Method not found"}}"#.to_string())
            }
        });
        let a2a = A2a::baru(format!("{base}/a2a/v1")).unwrap().dengan_peer_token("token-peer");
        assert_eq!(a2a.kirim("peer1", "halo agen").unwrap(), "task-42");
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan[0].contains("SendMessage"));
        assert!(permintaan[0].contains(&format!("Bearer {}", "token-peer")), "{}", permintaan[0]);
        assert!(permintaan[1].contains("message/send"));
        assert!(!format!("{a2a:?}").contains("token-peer"));
    }

    #[test]
    fn server_a2a_card_auth_dan_task() {
        let server = ServerA2a::baru(
            A2a::baru("http://127.0.0.1:9/a2a/v1")
                .unwrap()
                .dengan_inbound("https://contoh.id", "token-masuk"),
        );
        let auth_masuk = format!("Bearer {}", "token-masuk");
        let buat = |metode: &str, jalur: &str, auth: Option<&str>, badan: &str| PermintaanHttp {
            metode: metode.into(),
            jalur: jalur.into(),
            kueri: String::new(),
            header: auth
                .map(|a| vec![("authorization".into(), a.into())])
                .unwrap_or_default(),
            badan: badan.as_bytes().to_vec(),
        };
        let mut penangan = |p: &PesanMasuk| Ok(Some(format!("balas: {}", p.teks)));
        let card = server.tangani(&buat("GET", "/.well-known/agent-card.json", None, ""), &mut penangan);
        assert_eq!(card.status, 200);
        assert!(String::from_utf8_lossy(&card.badan).contains("supportedInterfaces"));

        let badan = r#"{"jsonrpc":"2.0","id":"1","method":"SendMessage","params":{"message":{"messageId":"m1","role":"ROLE_USER","contextId":"ctx-1","parts":[{"text":"halo"}]}}}"#;
        assert_eq!(server.tangani(&buat("POST", "/a2a/v1", None, badan), &mut penangan).status, 401);
        let respons = server.tangani(
            &buat("POST", "/a2a/v1", Some(&auth_masuk), badan),
            &mut penangan,
        );
        assert_eq!(respons.status, 200);
        let v: Value = serde_json::from_slice(&respons.badan).unwrap();
        assert_eq!(v["result"]["task"]["status"]["state"], "TASK_STATE_COMPLETED");
        assert_eq!(
            v["result"]["task"]["artifacts"][0]["parts"][0]["text"],
            "balas: halo"
        );
        let task_id = v["result"]["task"]["id"].as_str().unwrap().to_string();
        let get = format!(
            r#"{{"jsonrpc":"2.0","id":"2","method":"GetTask","params":{{"id":"{task_id}"}}}}"#
        );
        let respons = server.tangani(
            &buat("POST", "/a2a/v1", Some(&auth_masuk), &get),
            &mut penangan,
        );
        let v: Value = serde_json::from_slice(&respons.badan).unwrap();
        assert_eq!(v["result"]["id"], task_id);
    }
}

//! Klien bersama protokol gateway MonClaw v4 untuk app desktop/mobile.
//!
//! Acuan server: `crates/gateway/src/protocol.rs` di repo ini.
//! Alur: WebSocket ke origin gateway -> server mengirim event
//! `connect.challenge` {nonce, ts} -> klien mengirim frame pertama
//! `req connect` -> server membalas `res` payload `hello-ok` ->
//! selanjutnya `req`/`res` berkorelasi id + `event` tak diminta
//! (chat, health, presence, tick, ...).
//!
//! Transport bawaan tidak ada: platform menyediakan WebSocket lewat
//! trait [`Transport`]. Fitur `ws` menambah transport tungstenite
//! nyata (ws:// saja, tanpa TLS) untuk probe/tes lokal. Belum ada:
//! TLS/wss, tanda tangan perangkat Ed25519/pairing (bila
//! `params.device` tidak dikirim, gateway memakai auth token /
//! tanpa auth), penyimpanan token aman.

use serde_json::{json, Value};
use std::collections::VecDeque;
use std::fmt;

pub const PROTOCOL_VERSION: u64 = 4;
pub const DEFAULT_PORT: u16 = 18789;
pub const DEFAULT_GATEWAY_URL: &str = "ws://127.0.0.1:18789/";
pub const MAIN_SESSION_KEY: &str = "agent:main:main";
/// Scope operator yang dikenal gateway (subset yang relevan untuk app).
pub const OPERATOR_SCOPES: &[&str] = &[
    "operator.admin",
    "operator.read",
    "operator.write",
    "operator.sessions.read",
    "operator.sessions.write",
    "operator.approvals",
    "operator.pairing",
];

// ---------- URL gateway ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GatewayUrl {
    pub secure: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl GatewayUrl {
    /// Terima ws/wss/http/https; http(s) dinormalisasi ke ws(s).
    /// Tanpa skema dianggap ws. Port bawaan 18789, path bawaan "/"
    /// (Control UI dan app mendial origin akar, bukan /ws).
    pub fn parse(raw: &str) -> Result<Self, String> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err("URL gateway kosong".into());
        }
        if raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err("URL gateway tidak boleh memuat spasi/karakter kontrol".into());
        }
        let (secure, rest) = if let Some(r) = raw.strip_prefix("wss://") {
            (true, r)
        } else if let Some(r) = raw.strip_prefix("ws://") {
            (false, r)
        } else if let Some(r) = raw.strip_prefix("https://") {
            (true, r)
        } else if let Some(r) = raw.strip_prefix("http://") {
            (false, r)
        } else if raw.contains("://") {
            return Err(format!("skema URL tidak didukung: {raw}"));
        } else {
            (false, raw)
        };
        if rest.contains('@') {
            return Err("URL gateway tidak boleh memuat kredensial".into());
        }
        let (otoritas, path) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        if path.contains('?') || path.contains('#') {
            return Err("URL gateway tidak boleh memuat query/fragment".into());
        }
        // Host IPv6 dalam kurung siku: [::1]:18789
        let (host, port) = if let Some(akhir) = otoritas.strip_prefix('[').and_then(|s| {
            s.find(']').map(|i| (s[..i].to_string(), &s[i + 1..]))
        }) {
            let port = match akhir.1.strip_prefix(':') {
                Some(p) => p.parse().map_err(|_| format!("port tidak valid: {p}"))?,
                None if akhir.1.is_empty() => DEFAULT_PORT,
                None => return Err(format!("otoritas tidak valid: {otoritas}")),
            };
            (format!("[{}]", akhir.0), port)
        } else {
            match otoritas.rsplit_once(':') {
                Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => {
                    (h.to_string(), p.parse().map_err(|_| format!("port tidak valid: {p}"))?)
                }
                _ => (otoritas.to_string(), DEFAULT_PORT),
            }
        };
        if host.is_empty() {
            return Err("host gateway kosong".into());
        }
        if port == 0 {
            return Err("port gateway tidak boleh 0".into());
        }
        // Hostname/IP polos saja (IPv6 sudah dalam kurung siku): tolak
        // karakter yang bisa menyusupkan otoritas/path kedua.
        let host_polos = host.trim_start_matches('[').trim_end_matches(']');
        if !host_polos.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | ':')) {
            return Err(format!("host gateway tidak valid: {host}"));
        }
        Ok(Self { secure, host, port, path: path.to_string() })
    }

    pub fn ws_url(&self) -> String {
        format!("{}://{}:{}{}", if self.secure { "wss" } else { "ws" }, self.host, self.port, self.path)
    }
    pub fn http_url(&self) -> String {
        format!("{}://{}:{}{}", if self.secure { "https" } else { "http" }, self.host, self.port, self.path)
    }
    /// ws:// ke host non-loopback = token jalan plaintext; UI wajib memperingatkan.
    pub fn is_loopback(&self) -> bool {
        // Seluruh 127.0.0.0/8 adalah loopback, bukan hanya 127.0.0.1.
        self.host == "localhost" || self.host == "[::1]"
            || self.host.strip_prefix("127.").is_some_and(|sisa| {
                sisa.split('.').count() == 3
                    && sisa.split('.').all(|o| !o.is_empty()
                        && o.chars().all(|c| c.is_ascii_digit())
                        && o.parse::<u16>().is_ok_and(|n| n <= 255))
            })
    }
    /// Benar bila token/pesan akan jalan plaintext ke luar mesin ini.
    pub fn needs_plaintext_warning(&self) -> bool {
        !self.secure && !self.is_loopback()
    }
}

impl fmt::Display for GatewayUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.ws_url())
    }
}

// ---------- Frame ----------

#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    Req { id: String, method: String, params: Value },
    Res { id: String, ok: bool, payload: Option<Value>, error: Option<Value> },
    Event { event: String, payload: Value, seq: Option<u64> },
}

impl Frame {
    pub fn parse(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("frame bukan JSON: {e}"))?;
        let tipe = v.get("type").and_then(Value::as_str).unwrap_or("");
        match tipe {
            "req" => Ok(Frame::Req {
                id: ambil_str(&v, "id")?,
                method: ambil_str(&v, "method")?,
                params: v.get("params").cloned().unwrap_or_else(|| json!({})),
            }),
            "res" => Ok(Frame::Res {
                id: ambil_str(&v, "id")?,
                ok: v.get("ok").and_then(Value::as_bool).unwrap_or(false),
                payload: v.get("payload").cloned(),
                error: v.get("error").cloned(),
            }),
            "event" => Ok(Frame::Event {
                event: ambil_str(&v, "event")?,
                payload: v.get("payload").cloned().unwrap_or(Value::Null),
                seq: v.get("seq").and_then(Value::as_u64),
            }),
            lain => Err(format!("type frame tidak dikenal: {lain:?}")),
        }
    }

    pub fn to_json_string(&self) -> String {
        let v = match self {
            Frame::Req { id, method, params } =>
                json!({"type": "req", "id": id, "method": method, "params": params}),
            Frame::Res { id, ok, payload, error } => {
                let mut o = json!({"type": "res", "id": id, "ok": ok});
                if let Some(p) = payload { o["payload"] = p.clone(); }
                if let Some(e) = error { o["error"] = e.clone(); }
                o
            }
            Frame::Event { event, payload, seq } => {
                let mut o = json!({"type": "event", "event": event, "payload": payload});
                if let Some(s) = seq { o["seq"] = json!(s); }
                o
            }
        };
        v.to_string()
    }
}

fn ambil_str(v: &Value, kunci: &str) -> Result<String, String> {
    v.get(kunci).and_then(Value::as_str).filter(|s| !s.is_empty())
        .map(String::from).ok_or_else(|| format!("frame tanpa {kunci}"))
}

// ---------- Connect / hello-ok ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Operator,
    Node,
}
impl Role {
    pub fn as_str(self) -> &'static str {
        match self { Role::Operator => "operator", Role::Node => "node" }
    }
}

#[derive(Debug, Clone)]
pub struct ClientInfo {
    pub id: String,       // mis. "monclaw-desktop", "monclaw-android", "monclaw-ios"
    pub version: String,
    pub platform: String, // "linux" | "macos" | "windows" | "android" | "ios"
    pub mode: String,     // "ui" untuk operator, "node" untuk node
    pub display_name: Option<String>,
}

#[derive(Clone)]
pub struct ConnectParams {
    pub client: ClientInfo,
    pub role: Role,
    pub scopes: Vec<String>,
    /// Token gateway dari input pengguna; jangan pernah ditulis ke berkas/log.
    pub auth_token: Option<String>,
    pub caps: Vec<String>,
    pub commands: Vec<String>,
}

impl fmt::Debug for ConnectParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectParams")
            .field("client", &self.client)
            .field("role", &self.role)
            .field("scopes", &self.scopes)
            .field("auth_token", &self.auth_token.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

impl ConnectParams {
    pub fn operator(client: ClientInfo) -> Self {
        Self {
            client,
            role: Role::Operator,
            scopes: OPERATOR_SCOPES.iter().map(|s| s.to_string()).collect(),
            auth_token: None,
            caps: vec![],
            commands: vec![],
        }
    }

    pub fn to_value(&self) -> Value {
        let mut client = json!({
            "id": self.client.id,
            "version": self.client.version,
            "platform": self.client.platform,
            "mode": self.client.mode,
        });
        if let Some(nama) = &self.client.display_name {
            client["displayName"] = json!(nama);
        }
        let mut params = json!({
            "minProtocol": PROTOCOL_VERSION,
            "maxProtocol": PROTOCOL_VERSION,
            "client": client,
            "role": self.role.as_str(),
            "scopes": if self.role == Role::Node { Vec::<String>::new() } else { self.scopes.clone() },
            "caps": self.caps,
            "commands": self.commands,
            "permissions": {},
        });
        if let Some(token) = &self.auth_token {
            params["auth"] = json!({"token": token});
        }
        params
    }

    pub fn to_frame(&self, id: &str) -> Frame {
        Frame::Req { id: id.into(), method: "connect".into(), params: self.to_value() }
    }
}

#[derive(Clone)]
pub struct HelloOk {
    pub protocol: u64,
    pub conn_id: Option<String>,
    pub server_version: Option<String>,
    /// `policy.tickIntervalMs` (server mengirim event `tick` berkala).
    pub tick_interval_ms: Option<u64>,
    /// `policy.maxPayload` (batas ukuran frame yang diterima server).
    pub max_payload: Option<u64>,
    pub methods: Vec<String>,
    pub events: Vec<String>,
    pub role: Option<String>,
    pub scopes: Vec<String>,
    /// Token perangkat dari gateway; simpan hanya di penyimpanan aman platform.
    pub device_token: Option<String>,
}

impl fmt::Debug for HelloOk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HelloOk")
            .field("protocol", &self.protocol)
            .field("conn_id", &self.conn_id)
            .field("methods", &self.methods.len())
            .field("events", &self.events.len())
            .field("role", &self.role)
            .field("scopes", &self.scopes)
            .field("device_token", &self.device_token.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

impl HelloOk {
    pub fn parse(payload: &Value) -> Result<Self, String> {
        if payload.get("type").and_then(Value::as_str) != Some("hello-ok") {
            return Err("payload connect bukan hello-ok".into());
        }
        let protocol = payload.get("protocol").and_then(Value::as_u64)
            .ok_or("hello-ok tanpa protocol")?;
        if protocol != PROTOCOL_VERSION {
            return Err(format!("protocol gateway {protocol} != {PROTOCOL_VERSION}"));
        }
        let daftar = |jalur: &str| -> Vec<String> {
            payload.pointer(jalur).and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect())
                .unwrap_or_default()
        };
        Ok(Self {
            protocol,
            conn_id: payload.pointer("/server/connId").and_then(Value::as_str).map(String::from),
            server_version: payload.pointer("/server/version").and_then(Value::as_str).map(String::from),
            tick_interval_ms: payload.pointer("/policy/tickIntervalMs").and_then(Value::as_u64),
            max_payload: payload.pointer("/policy/maxPayload").and_then(Value::as_u64),
            methods: daftar("/features/methods"),
            events: daftar("/features/events"),
            role: payload.pointer("/auth/role").and_then(Value::as_str).map(String::from),
            scopes: daftar("/auth/scopes"),
            device_token: payload.pointer("/auth/deviceToken")
                .and_then(Value::as_str).map(String::from),
        })
    }
    pub fn supports(&self, method: &str) -> bool {
        self.methods.iter().any(|m| m == method)
    }
}

// ---------- chat.send ----------

pub fn chat_send_params(session_key: &str, message: &str, idempotency_key: &str) -> Value {
    json!({
        "sessionKey": session_key,
        "message": message,
        "idempotencyKey": idempotency_key,
    })
}

/// Kunci idempoten unik-per-kirim; pemanggil menyediakan waktu agar murni/teruji.
pub fn idempotency_key(prefix: &str, counter: u64, now_ms: u64) -> String {
    format!("{prefix}-{now_ms}-{counter}")
}

pub fn chat_abort_params(session_key: &str, run_id: Option<&str>) -> Value {
    let mut p = json!({"sessionKey": session_key});
    if let Some(id) = run_id {
        p["runId"] = json!(id);
    }
    p
}

pub fn sessions_list_params(limit: u64) -> Value {
    json!({"limit": limit})
}

pub fn chat_history_params(session_key: &str, limit: u64) -> Value {
    json!({"sessionKey": session_key, "limit": limit})
}

// ---------- Event chat ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatState {
    Delta,
    Final,
    Error,
    Lain,
}

/// Event `chat` yang sudah diurai (payload server: runId, sessionKey,
/// seq, state delta|final|error, deltaText pada delta, message pada
/// final, errorMessage pada error).
#[derive(Debug, Clone, PartialEq)]
pub struct ChatEvent {
    pub run_id: Option<String>,
    pub session_key: Option<String>,
    pub seq: Option<u64>,
    pub state: ChatState,
    /// Potongan teks streaming (state delta).
    pub delta_text: Option<String>,
    /// Teks jawaban utuh dari message.content[] (state final).
    pub final_text: Option<String>,
    pub error_message: Option<String>,
}

impl ChatEvent {
    /// `None` bila frame bukan event chat.
    pub fn from_frame(frame: &Frame) -> Option<Self> {
        match frame {
            Frame::Event { event, payload, .. } if event == "chat" => {
                Some(Self::from_payload(payload))
            }
            _ => None,
        }
    }

    pub fn from_payload(payload: &Value) -> Self {
        let teks = |k: &str| payload.get(k).and_then(Value::as_str).map(String::from);
        let state = match payload.get("state").and_then(Value::as_str) {
            Some("delta") => ChatState::Delta,
            Some("final") => ChatState::Final,
            Some("error") => ChatState::Error,
            _ => ChatState::Lain,
        };
        // message.content bisa [{type:"text",text}] atau string polos.
        let final_text = match payload.pointer("/message/content") {
            Some(Value::String(t)) => Some(t.clone()),
            Some(Value::Array(bagian)) => {
                let gabung: String = bagian.iter()
                    .filter_map(|b| b.get("text").and_then(Value::as_str))
                    .collect();
                (!gabung.is_empty()).then_some(gabung)
            }
            _ => None,
        };
        Self {
            run_id: teks("runId"),
            session_key: teks("sessionKey"),
            seq: payload.get("seq").and_then(Value::as_u64),
            state,
            delta_text: teks("deltaText"),
            final_text,
            error_message: teks("errorMessage"),
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(self.state, ChatState::Final | ChatState::Error)
    }
}

// ---------- Transport + klien ----------

/// WebSocket teks milik platform. `recv_text` mengembalikan
/// `Ok(None)` bila koneksi ditutup bersih.
pub trait Transport {
    fn send_text(&mut self, text: &str) -> Result<(), String>;
    fn recv_text(&mut self) -> Result<Option<String>, String>;
}

/// Transport dalam memori untuk tes app (bukan jaringan).
#[derive(Default)]
pub struct MockTransport {
    pub incoming: VecDeque<String>,
    pub sent: Vec<String>,
}
impl MockTransport {
    pub fn with_incoming(frames: Vec<String>) -> Self {
        Self { incoming: frames.into(), sent: vec![] }
    }
}
impl Transport for MockTransport {
    fn send_text(&mut self, text: &str) -> Result<(), String> {
        self.sent.push(text.to_string());
        Ok(())
    }
    fn recv_text(&mut self) -> Result<Option<String>, String> {
        Ok(self.incoming.pop_front())
    }
}

/// Plafon antrean event tak diminta; yang tertua dibuang agar klien
/// yang lama tidak menguras event tidak tumbuh tanpa batas.
pub const MAX_QUEUED_EVENTS: usize = 512;

pub struct GatewayClient<T: Transport> {
    transport: T,
    next_id: u64,
    pub hello: Option<HelloOk>,
    /// Event yang tiba selagi menunggu res; UI mengurasnya via `take_events`.
    events: VecDeque<Frame>,
    /// Jumlah event yang dibuang karena antrean penuh (diagnosis UI).
    pub dropped_events: u64,
}

impl<T: Transport> GatewayClient<T> {
    pub fn new(transport: T) -> Self {
        Self { transport, next_id: 1, hello: None, events: VecDeque::new(), dropped_events: 0 }
    }
    pub fn transport(&self) -> &T { &self.transport }
    pub fn take_events(&mut self) -> Vec<Frame> { self.events.drain(..).collect() }

    fn antre_event(&mut self, ev: Frame) {
        if self.events.len() >= MAX_QUEUED_EVENTS {
            self.events.pop_front();
            self.dropped_events += 1;
        }
        self.events.push_back(ev);
    }

    /// Tunggu satu event tak diminta (mis. streaming `chat` sesudah
    /// `chat.send` dibalas). Antrean lama dikuras lebih dulu. Frame
    /// res yatim yang tiba di sini diabaikan. Memblokir sesuai
    /// transport; beri timeout di transport platform bila perlu.
    pub fn next_event(&mut self) -> Result<Frame, String> {
        if let Some(ev) = self.events.pop_front() {
            return Ok(ev);
        }
        loop {
            match self.terima()? {
                ev @ Frame::Event { .. } => return Ok(ev),
                _ => continue,
            }
        }
    }

    /// Seperti `next_event`, tetapi hanya mengembalikan event chat;
    /// event lain (tick/health/presence) dilewati.
    pub fn next_chat_event(&mut self) -> Result<ChatEvent, String> {
        loop {
            let frame = self.next_event()?;
            if let Some(chat) = ChatEvent::from_frame(&frame) {
                return Ok(chat);
            }
        }
    }

    fn id_baru(&mut self, prefix: &str) -> String {
        let id = format!("{prefix}-{}", self.next_id);
        self.next_id += 1;
        id
    }

    fn terima(&mut self) -> Result<Frame, String> {
        match self.transport.recv_text()? {
            Some(teks) => Frame::parse(&teks),
            None => Err("koneksi gateway ditutup".into()),
        }
    }

    /// Tunggu `connect.challenge`, kirim `connect`, validasi `hello-ok`.
    /// Mengembalikan nonce challenge (untuk tanda tangan perangkat nanti).
    pub fn handshake(&mut self, params: &ConnectParams) -> Result<String, String> {
        let nonce = loop {
            match self.terima()? {
                Frame::Event { event, payload, .. } if event == "connect.challenge" => {
                    break payload.get("nonce").and_then(Value::as_str)
                        .map(String::from).ok_or("connect.challenge tanpa nonce")?;
                }
                Frame::Event { .. } => continue,
                _ => return Err("frame pertama dari gateway bukan connect.challenge".into()),
            }
        };
        let id = self.id_baru("connect");
        self.transport.send_text(&params.to_frame(&id).to_json_string())?;
        loop {
            match self.terima()? {
                Frame::Res { id: rid, ok, payload, error } if rid == id => {
                    if !ok {
                        return Err(format!("connect ditolak: {}", ringkas_error(error.as_ref())));
                    }
                    let payload = payload.ok_or("res connect tanpa payload")?;
                    self.hello = Some(HelloOk::parse(&payload)?);
                    return Ok(nonce);
                }
                Frame::Event { .. } => continue,
                lain => return Err(format!("frame tak terduga saat handshake: {lain:?}")),
            }
        }
    }

    /// Kirim req dan tunggu res ber-id sama; event di antaranya diantrekan.
    pub fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        if self.hello.is_none() {
            return Err("belum handshake; panggil handshake() dulu".into());
        }
        let id = self.id_baru("req");
        let frame = Frame::Req { id: id.clone(), method: method.into(), params };
        self.transport.send_text(&frame.to_json_string())?;
        loop {
            match self.terima()? {
                Frame::Res { id: rid, ok, payload, error } if rid == id => {
                    if ok {
                        return Ok(payload.unwrap_or(Value::Null));
                    }
                    return Err(format!("{method} gagal: {}", ringkas_error(error.as_ref())));
                }
                ev @ Frame::Event { .. } => self.antre_event(ev),
                _ => continue, // res id lain: abaikan, bukan milik kita
            }
        }
    }

    pub fn health(&mut self) -> Result<Value, String> {
        self.request("health", json!({}))
    }
    pub fn chat_send(&mut self, session_key: &str, message: &str, key: &str)
        -> Result<Value, String>
    {
        self.request("chat.send", chat_send_params(session_key, message, key))
    }
    pub fn chat_abort(&mut self, session_key: &str, run_id: Option<&str>)
        -> Result<Value, String>
    {
        self.request("chat.abort", chat_abort_params(session_key, run_id))
    }
    pub fn sessions_list(&mut self, limit: u64) -> Result<Value, String> {
        self.request("sessions.list", sessions_list_params(limit))
    }
    pub fn chat_history(&mut self, session_key: &str, limit: u64)
        -> Result<Value, String>
    {
        self.request("chat.history", chat_history_params(session_key, limit))
    }
}

fn ringkas_error(error: Option<&Value>) -> String {
    match error {
        Some(e) => {
            let pesan = e.get("message").and_then(Value::as_str).unwrap_or("error gateway");
            match e.pointer("/details/code").and_then(Value::as_str) {
                Some(kode) => format!("{pesan} [{kode}]"),
                None => pesan.to_string(),
            }
        }
        None => "error gateway tanpa detail".into(),
    }
}

// ---------- Transport WebSocket nyata (fitur `ws`) ----------

/// Transport tungstenite sinkron, ws:// saja (tanpa TLS). Untuk
/// probe/tes lokal dan basis desktop; bukan untuk wss:// remote.
#[cfg(feature = "ws")]
pub struct WsTransport {
    socket: tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>,
}

#[cfg(feature = "ws")]
impl WsTransport {
    pub fn connect(url: &GatewayUrl) -> Result<Self, String> {
        if url.secure {
            return Err("fitur ws tanpa TLS: wss:// belum didukung, pakai transport platform".into());
        }
        let (socket, _respons) = tungstenite::connect(url.ws_url())
            .map_err(|e| format!("gagal membuka WebSocket {}: {e}", url.ws_url()))?;
        Ok(Self { socket })
    }
    /// Timeout baca socket; `None` = memblokir tanpa batas.
    pub fn set_read_timeout(&mut self, timeout: Option<std::time::Duration>)
        -> Result<(), String>
    {
        match self.socket.get_mut() {
            tungstenite::stream::MaybeTlsStream::Plain(stream) => stream
                .set_read_timeout(timeout)
                .map_err(|e| format!("set_read_timeout gagal: {e}")),
            _ => Err("set_read_timeout hanya untuk stream polos".into()),
        }
    }
    pub fn close(&mut self) {
        let _ = self.socket.close(None);
    }
}

#[cfg(feature = "ws")]
impl Transport for WsTransport {
    fn send_text(&mut self, text: &str) -> Result<(), String> {
        self.socket.send(tungstenite::Message::Text(text.to_string().into()))
            .map_err(|e| format!("kirim WebSocket gagal: {e}"))
    }
    fn recv_text(&mut self) -> Result<Option<String>, String> {
        loop {
            match self.socket.read() {
                Ok(tungstenite::Message::Text(t)) => return Ok(Some(t.to_string())),
                Ok(tungstenite::Message::Binary(b)) => {
                    return Ok(Some(String::from_utf8_lossy(&b).into_owned()));
                }
                Ok(tungstenite::Message::Ping(data)) => {
                    let _ = self.socket.send(tungstenite::Message::Pong(data));
                }
                Ok(tungstenite::Message::Close(_)) => return Ok(None),
                Ok(_) => continue,
                Err(tungstenite::Error::ConnectionClosed)
                | Err(tungstenite::Error::AlreadyClosed) => return Ok(None),
                Err(e) => return Err(format!("baca WebSocket gagal: {e}")),
            }
        }
    }
}

// ---------- Backoff reconnect ----------

/// Backoff eksponensial berplafon; `jitter_ms` dari RNG platform (0..=250).
pub fn backoff_ms(attempt: u32, jitter_ms: u64) -> u64 {
    let dasar = 500u64.saturating_mul(1u64 << attempt.min(6)); // 0,5 dtk .. 32 dtk
    dasar.min(30_000) + jitter_ms.min(250)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client_info() -> ClientInfo {
        ClientInfo {
            id: "monclaw-desktop".into(),
            version: "0.1.0".into(),
            platform: "linux".into(),
            mode: "ui".into(),
            display_name: None,
        }
    }

    #[test]
    fn url_normalisasi_dan_penolakan() {
        assert_eq!(GatewayUrl::parse("127.0.0.1").unwrap().ws_url(), DEFAULT_GATEWAY_URL);
        assert_eq!(GatewayUrl::parse("http://localhost:18789/").unwrap().ws_url(),
                   "ws://localhost:18789/");
        assert_eq!(GatewayUrl::parse("https://gw.example").unwrap().ws_url(),
                   "wss://gw.example:18789/");
        assert_eq!(GatewayUrl::parse("ws://[::1]:9999").unwrap().port, 9999);
        assert!(GatewayUrl::parse("ws://user:pass@host/").is_err());
        assert!(GatewayUrl::parse("ftp://host/").is_err());
        assert!(GatewayUrl::parse("ws://host/?token=x").is_err());
        assert!(GatewayUrl::parse("ws://127.0.0.1:18789/").unwrap().is_loopback());
        assert!(!GatewayUrl::parse("ws://192.168.1.2:18789/").unwrap().is_loopback());
    }

    #[test]
    fn frame_bolak_balik() {
        let req = Frame::Req { id: "1".into(), method: "health".into(), params: json!({}) };
        assert_eq!(Frame::parse(&req.to_json_string()).unwrap(), req);
        let ev = Frame::parse(r#"{"type":"event","event":"tick","payload":{"ts":1},"seq":7}"#).unwrap();
        assert_eq!(ev, Frame::Event { event: "tick".into(), payload: json!({"ts": 1}), seq: Some(7) });
        assert!(Frame::parse(r#"{"type":"aneh"}"#).is_err());
        assert!(Frame::parse("bukan json").is_err());
    }

    #[test]
    fn connect_params_bentuk_dan_redaksi() {
        let mut p = ConnectParams::operator(client_info());
        p.auth_token = Some("rahasia-uji".into());
        let v = p.to_value();
        assert_eq!(v["minProtocol"], 4);
        assert_eq!(v["maxProtocol"], 4);
        assert_eq!(v["client"]["id"], "monclaw-desktop");
        assert_eq!(v["role"], "operator");
        assert_eq!(v["auth"]["token"], "rahasia-uji");
        assert!(!format!("{p:?}").contains("rahasia-uji"), "token bocor ke Debug");
        let tanpa = ConnectParams::operator(client_info()).to_value();
        assert!(tanpa.get("auth").is_none());
    }

    #[test]
    fn handshake_dan_request_dengan_mock() {
        let masuk = vec![
            json!({"type":"event","event":"connect.challenge",
                   "payload":{"nonce":"nonce-1","ts":1}}).to_string(),
            json!({"type":"res","id":"connect-1","ok":true,"payload":{
                "type":"hello-ok","protocol":4,
                "server":{"connId":"c1"},
                "features":{"methods":["health","chat.send"],"events":["chat"]},
                "auth":{"role":"operator","scopes":["operator.read"]}}}).to_string(),
            json!({"type":"event","event":"health","payload":{"ok":true}}).to_string(),
            json!({"type":"res","id":"req-2","ok":true,"payload":{"ok":true}}).to_string(),
        ];
        let mut klien = GatewayClient::new(MockTransport::with_incoming(masuk));
        assert!(klien.health().is_err(), "request sebelum handshake harus gagal");
        let nonce = klien.handshake(&ConnectParams::operator(client_info())).unwrap();
        assert_eq!(nonce, "nonce-1");
        let hello = klien.hello.as_ref().unwrap();
        assert!(hello.supports("chat.send"));
        assert_eq!(hello.conn_id.as_deref(), Some("c1"));
        assert_eq!(klien.health().unwrap()["ok"], true);
        assert_eq!(klien.take_events().len(), 1, "event health harus terantre");
        let terkirim = Frame::parse(&klien.transport().sent[0]).unwrap();
        match terkirim {
            Frame::Req { method, .. } => assert_eq!(method, "connect"),
            lain => panic!("frame pertama terkirim bukan req connect: {lain:?}"),
        }
    }

    #[test]
    fn handshake_ditolak_dan_hello_salah_versi() {
        let masuk = vec![
            json!({"type":"event","event":"connect.challenge","payload":{"nonce":"n"}}).to_string(),
            json!({"type":"res","id":"connect-1","ok":false,"error":{
                "code":"INVALID_REQUEST","message":"pairing required",
                "details":{"code":"PAIRING_REQUIRED"}}}).to_string(),
        ];
        let mut klien = GatewayClient::new(MockTransport::with_incoming(masuk));
        let galat = klien.handshake(&ConnectParams::operator(client_info())).unwrap_err();
        assert!(galat.contains("PAIRING_REQUIRED"), "{galat}");
        assert!(HelloOk::parse(&json!({"type":"hello-ok","protocol":3})).is_err());
    }

    #[test]
    fn url_keras_dan_loopback() {
        assert!(GatewayUrl::parse("ws://127.0.0.1:0/").is_err());
        assert!(GatewayUrl::parse("ws://ho st:18789/").is_err());
        assert!(GatewayUrl::parse("ws://host|jahat/").is_err());
        assert!(GatewayUrl::parse("ws://127.5.0.9:18789/").unwrap().is_loopback());
        assert!(!GatewayUrl::parse("ws://127.0.0.999:18789/").unwrap().is_loopback());
        assert!(GatewayUrl::parse("ws://192.168.1.2/").unwrap().needs_plaintext_warning());
        assert!(!GatewayUrl::parse("wss://192.168.1.2/").unwrap().needs_plaintext_warning());
        assert!(!GatewayUrl::parse(DEFAULT_GATEWAY_URL).unwrap().needs_plaintext_warning());
    }

    #[test]
    fn event_chat_diurai() {
        let delta = Frame::parse(r#"{"type":"event","event":"chat","seq":9,"payload":{
            "runId":"r1","sessionKey":"agent:main:main","seq":2,
            "state":"delta","deltaText":"ha"}}"#).unwrap();
        let chat = ChatEvent::from_frame(&delta).unwrap();
        assert_eq!(chat.state, ChatState::Delta);
        assert_eq!(chat.delta_text.as_deref(), Some("ha"));
        assert!(!chat.is_terminal());
        let fin = ChatEvent::from_payload(&json!({
            "state":"final","message":{"role":"assistant","content":[
                {"type":"text","text":"halo "},{"type":"text","text":"dunia"}]}}));
        assert_eq!(fin.final_text.as_deref(), Some("halo dunia"));
        assert!(fin.is_terminal());
        let galat = ChatEvent::from_payload(&json!({"state":"error","errorMessage":"boom"}));
        assert_eq!(galat.error_message.as_deref(), Some("boom"));
        assert!(ChatEvent::from_frame(&Frame::parse(
            r#"{"type":"event","event":"tick","payload":{}}"#).unwrap()).is_none());
        assert_eq!(chat_abort_params(MAIN_SESSION_KEY, Some("r1"))["runId"], "r1");
        assert_eq!(sessions_list_params(10)["limit"], 10);
    }

    #[test]
    fn next_event_menguras_antrean_dan_melewati_tick() {
        let masuk = vec![
            json!({"type":"event","event":"connect.challenge",
                   "payload":{"nonce":"n"}}).to_string(),
            json!({"type":"res","id":"connect-1","ok":true,"payload":{
                "type":"hello-ok","protocol":4,
                "server":{"version":"0.1.0","connId":"c1"},
                "features":{"methods":["health"],"events":["chat","tick"]},
                "auth":{"role":"operator","scopes":[]},
                "policy":{"tickIntervalMs":30000,"maxPayload":26214400}}}).to_string(),
            json!({"type":"event","event":"tick","payload":{"ts":1}}).to_string(),
            json!({"type":"event","event":"chat","payload":{
                "state":"final","message":{"content":[{"type":"text","text":"ok"}]}}}).to_string(),
        ];
        let mut klien = GatewayClient::new(MockTransport::with_incoming(masuk));
        klien.handshake(&ConnectParams::operator(client_info())).unwrap();
        let hello = klien.hello.as_ref().unwrap();
        assert_eq!(hello.tick_interval_ms, Some(30_000));
        assert_eq!(hello.server_version.as_deref(), Some("0.1.0"));
        let chat = klien.next_chat_event().unwrap();
        assert_eq!(chat.final_text.as_deref(), Some("ok"));
    }

    #[test]
    fn chat_dan_backoff() {
        let p = chat_send_params(MAIN_SESSION_KEY, "halo", &idempotency_key("app", 3, 1000));
        assert_eq!(p["sessionKey"], "agent:main:main");
        assert_eq!(p["idempotencyKey"], "app-1000-3");
        assert_eq!(backoff_ms(0, 0), 500);
        assert_eq!(backoff_ms(1, 100), 1100);
        assert_eq!(backoff_ms(99, 9999), 30_250);
    }
}

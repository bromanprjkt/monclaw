//! Gateway dasar: server HTTP (std TCP, satu thread per koneksi).
//! Endpoint: GET /health, GET /status, POST /chat {"message":"...","session":"utama"}.
//! Bila config gateway.token_env terisi, wajib header Authorization: Bearer <token>.

pub mod ed25519;
pub mod kanal_auto;
pub mod lanjut;
pub mod methods;
pub mod protocol;
pub mod registry;
pub mod sisa;
pub mod ui_tertanam;

use monclaw_agent::Agen;
use monclaw_core::{Config, Hasil, Sesi};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub struct Gateway {
    config: Config,
    state_dir: PathBuf,
    token: Option<String>,
    /// Registry bersama semua koneksi (pairing/node/presence/...).
    registry: std::sync::Arc<registry::Registry>,
}

impl Gateway {
    pub fn baru(config: Config, state_dir: PathBuf) -> Self {
        let token = config.gateway.token_env.as_ref()
            .and_then(|env| std::env::var(env).ok()).filter(|t| !t.trim().is_empty());
        let registry = registry::Registry::baru(&state_dir, config.clone());
        Self { config, state_dir, token, registry }
    }

    pub fn jalankan(&self) -> Hasil<()> {
        let alamat = format!("{}:{}", self.config.gateway.host, self.config.gateway.port);
        let pendengar = TcpListener::bind(&alamat)
            .map_err(|e| format!("Gateway gagal bind {alamat}: {e}"))?;
        println!("MonClaw gateway jalan di http://{alamat} (Ctrl+C untuk berhenti)");
        // Kanal balas-otomatis ikut menyala bersama gateway — tidak
        // perlu daemon manual terpisah (opt-out: MONCLAW_GATEWAY_CHANNELS=0).
        kanal_auto::mulai_kanal_otomatis(&self.config, &self.state_dir);
        let bersama = Arc::new(Mutex::new(())); // serialisasi putaran agen
        for aliran in pendengar.incoming() {
            let Ok(mut aliran) = aliran else { continue };
            let config = self.config.clone();
            let state_dir = self.state_dir.clone();
            let token = self.token.clone();
            let kunci = Arc::clone(&bersama);
            let registry = Arc::clone(&self.registry);
            std::thread::spawn(move || {
                let _ = tangani(&mut aliran, &config, &state_dir,
                                token.as_deref(), &kunci, &registry);
            });
        }
        Ok(())
    }
}

fn baca_permintaan(aliran: &mut TcpStream) -> Hasil<(String, String, Vec<(String, String)>, String)> {
    let mut buf = Vec::new();
    let mut potongan = [0u8; 4096];
    let mut panjang_isi = 0usize;
    let mut akhir_header: Option<usize> = None;
    loop {
        let n = aliran.read(&mut potongan).map_err(|e| e.to_string())?;
        if n == 0 { break; }
        buf.extend_from_slice(&potongan[..n]);
        if akhir_header.is_none() {
            if let Some(pos) = cari(&buf, b"\r\n\r\n") {
                akhir_header = Some(pos + 4);
                let header = String::from_utf8_lossy(&buf[..pos]).to_string();
                for baris in header.lines() {
                    if let Some((k, v)) = baris.split_once(':') {
                        if k.trim().eq_ignore_ascii_case("content-length") {
                            panjang_isi = v.trim().parse().unwrap_or(0);
                        }
                    }
                }
            }
        }
        if let Some(awal) = akhir_header {
            if buf.len() >= awal + panjang_isi { break; }
        }
        if buf.len() > 1_000_000 { break; }
    }
    let teks = String::from_utf8_lossy(&buf).to_string();
    let (kepala, isi) = teks.split_once("\r\n\r\n").unwrap_or((&teks, ""));
    let mut baris = kepala.lines();
    let baris_pertama = baris.next().unwrap_or("");
    let mut bagian = baris_pertama.split_whitespace();
    let metode = bagian.next().unwrap_or("").to_string();
    let jalur = bagian.next().unwrap_or("/").to_string();
    let header: Vec<(String, String)> = baris.filter_map(|b| {
        b.split_once(':').map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
    }).collect();
    Ok((metode, jalur, header, isi.chars().take(panjang_isi.max(isi.len())).collect()))
}

fn cari(haystack: &[u8], jarum: &[u8]) -> Option<usize> {
    haystack.windows(jarum.len()).position(|w| w == jarum)
}

fn kirim_json(aliran: &mut TcpStream, kode: u16, v: &Value) -> Hasil<()> {
    let isi = v.to_string();
    let status = match kode { 200 => "OK", 400 => "Bad Request", 401 => "Unauthorized",
        404 => "Not Found", _ => "Internal Server Error" };
    let resp = format!("HTTP/1.1 {kode} {status}\r\nContent-Type: application/json\r\n\
        Content-Length: {}\r\nConnection: close\r\n\r\n{isi}", isi.len());
    aliran.write_all(resp.as_bytes()).map_err(|e| e.to_string())
}

fn tangani(aliran: &mut TcpStream, config: &Config, state_dir: &PathBuf,
           token: Option<&str>, kunci: &Arc<Mutex<()>>,
           registry: &Arc<registry::Registry>) -> Hasil<()> {
    let (metode, jalur, header, isi) = baca_permintaan(aliran)?;
    let jalur_bersih = jalur.split('?').next().unwrap_or("/");
    // /ws dan upgrade WS lain tidak digerbangi header Authorization:
    // Control UI mengautentikasi di frame connect (params.auth.token),
    // seperti gateway TS. Token header/query tetap diterima sebagai cadangan.
    let jalur_api = matches!(jalur_bersih, "/status" | "/chat" | "/chat/stream");
    if let (Some(wajib), true) = (token, jalur_api) {
        let diberi = header.iter().find(|(k, _)| k == "authorization")
            .map(|(_, v)| v.strip_prefix("Bearer ").unwrap_or(v).to_string());
        if diberi.as_deref() != Some(wajib) {
            return kirim_json(aliran, 401, &json!({"error": "token gateway tidak valid"}));
        }
    }
    let upgrade_ws = metode == "GET" && header.iter().any(|(k, v)|
        k == "upgrade" && v.to_ascii_lowercase().contains("websocket"));
    if upgrade_ws {
        return tangani_ws(aliran, config, state_dir, &header, &jalur, token, kunci, registry);
    }
    match (metode.as_str(), jalur_bersih) {
        ("GET", "/health") => kirim_json(aliran, 200, &json!({"ok": true, "service": "monclaw-gateway"})),
        ("GET", "/status") => kirim_json(aliran, 200, &json!({
            "ok": true, "model": config.agents.model,
            "stateDir": state_dir.display().to_string(),
            "version": monclaw_core::VERSI,
            "uiDir": direktori_ui(config, state_dir).map(|d| d.display().to_string()).unwrap_or_else(|| "tertanam".into()),
        })),
        ("POST", "/chat") => {
            let v: Value = serde_json::from_str(&isi).unwrap_or(Value::Null);
            let Some(pesan) = v.get("message").and_then(|m| m.as_str()) else {
                return kirim_json(aliran, 400, &json!({"error": "field \"message\" wajib ada"}));
            };
            let id_sesi = v.get("session").and_then(|s| s.as_str()).unwrap_or("utama");
            let _penjaga = kunci.lock().unwrap_or_else(|e| e.into_inner());
            let agen = match Agen::dari_config(config, state_dir) {
                Ok(a) => a,
                Err(e) => return kirim_json(aliran, 500, &json!({"error": e})),
            };
            let mut sesi = Sesi::muat(state_dir, id_sesi);
            match agen.putaran(&mut sesi, pesan) {
                Ok(h) => {
                    let _ = sesi.simpan(state_dir);
                    kirim_json(aliran, 200, &json!({
                        "reply": h.jawaban, "iterations": h.iterasi, "tools": h.tool_dipakai }))
                }
                Err(e) => kirim_json(aliran, 500, &json!({"error": e})),
            }
        }
        ("POST", "/chat/stream") => tangani_sse(aliran, config, state_dir, &isi, kunci),
        ("GET", "/ws") => tangani_ws(aliran, config, state_dir, &header, &jalur, token, kunci, registry),
        ("GET", _) => match direktori_ui(config, state_dir) {
            Some(ui) => sajikan_ui(aliran, &ui, jalur_bersih),
            None => sajikan_ui_tertanam(aliran, jalur_bersih),
        },
        _ => kirim_json(aliran, 404, &json!({"error": "endpoint tidak ditemukan",
            "endpoints": ["GET /health", "GET /status", "POST /chat", "POST /chat/stream", "GET /ws"]})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gateway_health_status_chat_mock() {
        let state = std::env::temp_dir().join(format!("monclaw-gw-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&state);
        std::fs::create_dir_all(&state).unwrap();
        let mut config = Config::default();
        config.agents.model = "mock/mock".into();
        config.gateway.port = 0; // diganti manual di bawah lewat bind sendiri
        // Bind port bebas dulu untuk tahu nomornya.
        let pendengar = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = pendengar.local_addr().unwrap().port();
        drop(pendengar);
        config.gateway.port = port;
        let gw = Gateway::baru(config, state.clone());
        std::thread::spawn(move || { let _ = gw.jalankan(); });
        std::thread::sleep(std::time::Duration::from_millis(300));
        let minta = |permintaan: &str| -> String {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.write_all(permintaan.as_bytes()).unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            out
        };
        assert!(minta("GET /health HTTP/1.1\r\nHost: x\r\n\r\n").contains("\"ok\":true"));
        assert!(minta("GET /status HTTP/1.1\r\nHost: x\r\n\r\n").contains("mock/mock"));
        let badan = r#"{"message":"halo gateway"}"#;
        let resp = minta(&format!("POST /chat HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{badan}", badan.len()));
        assert!(resp.contains("halo gateway"), "{resp}");
        assert!(minta("POST /ngawur HTTP/1.1\r\nHost: x\r\nContent-Length: 0\r\n\r\n").contains("404"));
        // UI tertanam: GET / 200 HTML walau tidak ada dist eksternal.
        let ui = minta("GET / HTTP/1.1\r\nHost: x\r\n\r\n");
        assert!(ui.contains("200 OK") && ui.contains("MonClaw"), "{ui}");
        let _ = std::fs::remove_dir_all(&state);
    }
}

// ---------- UI web bawaan, SSE, WebSocket ----------

/// Direktori UI eksternal: env MONCLAW_UI_DIR > config gateway.ui_dir >
/// <state>/control-ui > di samping binary (control-ui/) >
/// ../share/monclaw/control-ui. Bila tidak ada, gateway menyajikan
/// Control UI tertanam di binary (ui_tertanam), jadi rilis binary
/// tunggal tetap punya UI web tanpa berkas tambahan.
pub fn direktori_ui(config: &Config, state_dir: &PathBuf) -> Option<PathBuf> {
    let kandidat: Vec<PathBuf> = [
        std::env::var("MONCLAW_UI_DIR").ok().map(PathBuf::from),
        config.gateway.ui_dir.clone().map(PathBuf::from),
        Some(state_dir.join("control-ui")),
        std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("control-ui"))),
        std::env::current_exe().ok().and_then(|e| e.parent()
            .map(|d| d.join("../share/monclaw/control-ui"))),
    ].into_iter().flatten().collect();
    kandidat.into_iter().find(|d| d.join("index.html").is_file())
}

fn tipe_konten(jalur: &std::path::Path) -> &'static str {
    match jalur.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "webmanifest" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "mp4" => "video/mp4",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn kirim_berkas(aliran: &mut TcpStream, jalur: &std::path::Path) -> Hasil<()> {
    let isi = std::fs::read(jalur).map_err(|e| e.to_string())?;
    let kepala = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        tipe_konten(jalur), isi.len());
    aliran.write_all(kepala.as_bytes()).map_err(|e| e.to_string())?;
    aliran.write_all(&isi).map_err(|e| e.to_string())
}

/// Sajikan Control UI tertanam; rute SPA -> halaman yang sama,
/// aset berekstensi yang tidak ada tetap 404.
fn sajikan_ui_tertanam(aliran: &mut TcpStream, jalur_url: &str) -> Hasil<()> {
    let bersih = jalur_url.trim_start_matches('/');
    if !bersih.is_empty() && bersih.contains('.') && bersih != "index.html" {
        return kirim_json(aliran, 404, &json!({"error": "berkas UI tidak ditemukan"}));
    }
    let isi = ui_tertanam::HTML;
    let kepala = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n", isi.len());
    aliran.write_all(kepala.as_bytes()).map_err(|e| e.to_string())?;
    aliran.write_all(isi.as_bytes()).map_err(|e| e.to_string())
}

/// Sajikan berkas UI statis; jalur SPA tak dikenal -> index.html.
/// Penjaga traversal: hasil normalisasi wajib di dalam direktori UI.
fn sajikan_ui(aliran: &mut TcpStream, ui: &PathBuf, jalur_url: &str) -> Hasil<()> {
    let bersih = jalur_url.trim_start_matches('/');
    let bersih = if bersih.is_empty() { "index.html" } else { bersih };
    // Tolak .. dan backslash mentah.
    if bersih.split('/').any(|s| s == "..") || bersih.contains('\\') {
        return kirim_json(aliran, 404, &json!({"error": "jalur tidak valid"}));
    }
    let target = ui.join(bersih);
    if target.is_file() {
        return kirim_berkas(aliran, &target);
    }
    // Aset hilang tetap 404; rute SPA (tanpa ekstensi) ke index.html.
    if bersih.contains('.') {
        return kirim_json(aliran, 404, &json!({"error": "berkas UI tidak ditemukan"}));
    }
    kirim_berkas(aliran, &ui.join("index.html"))
}

/// POST /chat/stream -> SSE: event delta* lalu done/error.
fn tangani_sse(aliran: &mut TcpStream, config: &Config, state_dir: &PathBuf,
               isi: &str, kunci: &Arc<Mutex<()>>) -> Hasil<()> {
    let v: Value = serde_json::from_str(isi).unwrap_or(Value::Null);
    let Some(pesan) = v.get("message").and_then(|m| m.as_str()).map(String::from) else {
        return kirim_json(aliran, 400, &json!({"error": "field \"message\" wajib ada"}));
    };
    let id_sesi = v.get("session").and_then(|s| s.as_str()).unwrap_or("utama").to_string();
    aliran.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
        Cache-Control: no-cache\r\nConnection: close\r\n\r\n").map_err(|e| e.to_string())?;
    let _penjaga = kunci.lock().unwrap_or_else(|e| e.into_inner());
    let hasil = (|| -> Hasil<monclaw_agent::HasilPutaran> {
        let agen = Agen::dari_config(config, state_dir)?;
        let mut sesi = Sesi::muat(state_dir, &id_sesi);
        let mut penulis = aliran.try_clone().map_err(|e| e.to_string())?;
        let h = agen.putaran_stream(&mut sesi, &pesan, &mut |delta| {
            let _ = penulis.write_all(
                format!("event: delta\ndata: {}\n\n", json!({"text": delta})).as_bytes());
            let _ = penulis.flush();
        })?;
        sesi.simpan(state_dir)?;
        Ok(h)
    })();
    match hasil {
        Ok(h) => aliran.write_all(format!("event: done\ndata: {}\n\n",
            json!({"reply": h.jawaban, "iterations": h.iterasi, "tools": h.tool_dipakai}))
            .as_bytes()).map_err(|e| e.to_string()),
        Err(e) => aliran.write_all(format!("event: error\ndata: {}\n\n",
            json!({"error": e})).as_bytes()).map_err(|e| e.to_string()),
    }
}

// --- WebSocket RFC6455 minimal (teks, ping/pong, close) ---

fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for blok in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([blok[i*4], blok[i*4+1], blok[i*4+2], blok[i*4+3]]);
        }
        for i in 16..80 { w[i] = (w[i-3] ^ w[i-8] ^ w[i-14] ^ w[i-16]).rotate_left(1); }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for i in 0..80 {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let tmp = a.rotate_left(5).wrapping_add(f).wrapping_add(e)
                .wrapping_add(k).wrapping_add(w[i]);
            e = d; d = c; c = b.rotate_left(30); b = a; a = tmp;
        }
        h[0] = h[0].wrapping_add(a); h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c); h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for i in 0..5 { out[i*4..i*4+4].copy_from_slice(&h[i].to_be_bytes()); }
    out
}

fn base64(data: &[u8]) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for potong in data.chunks(3) {
        let n = potong.len();
        let b = [potong[0], *potong.get(1).unwrap_or(&0), *potong.get(2).unwrap_or(&0)];
        out.push(T[(b[0] >> 2) as usize] as char);
        out.push(T[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if n > 1 { T[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char } else { '=' });
        out.push(if n > 2 { T[(b[2] & 63) as usize] as char } else { '=' });
    }
    out
}

pub fn kunci_terima_ws(kunci_klien: &str) -> String {
    base64(&sha1(format!("{kunci_klien}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes()))
}

fn kirim_frame_ws(aliran: &mut TcpStream, opcode: u8, muatan: &[u8]) -> Hasil<()> {
    let mut kepala = vec![0x80 | opcode];
    match muatan.len() {
        n if n < 126 => kepala.push(n as u8),
        n if n <= 0xFFFF => { kepala.push(126); kepala.extend_from_slice(&(n as u16).to_be_bytes()); }
        n => { kepala.push(127); kepala.extend_from_slice(&(n as u64).to_be_bytes()); }
    }
    aliran.write_all(&kepala).map_err(|e| e.to_string())?;
    aliran.write_all(muatan).map_err(|e| e.to_string())?;
    aliran.flush().map_err(|e| e.to_string())
}

/// Baca satu frame klien (wajib masked). None = koneksi tutup.
fn baca_frame_ws(aliran: &mut TcpStream) -> Option<(bool, u8, Vec<u8>)> {
    let mut h = [0u8; 2];
    aliran.read_exact(&mut h).ok()?;
    let fin = h[0] & 0x80 != 0;
    let opcode = h[0] & 0x0F;
    let masked = h[1] & 0x80 != 0;
    let mut panjang = (h[1] & 0x7F) as usize;
    if panjang == 126 {
        let mut b = [0u8; 2];
        aliran.read_exact(&mut b).ok()?;
        panjang = u16::from_be_bytes(b) as usize;
    } else if panjang == 127 {
        let mut b = [0u8; 8];
        aliran.read_exact(&mut b).ok()?;
        panjang = u64::from_be_bytes(b) as usize;
    }
    if panjang as u64 > protocol::MAKS_PAYLOAD { return None; }
    let mut topeng = [0u8; 4];
    if masked { aliran.read_exact(&mut topeng).ok()?; }
    let mut muatan = vec![0u8; panjang];
    aliran.read_exact(&mut muatan).ok()?;
    if masked {
        for i in 0..panjang { muatan[i] ^= topeng[i % 4]; }
    }
    Some((fin, opcode, muatan))
}

/// Upgrade WebSocket (jalur apa pun, termasuk "/" yang didial Control UI
/// dan "/ws" lama): protokol gateway TS — event connect.challenge, frame
/// req "connect" -> res hello-ok, lalu req/res/event (lihat protocol.rs).
/// Klien lama yang mengirim {"message":"..."} sebagai frame pertama tetap
/// dilayani mode legacy {"type":"reply",...} (setelah frame challenge).
fn tangani_ws(aliran: &mut TcpStream, config: &Config, state_dir: &PathBuf,
              header: &[(String, String)], jalur: &str, token: Option<&str>,
              kunci: &Arc<Mutex<()>>,
              registry: &Arc<registry::Registry>) -> Hasil<()> {
    let Some(kunci_klien) = header.iter().find(|(k, _)| k == "sec-websocket-key")
        .map(|(_, v)| v.clone()) else {
        return kirim_json(aliran, 400, &json!({"error": "header Sec-WebSocket-Key wajib ada"}));
    };
    let terima = kunci_terima_ws(&kunci_klien);
    aliran.write_all(format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\
         Connection: Upgrade\r\nSec-WebSocket-Accept: {terima}\r\n\r\n").as_bytes())
        .map_err(|e| e.to_string())?;

    // Penulis bersama: loop baca, thread chat streaming, dan thread tick.
    let penulis = Arc::new(Mutex::new(
        aliran.try_clone().map_err(|e| e.to_string())?));
    let pengirim: protocol::PengirimFrame = {
        let penulis = Arc::clone(&penulis);
        Arc::new(move |frame: Value| {
            if let Ok(mut p) = penulis.lock() {
                let _ = kirim_frame_ws(&mut p, 1, frame.to_string().as_bytes());
            }
        })
    };

    let mut ctx = protocol::KonteksProtokol::baru(
        config.clone(), state_dir.clone(), token.map(String::from),
        Arc::clone(kunci))
        .dengan_registry(Arc::clone(registry));
    ctx.token_header = header.iter().find(|(k, _)| k == "authorization")
        .map(|(_, v)| v.strip_prefix("Bearer ").unwrap_or(v).trim().to_string())
        .filter(|t| !t.is_empty())
        .or_else(|| jalur.split_once('?').and_then(|(_, q)| {
            q.split('&').find_map(|pasangan| pasangan.strip_prefix("token="))
                .map(|t| t.to_string()).filter(|t| !t.is_empty())
        }));

    let mut sesi = protocol::SesiProtokol::baru(Arc::clone(&pengirim));
    pengirim(sesi.frame_challenge());

    // Tick berkala seperti TS (policy.tickIntervalMs); UI memakainya
    // sebagai heartbeat koneksi.
    {
        let hidup = Arc::clone(&ctx.hidup);
        let pengirim_tick = Arc::clone(&pengirim);
        std::thread::spawn(move || {
            while hidup.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(
                    protocol::TICK_INTERVAL_MS));
                if !hidup.load(std::sync::atomic::Ordering::Relaxed) { break; }
                pengirim_tick(protocol::frame_event("tick",
                    json!({"ts": protocol::sekarang_ms()}), None));
            }
        });
    }

    #[derive(PartialEq)]
    enum Mode { Belum, Protokol, Legacy }
    let mut mode = Mode::Belum;
    let mut fragmen: Vec<u8> = Vec::new();
    let hasil = (|| -> Hasil<()> {
        loop {
            let Some((fin, opcode, muatan)) = baca_frame_ws(aliran) else { break };
            match opcode {
                8 => {
                    if let Ok(mut p) = penulis.lock() {
                        let _ = kirim_frame_ws(&mut p, 8, &muatan);
                    }
                    break;
                }
                9 => {
                    if let Ok(mut p) = penulis.lock() {
                        kirim_frame_ws(&mut p, 10, &muatan)?;
                    }
                }
                0 | 1 | 2 => {
                    fragmen.extend_from_slice(&muatan);
                    if !fin { continue; }
                    let teks = String::from_utf8_lossy(&fragmen).to_string();
                    fragmen.clear();
                    if mode == Mode::Belum {
                        // Frame req = protokol TS; {"message":...} = legacy.
                        mode = if protocol::parse_frame(&teks).is_ok() {
                            Mode::Protokol
                        } else if serde_json::from_str::<Value>(&teks).ok()
                            .and_then(|v| v.get("message")
                                .and_then(|m| m.as_str()).map(String::from))
                            .is_some() {
                            Mode::Legacy
                        } else {
                            Mode::Protokol
                        };
                    }
                    match mode {
                        Mode::Protokol => {
                            match sesi.tangani_teks(&teks, &ctx) {
                                protocol::Aksi::Lanjut => {}
                                protocol::Aksi::Tutup(kode, alasan) => {
                                    let mut isi = kode.to_be_bytes().to_vec();
                                    isi.extend_from_slice(
                                        alasan.chars().take(100)
                                            .collect::<String>().as_bytes());
                                    if let Ok(mut p) = penulis.lock() {
                                        let _ = kirim_frame_ws(&mut p, 8, &isi);
                                    }
                                    break;
                                }
                            }
                        }
                        Mode::Legacy => {
                            let v: Value = serde_json::from_str(&teks)
                                .unwrap_or(Value::Null);
                            let pesan = v.get("message")
                                .and_then(|m| m.as_str()).unwrap_or(&teks)
                                .to_string();
                            let id_sesi = v.get("session")
                                .and_then(|s| s.as_str()).unwrap_or("utama")
                                .to_string();
                            let balasan = {
                                let _penjaga = kunci.lock()
                                    .unwrap_or_else(|e| e.into_inner());
                                match Agen::dari_config(config, state_dir) {
                                    Ok(agen) => {
                                        let mut sesi_legacy =
                                            Sesi::muat(state_dir, &id_sesi);
                                        match agen.putaran(&mut sesi_legacy, &pesan) {
                                            Ok(h) => {
                                                let _ = sesi_legacy.simpan(state_dir);
                                                json!({"type":"reply",
                                                    "reply":h.jawaban,
                                                    "tools":h.tool_dipakai})
                                            }
                                            Err(e) => json!({"type":"error","error":e}),
                                        }
                                    }
                                    Err(e) => json!({"type":"error","error":e}),
                                }
                            };
                            pengirim(balasan);
                        }
                        Mode::Belum => unreachable!(),
                    }
                }
                _ => {}
            }
        }
        Ok(())
    })();
    ctx.hidup.store(false, std::sync::atomic::Ordering::Relaxed);
    sesi.putus(&ctx);
    hasil
}

#[cfg(test)]
mod tests_ws {
    use super::*;
    #[test]
    fn sha1_base64_kunci_ws() {
        // Contoh RFC6455.
        assert_eq!(kunci_terima_ws("dGhlIHNhbXBsZSBub25jZQ=="),
                   "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
        assert_eq!(base64(b"halo"), "aGFsbw==");
    }
    #[test]
    fn ui_traversal_ditolak() {
        let d = std::env::temp_dir().join(format!("monclaw-ui-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("assets")).unwrap();
        std::fs::write(d.join("index.html"), "<html>ui</html>").unwrap();
        std::fs::write(d.join("assets/app.js"), "x").unwrap();
        let mut config = Config::default();
        config.agents.model = "mock/mock".into();
        config.gateway.ui_dir = Some(d.display().to_string());
        let pendengar = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = pendengar.local_addr().unwrap().port();
        drop(pendengar);
        config.gateway.port = port;
        let gw = Gateway::baru(config, d.clone());
        std::thread::spawn(move || { let _ = gw.jalankan(); });
        std::thread::sleep(std::time::Duration::from_millis(300));
        let minta = |req: &str| -> String {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.write_all(req.as_bytes()).unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            out
        };
        assert!(minta("GET / HTTP/1.1\r\nHost: x\r\n\r\n").contains("<html>ui</html>"));
        assert!(minta("GET /assets/app.js HTTP/1.1\r\nHost: x\r\n\r\n").contains("text/javascript"));
        assert!(minta("GET /rute/spa HTTP/1.1\r\nHost: x\r\n\r\n").contains("<html>ui</html>"));
        assert!(minta("GET /../rahasia HTTP/1.1\r\nHost: x\r\n\r\n").contains("404"));
        // SSE chat mock
        let badan = r#"{"message":"halo sse"}"#;
        let resp = minta(&format!("POST /chat/stream HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{badan}", badan.len()));
        assert!(resp.contains("event: delta") && resp.contains("halo sse"), "{resp}");
        assert!(resp.contains("event: done"), "{resp}");
        let _ = std::fs::remove_dir_all(&d);
    }
    fn kirim_frame_klien(s: &mut TcpStream, teks: &str) {
        let muatan = teks.as_bytes();
        let topeng = [1u8, 2, 3, 4];
        let mut kepala = vec![0x81u8];
        if muatan.len() < 126 {
            kepala.push(0x80 | muatan.len() as u8);
        } else {
            kepala.push(0x80 | 126);
            kepala.extend_from_slice(&(muatan.len() as u16).to_be_bytes());
        }
        kepala.extend_from_slice(&topeng);
        s.write_all(&kepala).unwrap();
        let tertopeng: Vec<u8> = muatan.iter().enumerate()
            .map(|(i, b)| b ^ topeng[i % 4]).collect();
        s.write_all(&tertopeng).unwrap();
    }

    fn baca_frame_server(s: &mut TcpStream) -> Value {
        let mut h = [0u8; 2];
        s.read_exact(&mut h).unwrap();
        let mut panjang = (h[1] & 0x7F) as usize;
        if panjang == 126 {
            let mut b = [0u8; 2];
            s.read_exact(&mut b).unwrap();
            panjang = u16::from_be_bytes(b) as usize;
        } else if panjang == 127 {
            let mut b = [0u8; 8];
            s.read_exact(&mut b).unwrap();
            panjang = u64::from_be_bytes(b) as usize;
        }
        let mut muatan = vec![0u8; panjang];
        s.read_exact(&mut muatan).unwrap();
        serde_json::from_slice(&muatan).unwrap_or(Value::Null)
    }

    #[test]
    fn ws_protokol_ts_di_akar_seperti_control_ui() {
        let state = std::env::temp_dir()
            .join(format!("monclaw-ws-proto-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&state);
        std::fs::create_dir_all(&state).unwrap();
        let mut config = Config::default();
        config.agents.model = "mock/mock".into();
        let pendengar = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = pendengar.local_addr().unwrap().port();
        drop(pendengar);
        config.gateway.port = port;
        let gw = Gateway::baru(config, state.clone());
        std::thread::spawn(move || { let _ = gw.jalankan(); });
        std::thread::sleep(std::time::Duration::from_millis(300));
        // Control UI mendial WS ke origin akar, bukan /ws.
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(std::time::Duration::from_secs(10))).unwrap();
        s.write_all(b"GET / HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\n\
            Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
            Sec-WebSocket-Version: 13\r\n\r\n").unwrap();
        // Baca header 101 byte demi byte sampai \r\n\r\n.
        let mut kepala = Vec::new();
        let mut satu = [0u8; 1];
        while !kepala.ends_with(b"\r\n\r\n") {
            s.read_exact(&mut satu).unwrap();
            kepala.push(satu[0]);
        }
        assert!(String::from_utf8_lossy(&kepala).contains("101"), "{kepala:?}");
        let challenge = baca_frame_server(&mut s);
        assert_eq!(challenge["event"], "connect.challenge");
        kirim_frame_klien(&mut s, &json!({
            "type": "req", "id": "connect-1", "method": "connect",
            "params": {"minProtocol": 4, "maxProtocol": 4,
                "client": {"id": "monclaw-control-ui", "version": "2026.12.17",
                           "platform": "web", "mode": "ui"},
                "role": "operator",
                "scopes": ["operator.admin", "operator.read", "operator.write"]},
        }).to_string());
        let hello = baca_frame_server(&mut s);
        assert_eq!(hello["id"], "connect-1");
        assert_eq!(hello["payload"]["type"], "hello-ok");
        let _health_event = baca_frame_server(&mut s);
        kirim_frame_klien(&mut s, &json!({
            "type": "req", "id": "h1", "method": "health", "params": {},
        }).to_string());
        let health = baca_frame_server(&mut s);
        assert_eq!(health["payload"]["ok"], true);
        kirim_frame_klien(&mut s, &json!({
            "type": "req", "id": "s1", "method": "chat.send",
            "params": {"sessionKey": "agent:main:main",
                       "message": "halo lewat ws",
                       "idempotencyKey": "run-ws-1"},
        }).to_string());
        let mut dapat_final = false;
        for _ in 0..50 {
            let f = baca_frame_server(&mut s);
            if f["event"] == "chat" && f["payload"]["state"] == "final" {
                assert!(f["payload"]["message"]["content"][0]["text"]
                    .as_str().unwrap().contains("halo lewat ws"));
                dapat_final = true;
                break;
            }
        }
        assert!(dapat_final, "event chat final tidak datang");
        let _ = std::fs::remove_dir_all(&state);
    }

    fn sambung_ws(port: u16) -> (TcpStream, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(std::time::Duration::from_secs(10))).unwrap();
        s.write_all(b"GET / HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\n\
            Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\
            Sec-WebSocket-Version: 13\r\n\r\n").unwrap();
        let mut kepala = Vec::new();
        let mut satu = [0u8; 1];
        while !kepala.ends_with(b"\r\n\r\n") {
            s.read_exact(&mut satu).unwrap();
            kepala.push(satu[0]);
        }
        assert!(String::from_utf8_lossy(&kepala).contains("101"));
        let challenge = baca_frame_server(&mut s);
        assert_eq!(challenge["event"], "connect.challenge");
        let nonce = challenge["payload"]["nonce"].as_str()
            .unwrap().to_string();
        (s, nonce)
    }

    fn baca_sampai(s: &mut TcpStream, cocok: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..50 {
            let f = baca_frame_server(s);
            if cocok(&f) { return f; }
        }
        panic!("frame yang dicari tidak datang");
    }

    #[test]
    fn ws_node_dan_operator_berbagi_registry() {
        let state = std::env::temp_dir()
            .join(format!("monclaw-ws-node-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&state);
        std::fs::create_dir_all(&state).unwrap();
        let mut config = Config::default();
        config.agents.model = "mock/mock".into();
        let pendengar = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = pendengar.local_addr().unwrap().port();
        drop(pendengar);
        config.gateway.port = port;
        let gw = Gateway::baru(config, state.clone());
        std::thread::spawn(move || { let _ = gw.jalankan(); });
        std::thread::sleep(std::time::Duration::from_millis(300));
        // Node connect (tanpa token gateway -> auto-pair lokal),
        // identitas Ed25519 nyata bertanda tangan nonce challenge.
        let (mut node, nonce) = sambung_ws(port);
        let (node_id, device) = crate::ed25519::uji::perangkat(
            &[9u8; 32], "node-host", "node", "node", &[], None,
            &nonce, Some("linux"), None);
        kirim_frame_klien(&mut node, &json!({
            "type": "req", "id": "n1", "method": "connect",
            "params": {"minProtocol": 4, "maxProtocol": 4,
                "client": {"id": "node-host", "version": "1",
                           "platform": "linux", "mode": "node"},
                "role": "node", "commands": ["system.run"],
                "device": device},
        }).to_string());
        let hello = baca_sampai(&mut node, |f| f["id"] == "n1");
        assert_eq!(hello["payload"]["auth"]["role"], "node");
        // Operator connect di koneksi lain melihat node yang sama.
        let (mut op, _nonce_op) = sambung_ws(port);
        kirim_frame_klien(&mut op, &json!({
            "type": "req", "id": "c1", "method": "connect",
            "params": {"minProtocol": 4, "maxProtocol": 4,
                "client": {"id": "monclaw-control-ui", "version": "1",
                           "platform": "web", "mode": "ui"},
                "role": "operator", "scopes": ["operator.admin"]},
        }).to_string());
        let hello = baca_sampai(&mut op, |f| f["id"] == "c1");
        assert_eq!(hello["payload"]["snapshot"]["presence"]
            .as_array().unwrap().len(), 2);
        kirim_frame_klien(&mut op, &json!({
            "type": "req", "id": "l1", "method": "node.list", "params": {},
        }).to_string());
        let daftar = baca_sampai(&mut op, |f| f["id"] == "l1");
        assert_eq!(daftar["payload"]["nodes"][0]["nodeId"], node_id.as_str());
        assert_eq!(daftar["payload"]["nodes"][0]["connected"], true);
        // Invoke lewat WS sungguhan: operator menunggu, node menjawab.
        kirim_frame_klien(&mut op, &json!({
            "type": "req", "id": "i1", "method": "node.invoke",
            "params": {"nodeId": node_id.clone(), "command": "system.run",
                       "timeoutMs": 5000, "idempotencyKey": "ws-1"},
        }).to_string());
        let ev = baca_sampai(&mut node,
            |f| f["event"] == "node.invoke.request");
        let invoke_id = ev["payload"]["id"].as_str().unwrap().to_string();
        kirim_frame_klien(&mut node, &json!({
            "type": "req", "id": "r1", "method": "node.invoke.result",
            "params": {"id": invoke_id, "nodeId": node_id.clone(), "ok": true,
                       "payload": {"stdout": "dari node"}},
        }).to_string());
        let hasil = baca_sampai(&mut op, |f| f["id"] == "i1");
        assert_eq!(hasil["payload"]["ok"], true, "{hasil}");
        assert_eq!(hasil["payload"]["payload"]["stdout"], "dari node");
        let _ = std::fs::remove_dir_all(&state);
    }
}

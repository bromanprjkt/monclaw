//! Tool browser JavaScript lewat Chrome DevTools Protocol (CDP).
//!
//! Meluncurkan Chromium/Chrome headless bila binary-nya ditemukan
//! (`MONCLAW_CHROME`, lalu jalur umum, lalu PATH), mengambil target halaman
//! dari endpoint HTTP DevTools `GET /json/list`, lalu berbicara CDP di atas
//! WebSocket. Klien WebSocket-nya minimal dan ditulis sendiri (handshake,
//! frame termasking, fragmentasi, ping/pong) agar tidak menambah dependensi;
//! hanya `ws://` (CDP lokal), `wss://` ditolak dengan pesan jelas.
//!
//! Bila tidak ada browser terpasang, tool gagal dengan pesan Bahasa
//! Indonesia yang menyebut cara memperbaikinya — bukan panic, bukan diam.
//! Di VM pengembangan saat ini memang tidak ada Chromium/Chrome, jadi jalur
//! peluncuran nyata belum terverifikasi di sini; protokolnya diuji melawan
//! server CDP tiruan lokal (lihat tests).

use crate::{ambil_str, base64, jalur_dalam_workspace, KonteksTool, Tool};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PESAN_TIDAK_ADA: &str = "Browser Chromium/Chrome tidak ditemukan. Pasang Chromium atau Google Chrome, \
    atau set variabel lingkungan MONCLAW_CHROME ke jalur binary-nya (mis. /usr/bin/chromium).";

fn dapat_dieksekusi(p: &Path) -> bool {
    if !p.is_file() { return false; }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(p).map(|m| m.permissions().mode() & 0o111 != 0).unwrap_or(false)
    }
    #[cfg(not(unix))]
    { true }
}

const NAMA_DI_PATH: &[&str] = &[
    "chromium", "chromium-browser", "google-chrome", "google-chrome-stable", "chrome",
];

fn jalur_umum() -> Vec<PathBuf> {
    [
        "/usr/bin/chromium", "/usr/bin/chromium-browser", "/usr/bin/google-chrome",
        "/usr/bin/google-chrome-stable", "/usr/bin/chrome", "/snap/bin/chromium",
        "/opt/google/chrome/chrome", "/usr/local/bin/chromium", "/usr/local/bin/google-chrome",
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
    ].iter().map(PathBuf::from).collect()
}

/// Inti pencarian yang bisa diuji tanpa menyentuh lingkungan proses.
pub fn temukan_browser_dari(
    dari_env: Option<&str>,
    kandidat: &[PathBuf],
    path_env: Option<&str>,
) -> Hasil<PathBuf> {
    if let Some(v) = dari_env.map(str::trim).filter(|v| !v.is_empty()) {
        let p = PathBuf::from(v);
        if dapat_dieksekusi(&p) { return Ok(p); }
        // Nama telanjang di MONCLAW_CHROME dicari juga di PATH.
        if !v.contains('/') && !v.contains('\\') {
            if let Some(ditemukan) = cari_di_path(&[v], path_env) { return Ok(ditemukan); }
        }
        return Err(format!(
            "MONCLAW_CHROME menunjuk ke {v:?} tetapi berkas itu tidak ada/tidak bisa dieksekusi. {PESAN_TIDAK_ADA}"
        ));
    }
    for p in kandidat {
        if dapat_dieksekusi(p) { return Ok(p.clone()); }
    }
    if let Some(p) = cari_di_path(NAMA_DI_PATH, path_env) { return Ok(p); }
    Err(PESAN_TIDAK_ADA.into())
}

fn cari_di_path(nama: &[&str], path_env: Option<&str>) -> Option<PathBuf> {
    let path_env = path_env?;
    for dir in std::env::split_paths(path_env) {
        for n in nama {
            let p = dir.join(n);
            if dapat_dieksekusi(&p) { return Some(p); }
        }
    }
    None
}

/// Cari binary Chromium/Chrome: `MONCLAW_CHROME`, jalur umum, lalu PATH.
pub fn temukan_browser() -> Hasil<PathBuf> {
    temukan_browser_dari(
        std::env::var("MONCLAW_CHROME").ok().as_deref(),
        &jalur_umum(),
        std::env::var("PATH").ok().as_deref(),
    )
}

// ---------------------------------------------------------------------------
// SHA-1 (untuk Sec-WebSocket-Accept) + frame WebSocket minimal.
// ---------------------------------------------------------------------------

pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64) * 8;
    let mut pesan = data.to_vec();
    pesan.push(0x80);
    while pesan.len() % 64 != 56 { pesan.push(0); }
    pesan.extend_from_slice(&bit_len.to_be_bytes());
    for blok in pesan.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([blok[4 * i], blok[4 * i + 1], blok[4 * i + 2], blok[4 * i + 3]]);
        }
        for i in 16..80 { w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1); }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let tmp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wi);
            e = d; d = c; c = b.rotate_left(30); b = a; a = tmp;
        }
        h[0] = h[0].wrapping_add(a); h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c); h[3] = h[3].wrapping_add(d); h[4] = h[4].wrapping_add(e);
    }
    let mut keluar = [0u8; 20];
    for (i, v) in h.iter().enumerate() { keluar[4 * i..4 * i + 4].copy_from_slice(&v.to_be_bytes()); }
    keluar
}

const GUID_WS: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

pub fn hitung_accept(kunci: &str) -> String {
    base64::enkode(&sha1(format!("{kunci}{GUID_WS}").as_bytes()))
}

#[derive(Debug, Clone, PartialEq)]
pub struct FrameWs {
    pub fin: bool,
    pub opcode: u8,
    pub payload: Vec<u8>,
}

/// Enkode satu frame. Klien WAJIB masking (RFC 6455); server tidak.
pub fn enkode_frame(opcode: u8, payload: &[u8], mask: Option<[u8; 4]>) -> Vec<u8> {
    let mut keluar = Vec::with_capacity(payload.len() + 14);
    keluar.push(0x80 | (opcode & 0x0f));
    let bit_mask = if mask.is_some() { 0x80 } else { 0 };
    match payload.len() {
        n if n < 126 => keluar.push(bit_mask | n as u8),
        n if n <= u16::MAX as usize => {
            keluar.push(bit_mask | 126);
            keluar.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            keluar.push(bit_mask | 127);
            keluar.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    if let Some(m) = mask {
        keluar.extend_from_slice(&m);
        keluar.extend(payload.iter().enumerate().map(|(i, b)| b ^ m[i % 4]));
    } else {
        keluar.extend_from_slice(payload);
    }
    keluar
}

/// Dekode satu frame dari awal buffer. `Ok(None)` = buffer belum cukup.
pub fn dekode_frame(buffer: &[u8]) -> Hasil<Option<(FrameWs, usize)>> {
    if buffer.len() < 2 { return Ok(None); }
    let fin = buffer[0] & 0x80 != 0;
    let opcode = buffer[0] & 0x0f;
    let termasking = buffer[1] & 0x80 != 0;
    let mut pos = 2usize;
    let mut panjang = (buffer[1] & 0x7f) as u64;
    if panjang == 126 {
        if buffer.len() < pos + 2 { return Ok(None); }
        panjang = u16::from_be_bytes([buffer[pos], buffer[pos + 1]]) as u64;
        pos += 2;
    } else if panjang == 127 {
        if buffer.len() < pos + 8 { return Ok(None); }
        panjang = u64::from_be_bytes(buffer[pos..pos + 8].try_into().unwrap());
        pos += 8;
    }
    if panjang > 64 * 1024 * 1024 {
        return Err(format!("Frame WebSocket terlalu besar: {panjang} byte"));
    }
    let mask = if termasking {
        if buffer.len() < pos + 4 { return Ok(None); }
        let m: [u8; 4] = buffer[pos..pos + 4].try_into().unwrap();
        pos += 4;
        Some(m)
    } else { None };
    let panjang = panjang as usize;
    if buffer.len() < pos + panjang { return Ok(None); }
    let mut payload = buffer[pos..pos + panjang].to_vec();
    if let Some(m) = mask {
        for (i, b) in payload.iter_mut().enumerate() { *b ^= m[i % 4]; }
    }
    Ok(Some((FrameWs { fin, opcode, payload }, pos + panjang)))
}

fn baca_frame_dari<R: Read>(pembaca: &mut R) -> Hasil<FrameWs> {
    let mut kepala = [0u8; 2];
    pembaca.read_exact(&mut kepala)
        .map_err(|e| format!("Baca frame WebSocket: {e}"))?;
    let mut buffer = kepala.to_vec();
    // Baca sisa header (panjang tambahan + mask) lalu payload persisnya.
    let perlu_header = match kepala[1] & 0x7f { 126 => 2, 127 => 8, _ => 0 }
        + if kepala[1] & 0x80 != 0 { 4 } else { 0 };
    if perlu_header > 0 {
        let mut sisa = vec![0u8; perlu_header];
        pembaca.read_exact(&mut sisa).map_err(|e| format!("Baca header WebSocket: {e}"))?;
        buffer.extend_from_slice(&sisa);
    }
    // Panjang payload diketahui dari header; baca lalu dekode utuh.
    let panjang = match kepala[1] & 0x7f {
        126 => u16::from_be_bytes([buffer[2], buffer[3]]) as usize,
        127 => {
            let n = u64::from_be_bytes(buffer[2..10].try_into().unwrap());
            if n > 64 * 1024 * 1024 { return Err(format!("Frame WebSocket terlalu besar: {n} byte")); }
            n as usize
        }
        n => n as usize,
    };
    let mut payload = vec![0u8; panjang];
    pembaca.read_exact(&mut payload).map_err(|e| format!("Baca payload WebSocket: {e}"))?;
    buffer.extend_from_slice(&payload);
    dekode_frame(&buffer)?.map(|(f, _)| f)
        .ok_or_else(|| "Frame WebSocket tidak lengkap".to_string())
}

fn acak_sederhana() -> u64 {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64).unwrap_or(0);
    nanos ^ ((std::process::id() as u64) << 32) ^ 0x9E3779B97F4A7C15
}

pub struct KoneksiWs {
    baca: BufReader<TcpStream>,
    tulis: TcpStream,
}

impl KoneksiWs {
    /// Sambung ke `ws://host:port/jalur` (CDP lokal). `wss://` ditolak.
    pub fn sambung(url: &str, timeout: Duration) -> Hasil<Self> {
        let sisa = url.strip_prefix("ws://").ok_or_else(|| {
            if url.starts_with("wss://") {
                "WebSocket TLS (wss://) tidak didukung klien CDP minimal ini; CDP lokal memakai ws://".to_string()
            } else {
                format!("URL WebSocket CDP harus diawali ws://: {url}")
            }
        })?;
        let (hostport, jalur) = match sisa.find('/') {
            Some(i) => (&sisa[..i], &sisa[i..]),
            None => (sisa, "/"),
        };
        if hostport.is_empty() { return Err(format!("URL WebSocket CDP tidak valid: {url}")); }
        let alamat: std::net::SocketAddr = hostport.parse()
            .or_else(|_| {
                use std::net::ToSocketAddrs;
                hostport.to_socket_addrs().map_err(|e| e.to_string())?
                    .next().ok_or_else(|| format!("Host tidak ditemukan: {hostport}"))
            })?;
        let mut stream = TcpStream::connect_timeout(&alamat, timeout)
            .map_err(|e| format!("Sambung WebSocket CDP {hostport}: {e}"))?;
        stream.set_read_timeout(Some(timeout)).ok();
        stream.set_write_timeout(Some(timeout)).ok();
        let kunci = base64::enkode(&acak_sederhana().to_be_bytes()
            .iter().chain(acak_sederhana().rotate_left(17).to_be_bytes().iter())
            .copied().collect::<Vec<u8>>());
        let permintaan = format!(
            "GET {jalur} HTTP/1.1\r\nHost: {hostport}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Key: {kunci}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        stream.write_all(permintaan.as_bytes())
            .map_err(|e| format!("Kirim handshake WebSocket: {e}"))?;
        let mut baca = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);
        let mut status = String::new();
        baca.read_line(&mut status).map_err(|e| format!("Baca handshake WebSocket: {e}"))?;
        if !status.contains(" 101") {
            return Err(format!("Handshake WebSocket ditolak: {}", status.trim()));
        }
        let mut accept: Option<String> = None;
        loop {
            let mut baris = String::new();
            let n = baca.read_line(&mut baris).map_err(|e| e.to_string())?;
            if n == 0 || baris == "\r\n" || baris == "\n" { break; }
            if let Some((k, v)) = baris.split_once(':') {
                if k.trim().eq_ignore_ascii_case("sec-websocket-accept") {
                    accept = Some(v.trim().to_string());
                }
            }
        }
        if accept.as_deref() != Some(hitung_accept(&kunci).as_str()) {
            return Err("Handshake WebSocket tidak valid: Sec-WebSocket-Accept tidak cocok".into());
        }
        Ok(Self { baca, tulis: stream })
    }

    pub fn atur_timeout_baca(&self, timeout: Duration) {
        self.baca.get_ref().set_read_timeout(Some(timeout)).ok();
    }

    pub fn kirim_teks(&mut self, teks: &str) -> Hasil<()> {
        let mask = (acak_sederhana() as u32).to_be_bytes();
        self.tulis.write_all(&enkode_frame(0x1, teks.as_bytes(), Some(mask)))
            .map_err(|e| format!("Kirim WebSocket: {e}"))
    }

    fn kirim_frame(&mut self, opcode: u8, payload: &[u8]) -> Hasil<()> {
        let mask = (acak_sederhana() as u32).to_be_bytes();
        self.tulis.write_all(&enkode_frame(opcode, payload, Some(mask)))
            .map_err(|e| format!("Kirim WebSocket: {e}"))
    }

    /// Terima satu pesan teks utuh (fragmentasi digabung, ping dibalas pong).
    pub fn terima_teks(&mut self) -> Hasil<String> {
        let mut gabungan: Vec<u8> = Vec::new();
        loop {
            let frame = baca_frame_dari(&mut self.baca)?;
            match frame.opcode {
                0x9 => self.kirim_frame(0xA, &frame.payload)?, // ping -> pong
                0xA => continue,                                // pong: abaikan
                0x8 => return Err("Koneksi WebSocket CDP ditutup server".into()),
                0x0 | 0x1 | 0x2 => {
                    gabungan.extend_from_slice(&frame.payload);
                    if frame.fin {
                        return Ok(String::from_utf8_lossy(&gabungan).to_string());
                    }
                }
                lain => return Err(format!("Opcode WebSocket tidak dikenal: {lain}")),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// CDP di atas WebSocket.
// ---------------------------------------------------------------------------

/// Bentuk pesan permintaan CDP (JSON-RPC tanpa field "jsonrpc").
pub fn pesan_cdp(id: u64, metode: &str, params: Value) -> Value {
    json!({"id": id, "method": metode, "params": params})
}

pub fn parse_pesan_cdp(teks: &str) -> Hasil<Value> {
    serde_json::from_str(teks).map_err(|e| format!("Pesan CDP bukan JSON valid: {e}"))
}

pub struct KlienCdp {
    ws: KoneksiWs,
    berikut_id: u64,
    /// Peristiwa (tanpa id) yang tiba selagi menunggu respons.
    peristiwa: Vec<Value>,
    pub timeout: Duration,
}

impl KlienCdp {
    pub fn baru(ws: KoneksiWs, timeout: Duration) -> Self {
        Self { ws, berikut_id: 1, peristiwa: Vec::new(), timeout }
    }

    /// Panggil metode CDP; peristiwa yang menyela disimpan untuk
    /// `tunggu_peristiwa`. Mengembalikan field `result`.
    pub fn panggil(&mut self, metode: &str, params: Value) -> Hasil<Value> {
        let id = self.berikut_id;
        self.berikut_id += 1;
        let teks = serde_json::to_string(&pesan_cdp(id, metode, params))
            .map_err(|e| e.to_string())?;
        self.ws.atur_timeout_baca(self.timeout);
        self.ws.kirim_teks(&teks)?;
        loop {
            let mentah = self.ws.terima_teks()
                .map_err(|e| format!("CDP {metode}: {e}"))?;
            let pesan = parse_pesan_cdp(&mentah)?;
            if pesan.get("id").and_then(Value::as_u64) == Some(id) {
                if let Some(galat) = pesan.get("error") {
                    let pesan_galat = galat.get("message").and_then(Value::as_str)
                        .unwrap_or("galat CDP tanpa pesan");
                    return Err(format!("CDP {metode} gagal: {pesan_galat}"));
                }
                return Ok(pesan.get("result").cloned().unwrap_or(Value::Null));
            }
            if pesan.get("method").is_some() {
                self.peristiwa.push(pesan);
            }
            // Respons id lain (tidak seharusnya) diabaikan.
        }
    }

    pub fn tunggu_peristiwa(&mut self, metode: &str, timeout: Duration) -> Hasil<Value> {
        if let Some(pos) = self.peristiwa.iter()
            .position(|p| p.get("method").and_then(Value::as_str) == Some(metode))
        {
            return Ok(self.peristiwa.remove(pos));
        }
        let batas = Instant::now() + timeout;
        loop {
            let sisa = batas.saturating_duration_since(Instant::now());
            if sisa.is_zero() {
                return Err(format!("Timeout menunggu peristiwa CDP {metode}"));
            }
            self.ws.atur_timeout_baca(sisa);
            let mentah = self.ws.terima_teks()
                .map_err(|e| format!("Menunggu peristiwa CDP {metode}: {e}"))?;
            let pesan = parse_pesan_cdp(&mentah)?;
            if pesan.get("method").and_then(Value::as_str) == Some(metode) {
                return Ok(pesan);
            }
            if pesan.get("method").is_some() {
                self.peristiwa.push(pesan);
            }
        }
    }

    /// `Runtime.evaluate` dengan returnByValue + awaitPromise.
    pub fn evaluasi(&mut self, ekspresi: &str) -> Hasil<Value> {
        let hasil = self.panggil("Runtime.evaluate", json!({
            "expression": ekspresi, "returnByValue": true, "awaitPromise": true,
        }))?;
        if let Some(pengecualian) = hasil.get("exceptionDetails") {
            let teks = pengecualian.get("exception")
                .and_then(|e| e.get("description")).and_then(Value::as_str)
                .or_else(|| pengecualian.get("text").and_then(Value::as_str))
                .unwrap_or("pengecualian JavaScript tanpa pesan");
            return Err(format!("JavaScript gagal: {teks}"));
        }
        let objek = hasil.get("result").cloned().unwrap_or(Value::Null);
        if let Some(v) = objek.get("value") { return Ok(v.clone()); }
        if let Some(d) = objek.get("description").and_then(Value::as_str) {
            return Ok(Value::String(d.to_string()));
        }
        Ok(Value::Null)
    }

    pub fn navigasi(&mut self, url: &str) -> Hasil<()> {
        self.panggil("Page.enable", json!({}))?;
        let hasil = self.panggil("Page.navigate", json!({"url": url}))?;
        if let Some(teks_galat) = hasil.get("errorText").and_then(Value::as_str) {
            if !teks_galat.is_empty() {
                return Err(format!("Navigasi ke {url} gagal: {teks_galat}"));
            }
        }
        // loadEventFired ideal; bila tak kunjung tiba, readyState menentukan.
        match self.tunggu_peristiwa("Page.loadEventFired", self.timeout) {
            Ok(_) => Ok(()),
            Err(_) => {
                let keadaan = self.evaluasi("document.readyState")?;
                if keadaan.as_str() == Some("loading") {
                    Err(format!("Timeout memuat {url} (document.readyState masih \"loading\")"))
                } else {
                    Ok(())
                }
            }
        }
    }

    /// Judul, URL akhir, dan teks terlihat (`document.body.innerText`).
    pub fn ekstrak(&mut self) -> Hasil<Value> {
        let nilai = self.evaluasi(
            "/*__monclaw_extract*/ JSON.stringify({title: document.title, url: location.href, \
             text: document.body ? document.body.innerText : ''})",
        )?;
        match nilai {
            Value::String(s) => serde_json::from_str(&s)
                .map_err(|e| format!("Hasil ekstrak halaman tidak valid: {e}")),
            lain => Ok(lain),
        }
    }

    /// Screenshot PNG ke berkas; mengembalikan jumlah byte.
    pub fn screenshot(&mut self, jalur: &Path) -> Hasil<usize> {
        let hasil = self.panggil("Page.captureScreenshot", json!({
            "format": "png", "captureBeyondViewport": false,
        }))?;
        let data = hasil.get("data").and_then(Value::as_str)
            .ok_or("Respons screenshot CDP tidak memuat field data")?;
        let byte = base64::dekode(data)?;
        if let Some(induk) = jalur.parent() {
            if !induk.as_os_str().is_empty() {
                fs::create_dir_all(induk).map_err(|e| e.to_string())?;
            }
        }
        fs::write(jalur, &byte).map_err(|e| format!("Tulis screenshot {}: {e}", jalur.display()))?;
        Ok(byte.len())
    }
}

// ---------------------------------------------------------------------------
// Sesi browser: proses headless + target halaman dari /json/list.
// ---------------------------------------------------------------------------

pub struct SesiBrowser {
    anak: Option<Child>,
    dir_profil: Option<PathBuf>,
    pub cdp: KlienCdp,
    pub url_ws: String,
}

impl SesiBrowser {
    /// Sambung ke endpoint WebSocket CDP yang sudah berjalan (juga jalur uji).
    pub fn sambung(url_ws: &str, timeout: Duration) -> Hasil<Self> {
        let ws = KoneksiWs::sambung(url_ws, timeout)?;
        Ok(Self {
            anak: None, dir_profil: None,
            cdp: KlienCdp::baru(ws, timeout), url_ws: url_ws.to_string(),
        })
    }

    /// Luncurkan Chromium/Chrome headless, ambil target dari `GET /json/list`.
    pub fn luncurkan(binary: &Path, timeout: Duration) -> Hasil<Self> {
        if !dapat_dieksekusi(binary) {
            return Err(format!(
                "Binary browser {} tidak ada/tidak bisa dieksekusi. {PESAN_TIDAK_ADA}",
                binary.display()
            ));
        }
        let dir_profil = std::env::temp_dir().join(format!(
            "monclaw-browser-{}-{}", std::process::id(), acak_sederhana()
        ));
        fs::create_dir_all(&dir_profil).map_err(|e| e.to_string())?;
        let mut anak = Command::new(binary)
            .args([
                "--headless=new", "--disable-gpu", "--no-sandbox",
                "--disable-dev-shm-usage", "--no-first-run",
                "--remote-debugging-address=127.0.0.1", "--remote-debugging-port=0",
            ])
            .arg(format!("--user-data-dir={}", dir_profil.display()))
            .arg("about:blank")
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Luncurkan browser {}: {e}", binary.display()))?;

        let hasil = (|| -> Hasil<(u16, String)> {
            // Chromium menulis port terpilih ke <user-data-dir>/DevToolsActivePort.
            let batas = Instant::now() + timeout;
            let port = loop {
                if let Ok(Some(status)) = anak.try_wait() {
                    return Err(format!("Browser berhenti sebelum siap (status {status})"));
                }
                if let Ok(isi) = fs::read_to_string(dir_profil.join("DevToolsActivePort")) {
                    if let Some(p) = isi.lines().next().and_then(|l| l.trim().parse::<u16>().ok()) {
                        break p;
                    }
                }
                if Instant::now() >= batas {
                    return Err("Timeout menunggu browser headless siap (DevToolsActivePort tidak muncul)".into());
                }
                std::thread::sleep(Duration::from_millis(50));
            };
            let url_ws = ambil_target_halaman(port, timeout)?;
            Ok((port, url_ws))
        })();
        match hasil {
            Ok((_port, url_ws)) => {
                let ws = KoneksiWs::sambung(&url_ws, timeout)?;
                Ok(Self {
                    anak: Some(anak), dir_profil: Some(dir_profil),
                    cdp: KlienCdp::baru(ws, timeout), url_ws,
                })
            }
            Err(e) => {
                let _ = anak.kill();
                let _ = anak.wait();
                let _ = fs::remove_dir_all(&dir_profil);
                Err(e)
            }
        }
    }
}

impl Drop for SesiBrowser {
    fn drop(&mut self) {
        if let Some(anak) = &mut self.anak {
            let _ = anak.kill();
            let _ = anak.wait();
        }
        if let Some(dir) = &self.dir_profil {
            let _ = fs::remove_dir_all(dir);
        }
    }
}

/// `GET http://127.0.0.1:<port>/json/list` -> webSocketDebuggerUrl halaman.
pub fn ambil_target_halaman(port: u16, timeout: Duration) -> Hasil<String> {
    let url = format!("http://127.0.0.1:{port}/json/list");
    let agen = monclaw_core::agen_http(&url, Some(timeout));
    let daftar: Value = agen.get(&url)
        .call().map_err(|e| format!("Ambil daftar target DevTools /json/list: {e}"))?
        .into_json().map_err(|e| format!("Respons /json/list bukan JSON: {e}"))?;
    pilih_target_halaman(&daftar)
}

pub fn pilih_target_halaman(daftar: &Value) -> Hasil<String> {
    let entri = daftar.as_array().ok_or("Respons /json/list bukan array")?;
    for e in entri {
        if e.get("type").and_then(Value::as_str) == Some("page") {
            if let Some(url) = e.get("webSocketDebuggerUrl").and_then(Value::as_str) {
                return Ok(url.to_string());
            }
        }
    }
    Err("Tidak ada target halaman (type=page) pada /json/list DevTools".into())
}

// ---------------------------------------------------------------------------
// Tool untuk registri agen.
// ---------------------------------------------------------------------------

pub struct BrowserTool {
    /// Timpa penemuan binary (uji / pemanggil eksplisit); None = env+umum+PATH.
    pub binary: Option<PathBuf>,
    pub timeout: Duration,
}

impl Default for BrowserTool {
    fn default() -> Self { Self { binary: None, timeout: Duration::from_secs(30) } }
}

impl Tool for BrowserTool {
    fn nama(&self) -> &str { "browser" }
    fn deskripsi(&self) -> &str {
        "Buka URL di Chromium/Chrome headless (CDP): jalankan JavaScript halaman, \
         ambil judul+teks terlihat, opsional evaluasi script dan screenshot PNG. \
         Butuh Chromium/Chrome terpasang atau MONCLAW_CHROME."
    }
    fn skema(&self) -> Value {
        json!({"type":"object","properties":{
            "url":{"type":"string","description":"URL http/https/file yang dibuka"},
            "script":{"type":"string","description":"Ekspresi JavaScript opsional, dievaluasi setelah halaman dimuat"},
            "screenshot_path":{"type":"string","description":"Jalur PNG opsional di dalam workspace"},
            "max_chars":{"type":"integer","description":"Batas karakter teks halaman (bawaan 20000)"}
        },"required":["url"]})
    }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let url = ambil_str(a, "url")?;
        if !(url.starts_with("http://") || url.starts_with("https://")
            || url.starts_with("file://") || url == "about:blank")
        {
            return Err(format!("URL browser harus http://, https://, file://, atau about:blank: {url}"));
        }
        let maks = a.get("max_chars").and_then(Value::as_u64)
            .unwrap_or(20_000).clamp(100, 200_000) as usize;
        let binary = match &self.binary {
            Some(p) => {
                if dapat_dieksekusi(p) { p.clone() } else {
                    return Err(format!(
                        "Binary browser {} tidak ada/tidak bisa dieksekusi. {PESAN_TIDAK_ADA}",
                        p.display()
                    ));
                }
            }
            None => temukan_browser()?,
        };
        let mut sesi = SesiBrowser::luncurkan(&binary, self.timeout)?;
        sesi.cdp.navigasi(url)?;
        let halaman = sesi.cdp.ekstrak()?;
        let teks = halaman.get("text").and_then(Value::as_str).unwrap_or("");
        let mut hasil = json!({
            "url": halaman.get("url").cloned().unwrap_or_else(|| json!(url)),
            "title": halaman.get("title").cloned().unwrap_or_else(|| json!("")),
            "text": teks.chars().take(maks).collect::<String>(),
            "text_truncated": teks.chars().count() > maks,
        });
        if let Some(script) = a.get("script").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
            hasil["evaluation"] = sesi.cdp.evaluasi(script)?;
        }
        if let Some(jalur) = a.get("screenshot_path").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
            let penuh = jalur_dalam_workspace(ctx, jalur)?;
            let byte = sesi.cdp.screenshot(&penuh)?;
            hasil["screenshot"] = json!({"path": penuh.display().to_string(), "bytes": byte});
        }
        serde_json::to_string_pretty(&hasil).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::mpsc;

    #[test]
    fn sha1_dan_accept_vektor_rfc6455() {
        // RFC 6455 §1.3 contoh handshake.
        assert_eq!(hitung_accept("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
        let ringkas: String = sha1(b"abc").iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(ringkas, "a9993e364706816aba3e25717850c26c9cd0d89d");
    }

    #[test]
    fn frame_ws_encode_decode_masking_dan_panjang() {
        for payload in [b"halo".to_vec(), vec![b'x'; 200], vec![b'y'; 70_000]] {
            let terkode = enkode_frame(0x1, &payload, Some([1, 2, 3, 4]));
            assert_eq!(terkode[1] & 0x80, 0x80, "frame klien harus termasking");
            let (frame, terpakai) = dekode_frame(&terkode).unwrap().unwrap();
            assert_eq!(terpakai, terkode.len());
            assert!(frame.fin);
            assert_eq!(frame.payload, payload);
            // Buffer terpotong -> belum cukup, bukan galat.
            assert!(dekode_frame(&terkode[..terkode.len() - 1]).unwrap().is_none());
        }
        let server = enkode_frame(0x1, b"dari server", None);
        assert_eq!(server[1] & 0x80, 0);
        assert_eq!(dekode_frame(&server).unwrap().unwrap().0.payload, b"dari server");
    }

    #[test]
    fn pesan_cdp_encode_parse_dan_pilih_target() {
        let pesan = pesan_cdp(7, "Runtime.evaluate", json!({"expression": "1+1"}));
        assert_eq!(pesan["id"], 7);
        assert_eq!(pesan["method"], "Runtime.evaluate");
        let teks = serde_json::to_string(&pesan).unwrap();
        assert_eq!(parse_pesan_cdp(&teks).unwrap(), pesan);
        assert!(parse_pesan_cdp("bukan json").is_err());
        let daftar = json!([
            {"type": "browser", "webSocketDebuggerUrl": "ws://127.0.0.1:9/browser"},
            {"type": "page", "webSocketDebuggerUrl": "ws://127.0.0.1:9/page/1"},
        ]);
        assert_eq!(pilih_target_halaman(&daftar).unwrap(), "ws://127.0.0.1:9/page/1");
        assert!(pilih_target_halaman(&json!([])).is_err());
    }

    #[test]
    fn tanpa_browser_galat_bahasa_indonesia_yang_jelas() {
        // Kandidat kosong + PATH kosong: deterministik walau VM punya browser.
        let galat = temukan_browser_dari(None, &[], Some("")).unwrap_err();
        assert!(galat.contains("tidak ditemukan"), "{galat}");
        assert!(galat.contains("MONCLAW_CHROME"), "{galat}");
        let galat_env = temukan_browser_dari(Some("/tidak/ada/chromium"), &[], Some("")).unwrap_err();
        assert!(galat_env.contains("/tidak/ada/chromium"), "{galat_env}");
        // Tool dengan binary eksplisit yang tidak ada: galat sama, tanpa panic.
        let tool = BrowserTool {
            binary: Some(PathBuf::from("/tidak/ada/chromium")),
            timeout: Duration::from_secs(1),
        };
        let ctx = KonteksTool {
            workspace: std::env::temp_dir(), exec_enabled: false, exec_timeout_secs: 1,
        };
        let galat_tool = tool.jalankan(&json!({"url": "https://example.com"}), &ctx).unwrap_err();
        assert!(galat_tool.contains("MONCLAW_CHROME"), "{galat_tool}");
        // URL skema aneh ditolak sebelum mencari browser.
        assert!(tool.jalankan(&json!({"url": "javascript:alert(1)"}), &ctx).is_err());
    }

    /// Server CDP tiruan: handshake WS sungguhan + respons per metode.
    fn server_cdp_tiruan() -> (String, mpsc::Receiver<Vec<String>>) {
        let pendengar = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = pendengar.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (stream, _) = pendengar.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
            let mut baca = BufReader::new(stream.try_clone().unwrap());
            let mut tulis = stream;
            let mut kunci = String::new();
            loop {
                let mut baris = String::new();
                if baca.read_line(&mut baris).unwrap_or(0) == 0 || baris == "\r\n" { break; }
                if let Some((k, v)) = baris.split_once(':') {
                    if k.trim().eq_ignore_ascii_case("sec-websocket-key") {
                        kunci = v.trim().to_string();
                    }
                }
            }
            let respons = format!(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
                 Sec-WebSocket-Accept: {}\r\n\r\n", hitung_accept(&kunci)
            );
            tulis.write_all(respons.as_bytes()).unwrap();
            let mut metode_dilihat = Vec::new();
            loop {
                let frame = match baca_frame_dari(&mut baca) { Ok(f) => f, Err(_) => break };
                if frame.opcode == 0x8 { break; }
                if frame.opcode != 0x1 { continue; }
                let pesan: Value = serde_json::from_slice(&frame.payload).unwrap();
                let id = pesan["id"].clone();
                let metode = pesan["method"].as_str().unwrap_or("").to_string();
                metode_dilihat.push(metode.clone());
                let hasil = match metode.as_str() {
                    "Page.navigate" => json!({"frameId": "F1"}),
                    "Runtime.evaluate" => {
                        let expr = pesan["params"]["expression"].as_str().unwrap_or("");
                        if expr.contains("__monclaw_extract") {
                            json!({"result": {"type": "string", "value":
                                "{\"title\":\"Judul Uji\",\"url\":\"https://example.com/\",\"text\":\"isi halaman\"}"}})
                        } else if expr.contains("readyState") {
                            json!({"result": {"type": "string", "value": "complete"}})
                        } else if expr.contains("meledak") {
                            json!({"result": {"type": "object"},
                                   "exceptionDetails": {"text": "Uncaught",
                                       "exception": {"description": "Error: meledak"}}})
                        } else {
                            json!({"result": {"type": "number", "value": 2}})
                        }
                    }
                    "Page.captureScreenshot" => json!({"data": base64::enkode(b"\x89PNG\r\n\x1a\npalsu")}),
                    _ => json!({}),
                };
                let balas = serde_json::to_string(&json!({"id": id, "result": hasil})).unwrap();
                if tulis.write_all(&enkode_frame(0x1, balas.as_bytes(), None)).is_err() { break; }
                if metode == "Page.navigate" {
                    let peristiwa = serde_json::to_string(&json!({
                        "method": "Page.loadEventFired", "params": {"timestamp": 1.0}
                    })).unwrap();
                    if tulis.write_all(&enkode_frame(0x1, peristiwa.as_bytes(), None)).is_err() { break; }
                }
                if metode == "Page.captureScreenshot" { break; }
            }
            let _ = tx.send(metode_dilihat);
        });
        (format!("ws://127.0.0.1:{port}/devtools/page/1"), rx)
    }

    #[test]
    fn cdp_ujung_ke_ujung_lawan_server_tiruan() {
        let (url_ws, rx) = server_cdp_tiruan();
        let mut sesi = SesiBrowser::sambung(&url_ws, Duration::from_secs(5)).unwrap();
        sesi.cdp.navigasi("https://example.com").unwrap();
        let halaman = sesi.cdp.ekstrak().unwrap();
        assert_eq!(halaman["title"], "Judul Uji");
        assert_eq!(halaman["text"], "isi halaman");
        assert_eq!(sesi.cdp.evaluasi("1+1").unwrap(), json!(2));
        let galat = sesi.cdp.evaluasi("meledak()").unwrap_err();
        assert!(galat.contains("meledak"), "{galat}");
        let jalur = std::env::temp_dir()
            .join(format!("monclaw-screenshot-uji-{}.png", std::process::id()));
        let byte = sesi.cdp.screenshot(&jalur).unwrap();
        assert_eq!(fs::read(&jalur).unwrap(), b"\x89PNG\r\n\x1a\npalsu");
        assert_eq!(byte, 13);
        let _ = fs::remove_file(&jalur);
        drop(sesi);
        let metode = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(metode.first().map(String::as_str), Some("Page.enable"));
        assert!(metode.contains(&"Page.navigate".to_string()));
        assert!(metode.contains(&"Page.captureScreenshot".to_string()));
    }
}

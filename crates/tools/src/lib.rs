//! Tool bawaan agen: baca/tulis/edit/apply_patch berkas, daftar direktori,
//! cari teks, exec,
//! web_fetch, media_info, browser CDP (browser.rs), pembuatan media
//! gambar/suara (media_gen.rs), transkripsi/video/musik (media_lanjut.rs),
//! plus klien MCP (stdio JSON-RPC 2.0) untuk mendaftarkan tool dari server
//! MCP eksternal secara dinamis.
//! Exec dibatasi timeout dan bisa dimatikan lewat config (tools.exec_enabled).

pub mod browser;
pub mod edit_patch;
pub mod media_gen;
pub mod tools_baru;
pub mod media_lanjut;
mod base64;

/// Pembuat media (gambar/TTS) diekspos untuk gateway (tts.convert dkk).
pub use media_gen::PembuatMedia;
/// Enkode base64 standar, untuk audio hasil TTS di gateway.
pub use base64::enkode as base64_enkode;

use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct KonteksTool {
    pub workspace: PathBuf,
    pub exec_enabled: bool,
    pub exec_timeout_secs: u64,
}

pub trait Tool: Send + Sync {
    fn nama(&self) -> &str;
    fn deskripsi(&self) -> &str;
    fn skema(&self) -> Value;
    fn jalankan(&self, argumen: &Value, ctx: &KonteksTool) -> Hasil<String>;
}

pub struct RegistriTool { tools: BTreeMap<String, Box<dyn Tool>> }

impl RegistriTool {
    pub fn bawaan() -> Self {
        let mut r = Self { tools: BTreeMap::new() };
        r.daftar(Box::new(BacaBerkas));
        r.daftar(Box::new(TulisBerkas));
        r.daftar(Box::new(edit_patch::EditBerkas));
        r.daftar(Box::new(edit_patch::ApplyPatch));
        r.daftar(Box::new(DaftarDirektori));
        r.daftar(Box::new(CariTeks));
        r.daftar(Box::new(Exec));
        r.daftar(Box::new(WebFetch));
        r.daftar(Box::new(MediaInfo));
        r.daftar(Box::new(browser::BrowserTool::default()));
        r.daftar(Box::new(media_gen::GenerateImageTool::baru()));
        r.daftar(Box::new(media_gen::GenerateSpeechTool::baru()));
        r.daftar(Box::new(media_lanjut::TranscribeAudioTool::baru()));
        r.daftar(Box::new(media_lanjut::GenerateVideoTool::baru()));
        r.daftar(Box::new(media_lanjut::GenerateMusicTool::baru()));
        r.daftar(Box::new(tools_baru::MemoryStore));
        r.daftar(Box::new(tools_baru::MemorySearch));
        r.daftar(Box::new(tools_baru::DiffText));
        r.daftar(Box::new(tools_baru::Workboard));
        r.daftar(Box::new(tools_baru::KnowledgeSearch));
        r.daftar(Box::new(tools_baru::FileTransfer { pindah: false }));
        r.daftar(Box::new(tools_baru::FileTransfer { pindah: true }));
        r
    }
    /// Hubungi server MCP (command stdio), ambil daftar tool-nya, dan
    /// daftarkan tiap tool sebagai `mcp_<server>_<tool>`. Mengembalikan
    /// jumlah tool yang terdaftar. Nama server/tool disanitasi ke
    /// [A-Za-z0-9_]; tabrakan nama menimpa tool lama.
    pub fn daftar_mcp(&mut self, nama_server: &str, command: Vec<String>) -> Hasil<usize> {
        let klien = KlienMcp::baru(command)?;
        let daftar = klien.daftar_tool()?;
        let jumlah = daftar.len();
        for t in daftar {
            self.daftar(Box::new(ToolMcpDinamis {
                nama_penuh: format!(
                    "mcp_{}_{}",
                    sanitasi_nama(nama_server),
                    sanitasi_nama(&t.nama)
                ),
                nama_asli: t.nama,
                deskripsi: if t.deskripsi.is_empty() {
                    format!("Tool MCP dari server {nama_server}")
                } else {
                    format!("[MCP {nama_server}] {}", t.deskripsi)
                },
                skema: t.skema,
                klien: klien.clone(),
            }));
        }
        Ok(jumlah)
    }
    pub fn daftar(&mut self, t: Box<dyn Tool>) { self.tools.insert(t.nama().into(), t); }
    pub fn nama_semua(&self) -> Vec<String> { self.tools.keys().cloned().collect() }
    pub fn jalankan(&self, nama: &str, argumen: &Value, ctx: &KonteksTool) -> String {
        match self.tools.get(nama) {
            Some(t) => t.jalankan(argumen, ctx).unwrap_or_else(|e| format!("Error: {e}")),
            None => format!("Error: tool \"{nama}\" tidak dikenal. Tersedia: {}",
                self.nama_semua().join(", ")),
        }
    }
}

// Definisi tool diekspos sebagai (nama, deskripsi, skema) agar crate ini
// tidak bergantung ke crate providers; agen yang mengonversi.
impl RegistriTool {
    pub fn definisi_mentah(&self) -> Vec<(String, String, Value)> {
        self.tools.values().map(|t| (t.nama().into(), t.deskripsi().into(), t.skema())).collect()
    }
}

pub(crate) fn jalur_dalam_workspace(ctx: &KonteksTool, jalur: &str) -> Hasil<PathBuf> {
    let p = Path::new(jalur);
    let penuh = if p.is_absolute() { p.to_path_buf() } else { ctx.workspace.join(p) };
    // Normalisasi tanpa menyentuh filesystem (berkas mungkin belum ada).
    let mut bersih = PathBuf::new();
    for komponen in penuh.components() {
        match komponen {
            std::path::Component::ParentDir => { bersih.pop(); }
            std::path::Component::CurDir => {}
            lain => bersih.push(lain.as_os_str()),
        }
    }
    let ws = {
        let mut b = PathBuf::new();
        for komponen in ctx.workspace.components() {
            match komponen {
                std::path::Component::ParentDir => { b.pop(); }
                std::path::Component::CurDir => {}
                lain => b.push(lain.as_os_str()),
            }
        }
        b
    };
    if !bersih.starts_with(&ws) {
        return Err(format!("Jalur di luar workspace ditolak: {jalur}"));
    }
    Ok(bersih)
}

pub(crate) fn ambil_str<'a>(a: &'a Value, kunci: &str) -> Hasil<&'a str> {
    a.get(kunci).and_then(|v| v.as_str())
        .ok_or_else(|| format!("Argumen \"{kunci}\" (string) wajib ada"))
}

struct BacaBerkas;
impl Tool for BacaBerkas {
    fn nama(&self) -> &str { "read" }
    fn deskripsi(&self) -> &str { "Baca isi berkas teks di workspace" }
    fn skema(&self) -> Value { json!({"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}) }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let jalur = jalur_dalam_workspace(ctx, ambil_str(a, "path")?)?;
        let isi = fs::read_to_string(&jalur).map_err(|e| format!("Baca {}: {e}", jalur.display()))?;
        Ok(isi.chars().take(50_000).collect())
    }
}

struct TulisBerkas;
impl Tool for TulisBerkas {
    fn nama(&self) -> &str { "write" }
    fn deskripsi(&self) -> &str { "Tulis berkas teks di workspace (menimpa isi lama)" }
    fn skema(&self) -> Value { json!({"type":"object","properties":{"path":{"type":"string"},"content":{"type":"string"}},"required":["path","content"]}) }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let jalur = jalur_dalam_workspace(ctx, ambil_str(a, "path")?)?;
        if let Some(induk) = jalur.parent() { fs::create_dir_all(induk).map_err(|e| e.to_string())?; }
        fs::write(&jalur, ambil_str(a, "content")?).map_err(|e| e.to_string())?;
        Ok(format!("Tertulis: {}", jalur.display()))
    }
}

struct DaftarDirektori;
impl Tool for DaftarDirektori {
    fn nama(&self) -> &str { "list" }
    fn deskripsi(&self) -> &str { "Daftar isi direktori di workspace" }
    fn skema(&self) -> Value { json!({"type":"object","properties":{"path":{"type":"string"}}}) }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let jalur = jalur_dalam_workspace(ctx, a.get("path").and_then(|v| v.as_str()).unwrap_or("."))?;
        let mut baris = vec![];
        for e in fs::read_dir(&jalur).map_err(|e| e.to_string())?.flatten() {
            let jenis = if e.path().is_dir() { "/" } else { "" };
            baris.push(format!("{}{jenis}", e.file_name().to_string_lossy()));
        }
        baris.sort();
        Ok(baris.join("\n"))
    }
}

struct CariTeks;
impl Tool for CariTeks {
    fn nama(&self) -> &str { "search" }
    fn deskripsi(&self) -> &str { "Cari teks di berkas workspace (rekursif, maks 50 hasil)" }
    fn skema(&self) -> Value { json!({"type":"object","properties":{"query":{"type":"string"},"path":{"type":"string"}},"required":["query"]}) }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let kueri = ambil_str(a, "query")?;
        let akar = jalur_dalam_workspace(ctx, a.get("path").and_then(|v| v.as_str()).unwrap_or("."))?;
        let mut hasil = vec![];
        cari_rekursif(&akar, kueri, &mut hasil, 0);
        if hasil.is_empty() { Ok("Tidak ditemukan.".into()) } else { Ok(hasil.join("\n")) }
    }
}

fn cari_rekursif(dir: &Path, kueri: &str, hasil: &mut Vec<String>, dalam: usize) {
    if hasil.len() >= 50 || dalam > 8 { return; }
    let Ok(entri) = fs::read_dir(dir) else { return };
    for e in entri.flatten() {
        if hasil.len() >= 50 { return; }
        let p = e.path();
        let nama = e.file_name().to_string_lossy().to_string();
        if nama == ".git" || nama == "node_modules" || nama == "target" { continue; }
        if p.is_dir() { cari_rekursif(&p, kueri, hasil, dalam + 1); }
        else if p.is_file() {
            if let Ok(isi) = fs::read_to_string(&p) {
                for (i, baris) in isi.lines().enumerate() {
                    if baris.contains(kueri) {
                        hasil.push(format!("{}:{}: {}", p.display(), i + 1, baris.trim()));
                        if hasil.len() >= 50 { return; }
                    }
                }
            }
        }
    }
}

struct Exec;
impl Tool for Exec {
    fn nama(&self) -> &str { "exec" }
    fn deskripsi(&self) -> &str { "Jalankan perintah shell di workspace dengan timeout" }
    fn skema(&self) -> Value { json!({"type":"object","properties":{"command":{"type":"string"}},"required":["command"]}) }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        if !ctx.exec_enabled {
            return Err("Tool exec dimatikan di config (tools.exec_enabled=false)".into());
        }
        let perintah = ambil_str(a, "command")?;
        let mut anak = Command::new("sh").arg("-c").arg(perintah)
            .current_dir(&ctx.workspace)
            .stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().map_err(|e| format!("Gagal menjalankan perintah: {e}"))?;
        let batas = Instant::now() + Duration::from_secs(ctx.exec_timeout_secs.max(1));
        loop {
            match anak.try_wait().map_err(|e| e.to_string())? {
                Some(_) => break,
                None => {
                    if Instant::now() > batas {
                        let _ = anak.kill();
                        return Err(format!("Perintah melewati timeout {} detik", ctx.exec_timeout_secs));
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
        }
        let keluaran = anak.wait_with_output().map_err(|e| e.to_string())?;
        let mut teks = String::from_utf8_lossy(&keluaran.stdout).to_string();
        let galat = String::from_utf8_lossy(&keluaran.stderr).to_string();
        if !galat.trim().is_empty() { teks.push_str(&format!("\n[stderr]\n{galat}")); }
        teks.push_str(&format!("\n[exit {}]", keluaran.status.code().unwrap_or(-1)));
        Ok(teks.chars().take(20_000).collect())
    }
}

// ---------------------------------------------------------------------------
// web_fetch
// ---------------------------------------------------------------------------

struct WebFetch;
impl Tool for WebFetch {
    fn nama(&self) -> &str { "web_fetch" }
    fn deskripsi(&self) -> &str { "Ambil URL http/https (GET), kupas HTML jadi teks, potong seperlunya" }
    fn skema(&self) -> Value { json!({"type":"object","properties":{"url":{"type":"string"},"max_chars":{"type":"integer"}},"required":["url"]}) }
    fn jalankan(&self, a: &Value, _ctx: &KonteksTool) -> Hasil<String> {
        let url = ambil_str(a, "url")?;
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Err(format!("URL harus http:// atau https://: {url}"));
        }
        let maks = a.get("max_chars").and_then(|v| v.as_u64())
            .unwrap_or(20_000).clamp(100, 100_000) as usize;
        let agen = monclaw_core::agen_http(url, Some(Duration::from_secs(20)));
        let resp = match agen.get(url)
            .set("User-Agent", "MonClaw/0.1 (+web_fetch)")
            .call()
        {
            Ok(r) => r,
            // Status non-2xx tetap dibaca badannya agar agen melihat pesan galat.
            Err(ureq::Error::Status(_, r)) => r,
            Err(e) => return Err(format!("Gagal mengambil {url}: {e}")),
        };
        let status = resp.status();
        let tipe = resp.header("content-type").unwrap_or("").to_string();
        let mut mentah = Vec::new();
        resp.into_reader().take(2_000_000).read_to_end(&mut mentah)
            .map_err(|e| format!("Baca badan respons {url}: {e}"))?;
        let badan = String::from_utf8_lossy(&mentah).to_string();
        let teks = if tipe.contains("html") || badan.trim_start().starts_with('<') {
            kupas_html(&badan)
        } else {
            badan
        };
        let total = teks.chars().count();
        let mut hasil = format!("[HTTP {status}] {url}\n\n");
        hasil.extend(teks.chars().take(maks));
        if total > maks {
            hasil.push_str(&format!("\n[...dipotong, total {total} karakter]"));
        }
        Ok(hasil)
    }
}

/// Kupas HTML jadi teks polos secara kasar: buang blok script/style dan
/// komentar, tag blok jadi baris baru, tag lain dibuang, entitas umum
/// (termasuk numerik) didekode, spasi per baris dirapikan.
pub fn kupas_html(html: &str) -> String {
    let mut s = html.to_string();
    for tag in ["script", "style"] {
        s = buang_blok(&s, tag);
    }
    let bita = s.as_bytes();
    let mut keluar = String::with_capacity(s.len());
    let mut i = 0;
    while i < bita.len() {
        match bita[i] {
            b'<' => {
                // Komentar <!-- ... -->
                if s[i..].starts_with("<!--") {
                    match s[i + 4..].find("-->") {
                        Some(j) => { i += 4 + j + 3; continue; }
                        None => break,
                    }
                }
                match s[i..].find('>') {
                    Some(j) => {
                        let isi_tag = &s[i + 1..i + j];
                        let nama: String = isi_tag.trim_start_matches('/')
                            .chars().take_while(|c| c.is_ascii_alphanumeric())
                            .collect::<String>().to_ascii_lowercase();
                        if matches!(nama.as_str(),
                            "p" | "br" | "div" | "li" | "tr" | "h1" | "h2" | "h3"
                            | "h4" | "h5" | "h6" | "section" | "article" | "blockquote")
                        {
                            keluar.push('\n');
                        }
                        i += j + 1;
                    }
                    None => break,
                }
            }
            b'&' => {
                // Entitas: &nama; / &#123; / &#x1f600; (maks ~12 byte)
                let sisa = &s[i..];
                let titik_koma = sisa.find(';').filter(|&j| j <= 12);
                match titik_koma.and_then(|j| dekode_entitas(&sisa[1..j]).map(|c| (j, c))) {
                    Some((j, c)) => { keluar.push(c); i += j + 1; }
                    None => { keluar.push('&'); i += 1; }
                }
            }
            _ => {
                let c = s[i..].chars().next().unwrap();
                keluar.push(c);
                i += c.len_utf8();
            }
        }
    }
    keluar.lines()
        .map(|b| b.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|b| !b.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn dekode_entitas(e: &str) -> Option<char> {
    match e {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        _ => {
            let kode = if let Some(hex) = e.strip_prefix("#x").or_else(|| e.strip_prefix("#X")) {
                u32::from_str_radix(hex, 16).ok()?
            } else if let Some(des) = e.strip_prefix('#') {
                des.parse().ok()?
            } else {
                return None;
            };
            char::from_u32(kode)
        }
    }
}

/// Buang semua blok `<tag ...>...</tag>` (tidak peka huruf besar/kecil).
fn buang_blok(s: &str, tag: &str) -> String {
    let buka = format!("<{tag}");
    let tutup = format!("</{tag}>");
    let mut hasil = String::with_capacity(s.len());
    let mut sisa = s;
    loop {
        match cari_tidak_peka(sisa, &buka) {
            Some(awal) => {
                hasil.push_str(&sisa[..awal]);
                match cari_tidak_peka(&sisa[awal..], &tutup) {
                    Some(akhir) => sisa = &sisa[awal + akhir + tutup.len()..],
                    None => break, // blok tak tertutup: buang sisanya
                }
            }
            None => {
                hasil.push_str(sisa);
                break;
            }
        }
    }
    hasil
}

/// Cari `jarum` (ASCII) di `jerami` tanpa peka huruf. Indeks byte aman
/// dipakai memotong &str karena byte ASCII tak muncul di tengah UTF-8.
fn cari_tidak_peka(jerami: &str, jarum: &str) -> Option<usize> {
    let (j, n) = (jerami.as_bytes(), jarum.as_bytes());
    if n.is_empty() || j.len() < n.len() { return None; }
    j.windows(n.len()).position(|w| w.eq_ignore_ascii_case(n))
}

// ---------------------------------------------------------------------------
// media_info
// ---------------------------------------------------------------------------

/// Hasil deteksi berkas media dari magic bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct InfoMedia {
    /// "png" | "jpeg" | "gif" | "webp" | "pdf" | "mp3" | "mp4" | "wav" | "unknown"
    pub jenis: &'static str,
    pub mime: &'static str,
    /// Ukuran berkas penuh dalam byte (bukan hanya potongan yang dibaca).
    pub ukuran: u64,
    /// Dimensi piksel bila berhasil diparse (PNG/JPEG/GIF).
    pub lebar: Option<u32>,
    pub tinggi: Option<u32>,
}

/// Deteksi jenis media dari magic bytes di awal `data`; `ukuran` adalah
/// ukuran berkas sebenarnya (data boleh hanya potongan awal berkas).
pub fn deteksi_media(data: &[u8], ukuran: u64) -> InfoMedia {
    let mut info = InfoMedia { jenis: "unknown", mime: "application/octet-stream",
        ukuran, lebar: None, tinggi: None };
    let awalan = |pola: &[u8]| data.len() >= pola.len() && &data[..pola.len()] == pola;
    if awalan(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        info.jenis = "png"; info.mime = "image/png";
        // IHDR wajib chunk pertama: lebar/tinggi BE u32 di offset 16/20.
        if data.len() >= 24 && &data[12..16] == b"IHDR" {
            info.lebar = Some(u32::from_be_bytes(data[16..20].try_into().unwrap()));
            info.tinggi = Some(u32::from_be_bytes(data[20..24].try_into().unwrap()));
        }
    } else if awalan(&[0xFF, 0xD8, 0xFF]) {
        info.jenis = "jpeg"; info.mime = "image/jpeg";
        if let Some((l, t)) = dimensi_jpeg(data) { info.lebar = Some(l); info.tinggi = Some(t); }
    } else if awalan(b"GIF87a") || awalan(b"GIF89a") {
        info.jenis = "gif"; info.mime = "image/gif";
        if data.len() >= 10 {
            info.lebar = Some(u16::from_le_bytes(data[6..8].try_into().unwrap()) as u32);
            info.tinggi = Some(u16::from_le_bytes(data[8..10].try_into().unwrap()) as u32);
        }
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        info.jenis = "webp"; info.mime = "image/webp";
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WAVE" {
        info.jenis = "wav"; info.mime = "audio/wav";
    } else if awalan(b"%PDF-") {
        info.jenis = "pdf"; info.mime = "application/pdf";
    } else if data.len() >= 8 && &data[4..8] == b"ftyp" {
        info.jenis = "mp4"; info.mime = "video/mp4";
    } else if awalan(b"ID3")
        || (data.len() >= 2 && data[0] == 0xFF && matches!(data[1], 0xFB | 0xF3 | 0xF2))
    {
        info.jenis = "mp3"; info.mime = "audio/mpeg";
    }
    info
}

/// Pindai segmen JPEG sampai penanda SOF (start of frame) yang membawa
/// tinggi/lebar. Mengembalikan (lebar, tinggi).
fn dimensi_jpeg(data: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2; // lewati SOI (FF D8)
    while i + 4 <= data.len() {
        if data[i] != 0xFF { return None; }
        let penanda = data[i + 1];
        // Penanda tanpa muatan: RSTn, SOI, TEM.
        if (0xD0..=0xD9).contains(&penanda) || penanda == 0x01 {
            i += 2;
            continue;
        }
        let panjang = u16::from_be_bytes(data[i + 2..i + 4].try_into().unwrap()) as usize;
        if panjang < 2 { return None; }
        let sof = matches!(penanda,
            0xC0 | 0xC1 | 0xC2 | 0xC3 | 0xC5 | 0xC6 | 0xC7
            | 0xC9 | 0xCA | 0xCB | 0xCD | 0xCE | 0xCF);
        if sof {
            if i + 9 > data.len() { return None; }
            // Setelah panjang: presisi(1), tinggi BE u16, lebar BE u16.
            let tinggi = u16::from_be_bytes(data[i + 5..i + 7].try_into().unwrap()) as u32;
            let lebar = u16::from_be_bytes(data[i + 7..i + 9].try_into().unwrap()) as u32;
            return Some((lebar, tinggi));
        }
        i += 2 + panjang;
    }
    None
}

struct MediaInfo;
impl Tool for MediaInfo {
    fn nama(&self) -> &str { "media_info" }
    fn deskripsi(&self) -> &str { "Info berkas media di workspace: jenis (magic bytes), ukuran, dimensi gambar" }
    fn skema(&self) -> Value { json!({"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}) }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let jalur = jalur_dalam_workspace(ctx, ambil_str(a, "path")?)?;
        let ukuran = fs::metadata(&jalur)
            .map_err(|e| format!("Media {}: {e}", jalur.display()))?.len();
        // Cukup potongan awal untuk magic bytes + header dimensi.
        let mut awal = Vec::new();
        fs::File::open(&jalur).map_err(|e| e.to_string())?
            .take(4 * 1024 * 1024).read_to_end(&mut awal).map_err(|e| e.to_string())?;
        let info = deteksi_media(&awal, ukuran);
        let mut baris = vec![
            format!("path: {}", jalur.display()),
            format!("jenis: {} ({})", info.jenis, info.mime),
            format!("ukuran: {} byte", info.ukuran),
        ];
        if let (Some(l), Some(t)) = (info.lebar, info.tinggi) {
            baris.push(format!("dimensi: {l}x{t}"));
        }
        Ok(baris.join("\n"))
    }
}

// ---------------------------------------------------------------------------
// MCP (Model Context Protocol) lewat stdio, JSON-RPC 2.0 per baris.
// Setiap operasi membuka proses server baru: initialize ->
// notifications/initialized -> tools/list | tools/call, lalu proses dimatikan.
// Sederhana dan tanpa state; server yang mahal startup-nya membayar biaya
// itu per panggilan.
// ---------------------------------------------------------------------------

/// Satu tool yang diiklankan server MCP.
#[derive(Debug, Clone)]
pub struct ToolMcp {
    pub nama: String,
    pub deskripsi: String,
    /// inputSchema dari server (JSON Schema), atau skema objek kosong.
    pub skema: Value,
}

#[derive(Debug, Clone)]
pub struct KlienMcp {
    pub command: Vec<String>,
    timeout: Duration,
}

impl KlienMcp {
    /// Timeout bawaan 30 detik per operasi (termasuk initialize).
    pub fn baru(command: Vec<String>) -> Hasil<Self> {
        if command.is_empty() || command[0].trim().is_empty() {
            return Err("Command server MCP kosong".into());
        }
        Ok(Self { command, timeout: Duration::from_secs(30) })
    }
    pub fn dengan_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
    pub fn timeout(&self) -> Duration { self.timeout }

    /// initialize + tools/list (mengikuti nextCursor bila ada).
    pub fn daftar_tool(&self) -> Hasil<Vec<ToolMcp>> {
        let mut sesi = SesiMcp::buka(self)?;
        let mut semua = vec![];
        let mut kursor: Option<String> = None;
        loop {
            let params = match &kursor {
                Some(k) => json!({"cursor": k}),
                None => json!({}),
            };
            let hasil = sesi.minta("tools/list", params)?;
            if let Some(daftar) = hasil.get("tools").and_then(|v| v.as_array()) {
                for t in daftar {
                    let Some(nama) = t.get("name").and_then(|v| v.as_str()) else { continue };
                    semua.push(ToolMcp {
                        nama: nama.to_string(),
                        deskripsi: t.get("description").and_then(|v| v.as_str())
                            .unwrap_or("").to_string(),
                        skema: t.get("inputSchema").cloned()
                            .unwrap_or_else(|| json!({"type":"object","properties":{}})),
                    });
                }
            }
            match hasil.get("nextCursor").and_then(|v| v.as_str()) {
                Some(k) if !k.is_empty() => kursor = Some(k.to_string()),
                _ => break,
            }
        }
        Ok(semua)
    }

    /// initialize + tools/call. Isi teks (content[].text) digabung per baris;
    /// hasil non-teks dikembalikan sebagai JSON. isError -> Err.
    pub fn panggil(&self, nama: &str, argumen: &Value) -> Hasil<String> {
        let mut sesi = SesiMcp::buka(self)?;
        let hasil = sesi.minta("tools/call",
            json!({"name": nama, "arguments": argumen}))?;
        let teks: Vec<&str> = hasil.get("content").and_then(|v| v.as_array())
            .map(|isi| isi.iter()
                .filter(|b| b.get("type").and_then(|v| v.as_str()) == Some("text"))
                .filter_map(|b| b.get("text").and_then(|v| v.as_str()))
                .collect())
            .unwrap_or_default();
        let keluaran = if teks.is_empty() {
            serde_json::to_string_pretty(&hasil).unwrap_or_else(|_| hasil.to_string())
        } else {
            teks.join("\n")
        };
        if hasil.get("isError").and_then(|v| v.as_bool()) == Some(true) {
            Err(format!("Tool MCP \"{nama}\" gagal: {keluaran}"))
        } else {
            Ok(keluaran)
        }
    }
}

/// Tool dinamis hasil `RegistriTool::daftar_mcp`: nama/deskripsi/skema milik
/// sendiri (owned), panggilan diteruskan ke server MCP asalnya.
struct ToolMcpDinamis {
    nama_penuh: String,
    nama_asli: String,
    deskripsi: String,
    skema: Value,
    klien: KlienMcp,
}
impl Tool for ToolMcpDinamis {
    fn nama(&self) -> &str { &self.nama_penuh }
    fn deskripsi(&self) -> &str { &self.deskripsi }
    fn skema(&self) -> Value { self.skema.clone() }
    fn jalankan(&self, a: &Value, _ctx: &KonteksTool) -> Hasil<String> {
        self.klien.panggil(&self.nama_asli, a)
    }
}

fn sanitasi_nama(nama: &str) -> String {
    nama.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect()
}

/// Satu sesi stdio ke server MCP. Baris stdout dibaca thread terpisah agar
/// pembacaan bisa dibatasi timeout; stderr ditampung (maks 4 KB) untuk
/// pesan galat. Proses dimatikan saat sesi dibuang.
struct SesiMcp {
    anak: Child,
    stdin: ChildStdin,
    baris: Receiver<String>,
    stderr: Arc<Mutex<String>>,
    id_berikut: u64,
    batas: Instant,
    timeout: Duration,
}

impl SesiMcp {
    fn buka(klien: &KlienMcp) -> Hasil<Self> {
        let mut anak = Command::new(&klien.command[0])
            .args(&klien.command[1..])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Gagal menjalankan server MCP {:?}: {e}", klien.command))?;
        let stdin = anak.stdin.take().unwrap();
        let stdout = anak.stdout.take().unwrap();
        let stderr_anak = anak.stderr.take().unwrap();
        let (pengirim, baris) = channel();
        std::thread::spawn(move || {
            for b in BufReader::new(stdout).lines() {
                match b {
                    Ok(teks) => { if pengirim.send(teks).is_err() { break; } }
                    Err(_) => break,
                }
            }
        });
        let stderr = Arc::new(Mutex::new(String::new()));
        let tampung = Arc::clone(&stderr);
        std::thread::spawn(move || {
            let mut pembaca = BufReader::new(stderr_anak);
            let mut buf = String::new();
            while pembaca.read_line(&mut buf).map(|n| n > 0).unwrap_or(false) {
                if let Ok(mut s) = tampung.lock() {
                    if s.len() < 4096 { s.push_str(&buf); }
                }
                buf.clear();
            }
        });
        let mut sesi = Self {
            anak, stdin, baris, stderr,
            id_berikut: 1,
            batas: Instant::now() + klien.timeout,
            timeout: klien.timeout,
        };
        sesi.minta("initialize", json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {"name": "monclaw", "version": monclaw_core::VERSI},
        }))?;
        sesi.kirim(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))?;
        Ok(sesi)
    }

    fn kirim(&mut self, pesan: &Value) -> Hasil<()> {
        writeln!(self.stdin, "{pesan}")
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("Tulis ke server MCP gagal: {e}"))
    }

    /// Kirim permintaan JSON-RPC dan tunggu respons ber-id sama, melewati
    /// notifikasi; permintaan dari server (mis. ping) dijawab seadanya.
    fn minta(&mut self, metode: &str, params: Value) -> Hasil<Value> {
        let id = self.id_berikut;
        self.id_berikut += 1;
        self.kirim(&json!({"jsonrpc": "2.0", "id": id, "method": metode, "params": params}))?;
        loop {
            let sisa = self.batas.saturating_duration_since(Instant::now());
            let baris = match self.baris.recv_timeout(sisa) {
                Ok(b) => b,
                Err(RecvTimeoutError::Timeout) => return Err(format!(
                    "Server MCP timeout ({} detik) menunggu \"{metode}\"{}",
                    self.timeout.as_secs_f64(), self.catatan_stderr())),
                Err(RecvTimeoutError::Disconnected) => return Err(format!(
                    "Server MCP menutup stdout sebelum menjawab \"{metode}\"{}",
                    self.catatan_stderr())),
            };
            let Ok(pesan) = serde_json::from_str::<Value>(&baris) else { continue };
            if pesan.get("id").and_then(|v| v.as_u64()) == Some(id) {
                if let Some(galat) = pesan.get("error") {
                    let teks = galat.get("message").and_then(|v| v.as_str())
                        .unwrap_or("galat tanpa pesan");
                    return Err(format!("Server MCP galat pada \"{metode}\": {teks}"));
                }
                return Ok(pesan.get("result").cloned().unwrap_or(Value::Null));
            }
            // Permintaan dari server (punya method + id): jawab ping, tolak sisanya.
            if let (Some(metode_server), Some(id_server)) = (
                pesan.get("method").and_then(|v| v.as_str()),
                pesan.get("id").cloned(),
            ) {
                let balasan = if metode_server == "ping" {
                    json!({"jsonrpc": "2.0", "id": id_server, "result": {}})
                } else {
                    json!({"jsonrpc": "2.0", "id": id_server,
                        "error": {"code": -32601, "message": "tidak didukung klien MonClaw"}})
                };
                self.kirim(&balasan)?;
            }
            // Selain itu notifikasi: abaikan, terus menunggu.
        }
    }

    fn catatan_stderr(&self) -> String {
        match self.stderr.lock() {
            Ok(s) if !s.trim().is_empty() => format!("; stderr: {}", s.trim()),
            _ => String::new(),
        }
    }
}

impl Drop for SesiMcp {
    fn drop(&mut self) {
        let _ = self.anak.kill();
        let _ = self.anak.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ctx(nama: &str) -> (PathBuf, KonteksTool) {
        let d = std::env::temp_dir().join(format!("monclaw-tools-test-{nama}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        (d.clone(), KonteksTool { workspace: d, exec_enabled: true, exec_timeout_secs: 5 })
    }
    #[test]
    fn tulis_baca_daftar_cari() {
        let (d, c) = ctx("berkas");
        let r = RegistriTool::bawaan();
        assert!(r.jalankan("write", &json!({"path":"a.txt","content":"halo dunia"}), &c).contains("Tertulis"));
        assert_eq!(r.jalankan("read", &json!({"path":"a.txt"}), &c), "halo dunia");
        assert!(r.jalankan("list", &json!({}), &c).contains("a.txt"));
        assert!(r.jalankan("search", &json!({"query":"dunia"}), &c).contains("a.txt:1"));
        assert!(r.jalankan("read", &json!({"path":"../keluar.txt"}), &c).contains("di luar workspace"));
        assert!(r.jalankan("ngawur", &json!({}), &c).contains("tidak dikenal"));
        let _ = fs::remove_dir_all(&d);
    }
    #[test]
    fn exec_dan_timeout_dan_mati() {
        let (d, mut c) = ctx("exec");
        let r = RegistriTool::bawaan();
        assert!(r.jalankan("exec", &json!({"command":"echo hai"}), &c).contains("hai"));
        c.exec_timeout_secs = 1;
        assert!(r.jalankan("exec", &json!({"command":"sleep 5"}), &c).contains("timeout"));
        c.exec_enabled = false;
        assert!(r.jalankan("exec", &json!({"command":"echo hai"}), &c).contains("dimatikan"));
        let _ = fs::remove_dir_all(&d);
    }
    #[test]
    fn kupas_html_dan_web_fetch_validasi() {
        let html = "<html><head><style>p{color:red}</style>\
            <script>var x = '<p>jahat</p>';</script></head>\
            <body><h1>Judul &amp; Isi</h1><p>Halo&nbsp;<b>dunia</b> &#8212; &#x263A;</p>\
            <!-- komentar --><ul><li>satu</li><li>dua &lt;tiga&gt;</li></ul></body></html>";
        assert_eq!(kupas_html(html), "Judul & Isi\nHalo dunia \u{2014} \u{263A}\nsatu\ndua <tiga>");
        let (d, c) = ctx("webfetch");
        let r = RegistriTool::bawaan();
        assert!(r.nama_semua().contains(&"web_fetch".to_string()));
        assert!(r.nama_semua().contains(&"media_info".to_string()));
        assert!(r.jalankan("web_fetch", &json!({"url":"ftp://contoh"}), &c)
            .contains("harus http"));
        assert!(r.jalankan("web_fetch", &json!({}), &c).contains("wajib ada"));
        let _ = fs::remove_dir_all(&d);
    }
    #[test]
    fn media_info_png_jpeg_gif_dan_lainnya() {
        let (d, c) = ctx("media");
        // PNG 640x480: signature + IHDR (panjang, tipe, lebar, tinggi, ...).
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&640u32.to_be_bytes());
        png.extend_from_slice(&480u32.to_be_bytes());
        png.extend_from_slice(&[8, 2, 0, 0, 0]); // bit depth, warna, dst.
        fs::write(d.join("gambar.png"), &png).unwrap();
        let r = RegistriTool::bawaan();
        let keluar = r.jalankan("media_info", &json!({"path":"gambar.png"}), &c);
        assert!(keluar.contains("jenis: png (image/png)"), "{keluar}");
        assert!(keluar.contains(&format!("ukuran: {} byte", png.len())), "{keluar}");
        assert!(keluar.contains("dimensi: 640x480"), "{keluar}");
        assert!(r.jalankan("media_info", &json!({"path":"../luar.png"}), &c)
            .contains("di luar workspace"));

        // JPEG: SOI + APP0 kosong + SOF0 (tinggi 200, lebar 320).
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x02,
                    0xFF, 0xC0, 0x00, 0x11, 0x08, 0x00, 0xC8, 0x01, 0x40];
        let info = deteksi_media(&jpeg, 999);
        assert_eq!((info.jenis, info.lebar, info.tinggi, info.ukuran),
                   ("jpeg", Some(320), Some(200), 999));
        // GIF89a 16x9 (LE u16).
        let gif = [b'G', b'I', b'F', b'8', b'9', b'a', 16, 0, 9, 0];
        let info = deteksi_media(&gif, 10);
        assert_eq!((info.jenis, info.lebar, info.tinggi), ("gif", Some(16), Some(9)));
        // Jenis lain dari magic bytes.
        assert_eq!(deteksi_media(b"RIFF\x00\x00\x00\x00WEBP", 12).jenis, "webp");
        assert_eq!(deteksi_media(b"RIFF\x00\x00\x00\x00WAVE", 12).jenis, "wav");
        assert_eq!(deteksi_media(b"%PDF-1.7", 8).jenis, "pdf");
        assert_eq!(deteksi_media(b"\x00\x00\x00\x18ftypmp42", 12).jenis, "mp4");
        assert_eq!(deteksi_media(b"ID3\x04\x00", 5).jenis, "mp3");
        assert_eq!(deteksi_media(&[0xFF, 0xFB, 0x90], 3).jenis, "mp3");
        assert_eq!(deteksi_media(b"halo", 4).jenis, "unknown");
        let _ = fs::remove_dir_all(&d);
    }
    #[test]
    fn mcp_python_daftar_panggil_dan_registri() {
        if Command::new("python3").arg("--version").output().is_err() {
            return; // python3 tidak ada: lewati
        }
        let skrip = r#"
import sys, json
for baris in sys.stdin:
    pesan = json.loads(baris)
    if "id" not in pesan:
        continue
    metode = pesan.get("method")
    if metode == "initialize":
        hasil = {"protocolVersion": "2024-11-05", "capabilities": {},
                 "serverInfo": {"name": "uji", "version": "1"}}
    elif metode == "tools/list":
        hasil = {"tools": [{"name": "tambah", "description": "Jumlahkan a dan b",
                 "inputSchema": {"type": "object",
                                 "properties": {"a": {"type": "number"},
                                                "b": {"type": "number"}},
                                 "required": ["a", "b"]}}]}
    elif metode == "tools/call":
        arg = pesan["params"]["arguments"]
        hasil = {"content": [{"type": "text",
                              "text": "hasil:%s" % (arg["a"] + arg["b"])}]}
    else:
        hasil = {}
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": pesan["id"],
                                 "result": hasil}) + "\n")
    sys.stdout.flush()
"#;
        let command = vec!["python3".to_string(), "-c".to_string(), skrip.to_string()];
        let klien = KlienMcp::baru(command.clone()).unwrap();
        let daftar = klien.daftar_tool().unwrap();
        assert_eq!(daftar.len(), 1);
        assert_eq!(daftar[0].nama, "tambah");
        assert_eq!(daftar[0].skema["required"][0], "a");
        assert_eq!(klien.panggil("tambah", &json!({"a": 2, "b": 3})).unwrap(), "hasil:5");

        let (d, c) = ctx("mcp");
        let mut r = RegistriTool::bawaan();
        assert_eq!(r.daftar_mcp("server uji", command).unwrap(), 1);
        assert!(r.nama_semua().contains(&"mcp_server_uji_tambah".to_string()));
        assert_eq!(r.jalankan("mcp_server_uji_tambah", &json!({"a": 10, "b": 1}), &c),
                   "hasil:11");
        let definisi = r.definisi_mentah();
        let (_, deskripsi, skema) = definisi.iter()
            .find(|(n, _, _)| n == "mcp_server_uji_tambah").unwrap();
        assert!(deskripsi.contains("[MCP server uji]"), "{deskripsi}");
        assert_eq!(skema["type"], "object");
        let _ = fs::remove_dir_all(&d);
    }
    #[test]
    fn mcp_timeout_dan_command_kosong() {
        assert!(KlienMcp::baru(vec![]).is_err());
        if Command::new("python3").arg("--version").output().is_err() {
            return;
        }
        let klien = KlienMcp::baru(vec![
            "python3".into(), "-c".into(), "import time; time.sleep(5)".into(),
        ]).unwrap().dengan_timeout(Duration::from_millis(300));
        let galat = klien.daftar_tool().unwrap_err();
        assert!(galat.contains("timeout"), "{galat}");
    }
}

//! Tool pembuatan media: gambar (OpenAI Images API) dan suara/TTS
//! (OpenAI Audio Speech API). Berkas hasil disimpan di workspace.
//!
//! Konfigurasi lingkungan:
//! - API key: `MONCLAW_MEDIA_API_KEY`, atau `OPENAI_API_KEY`.
//! - Base URL: `MONCLAW_MEDIA_BASE_URL`, atau `OPENAI_BASE_URL`, atau
//!   `https://api.openai.com/v1`. Override ini juga yang dipakai uji dengan
//!   server HTTP tiruan lokal. Base URL localhost boleh tanpa key (server
//!   lokal kompatibel-OpenAI); endpoint publik tanpa key ditolak di muka
//!   dengan pesan jelas, sebelum permintaan apa pun dikirim.
//!
//! Kunci API tidak pernah ditulis ke pesan galat/log.

use crate::{ambil_str, base64, jalur_dalam_workspace, KonteksTool, Tool};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct PembuatMedia {
    pub base_url: String,
    pub api_key: Option<String>,
    pub timeout: Duration,
}

impl PembuatMedia {
    pub fn baru(base_url: impl Into<String>, api_key: Option<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            api_key: api_key.filter(|k| !k.trim().is_empty()),
            timeout: Duration::from_secs(120),
        }
    }

    pub fn dari_env() -> Self {
        let base = std::env::var("MONCLAW_MEDIA_BASE_URL").ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| std::env::var("OPENAI_BASE_URL").ok().filter(|v| !v.trim().is_empty()))
            .unwrap_or_else(|| "https://api.openai.com/v1".into());
        let kunci = std::env::var("MONCLAW_MEDIA_API_KEY").ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| std::env::var("OPENAI_API_KEY").ok().filter(|v| !v.trim().is_empty()));
        Self::baru(base, kunci)
    }

    /// Ada API key terkonfigurasi (nilai kunci tidak pernah diekspos).
    pub fn ada_kunci(&self) -> bool { self.api_key.is_some() }

    /// TTS/gambar benar-benar bisa dipanggil: ada kunci, atau base URL
    /// lokal kompatibel-OpenAI yang memang boleh tanpa kunci.
    pub fn tersedia(&self) -> bool { self.ada_kunci() || self.lokal() }

    pub(crate) fn lokal(&self) -> bool {
        self.base_url.contains("://127.0.0.1") || self.base_url.contains("://localhost")
            || self.base_url.contains("://[::1]")
    }

    pub(crate) fn pastikan_kunci(&self) -> Hasil<()> {
        if self.api_key.is_none() && !self.lokal() {
            return Err("API key media belum diatur. Set OPENAI_API_KEY \
                        (atau MONCLAW_MEDIA_API_KEY) untuk membuat gambar/suara.".into());
        }
        Ok(())
    }

    pub(crate) fn agen(&self, url: &str) -> ureq::Agent {
        monclaw_core::agen_http(url, Some(self.timeout))
    }

    /// POST JSON; galat HTTP membawa status + potongan badan (tanpa kunci).
    pub(crate) fn post_json(&self, jalur: &str, badan: &Value) -> Hasil<ureq::Response> {
        self.pastikan_kunci()?;
        let url = format!("{}{jalur}", self.base_url);
        let mut req = self.agen(&url).post(&url)
            .set("Content-Type", "application/json");
        if let Some(kunci) = &self.api_key {
            req = req.set("Authorization", &format!("Bearer {kunci}"));
        }
        match req.send_json(badan.clone()) {
            Ok(r) => Ok(r),
            Err(ureq::Error::Status(status, r)) => {
                let teks = r.into_string().unwrap_or_default();
                let potong: String = teks.chars().take(500).collect();
                Err(format!("API media menolak permintaan (HTTP {status}): {potong}"))
            }
            Err(e) => Err(format!("Gagal menghubungi API media di {}: {e}", self.base_url)),
        }
    }

    /// `POST /images/generations` -> byte gambar (b64_json atau unduh url).
    pub fn buat_gambar(&self, prompt: &str, model: &str, ukuran: &str) -> Hasil<Vec<u8>> {
        if prompt.trim().is_empty() { return Err("Prompt gambar tidak boleh kosong".into()); }
        let mut badan = json!({
            "model": model, "prompt": prompt, "n": 1, "size": ukuran,
        });
        // gpt-image-* selalu mengembalikan b64_json dan menolak response_format;
        // dall-e-* membutuhkannya agar tidak mengembalikan URL sementara.
        if model.starts_with("dall-e") {
            badan["response_format"] = json!("b64_json");
        }
        let respons: Value = self.post_json("/images/generations", &badan)?
            .into_json().map_err(|e| format!("Respons API gambar bukan JSON: {e}"))?;
        let pertama = respons.get("data").and_then(Value::as_array)
            .and_then(|d| d.first())
            .ok_or("Respons API gambar tidak memuat data[0]")?;
        if let Some(b64) = pertama.get("b64_json").and_then(Value::as_str) {
            return base64::dekode(b64);
        }
        if let Some(url) = pertama.get("url").and_then(Value::as_str) {
            // Unduh tanpa header Authorization: URL hasil bisa milik CDN lain.
            let mut byte = Vec::new();
            self.agen(url).get(url).call()
                .map_err(|e| format!("Unduh gambar hasil dari {url}: {e}"))?
                .into_reader().take(50_000_000).read_to_end(&mut byte)
                .map_err(|e| format!("Baca gambar hasil: {e}"))?;
            if byte.is_empty() { return Err("Gambar hasil kosong".into()); }
            return Ok(byte);
        }
        Err("Respons API gambar tidak memuat b64_json maupun url".into())
    }

    /// `POST /audio/speech` -> byte audio dalam format yang diminta.
    pub fn buat_suara(&self, teks: &str, model: &str, suara: &str, format: &str) -> Hasil<Vec<u8>> {
        if teks.trim().is_empty() { return Err("Teks suara tidak boleh kosong".into()); }
        if !["mp3", "wav", "opus", "aac", "flac", "pcm"].contains(&format) {
            return Err(format!(
                "Format suara \"{format}\" tidak didukung; gunakan mp3, wav, opus, aac, flac, atau pcm"
            ));
        }
        let badan = json!({
            "model": model, "input": teks, "voice": suara, "response_format": format,
        });
        let mut byte = Vec::new();
        self.post_json("/audio/speech", &badan)?
            .into_reader().take(50_000_000).read_to_end(&mut byte)
            .map_err(|e| format!("Baca audio hasil: {e}"))?;
        if byte.is_empty() { return Err("Audio hasil kosong".into()); }
        Ok(byte)
    }
}

pub(crate) fn nama_bawaan(awalan: &str, ekstensi: &str) -> String {
    let detik = SystemTime::now().duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs()).unwrap_or(0);
    format!("media/{awalan}-{detik}-{}.{ekstensi}", std::process::id())
}

pub(crate) fn simpan(ctx: &KonteksTool, jalur_arg: Option<&str>, bawaan: String, byte: &[u8])
    -> Hasil<PathBuf>
{
    let jalur = jalur_dalam_workspace(ctx, jalur_arg.unwrap_or(&bawaan))?;
    if let Some(induk) = jalur.parent() {
        fs::create_dir_all(induk).map_err(|e| e.to_string())?;
    }
    fs::write(&jalur, byte).map_err(|e| format!("Tulis {}: {e}", jalur.display()))?;
    Ok(jalur)
}

pub struct GenerateImageTool {
    /// None = baca lingkungan tiap panggilan; Some = suntikan uji/pemanggil.
    pub pembuat: Option<PembuatMedia>,
}
impl GenerateImageTool {
    pub fn baru() -> Self { Self { pembuat: None } }
    fn pembuat(&self) -> PembuatMedia {
        self.pembuat.clone().unwrap_or_else(PembuatMedia::dari_env)
    }
}
impl Default for GenerateImageTool { fn default() -> Self { Self::baru() } }

impl Tool for GenerateImageTool {
    fn nama(&self) -> &str { "generate_image" }
    fn deskripsi(&self) -> &str {
        "Buat gambar dari prompt teks lewat OpenAI Images API, simpan ke workspace. \
         Butuh OPENAI_API_KEY (atau MONCLAW_MEDIA_API_KEY)."
    }
    fn skema(&self) -> Value {
        json!({"type":"object","properties":{
            "prompt":{"type":"string"},
            "path":{"type":"string","description":"Jalur simpan opsional di workspace"},
            "model":{"type":"string","description":"Bawaan gpt-image-1"},
            "size":{"type":"string","description":"Bawaan 1024x1024"}
        },"required":["prompt"]})
    }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let prompt = ambil_str(a, "prompt")?;
        let model = a.get("model").and_then(Value::as_str).unwrap_or("gpt-image-1");
        let ukuran = a.get("size").and_then(Value::as_str).unwrap_or("1024x1024");
        let byte = self.pembuat().buat_gambar(prompt, model, ukuran)?;
        let jalur = simpan(ctx, a.get("path").and_then(Value::as_str),
                           nama_bawaan("gambar", "png"), &byte)?;
        Ok(json!({"path": jalur.display().to_string(), "bytes": byte.len(), "model": model})
            .to_string())
    }
}

pub struct GenerateSpeechTool {
    pub pembuat: Option<PembuatMedia>,
}
impl GenerateSpeechTool {
    pub fn baru() -> Self { Self { pembuat: None } }
    fn pembuat(&self) -> PembuatMedia {
        self.pembuat.clone().unwrap_or_else(PembuatMedia::dari_env)
    }
}
impl Default for GenerateSpeechTool { fn default() -> Self { Self::baru() } }

impl Tool for GenerateSpeechTool {
    fn nama(&self) -> &str { "generate_speech" }
    fn deskripsi(&self) -> &str {
        "Ubah teks menjadi suara (TTS) lewat OpenAI Audio Speech API, simpan ke workspace. \
         Butuh OPENAI_API_KEY (atau MONCLAW_MEDIA_API_KEY)."
    }
    fn skema(&self) -> Value {
        json!({"type":"object","properties":{
            "text":{"type":"string"},
            "path":{"type":"string","description":"Jalur simpan opsional di workspace"},
            "model":{"type":"string","description":"Bawaan tts-1"},
            "voice":{"type":"string","description":"Bawaan alloy"},
            "format":{"type":"string","description":"mp3 (bawaan), wav, opus, aac, flac, pcm"}
        },"required":["text"]})
    }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let teks = ambil_str(a, "text")?;
        let model = a.get("model").and_then(Value::as_str).unwrap_or("tts-1");
        let suara = a.get("voice").and_then(Value::as_str).unwrap_or("alloy");
        let format = a.get("format").and_then(Value::as_str).unwrap_or("mp3");
        let byte = self.pembuat().buat_suara(teks, model, suara, format)?;
        let jalur = simpan(ctx, a.get("path").and_then(Value::as_str),
                           nama_bawaan("suara", format), &byte)?;
        Ok(json!({"path": jalur.display().to_string(), "bytes": byte.len(),
                  "model": model, "voice": suara, "format": format}).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;

    struct Permintaan { jalur: String, otorisasi: Option<String>, badan: Value }

    /// Server HTTP tiruan: melayani `jumlah` permintaan lalu berhenti.
    /// `balas(jalur) -> (status, content-type, byte)`.
    fn server_tiruan<F>(jumlah: usize, balas: F) -> (String, mpsc::Receiver<Permintaan>)
    where F: Fn(&str) -> (u16, &'static str, Vec<u8>) + Send + 'static {
        let pendengar = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = pendengar.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for _ in 0..jumlah {
                let Ok((stream, _)) = pendengar.accept() else { break };
                stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
                let mut baca = BufReader::new(stream.try_clone().unwrap());
                let mut tulis = stream;
                let mut baris_pertama = String::new();
                if baca.read_line(&mut baris_pertama).unwrap_or(0) == 0 { break; }
                let jalur = baris_pertama.split_whitespace().nth(1).unwrap_or("").to_string();
                let (mut panjang, mut otorisasi) = (0usize, None);
                loop {
                    let mut baris = String::new();
                    if baca.read_line(&mut baris).unwrap_or(0) == 0 || baris == "\r\n" { break; }
                    if let Some((k, v)) = baris.split_once(':') {
                        match k.trim().to_ascii_lowercase().as_str() {
                            "content-length" => panjang = v.trim().parse().unwrap_or(0),
                            "authorization" => otorisasi = Some(v.trim().to_string()),
                            _ => {}
                        }
                    }
                }
                let mut badan_byte = vec![0u8; panjang];
                baca.read_exact(&mut badan_byte).unwrap();
                let badan: Value = serde_json::from_slice(&badan_byte).unwrap_or(Value::Null);
                let _ = tx.send(Permintaan { jalur: jalur.clone(), otorisasi, badan });
                let (status, tipe, isi) = balas(&jalur);
                let kepala = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: {tipe}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    isi.len()
                );
                let _ = tulis.write_all(kepala.as_bytes());
                let _ = tulis.write_all(&isi);
            }
        });
        (format!("http://127.0.0.1:{port}/v1"), rx)
    }

    fn ctx_uji(nama: &str) -> (PathBuf, KonteksTool) {
        let d = std::env::temp_dir().join(format!("monclaw-media-uji-{nama}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let ctx = KonteksTool { workspace: d.clone(), exec_enabled: false, exec_timeout_secs: 1 };
        (d, ctx)
    }

    #[test]
    fn gambar_dan_suara_lawan_server_tiruan() {
        let png = b"\x89PNG\r\n\x1a\nisi-gambar".to_vec();
        let png_b64 = base64::enkode(&png);
        let (base, rx) = server_tiruan(2, move |jalur| {
            if jalur.ends_with("/images/generations") {
                (200, "application/json",
                 json!({"data": [{"b64_json": png_b64}]}).to_string().into_bytes())
            } else {
                (200, "audio/mpeg", b"ID3-audio-palsu".to_vec())
            }
        });
        let pembuat = PembuatMedia::baru(base, Some("kunci-uji".into()));
        let (d, ctx) = ctx_uji("sukses");

        let tool_gambar = GenerateImageTool { pembuat: Some(pembuat.clone()) };
        let hasil = tool_gambar.jalankan(
            &json!({"prompt": "kucing oranye", "path": "hasil/kucing.png"}), &ctx).unwrap();
        assert!(hasil.contains("kucing.png"), "{hasil}");
        assert_eq!(fs::read(d.join("hasil/kucing.png")).unwrap(), png);

        let tool_suara = GenerateSpeechTool { pembuat: Some(pembuat) };
        let hasil = tool_suara.jalankan(
            &json!({"text": "halo dunia", "path": "halo.mp3", "voice": "nova"}), &ctx).unwrap();
        assert!(hasil.contains("halo.mp3"), "{hasil}");
        assert_eq!(fs::read(d.join("halo.mp3")).unwrap(), b"ID3-audio-palsu");

        let p1 = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(p1.jalur, "/v1/images/generations");
        assert_eq!(p1.otorisasi.as_deref(), Some("Bearer kunci-uji"));
        assert_eq!(p1.badan["prompt"], "kucing oranye");
        assert_eq!(p1.badan["model"], "gpt-image-1");
        assert!(p1.badan.get("response_format").is_none(),
                "gpt-image-1 menolak response_format");
        let p2 = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(p2.jalur, "/v1/audio/speech");
        assert_eq!(p2.badan["input"], "halo dunia");
        assert_eq!(p2.badan["voice"], "nova");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn galat_api_dan_tanpa_kunci() {
        let (base, _rx) = server_tiruan(1, |_| {
            (401, "application/json",
             br#"{"error":{"message":"kunci tidak valid"}}"#.to_vec())
        });
        let pembuat = PembuatMedia::baru(base, Some("kunci-rahasia-uji".into()));
        let galat = pembuat.buat_gambar("apa saja", "gpt-image-1", "1024x1024").unwrap_err();
        assert!(galat.contains("401"), "{galat}");
        assert!(galat.contains("kunci tidak valid"), "{galat}");
        assert!(!galat.contains("kunci-rahasia-uji"), "kunci bocor ke galat: {galat}");

        // Endpoint publik tanpa kunci: ditolak sebelum jaringan.
        let tanpa = PembuatMedia::baru("https://api.openai.com/v1", None);
        let galat = tanpa.buat_suara("halo", "tts-1", "alloy", "mp3").unwrap_err();
        assert!(galat.contains("OPENAI_API_KEY"), "{galat}");
        // Format tidak dikenal + prompt kosong ditolak lokal.
        let lokal = PembuatMedia::baru("http://127.0.0.1:1/v1", None);
        assert!(lokal.buat_suara("halo", "tts-1", "alloy", "ogg").is_err());
        assert!(lokal.buat_gambar("  ", "gpt-image-1", "1024x1024").is_err());
    }
}

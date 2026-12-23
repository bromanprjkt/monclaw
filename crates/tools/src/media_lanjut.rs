//! Tool media lanjutan: transkripsi audio (OpenAI Whisper + Deepgram),
//! pembuatan video (OpenAI Sora, Replicate, fal, endpoint generik), dan
//! pembuatan musik (fal, Replicate, endpoint generik).
//!
//! Kunci dari lingkungan, tidak pernah ditulis ke galat/log:
//! - OpenAI: sama seperti media_gen (`OPENAI_API_KEY`/`MONCLAW_MEDIA_*`).
//! - Deepgram: `DEEPGRAM_API_KEY` (base `MONCLAW_DEEPGRAM_BASE_URL`).
//! - Replicate: `REPLICATE_API_TOKEN` (base `MONCLAW_REPLICATE_BASE_URL`).
//! - fal: `FAL_KEY`/`FAL_API_KEY` (antrean `MONCLAW_FAL_QUEUE_URL`).
//! - Generik: `MONCLAW_VIDEO_BASE_URL`/`MONCLAW_VIDEO_API_KEY` dan
//!   `MONCLAW_MUSIC_BASE_URL`/`MONCLAW_MUSIC_API_KEY` — POST JSON
//!   `{prompt, model, ...}` ke URL itu; respons boleh memuat URL hasil
//!   (`url`/`video.url`/`audio.url`/`output`), `b64_json`, `status_url`
//!   untuk di-poll, atau `id` yang di-poll di `<url>/<id>`.
//! Base URL localhost boleh tanpa kunci (server tiruan uji / lokal).

use crate::media_gen::{nama_bawaan, simpan, PembuatMedia};
use crate::{ambil_str, base64, jalur_dalam_workspace, KonteksTool, Tool};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct KonfigMediaLanjut {
    pub openai: PembuatMedia,
    pub deepgram_base: String,
    pub deepgram_key: Option<String>,
    pub replicate_base: String,
    pub replicate_key: Option<String>,
    pub fal_queue: String,
    pub fal_key: Option<String>,
    pub video_generic_url: Option<String>,
    pub video_generic_key: Option<String>,
    pub music_generic_url: Option<String>,
    pub music_generic_key: Option<String>,
    pub poll_interval: Duration,
    pub max_wait: Duration,
}

fn env(kunci: &str) -> Option<String> {
    std::env::var(kunci).ok().filter(|v| !v.trim().is_empty())
}

impl KonfigMediaLanjut {
    pub fn dari_env() -> Self {
        Self {
            openai: PembuatMedia::dari_env(),
            deepgram_base: env("MONCLAW_DEEPGRAM_BASE_URL")
                .unwrap_or_else(|| "https://api.deepgram.com".into())
                .trim_end_matches('/').to_string(),
            deepgram_key: env("DEEPGRAM_API_KEY"),
            replicate_base: env("MONCLAW_REPLICATE_BASE_URL")
                .unwrap_or_else(|| "https://api.replicate.com".into())
                .trim_end_matches('/').to_string(),
            replicate_key: env("REPLICATE_API_TOKEN"),
            fal_queue: env("MONCLAW_FAL_QUEUE_URL")
                .unwrap_or_else(|| "https://queue.fal.run".into())
                .trim_end_matches('/').to_string(),
            fal_key: env("FAL_KEY").or_else(|| env("FAL_API_KEY")),
            video_generic_url: env("MONCLAW_VIDEO_BASE_URL"),
            video_generic_key: env("MONCLAW_VIDEO_API_KEY"),
            music_generic_url: env("MONCLAW_MUSIC_BASE_URL"),
            music_generic_key: env("MONCLAW_MUSIC_API_KEY"),
            poll_interval: Duration::from_secs(5),
            max_wait: Duration::from_secs(900),
        }
    }

    fn agen(&self, url: &str) -> ureq::Agent {
        monclaw_core::agen_http(url, Some(Duration::from_secs(180)))
    }
}

fn lokal(url: &str) -> bool {
    url.contains("://127.0.0.1") || url.contains("://localhost") || url.contains("://[::1]")
}

/// Tolak di muka bila endpoint publik tanpa kunci (sebelum jaringan).
fn pastikan_kunci(base: &str, kunci: &Option<String>, nama_env: &str, layanan: &str) -> Hasil<()> {
    if kunci.is_none() && !lokal(base) {
        return Err(format!("API key {layanan} belum diatur. Set {nama_env} untuk memakainya."));
    }
    Ok(())
}

fn galat_status(layanan: &str, e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(status, r) => {
            let teks = r.into_string().unwrap_or_default();
            let potong: String = teks.chars().take(500).collect();
            format!("API {layanan} menolak permintaan (HTTP {status}): {potong}")
        }
        lain => format!("Gagal menghubungi API {layanan}: {lain}"),
    }
}

impl KonfigMediaLanjut {
    fn post_json(&self, layanan: &str, url: &str, header: &[(&str, String)],
                 badan: &Value) -> Hasil<Value> {
        let mut req = self.agen(url).post(url).set("Content-Type", "application/json");
        for (k, v) in header { req = req.set(k, v); }
        req.send_json(badan.clone())
            .map_err(|e| galat_status(layanan, e))?
            .into_json().map_err(|e| format!("Respons API {layanan} bukan JSON: {e}"))
    }

    fn get_json(&self, layanan: &str, url: &str, header: &[(&str, String)]) -> Hasil<Value> {
        let mut req = self.agen(url).get(url);
        for (k, v) in header { req = req.set(k, v); }
        req.call()
            .map_err(|e| galat_status(layanan, e))?
            .into_json().map_err(|e| format!("Respons API {layanan} bukan JSON: {e}"))
    }

    fn unduh(&self, layanan: &str, url: &str, header: &[(&str, String)],
             maks: u64) -> Hasil<Vec<u8>> {
        let mut req = self.agen(url).get(url);
        for (k, v) in header { req = req.set(k, v); }
        let mut byte = Vec::new();
        req.call().map_err(|e| galat_status(layanan, e))?
            .into_reader().take(maks).read_to_end(&mut byte)
            .map_err(|e| format!("Baca hasil {layanan}: {e}"))?;
        if byte.is_empty() { return Err(format!("Hasil {layanan} kosong")); }
        Ok(byte)
    }

    /// Poll sampai `cek` mengembalikan Some, atau max_wait habis.
    fn tunggu<T, F: FnMut() -> Hasil<Option<T>>>(&self, layanan: &str, mut cek: F) -> Hasil<T> {
        let mulai = Instant::now();
        loop {
            if let Some(hasil) = cek()? { return Ok(hasil); }
            if mulai.elapsed() >= self.max_wait {
                return Err(format!(
                    "Pembuatan {layanan} belum selesai setelah {} detik; coba lagi nanti",
                    self.max_wait.as_secs()));
            }
            std::thread::sleep(self.poll_interval);
        }
    }
}

/// URL relatif digabung ke origin base; URL absolut dibiarkan.
fn gabung_url(base: &str, url: &str) -> String {
    if url.starts_with("http://") || url.starts_with("https://") {
        return url.to_string();
    }
    let origin = match base.find("://") {
        Some(i) => {
            let sisa = &base[i + 3..];
            match sisa.find('/') {
                Some(j) => &base[..i + 3 + j],
                None => base,
            }
        }
        None => base,
    };
    format!("{origin}/{}", url.trim_start_matches('/'))
}

/// Cari URL media di bentuk respons yang umum antar-provider.
fn cari_url_media(v: &Value) -> Option<String> {
    for jalur in ["/url", "/video/url", "/audio/url", "/audio_file/url",
                  "/output/url", "/result/url", "/data/0/url"] {
        if let Some(u) = v.pointer(jalur).and_then(Value::as_str) {
            if !u.is_empty() { return Some(u.to_string()); }
        }
    }
    match v.get("output") {
        Some(Value::String(u)) if u.starts_with("http") || u.starts_with('/') => Some(u.clone()),
        Some(Value::Array(a)) => a.iter().find_map(|x| x.as_str().map(String::from)),
        _ => None,
    }
}

fn cari_b64(v: &Value) -> Option<String> {
    for jalur in ["/b64_json", "/audio_base64", "/data/0/b64_json"] {
        if let Some(b) = v.pointer(jalur).and_then(Value::as_str) {
            return Some(b.to_string());
        }
    }
    None
}

fn tipe_audio(nama: &str) -> &'static str {
    match nama.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "wav" => "audio/wav", "ogg" | "oga" => "audio/ogg", "flac" => "audio/flac",
        "m4a" => "audio/mp4", "webm" => "audio/webm", _ => "audio/mpeg",
    }
}

// ---------- Transkripsi ----------

impl KonfigMediaLanjut {
    /// OpenAI Whisper: POST multipart /audio/transcriptions.
    pub fn transkripsi_openai(&self, byte: &[u8], nama_berkas: &str, model: &str,
                              bahasa: Option<&str>) -> Hasil<String> {
        self.openai.pastikan_kunci()?;
        let batas = "----monclaw-transkripsi-7MA4YWxkTrZu0gW";
        let mut badan: Vec<u8> = Vec::new();
        let mut bidang = |nama: &str, nilai: &str| {
            badan.extend_from_slice(format!(
                "--{batas}\r\nContent-Disposition: form-data; name=\"{nama}\"\r\n\r\n{nilai}\r\n"
            ).as_bytes());
        };
        bidang("model", model);
        bidang("response_format", "json");
        if let Some(b) = bahasa { bidang("language", b); }
        badan.extend_from_slice(format!(
            "--{batas}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{nama_berkas}\"\r\n\
             Content-Type: {}\r\n\r\n", tipe_audio(nama_berkas)).as_bytes());
        badan.extend_from_slice(byte);
        badan.extend_from_slice(format!("\r\n--{batas}--\r\n").as_bytes());

        let url = format!("{}/audio/transcriptions", self.openai.base_url);
        let mut req = self.agen(&url)
            .post(&url)
            .set("Content-Type", &format!("multipart/form-data; boundary={batas}"));
        if let Some(k) = &self.openai.api_key {
            req = req.set("Authorization", &format!("Bearer {k}"));
        }
        let v: Value = req.send_bytes(&badan)
            .map_err(|e| galat_status("transkripsi OpenAI", e))?
            .into_json().map_err(|e| format!("Respons transkripsi bukan JSON: {e}"))?;
        v.get("text").and_then(Value::as_str).map(String::from)
            .ok_or_else(|| format!("Respons transkripsi tanpa text: {v}"))
    }

    /// Deepgram: POST byte audio mentah ke /v1/listen (header Token).
    pub fn transkripsi_deepgram(&self, byte: &[u8], nama_berkas: &str, model: &str,
                                bahasa: Option<&str>) -> Hasil<String> {
        pastikan_kunci(&self.deepgram_base, &self.deepgram_key, "DEEPGRAM_API_KEY", "Deepgram")?;
        let mut url = format!("{}/v1/listen?model={model}&smart_format=true", self.deepgram_base);
        if let Some(b) = bahasa { url.push_str(&format!("&language={b}")); }
        let mut req = self.agen(&url).post(&url).set("Content-Type", tipe_audio(nama_berkas));
        if let Some(k) = &self.deepgram_key {
            req = req.set("Authorization", &format!("Token {k}"));
        }
        let v: Value = req.send_bytes(byte)
            .map_err(|e| galat_status("Deepgram", e))?
            .into_json().map_err(|e| format!("Respons Deepgram bukan JSON: {e}"))?;
        v.pointer("/results/channels/0/alternatives/0/transcript")
            .and_then(Value::as_str).map(String::from)
            .ok_or_else(|| format!("Respons Deepgram tanpa transcript: {v}"))
    }
}

pub struct TranscribeAudioTool { pub konfig: Option<KonfigMediaLanjut> }
impl TranscribeAudioTool {
    pub fn baru() -> Self { Self { konfig: None } }
    fn konfig(&self) -> KonfigMediaLanjut {
        self.konfig.clone().unwrap_or_else(KonfigMediaLanjut::dari_env)
    }
}
impl Default for TranscribeAudioTool { fn default() -> Self { Self::baru() } }

impl Tool for TranscribeAudioTool {
    fn nama(&self) -> &str { "transcribe_audio" }
    fn deskripsi(&self) -> &str {
        "Transkripsi berkas audio di workspace menjadi teks. Provider \"openai\" \
         (Whisper, butuh OPENAI_API_KEY) atau \"deepgram\" (butuh DEEPGRAM_API_KEY)."
    }
    fn skema(&self) -> Value {
        json!({"type":"object","properties":{
            "path":{"type":"string","description":"Berkas audio di workspace"},
            "provider":{"type":"string","description":"openai (bawaan) atau deepgram"},
            "model":{"type":"string","description":"Bawaan whisper-1 / nova-2"},
            "language":{"type":"string","description":"Kode bahasa opsional, mis. id"},
            "save_path":{"type":"string","description":"Simpan teks hasil ke jalur ini (opsional)"}
        },"required":["path"]})
    }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let jalur = jalur_dalam_workspace(ctx, ambil_str(a, "path")?)?;
        let byte = fs::read(&jalur)
            .map_err(|e| format!("Baca audio {}: {e}", jalur.display()))?;
        if byte.is_empty() { return Err("Berkas audio kosong".into()); }
        let nama_berkas = jalur.file_name().map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "audio.mp3".into());
        let provider = a.get("provider").and_then(Value::as_str).unwrap_or("openai");
        let bahasa = a.get("language").and_then(Value::as_str);
        let konfig = self.konfig();
        let (teks, model) = match provider {
            "openai" | "whisper" => {
                let model = a.get("model").and_then(Value::as_str).unwrap_or("whisper-1");
                (konfig.transkripsi_openai(&byte, &nama_berkas, model, bahasa)?, model)
            }
            "deepgram" => {
                let model = a.get("model").and_then(Value::as_str).unwrap_or("nova-2");
                (konfig.transkripsi_deepgram(&byte, &nama_berkas, model, bahasa)?, model)
            }
            lain => return Err(format!(
                "Provider transkripsi \"{lain}\" tidak dikenal; gunakan openai atau deepgram")),
        };
        let mut hasil = json!({"text": teks, "provider": provider, "model": model});
        if let Some(simpan_ke) = a.get("save_path").and_then(Value::as_str) {
            let tujuan = simpan(ctx, Some(simpan_ke), nama_bawaan("transkrip", "txt"),
                                teks.as_bytes())?;
            hasil["path"] = json!(tujuan.display().to_string());
        }
        Ok(hasil.to_string())
    }
}

// ---------- Video & musik: mesin provider bersama ----------

impl KonfigMediaLanjut {
    fn header_replicate(&self) -> Hasil<Vec<(&'static str, String)>> {
        pastikan_kunci(&self.replicate_base, &self.replicate_key,
                       "REPLICATE_API_TOKEN", "Replicate")?;
        Ok(match &self.replicate_key {
            Some(k) => vec![("Authorization", format!("Bearer {k}"))],
            None => vec![],
        })
    }

    fn header_fal(&self) -> Hasil<Vec<(&'static str, String)>> {
        pastikan_kunci(&self.fal_queue, &self.fal_key, "FAL_KEY", "fal")?;
        Ok(match &self.fal_key {
            Some(k) => vec![("Authorization", format!("Key {k}"))],
            None => vec![],
        })
    }

    /// Replicate: buat prediction, poll urls.get, unduh output.
    fn jalan_replicate(&self, model: &str, input: Value, maks: u64) -> Hasil<Vec<u8>> {
        let header = self.header_replicate()?;
        let (url, badan) = if model.contains('/') {
            (format!("{}/v1/models/{model}/predictions", self.replicate_base),
             json!({"input": input}))
        } else {
            (format!("{}/v1/predictions", self.replicate_base),
             json!({"version": model, "input": input}))
        };
        let mut buat = self.post_json("Replicate", &url, &header, &badan)?;
        let selesai = self.tunggu("Replicate", || {
            match buat.get("status").and_then(Value::as_str) {
                Some("succeeded") => Ok(Some(buat.clone())),
                Some(s @ ("failed" | "canceled")) => Err(format!(
                    "Prediction Replicate {s}: {}",
                    buat.get("error").and_then(Value::as_str).unwrap_or("tanpa pesan"))),
                _ => {
                    let get = buat.pointer("/urls/get").and_then(Value::as_str)
                        .ok_or("Respons Replicate tanpa urls.get untuk polling")?;
                    buat = self.get_json("Replicate", &gabung_url(&self.replicate_base, get),
                                         &header)?;
                    Ok(None)
                }
            }
        })?;
        let url_hasil = cari_url_media(&selesai)
            .ok_or_else(|| format!("Output Replicate tanpa URL media: {selesai}"))?;
        // URL output Replicate tidak butuh Authorization.
        self.unduh("Replicate", &gabung_url(&self.replicate_base, &url_hasil), &[], maks)
    }

    /// fal queue: POST model, poll status_url, ambil response_url, unduh.
    fn jalan_fal(&self, model: &str, input: Value, maks: u64) -> Hasil<Vec<u8>> {
        let header = self.header_fal()?;
        let buat = self.post_json("fal", &format!("{}/{model}", self.fal_queue),
                                  &header, &input)?;
        if let Some(url) = cari_url_media(&buat) {
            return self.unduh("fal", &gabung_url(&self.fal_queue, &url), &[], maks);
        }
        let status_url = buat.get("status_url").and_then(Value::as_str)
            .map(|u| gabung_url(&self.fal_queue, u))
            .ok_or_else(|| format!("Respons fal tanpa status_url: {buat}"))?;
        let response_url = buat.get("response_url").and_then(Value::as_str)
            .map(|u| gabung_url(&self.fal_queue, u))
            .ok_or_else(|| format!("Respons fal tanpa response_url: {buat}"))?;
        self.tunggu("fal", || {
            let s = self.get_json("fal", &status_url, &header)?;
            match s.get("status").and_then(Value::as_str) {
                Some("COMPLETED") => Ok(Some(())),
                Some("FAILED") | Some("ERROR") => Err(format!("Pembuatan fal gagal: {s}")),
                _ => Ok(None),
            }
        })?;
        let hasil = self.get_json("fal", &response_url, &header)?;
        if let Some(b64) = cari_b64(&hasil) { return base64::dekode(&b64); }
        let url = cari_url_media(&hasil)
            .ok_or_else(|| format!("Hasil fal tanpa URL media: {hasil}"))?;
        self.unduh("fal", &gabung_url(&self.fal_queue, &url), &[], maks)
    }

    /// Endpoint generik: POST {prompt, model, ...}; URL/b64 langsung,
    /// status_url di-poll, atau id di-poll di <url>/<id>.
    fn jalan_generik(&self, layanan: &str, url: &Option<String>, kunci: &Option<String>,
                     nama_env_url: &str, nama_env_kunci: &str,
                     badan: Value, maks: u64) -> Hasil<Vec<u8>> {
        let url = url.clone().ok_or_else(|| format!(
            "Endpoint {layanan} generik belum diatur. Set {nama_env_url} \
             (dan {nama_env_kunci} bila perlu)."))?;
        pastikan_kunci(&url, kunci, nama_env_kunci, layanan)?;
        let header: Vec<(&str, String)> = match kunci {
            Some(k) => vec![("Authorization", format!("Bearer {k}"))],
            None => vec![],
        };
        let mut respons = self.post_json(layanan, &url, &header, &badan)?;
        loop {
            if let Some(b64) = cari_b64(&respons) { return base64::dekode(&b64); }
            if let Some(u) = cari_url_media(&respons) {
                return self.unduh(layanan, &gabung_url(&url, &u), &[], maks);
            }
            match respons.get("status").and_then(Value::as_str) {
                Some(s @ ("failed" | "error" | "canceled")) => {
                    return Err(format!("Pembuatan {layanan} {s}: {respons}"));
                }
                _ => {}
            }
            let poll_url = if let Some(s) = respons.get("status_url").and_then(Value::as_str) {
                gabung_url(&url, s)
            } else if let Some(id) = respons.get("id").and_then(Value::as_str) {
                format!("{}/{}", url.trim_end_matches('/'), id)
            } else {
                return Err(format!(
                    "Respons {layanan} generik tanpa url/b64_json/status_url/id: {respons}"));
            };
            // Status generik: COMPLETED/completed/succeeded semua diterima;
            // bentuk akhir dibaca ulang di putaran berikutnya.
            let berikutnya = self.tunggu(layanan, || {
                let s = self.get_json(layanan, &poll_url, &header)?;
                let status = s.get("status").and_then(Value::as_str).unwrap_or("");
                if cari_url_media(&s).is_some() || cari_b64(&s).is_some()
                    || matches!(status, "COMPLETED" | "completed" | "succeeded" | "failed" | "error") {
                    Ok(Some(s))
                } else {
                    Ok(None)
                }
            })?;
            // Bila poll mengembalikan penunjuk response_url (gaya fal), ikuti.
            if cari_url_media(&berikutnya).is_none() && cari_b64(&berikutnya).is_none() {
                if let Some(r) = berikutnya.get("response_url").and_then(Value::as_str)
                    .or_else(|| respons.get("response_url").and_then(Value::as_str)) {
                    respons = self.get_json(layanan, &gabung_url(&url, r), &header)?;
                    continue;
                }
            }
            respons = berikutnya;
        }
    }

    /// OpenAI Sora: POST /videos, poll /videos/<id>, unduh /videos/<id>/content.
    fn jalan_sora(&self, prompt: &str, model: &str, a: &Value) -> Hasil<Vec<u8>> {
        self.openai.pastikan_kunci()?;
        let mut badan = json!({"model": model, "prompt": prompt});
        if let Some(s) = a.get("seconds") {
            badan["seconds"] = match s {
                Value::Number(n) => json!(n.to_string()),
                lain => lain.clone(),
            };
        }
        if let Some(s) = a.get("size") { badan["size"] = s.clone(); }
        let header: Vec<(&str, String)> = match &self.openai.api_key {
            Some(k) => vec![("Authorization", format!("Bearer {k}"))],
            None => vec![],
        };
        let buat = self.post_json("video OpenAI",
            &format!("{}/videos", self.openai.base_url), &header, &badan)?;
        let id = buat.get("id").and_then(Value::as_str)
            .ok_or_else(|| format!("Respons Sora tanpa id: {buat}"))?.to_string();
        let url_status = format!("{}/videos/{id}", self.openai.base_url);
        self.tunggu("video OpenAI", || {
            let s = self.get_json("video OpenAI", &url_status, &header)?;
            match s.get("status").and_then(Value::as_str) {
                Some("completed") => Ok(Some(())),
                Some("failed") => Err(format!(
                    "Pembuatan video OpenAI gagal: {}",
                    s.pointer("/error/message").and_then(Value::as_str).unwrap_or("tanpa pesan"))),
                _ => Ok(None),
            }
        })?;
        self.unduh("video OpenAI", &format!("{url_status}/content"), &header, 500_000_000)
    }
}

fn input_dari_argumen(a: &Value, prompt: &str) -> Value {
    let mut input = json!({"prompt": prompt});
    if let Some(tambahan) = a.get("input").and_then(Value::as_object) {
        for (k, v) in tambahan { input[k] = v.clone(); }
    }
    input
}

pub struct GenerateVideoTool { pub konfig: Option<KonfigMediaLanjut> }
impl GenerateVideoTool {
    pub fn baru() -> Self { Self { konfig: None } }
    fn konfig(&self) -> KonfigMediaLanjut {
        self.konfig.clone().unwrap_or_else(KonfigMediaLanjut::dari_env)
    }
}
impl Default for GenerateVideoTool { fn default() -> Self { Self::baru() } }

impl Tool for GenerateVideoTool {
    fn nama(&self) -> &str { "generate_video" }
    fn deskripsi(&self) -> &str {
        "Buat video dari prompt teks, simpan ke workspace. Provider: \"openai\" \
         (Sora, OPENAI_API_KEY), \"replicate\" (REPLICATE_API_TOKEN), \"fal\" \
         (FAL_KEY), atau \"generic\" (MONCLAW_VIDEO_BASE_URL)."
    }
    fn skema(&self) -> Value {
        json!({"type":"object","properties":{
            "prompt":{"type":"string"},
            "path":{"type":"string","description":"Jalur simpan opsional di workspace"},
            "provider":{"type":"string","description":"openai (bawaan), replicate, fal, generic"},
            "model":{"type":"string","description":"Bawaan sora-2 / minimax/video-01 / fal-ai/wan/v2.2-a14b/text-to-video"},
            "seconds":{"description":"Durasi Sora: 4, 8, atau 12"},
            "size":{"type":"string","description":"Ukuran Sora, mis. 720x1280"},
            "input":{"type":"object","description":"Parameter tambahan provider (replicate/fal/generic)"}
        },"required":["prompt"]})
    }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let prompt = ambil_str(a, "prompt")?;
        if prompt.trim().is_empty() { return Err("Prompt video tidak boleh kosong".into()); }
        let provider = a.get("provider").and_then(Value::as_str).unwrap_or("openai");
        let konfig = self.konfig();
        let (byte, model) = match provider {
            "openai" | "sora" => {
                let model = a.get("model").and_then(Value::as_str).unwrap_or("sora-2");
                (konfig.jalan_sora(prompt, model, a)?, model.to_string())
            }
            "replicate" => {
                let model = a.get("model").and_then(Value::as_str).unwrap_or("minimax/video-01");
                (konfig.jalan_replicate(model, input_dari_argumen(a, prompt), 500_000_000)?,
                 model.to_string())
            }
            "fal" => {
                let model = a.get("model").and_then(Value::as_str)
                    .unwrap_or("fal-ai/wan/v2.2-a14b/text-to-video");
                (konfig.jalan_fal(model, input_dari_argumen(a, prompt), 500_000_000)?,
                 model.to_string())
            }
            "generic" => {
                let model = a.get("model").and_then(Value::as_str).unwrap_or("").to_string();
                let mut badan = input_dari_argumen(a, prompt);
                if !model.is_empty() { badan["model"] = json!(model); }
                (konfig.jalan_generik("video", &konfig.video_generic_url,
                                      &konfig.video_generic_key, "MONCLAW_VIDEO_BASE_URL",
                                      "MONCLAW_VIDEO_API_KEY", badan, 500_000_000)?, model)
            }
            lain => return Err(format!(
                "Provider video \"{lain}\" tidak dikenal; gunakan openai, replicate, fal, generic")),
        };
        let jalur = simpan(ctx, a.get("path").and_then(Value::as_str),
                           nama_bawaan("video", "mp4"), &byte)?;
        Ok(json!({"path": jalur.display().to_string(), "bytes": byte.len(),
                  "provider": provider, "model": model}).to_string())
    }
}

pub struct GenerateMusicTool { pub konfig: Option<KonfigMediaLanjut> }
impl GenerateMusicTool {
    pub fn baru() -> Self { Self { konfig: None } }
    fn konfig(&self) -> KonfigMediaLanjut {
        self.konfig.clone().unwrap_or_else(KonfigMediaLanjut::dari_env)
    }
}
impl Default for GenerateMusicTool { fn default() -> Self { Self::baru() } }

impl Tool for GenerateMusicTool {
    fn nama(&self) -> &str { "generate_music" }
    fn deskripsi(&self) -> &str {
        "Buat musik/audio dari prompt teks, simpan ke workspace. Provider: \
         \"fal\" (bawaan, FAL_KEY), \"replicate\" (REPLICATE_API_TOKEN), atau \
         \"generic\" (MONCLAW_MUSIC_BASE_URL)."
    }
    fn skema(&self) -> Value {
        json!({"type":"object","properties":{
            "prompt":{"type":"string"},
            "path":{"type":"string","description":"Jalur simpan opsional di workspace"},
            "provider":{"type":"string","description":"fal (bawaan), replicate, generic"},
            "model":{"type":"string","description":"Bawaan fal-ai/stable-audio-25/text-to-audio / meta/musicgen"},
            "input":{"type":"object","description":"Parameter tambahan provider"}
        },"required":["prompt"]})
    }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let prompt = ambil_str(a, "prompt")?;
        if prompt.trim().is_empty() { return Err("Prompt musik tidak boleh kosong".into()); }
        let provider = a.get("provider").and_then(Value::as_str).unwrap_or("fal");
        let konfig = self.konfig();
        let (byte, model) = match provider {
            "fal" => {
                let model = a.get("model").and_then(Value::as_str)
                    .unwrap_or("fal-ai/stable-audio-25/text-to-audio");
                (konfig.jalan_fal(model, input_dari_argumen(a, prompt), 100_000_000)?,
                 model.to_string())
            }
            "replicate" => {
                let model = a.get("model").and_then(Value::as_str).unwrap_or("meta/musicgen");
                (konfig.jalan_replicate(model, input_dari_argumen(a, prompt), 100_000_000)?,
                 model.to_string())
            }
            "generic" => {
                let model = a.get("model").and_then(Value::as_str).unwrap_or("").to_string();
                let mut badan = input_dari_argumen(a, prompt);
                if !model.is_empty() { badan["model"] = json!(model); }
                (konfig.jalan_generik("musik", &konfig.music_generic_url,
                                      &konfig.music_generic_key, "MONCLAW_MUSIC_BASE_URL",
                                      "MONCLAW_MUSIC_API_KEY", badan, 100_000_000)?, model)
            }
            lain => return Err(format!(
                "Provider musik \"{lain}\" tidak dikenal; gunakan fal, replicate, generic")),
        };
        let jalur = simpan(ctx, a.get("path").and_then(Value::as_str),
                           nama_bawaan("musik", "mp3"), &byte)?;
        Ok(json!({"path": jalur.display().to_string(), "bytes": byte.len(),
                  "provider": provider, "model": model}).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    struct Permintaan {
        metode: String, jalur: String,
        header: Vec<(String, String)>, badan: Vec<u8>,
    }
    impl Permintaan {
        fn header(&self, nama: &str) -> Option<&str> {
            self.header.iter().find(|(k, _)| k == nama).map(|(_, v)| v.as_str())
        }
        fn badan_json(&self) -> Value { serde_json::from_slice(&self.badan).unwrap_or(Value::Null) }
    }

    /// Server tiruan: `balas(metode, jalur, hitungan)` -> (status, tipe, byte).
    fn server_tiruan<F>(jumlah: usize, balas: F) -> (String, mpsc::Receiver<Permintaan>)
    where F: Fn(&str, &str, usize) -> (u16, &'static str, Vec<u8>) + Send + 'static {
        let pendengar = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = pendengar.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for hitungan in 0..jumlah {
                let Ok((stream, _)) = pendengar.accept() else { break };
                stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
                let mut baca = BufReader::new(stream.try_clone().unwrap());
                let mut tulis = stream;
                let mut baris_pertama = String::new();
                if baca.read_line(&mut baris_pertama).unwrap_or(0) == 0 { break; }
                let mut bagian = baris_pertama.split_whitespace();
                let metode = bagian.next().unwrap_or("").to_string();
                let jalur = bagian.next().unwrap_or("").to_string();
                let (mut panjang, mut header) = (0usize, vec![]);
                loop {
                    let mut baris = String::new();
                    if baca.read_line(&mut baris).unwrap_or(0) == 0 || baris == "\r\n" { break; }
                    if let Some((k, v)) = baris.split_once(':') {
                        let k = k.trim().to_ascii_lowercase();
                        if k == "content-length" { panjang = v.trim().parse().unwrap_or(0); }
                        header.push((k, v.trim().to_string()));
                    }
                }
                let mut badan = vec![0u8; panjang];
                baca.read_exact(&mut badan).unwrap();
                let _ = tx.send(Permintaan { metode: metode.clone(), jalur: jalur.clone(),
                                             header, badan });
                let (status, tipe, isi) = balas(&metode, &jalur, hitungan);
                let _ = tulis.write_all(format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: {tipe}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    isi.len()).as_bytes());
                let _ = tulis.write_all(&isi);
            }
        });
        (format!("http://127.0.0.1:{port}"), rx)
    }

    fn konfig_uji(base: &str) -> KonfigMediaLanjut {
        KonfigMediaLanjut {
            openai: PembuatMedia::baru(format!("{base}/v1"), Some("kunci-openai-uji".into())),
            deepgram_base: base.into(), deepgram_key: Some("kunci-deepgram-uji".into()),
            replicate_base: format!("{base}/replicate"),
            replicate_key: Some("kunci-replicate-uji".into()),
            fal_queue: format!("{base}/fal"), fal_key: Some("kunci-fal-uji".into()),
            video_generic_url: Some(format!("{base}/generic-video")),
            video_generic_key: Some("kunci-generik-uji".into()),
            music_generic_url: Some(format!("{base}/generic-music")),
            music_generic_key: None,
            poll_interval: Duration::from_millis(1),
            max_wait: Duration::from_secs(10),
        }
    }

    fn ctx_uji(nama: &str) -> (PathBuf, KonteksTool) {
        let d = std::env::temp_dir().join(format!("monclaw-media-lanjut-{nama}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let ctx = KonteksTool { workspace: d.clone(), exec_enabled: false, exec_timeout_secs: 1 };
        (d, ctx)
    }

    #[test]
    fn transkripsi_whisper_dan_deepgram() {
        let (base, rx) = server_tiruan(2, |_, jalur, _| {
            if jalur.starts_with("/v1/audio/transcriptions") {
                (200, "application/json", br#"{"text":"halo dari whisper"}"#.to_vec())
            } else {
                (200, "application/json", json!({"results": {"channels": [
                    {"alternatives": [{"transcript": "halo dari deepgram"}]}]}})
                    .to_string().into_bytes())
            }
        });
        let (d, ctx) = ctx_uji("transkripsi");
        fs::write(d.join("suara.mp3"), b"ID3-audio-palsu").unwrap();
        let tool = TranscribeAudioTool { konfig: Some(konfig_uji(&base)) };

        let hasil = tool.jalankan(&json!({"path": "suara.mp3", "language": "id",
                                          "save_path": "hasil.txt"}), &ctx).unwrap();
        assert!(hasil.contains("halo dari whisper"), "{hasil}");
        assert_eq!(fs::read_to_string(d.join("hasil.txt")).unwrap(), "halo dari whisper");

        let hasil = tool.jalankan(&json!({"path": "suara.mp3", "provider": "deepgram"}), &ctx)
            .unwrap();
        assert!(hasil.contains("halo dari deepgram"), "{hasil}");

        let p1 = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(p1.jalur, "/v1/audio/transcriptions");
        assert_eq!(p1.header("authorization"), Some("Bearer kunci-openai-uji"));
        assert!(p1.header("content-type").unwrap().starts_with("multipart/form-data; boundary="));
        let badan = String::from_utf8_lossy(&p1.badan);
        assert!(badan.contains("name=\"model\"\r\n\r\nwhisper-1"), "{badan}");
        assert!(badan.contains("filename=\"suara.mp3\""), "{badan}");
        assert!(badan.contains("ID3-audio-palsu"), "{badan}");
        let p2 = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(p2.jalur.starts_with("/v1/listen?model=nova-2"), "{}", p2.jalur);
        assert_eq!(p2.header("authorization"), Some("Token kunci-deepgram-uji"));
        assert_eq!(p2.badan, b"ID3-audio-palsu");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn video_sora_poll_lalu_unduh() {
        let hitung_status = AtomicUsize::new(0);
        let (base, rx) = server_tiruan(4, move |metode, jalur, _| {
            match (metode, jalur) {
                ("POST", "/v1/videos") =>
                    (200, "application/json", br#"{"id":"vid_1","status":"queued"}"#.to_vec()),
                ("GET", "/v1/videos/vid_1/content") =>
                    (200, "video/mp4", b"\x00\x00\x00\x18ftypmp42-video".to_vec()),
                ("GET", "/v1/videos/vid_1") => {
                    let n = hitung_status.fetch_add(1, Ordering::SeqCst);
                    let status = if n == 0 { "in_progress" } else { "completed" };
                    (200, "application/json",
                     format!(r#"{{"id":"vid_1","status":"{status}"}}"#).into_bytes())
                }
                _ => (404, "application/json", b"{}".to_vec()),
            }
        });
        let (d, ctx) = ctx_uji("sora");
        let tool = GenerateVideoTool { konfig: Some(konfig_uji(&base)) };
        let hasil = tool.jalankan(&json!({"prompt": "kucing terbang", "seconds": 8,
                                          "path": "kucing.mp4"}), &ctx).unwrap();
        assert!(hasil.contains("kucing.mp4"), "{hasil}");
        assert!(fs::read(d.join("kucing.mp4")).unwrap().ends_with(b"video"));
        let p1 = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(p1.badan_json()["model"], "sora-2");
        assert_eq!(p1.badan_json()["seconds"], "8");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn video_replicate_dan_musik_fal_dan_generik() {
        let mp3_b64 = base64::enkode(b"ID3-musik-generik");
        let (base, rx) = server_tiruan(8, move |metode, jalur, _| {
            match (metode, jalur) {
                ("POST", "/replicate/v1/models/minimax/video-01/predictions") =>
                    (201, "application/json", json!({"status": "processing",
                        "urls": {"get": "/replicate/pred/1"}}).to_string().into_bytes()),
                ("GET", "/replicate/pred/1") =>
                    (200, "application/json", json!({"status": "succeeded",
                        "output": "/replicate/hasil.mp4"}).to_string().into_bytes()),
                ("GET", "/replicate/hasil.mp4") =>
                    (200, "video/mp4", b"video-replicate".to_vec()),
                ("POST", "/fal/fal-ai/stable-audio-25/text-to-audio") =>
                    (200, "application/json", json!({"request_id": "r1",
                        "status_url": "/fal/status/r1",
                        "response_url": "/fal/resp/r1"}).to_string().into_bytes()),
                ("GET", "/fal/status/r1") =>
                    (200, "application/json", br#"{"status":"COMPLETED"}"#.to_vec()),
                ("GET", "/fal/resp/r1") =>
                    (200, "application/json",
                     json!({"audio": {"url": "/fal/lagu.mp3"}}).to_string().into_bytes()),
                ("GET", "/fal/lagu.mp3") => (200, "audio/mpeg", b"ID3-musik-fal".to_vec()),
                ("POST", "/generic-music") =>
                    (200, "application/json",
                     json!({"b64_json": mp3_b64}).to_string().into_bytes()),
                _ => (404, "application/json", b"{}".to_vec()),
            }
        });
        let (d, ctx) = ctx_uji("replicate-fal");
        let konfig = konfig_uji(&base);

        let video = GenerateVideoTool { konfig: Some(konfig.clone()) };
        video.jalankan(&json!({"prompt": "ombak", "provider": "replicate",
                               "path": "ombak.mp4"}), &ctx).unwrap();
        assert_eq!(fs::read(d.join("ombak.mp4")).unwrap(), b"video-replicate");

        let musik = GenerateMusicTool { konfig: Some(konfig.clone()) };
        musik.jalankan(&json!({"prompt": "piano santai", "path": "lagu.mp3"}), &ctx).unwrap();
        assert_eq!(fs::read(d.join("lagu.mp3")).unwrap(), b"ID3-musik-fal");

        musik.jalankan(&json!({"prompt": "jazz", "provider": "generic",
                               "path": "jazz.mp3"}), &ctx).unwrap();
        assert_eq!(fs::read(d.join("jazz.mp3")).unwrap(), b"ID3-musik-generik");

        let permintaan: Vec<Permintaan> = (0..8)
            .map(|_| rx.recv_timeout(Duration::from_secs(5)).unwrap()).collect();
        assert_eq!(permintaan[0].metode, "POST");
        assert_eq!(permintaan[0].header("authorization"), Some("Bearer kunci-replicate-uji"));
        assert_eq!(permintaan[0].badan_json()["input"]["prompt"], "ombak");
        let fal_post = &permintaan[3];
        assert_eq!(fal_post.header("authorization"), Some("Key kunci-fal-uji"));
        assert_eq!(fal_post.badan_json()["prompt"], "piano santai");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn galat_tanpa_kunci_dan_provider_asing() {
        let (d, ctx) = ctx_uji("galat");
        fs::write(d.join("a.mp3"), b"x").unwrap();
        let mut konfig = konfig_uji("http://127.0.0.1:1");
        konfig.deepgram_base = "https://api.deepgram.com".into();
        konfig.deepgram_key = None;
        konfig.fal_queue = "https://queue.fal.run".into();
        konfig.fal_key = None;
        konfig.music_generic_url = None;

        let transkrip = TranscribeAudioTool { konfig: Some(konfig.clone()) };
        let galat = transkrip.jalankan(&json!({"path": "a.mp3", "provider": "deepgram"}), &ctx)
            .unwrap_err();
        assert!(galat.contains("DEEPGRAM_API_KEY"), "{galat}");
        assert!(transkrip.jalankan(&json!({"path": "tidak-ada.mp3"}), &ctx).is_err());
        assert!(transkrip.jalankan(&json!({"path": "a.mp3", "provider": "xyz"}), &ctx)
            .unwrap_err().contains("tidak dikenal"));

        let musik = GenerateMusicTool { konfig: Some(konfig) };
        assert!(musik.jalankan(&json!({"prompt": "x"}), &ctx)
            .unwrap_err().contains("FAL_KEY"));
        assert!(musik.jalankan(&json!({"prompt": "x", "provider": "generic"}), &ctx)
            .unwrap_err().contains("MONCLAW_MUSIC_BASE_URL"));
        let _ = fs::remove_dir_all(&d);
    }
}

//! Provider cloud native: Azure OpenAI (header `api-key`, URL per
//! deployment) dan Amazon Bedrock Converse API (SigV4, lihat sigv4.rs),
//! termasuk streaming ConverseStream: framing biner AWS event-stream
//! (prelude + header bertipe + payload + CRC32 prelude & pesan) diurai
//! inkremental, potongan teks/toolUse dirakit seperti provider SSE lain.

use crate::sigv4::{persen_encode, tandatangani, KredensialAws};
use crate::{baca_stream_openai, badan_openai, galat_http, urai_respons,
            DefinisiTool, Provider, ResponsModel};
use monclaw_core::{Config, Hasil, PanggilanTool, Pesan, Peran};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Read;

fn env(kunci: &str) -> Option<String> {
    std::env::var(kunci).ok().filter(|v| !v.trim().is_empty())
}

/// Azure OpenAI: `model` = nama deployment. Endpoint dari
/// models.providers.azure.base_url atau AZURE_OPENAI_ENDPOINT, kunci dari
/// api_key_env config atau AZURE_OPENAI_API_KEY, versi API dari
/// AZURE_OPENAI_API_VERSION (bawaan 2024-10-21).
pub struct ProviderAzureOpenAi {
    endpoint: String,
    api_key: String,
    api_version: String,
}

impl ProviderAzureOpenAi {
    pub fn dari_config(config: &Config) -> Hasil<Self> {
        let p = config.provider("azure");
        let endpoint = p.base_url.or_else(|| env("AZURE_OPENAI_ENDPOINT"))
            .ok_or("Azure OpenAI butuh endpoint: set models.providers.azure.base_url \
                    atau AZURE_OPENAI_ENDPOINT (mis. https://<resource>.openai.azure.com)")?;
        let kunci_env = p.api_key_env.unwrap_or_else(|| "AZURE_OPENAI_API_KEY".into());
        let api_key = env(&kunci_env).ok_or_else(|| format!(
            "API key Azure OpenAI kosong: isi variabel {kunci_env}"))?;
        Ok(Self {
            endpoint: endpoint.trim_end_matches('/').into(),
            api_key,
            api_version: env("AZURE_OPENAI_API_VERSION").unwrap_or_else(|| "2024-10-21".into()),
        })
    }

    /// Konstruktor langsung (uji server tiruan / pemanggil lain).
    pub fn baru(endpoint: impl Into<String>, api_key: impl Into<String>, api_version: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into().trim_end_matches('/').to_string(),
            api_key: api_key.into(),
            api_version: api_version.into(),
        }
    }

    fn url(&self, deployment: &str) -> String {
        format!("{}/openai/deployments/{}/chat/completions?api-version={}",
                self.endpoint, persen_encode(deployment, true), self.api_version)
    }

    fn permintaan(&self, deployment: &str, badan: Value) -> Hasil<ureq::Response> {
        monclaw_core::agen_http(&self.url(deployment), None).post(&self.url(deployment))
            .set("Content-Type", "application/json")
            .set("api-key", &self.api_key)
            .send_json(badan)
            .map_err(|e| galat_http("azure", e))
    }
}

impl Provider for ProviderAzureOpenAi {
    fn nama(&self) -> &str { "azure" }
    fn chat(&self, model: &str, pesan: &[Pesan], tools: &[DefinisiTool]) -> Hasil<ResponsModel> {
        // Badan tanpa "model": Azure menentukan model dari deployment di URL.
        let mut badan = badan_openai(model, pesan, tools, false);
        if let Some(o) = badan.as_object_mut() { o.remove("model"); }
        let v: Value = self.permintaan(model, badan)?.into_json()
            .map_err(|e| format!("Respons Azure bukan JSON: {e}"))?;
        urai_respons(&v)
    }
    fn chat_stream(&self, model: &str, pesan: &[Pesan], tools: &[DefinisiTool],
                   on_delta: &mut dyn FnMut(&str)) -> Hasil<ResponsModel> {
        let mut badan = badan_openai(model, pesan, tools, true);
        if let Some(o) = badan.as_object_mut() { o.remove("model"); }
        let resp = self.permintaan(model, badan)?;
        baca_stream_openai(resp.into_reader(), on_delta)
    }
}

/// Amazon Bedrock Converse API. Kredensial AWS standar dari lingkungan
/// (AWS_ACCESS_KEY_ID/AWS_SECRET_ACCESS_KEY/AWS_SESSION_TOKEN), region dari
/// AWS_REGION/AWS_DEFAULT_REGION (bawaan us-east-1). base_url config boleh
/// menimpa endpoint (mis. VPC endpoint / server tiruan uji); host untuk
/// SigV4 diambil dari endpoint itu.
pub struct ProviderBedrock {
    endpoint: String,
    region: String,
    kred: KredensialAws,
}

impl ProviderBedrock {
    pub fn dari_config(config: &Config) -> Hasil<Self> {
        let region = env("AWS_REGION").or_else(|| env("AWS_DEFAULT_REGION"))
            .unwrap_or_else(|| "us-east-1".into());
        let endpoint = config.provider("bedrock").base_url
            .unwrap_or_else(|| format!("https://bedrock-runtime.{region}.amazonaws.com"));
        let access_key = env("AWS_ACCESS_KEY_ID")
            .ok_or("Bedrock butuh AWS_ACCESS_KEY_ID (dan AWS_SECRET_ACCESS_KEY)")?;
        let secret_key = env("AWS_SECRET_ACCESS_KEY")
            .ok_or("Bedrock butuh AWS_SECRET_ACCESS_KEY")?;
        Ok(Self {
            endpoint: endpoint.trim_end_matches('/').into(),
            region,
            kred: KredensialAws { access_key, secret_key, session_token: env("AWS_SESSION_TOKEN") },
        })
    }

    pub fn baru(endpoint: impl Into<String>, region: impl Into<String>, kred: KredensialAws) -> Self {
        Self { endpoint: endpoint.into().trim_end_matches('/').to_string(), region: region.into(), kred }
    }

    fn host(&self) -> String {
        self.endpoint.split("://").nth(1).unwrap_or(&self.endpoint)
            .split('/').next().unwrap_or("").to_string()
    }
}

/// Badan Converse: system terpisah, blok text/toolUse/toolResult, toolConfig.
pub fn badan_bedrock(pesan: &[Pesan], tools: &[DefinisiTool]) -> Value {
    let sistem: Vec<Value> = pesan.iter().filter(|p| p.role == Peran::System)
        .map(|p| json!({"text": p.content})).collect();
    let mut msgs = vec![];
    for p in pesan.iter().filter(|p| p.role != Peran::System) {
        match p.role {
            Peran::Tool => msgs.push(json!({"role": "user", "content": [
                {"toolResult": {"toolUseId": p.tool_call_id.clone().unwrap_or_default(),
                                "content": [{"text": p.content}]}}]})),
            Peran::Assistant if !p.tool_calls.is_empty() => {
                let mut blok = vec![];
                if !p.content.is_empty() { blok.push(json!({"text": p.content})); }
                for t in &p.tool_calls {
                    blok.push(json!({"toolUse": {"toolUseId": t.id, "name": t.name, "input": t.arguments}}));
                }
                msgs.push(json!({"role": "assistant", "content": blok}));
            }
            Peran::Assistant => msgs.push(json!({"role": "assistant", "content": [{"text": p.content}]})),
            _ => msgs.push(json!({"role": "user", "content": [{"text": p.content}]})),
        }
    }
    let mut badan = json!({"messages": msgs, "inferenceConfig": {"maxTokens": 4096}});
    if !sistem.is_empty() { badan["system"] = Value::Array(sistem); }
    if !tools.is_empty() {
        badan["toolConfig"] = json!({"tools": tools.iter().map(|t| json!({
            "toolSpec": {"name": t.name, "description": t.description,
                         "inputSchema": {"json": t.parameters}}
        })).collect::<Vec<_>>()});
    }
    badan
}

/// Urai respons Converse: output.message.content[] (text/toolUse) + stopReason.
pub fn urai_respons_bedrock(v: &Value) -> Hasil<ResponsModel> {
    let blok = v.pointer("/output/message/content").and_then(|c| c.as_array())
        .ok_or_else(|| format!("Respons Bedrock tanpa output.message.content: {v}"))?;
    let mut content = String::new();
    let mut tool_calls = vec![];
    for (i, b) in blok.iter().enumerate() {
        if let Some(t) = b.get("text").and_then(|t| t.as_str()) { content.push_str(t); }
        if let Some(tu) = b.get("toolUse") {
            tool_calls.push(PanggilanTool {
                id: tu.get("toolUseId").and_then(|x| x.as_str())
                    .map(String::from).unwrap_or_else(|| format!("call_bedrock_{i}")),
                name: tu.get("name").and_then(|x| x.as_str()).unwrap_or("").into(),
                arguments: tu.get("input").cloned().unwrap_or_else(|| json!({})),
            });
        }
    }
    Ok(ResponsModel {
        content, tool_calls,
        finish_reason: v.get("stopReason").and_then(|s| s.as_str()).unwrap_or("").into(),
    })
}

// ---------- AWS event-stream (framing biner ConverseStream) ----------

/// CRC32 IEEE (polinomial refleksi 0xEDB88320) yang dipakai framing
/// event-stream AWS untuk prelude dan keseluruhan pesan.
pub fn crc32_aws(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// Satu pesan event-stream AWS terurai: header (nama, nilai teks) + payload.
/// Nilai header non-string (bool/angka/byte-array/timestamp/uuid) dirender
/// ke bentuk teksnya; header event Bedrock sendiri semuanya string.
#[derive(Debug, Clone, PartialEq)]
pub struct PesanEventStream {
    pub header: Vec<(String, String)>,
    pub payload: Vec<u8>,
}

impl PesanEventStream {
    pub fn header(&self, nama: &str) -> Option<&str> {
        self.header.iter().find(|(k, _)| k == nama).map(|(_, v)| v.as_str())
    }
}

const MAKS_PESAN_EVENT_STREAM: usize = 16 * 1024 * 1024;

/// Baca satu pesan event-stream dari pembaca (inkremental, tanpa menunggu
/// seluruh badan). `Ok(None)` = EOF bersih tepat di batas pesan.
/// Format: total_length u32BE, headers_length u32BE, prelude_crc u32BE
/// (CRC 8 byte pertama), header, payload, message_crc u32BE (CRC semua
/// byte pesan sebelumnya). Kedua CRC dan batas panjang diverifikasi;
/// frame rusak/terpotong adalah galat, bukan diam-diam dilewati.
pub fn baca_pesan_event_stream<R: Read>(pembaca: &mut R) -> Hasil<Option<PesanEventStream>> {
    let mut prelude = [0u8; 12];
    match pembaca.read(&mut prelude[..1]) {
        Ok(0) => return Ok(None),
        Ok(_) => {}
        Err(e) => return Err(format!("Event-stream Bedrock gagal dibaca: {e}")),
    }
    pembaca.read_exact(&mut prelude[1..])
        .map_err(|e| format!("Event-stream Bedrock terpotong di prelude: {e}"))?;
    let total = u32::from_be_bytes(prelude[0..4].try_into().unwrap()) as usize;
    let panjang_header = u32::from_be_bytes(prelude[4..8].try_into().unwrap()) as usize;
    let crc_prelude = u32::from_be_bytes(prelude[8..12].try_into().unwrap());
    if crc32_aws(&prelude[..8]) != crc_prelude {
        return Err("Event-stream Bedrock: CRC prelude tidak cocok".into());
    }
    if !(16..=MAKS_PESAN_EVENT_STREAM).contains(&total) || panjang_header > total - 16 {
        return Err(format!(
            "Event-stream Bedrock: panjang pesan tidak masuk akal (total {total}, header {panjang_header})"));
    }
    let mut sisa = vec![0u8; total - 12];
    pembaca.read_exact(&mut sisa)
        .map_err(|e| format!("Event-stream Bedrock terpotong di badan pesan: {e}"))?;
    let crc_pesan = u32::from_be_bytes(sisa[sisa.len() - 4..].try_into().unwrap());
    let mut utuh = prelude.to_vec();
    utuh.extend_from_slice(&sisa[..sisa.len() - 4]);
    if crc32_aws(&utuh) != crc_pesan {
        return Err("Event-stream Bedrock: CRC pesan tidak cocok".into());
    }
    let header = urai_header_event_stream(&sisa[..panjang_header])?;
    let payload = sisa[panjang_header..sisa.len() - 4].to_vec();
    Ok(Some(PesanEventStream { header, payload }))
}

/// Header event-stream: nama_len u8, nama, tipe u8, nilai sesuai tipe
/// (0/1 bool, 2 byte, 3 short, 4 int, 5 long, 6 byte-array u16BE+byte,
/// 7 string u16BE+utf8, 8 timestamp i64BE ms, 9 uuid 16 byte).
fn urai_header_event_stream(byte: &[u8]) -> Hasil<Vec<(String, String)>> {
    fn ambil<'a>(byte: &'a [u8], pos: &mut usize, n: usize) -> Hasil<&'a [u8]> {
        let akhir = pos.checked_add(n).filter(|a| *a <= byte.len())
            .ok_or("Event-stream Bedrock: header terpotong")?;
        let potong = &byte[*pos..akhir];
        *pos = akhir;
        Ok(potong)
    }
    let mut header = vec![];
    let mut pos = 0usize;
    while pos < byte.len() {
        let nama_len = ambil(byte, &mut pos, 1)?[0] as usize;
        let nama = String::from_utf8_lossy(ambil(byte, &mut pos, nama_len)?).into_owned();
        let tipe = ambil(byte, &mut pos, 1)?[0];
        let nilai = match tipe {
            0 => "true".to_string(),
            1 => "false".to_string(),
            2 => (ambil(byte, &mut pos, 1)?[0] as i8).to_string(),
            3 => i16::from_be_bytes(ambil(byte, &mut pos, 2)?.try_into().unwrap()).to_string(),
            4 => i32::from_be_bytes(ambil(byte, &mut pos, 4)?.try_into().unwrap()).to_string(),
            5 | 8 => i64::from_be_bytes(ambil(byte, &mut pos, 8)?.try_into().unwrap()).to_string(),
            6 | 7 => {
                let n = u16::from_be_bytes(ambil(byte, &mut pos, 2)?.try_into().unwrap()) as usize;
                let isi = ambil(byte, &mut pos, n)?;
                if tipe == 7 { String::from_utf8_lossy(isi).into_owned() }
                else { isi.iter().map(|b| format!("{b:02x}")).collect() }
            }
            9 => {
                let isi = ambil(byte, &mut pos, 16)?;
                let hex: String = isi.iter().map(|b| format!("{b:02x}")).collect();
                format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16],
                        &hex[16..20], &hex[20..32])
            }
            lain => return Err(format!("Event-stream Bedrock: tipe header {lain} tidak dikenal")),
        };
        header.push((nama, nilai));
    }
    Ok(header)
}

#[derive(Default)]
struct BlokToolBedrock { id: String, name: String, input: String }

/// Perakit ConverseStream: messageStart/contentBlockStart (toolUse
/// id+nama)/contentBlockDelta (delta.text + delta.toolUse.input
/// sepotong-sepotong)/messageStop (stopReason)/metadata (diabaikan).
/// Pesan exception/error AWS menjadi galat berisi tipe + pesannya.
#[derive(Default)]
pub struct PerakitStreamBedrock {
    content: String,
    blok_tool: BTreeMap<usize, BlokToolBedrock>,
    finish_reason: String,
}

impl PerakitStreamBedrock {
    pub fn baru() -> Self { Self::default() }

    /// Terima satu pesan event-stream; kembalikan potongan teks baru.
    pub fn terima(&mut self, pesan: &PesanEventStream) -> Hasil<Option<String>> {
        match pesan.header(":message-type") {
            Some("exception") => {
                let tipe = pesan.header(":exception-type").unwrap_or("exception");
                let isi: Value = serde_json::from_slice(&pesan.payload).unwrap_or(Value::Null);
                let teks = isi.get("message").and_then(|m| m.as_str())
                    .unwrap_or_else(|| std::str::from_utf8(&pesan.payload).unwrap_or(""));
                return Err(format!("Bedrock {tipe}: {teks}"));
            }
            Some("error") => {
                return Err(format!("Bedrock {}: {}",
                    pesan.header(":error-code").unwrap_or("error"),
                    pesan.header(":error-message").unwrap_or("")));
            }
            _ => {}
        }
        let Some(tipe_event) = pesan.header(":event-type") else { return Ok(None) };
        let v: Value = serde_json::from_slice(&pesan.payload)
            .map_err(|e| format!("Payload event Bedrock {tipe_event} bukan JSON: {e}"))?;
        // Payload terbungkus nama event: {"contentBlockDelta": {...}}.
        let isi = v.get(tipe_event).unwrap_or(&v);
        let indeks = isi.get("contentBlockIndex").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
        match tipe_event {
            "contentBlockStart" => {
                if let Some(tu) = isi.pointer("/start/toolUse") {
                    let blok = self.blok_tool.entry(indeks).or_default();
                    blok.id = tu.get("toolUseId").and_then(|x| x.as_str()).unwrap_or("").into();
                    blok.name = tu.get("name").and_then(|x| x.as_str()).unwrap_or("").into();
                }
                Ok(None)
            }
            "contentBlockDelta" => {
                let Some(delta) = isi.get("delta") else { return Ok(None) };
                if let Some(potong) = delta.pointer("/toolUse/input").and_then(|x| x.as_str()) {
                    self.blok_tool.entry(indeks).or_default().input.push_str(potong);
                }
                match delta.get("text").and_then(|t| t.as_str()) {
                    Some(teks) if !teks.is_empty() => {
                        self.content.push_str(teks);
                        Ok(Some(teks.to_string()))
                    }
                    _ => Ok(None),
                }
            }
            "messageStop" => {
                if let Some(sr) = isi.get("stopReason").and_then(|s| s.as_str()) {
                    self.finish_reason = sr.into();
                }
                Ok(None)
            }
            _ => Ok(None), // messageStart/contentBlockStop/metadata/dll
        }
    }

    pub fn selesai(self) -> ResponsModel {
        let tool_calls = self.blok_tool.into_iter()
            .filter(|(_, t)| !t.name.is_empty())
            .map(|(i, t)| PanggilanTool {
                id: if t.id.is_empty() { format!("call_bedrock_{i}") } else { t.id },
                name: t.name,
                arguments: serde_json::from_str(&t.input).unwrap_or_else(|_| json!({})),
            }).collect::<Vec<_>>();
        let finish_reason = if !self.finish_reason.is_empty() {
            self.finish_reason
        } else if tool_calls.is_empty() { "end_turn".into() } else { "tool_use".into() };
        ResponsModel { content: self.content, tool_calls, finish_reason }
    }
}

/// Baca badan ConverseStream sampai EOF bersih, kirim delta teks ke
/// on_delta, kembalikan respons terakit (teks + tool call).
pub fn baca_stream_bedrock<R: Read>(mut pembaca: R,
    on_delta: &mut dyn FnMut(&str)) -> Hasil<ResponsModel> {
    let mut perakit = PerakitStreamBedrock::baru();
    while let Some(pesan) = baca_pesan_event_stream(&mut pembaca)? {
        if let Some(d) = perakit.terima(&pesan)? { on_delta(&d); }
    }
    Ok(perakit.selesai())
}

impl ProviderBedrock {
    /// Kirim Converse (stream=false) / ConverseStream (stream=true),
    /// ditandatangani SigV4; jalur stream ikut menandatangani Accept
    /// application/vnd.amazon.eventstream.
    fn kirim(&self, model: &str, pesan: &[Pesan], tools: &[DefinisiTool],
             stream: bool) -> Hasil<ureq::Response> {
        let badan_byte = serde_json::to_vec(&badan_bedrock(pesan, tools))
            .map_err(|e| e.to_string())?;
        // Model id Bedrock memuat ':' dan '.'; segmen jalur di-encode penuh,
        // dan canonical URI SigV4 memakai bentuk ter-encode yang sama.
        let akhir = if stream { "converse-stream" } else { "converse" };
        let jalur = format!("/model/{}/{akhir}", persen_encode(model, true));
        let unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let mut header_tanda = vec![("content-type".into(), "application/json".into())];
        if stream {
            header_tanda.push(("accept".into(), "application/vnd.amazon.eventstream".into()));
        }
        let tanda = tandatangani(
            &self.kred, &self.region, "bedrock", "POST", &self.host(), &jalur, &[],
            &header_tanda, &badan_byte, unix,
        );
        let url = format!("{}{jalur}", self.endpoint);
        let mut req = monclaw_core::agen_http(&url, None).post(&url)
            .set("Content-Type", "application/json")
            .set("Authorization", &tanda.authorization)
            .set("X-Amz-Date", &tanda.amz_date);
        if stream { req = req.set("Accept", "application/vnd.amazon.eventstream"); }
        if let Some(t) = &tanda.session_token { req = req.set("X-Amz-Security-Token", t); }
        req.send_bytes(&badan_byte).map_err(|e| galat_http("bedrock", e))
    }
}

impl Provider for ProviderBedrock {
    fn nama(&self) -> &str { "bedrock" }
    fn chat(&self, model: &str, pesan: &[Pesan], tools: &[DefinisiTool]) -> Hasil<ResponsModel> {
        let resp = self.kirim(model, pesan, tools, false)?;
        let v: Value = resp.into_json().map_err(|e| format!("Respons Bedrock bukan JSON: {e}"))?;
        urai_respons_bedrock(&v)
    }
    fn chat_stream(&self, model: &str, pesan: &[Pesan], tools: &[DefinisiTool],
                   on_delta: &mut dyn FnMut(&str)) -> Hasil<ResponsModel> {
        let resp = self.kirim(model, pesan, tools, true)?;
        baca_stream_bedrock(resp.into_reader(), on_delta)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::time::Duration;

    struct Permintaan { jalur: String, header: Vec<(String, String)>, badan: Value }
    impl Permintaan {
        fn header(&self, nama: &str) -> Option<&str> {
            self.header.iter().find(|(k, _)| k == nama).map(|(_, v)| v.as_str())
        }
    }

    /// Server tiruan sekali pakai: balas badan JSON yang diberikan.
    fn server_tiruan(balas: Value) -> (String, mpsc::Receiver<Permintaan>) {
        server_tiruan_biner(balas.to_string().into_bytes(), "application/json")
    }

    /// Server tiruan sekali pakai: balas byte mentah (event-stream biner).
    fn server_tiruan_biner(balas: Vec<u8>, tipe_konten: &'static str)
        -> (String, mpsc::Receiver<Permintaan>) {
        let pendengar = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = pendengar.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let Ok((stream, _)) = pendengar.accept() else { return };
            stream.set_read_timeout(Some(Duration::from_secs(10))).ok();
            let mut baca = BufReader::new(stream.try_clone().unwrap());
            let mut tulis = stream;
            let mut baris_pertama = String::new();
            if baca.read_line(&mut baris_pertama).unwrap_or(0) == 0 { return; }
            let jalur = baris_pertama.split_whitespace().nth(1).unwrap_or("").to_string();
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
            let mut byte = vec![0u8; panjang];
            baca.read_exact(&mut byte).unwrap();
            let badan: Value = serde_json::from_slice(&byte).unwrap_or(Value::Null);
            let _ = tx.send(Permintaan { jalur, header, badan });
            let _ = tulis.write_all(format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {tipe_konten}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                balas.len()).as_bytes());
            let _ = tulis.write_all(&balas);
        });
        (format!("http://127.0.0.1:{port}"), rx)
    }

    #[test]
    fn azure_url_deployment_dan_header_api_key() {
        let (base, rx) = server_tiruan(json!({"choices": [
            {"finish_reason": "stop", "message": {"content": "halo dari azure"}}]}));
        let p = ProviderAzureOpenAi::baru(base, "kunci-uji", "2024-10-21");
        let r = p.chat("gpt-4o-deployment", &[Pesan::pengguna("halo")], &[]).unwrap();
        assert_eq!(r.content, "halo dari azure");
        let req = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(req.jalur,
            "/openai/deployments/gpt-4o-deployment/chat/completions?api-version=2024-10-21");
        assert_eq!(req.header("api-key"), Some("kunci-uji"));
        assert!(req.header("authorization").is_none(), "Azure memakai api-key, bukan Bearer");
        assert!(req.badan.get("model").is_none(), "model ditentukan deployment di URL");
    }

    #[test]
    fn bedrock_converse_ditandatangani_sigv4() {
        let (base, rx) = server_tiruan(json!({
            "output": {"message": {"role": "assistant", "content": [
                {"text": "cek dulu "},
                {"toolUse": {"toolUseId": "t1", "name": "exec", "input": {"command": "ls"}}}]}},
            "stopReason": "tool_use"}));
        let p = ProviderBedrock::baru(base, "us-east-1", KredensialAws {
            access_key: "AKIDEXAMPLE".into(),
            secret_key: "rahasia-uji".into(),
            session_token: Some("token-sesi-uji".into()),
        });
        let tools = vec![DefinisiTool { name: "exec".into(), description: "jalan".into(),
                                        parameters: json!({"type": "object"}) }];
        let r = p.chat("anthropic.claude-3-5-sonnet-20241022-v2:0",
                       &[Pesan::sistem("kamu asisten"), Pesan::pengguna("halo")], &tools).unwrap();
        assert_eq!(r.content, "cek dulu ");
        assert_eq!(r.tool_calls[0].arguments["command"], "ls");
        assert_eq!(r.finish_reason, "tool_use");

        let req = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(req.jalur,
            "/model/anthropic.claude-3-5-sonnet-20241022-v2%3A0/converse");
        let auth = req.header("authorization").unwrap();
        assert!(auth.starts_with(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/"), "{auth}");
        assert!(auth.contains("/us-east-1/bedrock/aws4_request"), "{auth}");
        assert!(auth.contains("SignedHeaders=content-type;host;x-amz-date;x-amz-security-token"),
                "{auth}");
        assert!(!auth.contains("rahasia-uji"), "secret bocor: {auth}");
        assert_eq!(req.header("x-amz-security-token"), Some("token-sesi-uji"));
        assert!(req.header("x-amz-date").is_some());
        assert_eq!(req.badan["system"][0]["text"], "kamu asisten");
        assert_eq!(req.badan["messages"][0]["content"][0]["text"], "halo");
        assert_eq!(req.badan["toolConfig"]["tools"][0]["toolSpec"]["name"], "exec");
    }

    /// Rakit frame event-stream AWS yang benar formatnya (header string
    /// tipe 7, CRC prelude + CRC pesan) untuk server tiruan.
    fn bingkai(header: &[(&str, &str)], payload: &[u8]) -> Vec<u8> {
        let mut hb = vec![];
        for (k, v) in header {
            hb.push(k.len() as u8);
            hb.extend_from_slice(k.as_bytes());
            hb.push(7);
            hb.extend_from_slice(&(v.len() as u16).to_be_bytes());
            hb.extend_from_slice(v.as_bytes());
        }
        let total = 12 + hb.len() + payload.len() + 4;
        let mut pesan = Vec::new();
        pesan.extend_from_slice(&(total as u32).to_be_bytes());
        pesan.extend_from_slice(&(hb.len() as u32).to_be_bytes());
        let crc_prelude = crc32_aws(&pesan);
        pesan.extend_from_slice(&crc_prelude.to_be_bytes());
        pesan.extend_from_slice(&hb);
        pesan.extend_from_slice(payload);
        let crc_pesan = crc32_aws(&pesan);
        pesan.extend_from_slice(&crc_pesan.to_be_bytes());
        pesan
    }

    fn bingkai_event(tipe: &str, payload: Value) -> Vec<u8> {
        bingkai(&[(":message-type", "event"), (":event-type", tipe),
                  (":content-type", "application/json")],
                payload.to_string().as_bytes())
    }

    #[test]
    fn crc32_dan_frame_literal_independen() {
        // Vektor CRC32 standar.
        assert_eq!(crc32_aws(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32_aws(b""), 0);
        // Frame literal dibuat independen (Python binascii.crc32), bukan
        // oleh bingkai() di atas: contentBlockDelta teks "halo".
        let frame: &[u8] = &[
            0, 0, 0, 177, 0, 0, 0, 87, 189, 138, 58, 154, 13, 58, 109, 101, 115, 115, 97, 103,
            101, 45, 116, 121, 112, 101, 7, 0, 5, 101, 118, 101, 110, 116, 11, 58, 101, 118,
            101, 110, 116, 45, 116, 121, 112, 101, 7, 0, 17, 99, 111, 110, 116, 101, 110, 116,
            66, 108, 111, 99, 107, 68, 101, 108, 116, 97, 13, 58, 99, 111, 110, 116, 101, 110,
            116, 45, 116, 121, 112, 101, 7, 0, 16, 97, 112, 112, 108, 105, 99, 97, 116, 105,
            111, 110, 47, 106, 115, 111, 110, 123, 34, 99, 111, 110, 116, 101, 110, 116, 66,
            108, 111, 99, 107, 68, 101, 108, 116, 97, 34, 58, 32, 123, 34, 100, 101, 108, 116,
            97, 34, 58, 32, 123, 34, 116, 101, 120, 116, 34, 58, 32, 34, 104, 97, 108, 111, 34,
            125, 44, 32, 34, 99, 111, 110, 116, 101, 110, 116, 66, 108, 111, 99, 107, 73, 110,
            100, 101, 120, 34, 58, 32, 48, 125, 125, 140, 25, 39, 121];
        let mut pembaca = std::io::Cursor::new(frame.to_vec());
        let pesan = baca_pesan_event_stream(&mut pembaca).unwrap().unwrap();
        assert_eq!(pesan.header(":message-type"), Some("event"));
        assert_eq!(pesan.header(":event-type"), Some("contentBlockDelta"));
        let mut perakit = PerakitStreamBedrock::baru();
        assert_eq!(perakit.terima(&pesan).unwrap().as_deref(), Some("halo"));
        // EOF bersih tepat di batas pesan.
        assert!(baca_pesan_event_stream(&mut pembaca).unwrap().is_none());
    }

    #[test]
    fn bedrock_converse_stream_server_tiruan() {
        let mut badan = vec![];
        for frame in [
            bingkai_event("messageStart", json!({"messageStart": {"role": "assistant"}})),
            bingkai_event("contentBlockDelta", json!({"contentBlockDelta":
                {"delta": {"text": "cek "}, "contentBlockIndex": 0}})),
            bingkai_event("contentBlockStart", json!({"contentBlockStart":
                {"start": {"toolUse": {"toolUseId": "t1", "name": "exec"}},
                 "contentBlockIndex": 1}})),
            bingkai_event("contentBlockDelta", json!({"contentBlockDelta":
                {"delta": {"toolUse": {"input": "{\"command\":"}}, "contentBlockIndex": 1}})),
            bingkai_event("contentBlockDelta", json!({"contentBlockDelta":
                {"delta": {"toolUse": {"input": "\"ls -la\"}"}}, "contentBlockIndex": 1}})),
            bingkai_event("contentBlockStop", json!({"contentBlockStop": {"contentBlockIndex": 1}})),
            bingkai_event("messageStop", json!({"messageStop": {"stopReason": "tool_use"}})),
            bingkai_event("metadata", json!({"metadata": {"usage": {"inputTokens": 3}}})),
        ] { badan.extend_from_slice(&frame); }
        let (base, rx) = server_tiruan_biner(badan, "application/vnd.amazon.eventstream");
        let p = ProviderBedrock::baru(base, "us-east-1", KredensialAws {
            access_key: "AKIDEXAMPLE".into(), secret_key: "rahasia-uji".into(),
            session_token: None,
        });
        let tools = vec![DefinisiTool { name: "exec".into(), description: "jalan".into(),
                                        parameters: json!({"type": "object"}) }];
        let mut delta = String::new();
        let r = p.chat_stream("anthropic.claude-3-5-sonnet-20241022-v2:0",
                              &[Pesan::pengguna("halo")], &tools,
                              &mut |d| delta.push_str(d)).unwrap();
        assert_eq!(delta, "cek ");
        assert_eq!(r.content, "cek ");
        assert_eq!(r.finish_reason, "tool_use");
        assert_eq!(r.tool_calls.len(), 1);
        assert_eq!(r.tool_calls[0].id, "t1");
        assert_eq!(r.tool_calls[0].name, "exec");
        assert_eq!(r.tool_calls[0].arguments["command"], "ls -la");

        let req = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(req.jalur,
            "/model/anthropic.claude-3-5-sonnet-20241022-v2%3A0/converse-stream");
        assert_eq!(req.header("accept"), Some("application/vnd.amazon.eventstream"));
        let auth = req.header("authorization").unwrap();
        assert!(auth.contains("SignedHeaders=accept;content-type;host;x-amz-date"), "{auth}");
        assert_eq!(req.badan["toolConfig"]["tools"][0]["toolSpec"]["name"], "exec");
    }

    #[test]
    fn bedrock_stream_exception_crc_rusak_dan_terpotong() {
        // Exception di tengah stream (setelah delta) -> galat bertipe.
        let mut badan = bingkai_event("contentBlockDelta", json!({"contentBlockDelta":
            {"delta": {"text": "ha"}, "contentBlockIndex": 0}}));
        badan.extend_from_slice(&bingkai(
            &[(":message-type", "exception"), (":exception-type", "throttlingException"),
              (":content-type", "application/json")],
            br#"{"message":"Too many requests"}"#));
        let mut delta = String::new();
        let galat = baca_stream_bedrock(std::io::Cursor::new(badan),
                                        &mut |d| delta.push_str(d)).unwrap_err();
        assert_eq!(delta, "ha");
        assert!(galat.contains("throttlingException") && galat.contains("Too many"), "{galat}");

        // Error message-type: kode+pesan dari header.
        let badan = bingkai(&[(":message-type", "error"), (":error-code", "InternalError"),
                               (":error-message", "boom")], b"");
        let galat = baca_stream_bedrock(std::io::Cursor::new(badan), &mut |_| {}).unwrap_err();
        assert!(galat.contains("InternalError") && galat.contains("boom"), "{galat}");

        // CRC pesan dirusak -> ditolak, bukan diurai.
        let mut badan = bingkai_event("messageStop",
            json!({"messageStop": {"stopReason": "end_turn"}}));
        let n = badan.len();
        badan[n - 5] ^= 0xFF; // byte payload terakhir
        let galat = baca_stream_bedrock(std::io::Cursor::new(badan), &mut |_| {}).unwrap_err();
        assert!(galat.contains("CRC pesan"), "{galat}");

        // Frame terpotong -> galat, bukan EOF bersih.
        let badan = bingkai_event("messageStop",
            json!({"messageStop": {"stopReason": "end_turn"}}));
        let galat = baca_stream_bedrock(
            std::io::Cursor::new(badan[..badan.len() - 3].to_vec()), &mut |_| {}).unwrap_err();
        assert!(galat.contains("terpotong"), "{galat}");
    }
}

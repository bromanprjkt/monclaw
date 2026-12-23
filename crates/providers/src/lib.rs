//! Provider model: trait bersama + klien kompatibel OpenAI (registri preset
//! Mistral/Groq/DeepSeek/OpenRouter/Cohere/dll), Anthropic + Google native
//! (termasuk streaming Gemini SSE), Azure OpenAI + Amazon Bedrock
//! Converse/ConverseStream/SigV4 (cloud.rs), streaming dengan perakitan
//! tool call, failover, + mock untuk tes.

pub mod cloud;
pub mod responses;
pub mod sigv4;

pub use cloud::{baca_pesan_event_stream, baca_stream_bedrock, badan_bedrock, crc32_aws,
                urai_respons_bedrock, PerakitStreamBedrock, PesanEventStream,
                ProviderAzureOpenAi, ProviderBedrock};

use monclaw_core::{Config, Hasil, PanggilanTool, Pesan, Peran};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct DefinisiTool {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone, Default)]
pub struct ResponsModel {
    pub content: String,
    pub tool_calls: Vec<PanggilanTool>,
    pub finish_reason: String,
}

pub trait Provider: Send + Sync {
    fn nama(&self) -> &str;
    fn chat(&self, model: &str, pesan: &[Pesan], tools: &[DefinisiTool]) -> Hasil<ResponsModel>;
    /// Streaming: panggil on_delta per potongan teks. Bawaan: non-stream,
    /// kirim jawaban utuh sekali. Provider SSE menimpanya.
    fn chat_stream(&self, model: &str, pesan: &[Pesan], tools: &[DefinisiTool],
                   on_delta: &mut dyn FnMut(&str)) -> Hasil<ResponsModel> {
        let r = self.chat(model, pesan, tools)?;
        if !r.content.is_empty() { on_delta(&r.content); }
        Ok(r)
    }
}

/// Pisah "provider/model" -> (provider, model). Tanpa garis miring: openai.
pub fn pisah_model(model: &str) -> (String, String) {
    match model.split_once('/') {
        Some((p, m)) if !p.is_empty() && !m.is_empty() => (p.into(), m.into()),
        _ => ("openai".into(), model.into()),
    }
}

/// Preset provider kompatibel-OpenAI: (nama, base_url, variabel API key).
/// Base URL mengikuti manifest ekstensi versi TypeScript. Config pengguna
/// (models.providers.<nama>) selalu menimpa preset.
pub const PRESET_KOMPATIBEL: &[(&str, &str, Option<&str>)] = &[
    ("openai", "https://api.openai.com/v1", Some("OPENAI_API_KEY")),
    ("openrouter", "https://openrouter.ai/api/v1", Some("OPENROUTER_API_KEY")),
    ("mistral", "https://api.mistral.ai/v1", Some("MISTRAL_API_KEY")),
    ("groq", "https://api.groq.com/openai/v1", Some("GROQ_API_KEY")),
    ("deepseek", "https://api.deepseek.com", Some("DEEPSEEK_API_KEY")),
    ("cohere", "https://api.cohere.ai/compatibility/v1", Some("COHERE_API_KEY")),
    ("xai", "https://api.x.ai/v1", Some("XAI_API_KEY")),
    ("together", "https://api.together.xyz/v1", Some("TOGETHER_API_KEY")),
    ("perplexity", "https://api.perplexity.ai/v1", Some("PERPLEXITY_API_KEY")),
    ("fireworks", "https://api.fireworks.ai/inference/v1", Some("FIREWORKS_API_KEY")),
    ("cerebras", "https://api.cerebras.ai/v1", Some("CEREBRAS_API_KEY")),
    ("nvidia", "https://integrate.api.nvidia.com/v1", Some("NVIDIA_API_KEY")),
    ("huggingface", "https://router.huggingface.co/v1", Some("HF_TOKEN")),
    ("moonshot", "https://api.moonshot.ai/v1", Some("MOONSHOT_API_KEY")),
    ("deepinfra", "https://api.deepinfra.com/v1/openai", Some("DEEPINFRA_API_KEY")),
    ("novita", "https://api.novita.ai/openai/v1", Some("NOVITA_API_KEY")),
    ("venice", "https://api.venice.ai/api/v1", Some("VENICE_API_KEY")),
    ("zai", "https://api.z.ai/api/paas/v4", Some("ZAI_API_KEY")),
    ("qwen", "https://coding-intl.dashscope.aliyuncs.com/v1", Some("DASHSCOPE_API_KEY")),
    // Preset berikut dari manifest ekstensi TS (api: openai-completions).
    ("abliteration", "https://api.abliteration.ai/v1", Some("ABLITERATION_API_KEY")),
    ("arcee", "https://api.arcee.ai/api/v1", Some("ARCEEAI_API_KEY")),
    ("baseten", "https://inference.baseten.co/v1", Some("BASETEN_API_KEY")),
    ("byteplus", "https://ark.ap-southeast.bytepluses.com/api/v3", Some("BYTEPLUS_API_KEY")),
    ("chutes", "https://llm.chutes.ai/v1", Some("CHUTES_API_KEY")),
    ("featherless", "https://api.featherless.ai/v1", Some("FEATHERLESS_API_KEY")),
    ("gmi", "https://api.gmi-serving.com/v1", Some("GMI_API_KEY")),
    ("kilocode", "https://api.kilo.ai/api/gateway", Some("KILOCODE_API_KEY")),
    ("longcat", "https://api.longcat.chat/openai", Some("LONGCAT_API_KEY")),
    ("opencode", "https://opencode.ai/zen/v1", Some("OPENCODE_API_KEY")),
    ("opencode-go", "https://opencode.ai/inference/go/openai/v1", Some("OPENCODE_API_KEY")),
    ("particle", "https://api.particle.ai/v1", Some("PARTICLE_API_KEY")),
    ("qianfan", "https://qianfan.baidubce.com/v2", Some("QIANFAN_API_KEY")),
    ("requesty", "https://router.requesty.ai/v1", Some("REQUESTY_API_KEY")),
    ("stepfun", "https://api.stepfun.ai/v1", Some("STEPFUN_API_KEY")),
    ("stencil", "https://cloud.stencil.so/v1", Some("STENCIL_API_KEY")),
    ("tencent-tokenhub", "https://tokenhub.tencentmaas.com/v1", Some("TOKENHUB_API_KEY")),
    ("volcengine", "https://ark.cn-beijing.volces.com/api/v3", Some("VOLCANO_ENGINE_API_KEY")),
    ("xiaomi", "https://api.xiaomimimo.com/v1", Some("XIAOMI_API_KEY")),
    ("ollama", "http://127.0.0.1:11434/v1", None),
    ("lmstudio", "http://127.0.0.1:1234/v1", None),
    ("vllm", "http://127.0.0.1:8000/v1", None),
];

/// Cari preset kompatibel-OpenAI berdasarkan nama (None = bukan preset).
pub fn preset_kompatibel(nama: &str) -> Option<(&'static str, Option<&'static str>)> {
    PRESET_KOMPATIBEL.iter().find(|(n, _, _)| *n == nama)
        .map(|(_, base, env)| (*base, *env))
}

pub struct ProviderOpenAiKompatibel {
    nama: String,
    base_url: String,
    /// true = pakai Responses API (/responses), false = chat/completions.
    pakai_responses: bool,
    api_key: Option<String>,
    header_tambahan: Vec<(String, String)>,
}

impl ProviderOpenAiKompatibel {
    pub fn dari_config(config: &Config, nama: &str) -> Hasil<Self> {
        let p = config.provider(nama);
        let preset = preset_kompatibel(nama);
        let base_url = p.base_url.or_else(|| preset.map(|(b, _)| b.to_string()))
            .ok_or_else(|| format!(
                "Provider \"{nama}\" belum punya base_url di config (models.providers.{nama}.base_url)"))?;
        let kunci_env = p.api_key_env.or_else(|| preset.and_then(|(_, e)| e.map(String::from)));
        let api_key = kunci_env.as_ref().and_then(|env| std::env::var(env).ok())
            .filter(|k| !k.trim().is_empty());
        if let Some(env) = &kunci_env {
            if api_key.is_none() {
                return Err(format!("API key provider \"{nama}\" kosong: isi variabel {env}"));
            }
        }
        // OpenRouter menganjurkan atribusi opsional lewat header.
        let mut header_tambahan = vec![];
        if nama == "openrouter" {
            if let Ok(v) = std::env::var("OPENROUTER_HTTP_REFERER") {
                if !v.trim().is_empty() { header_tambahan.push(("HTTP-Referer".into(), v)); }
            }
            if let Ok(v) = std::env::var("OPENROUTER_X_TITLE") {
                if !v.trim().is_empty() { header_tambahan.push(("X-Title".into(), v)); }
            }
        }
        let pakai_responses = matches!(p.api.as_deref(),
            Some("openai-responses") | Some("responses"));
        Ok(Self { nama: nama.into(), base_url: base_url.trim_end_matches('/').into(),
                  pakai_responses, api_key, header_tambahan })
    }

    /// Konstruktor langsung (uji server tiruan / pemanggil lain).
    pub fn baru(nama: impl Into<String>, base_url: impl Into<String>,
                api_key: Option<String>) -> Self {
        Self { nama: nama.into(), base_url: base_url.into().trim_end_matches('/').to_string(),
               pakai_responses: false, api_key, header_tambahan: vec![] }
    }

    fn permintaan(&self) -> ureq::Request { self.permintaan_ke("/chat/completions") }

    fn permintaan_ke(&self, jalur: &str) -> ureq::Request {
        let url = format!("{}{jalur}", self.base_url);
        let mut req = monclaw_core::agen_http(&url, None).post(&url)
            .set("Content-Type", "application/json");
        if let Some(k) = &self.api_key { req = req.set("Authorization", &format!("Bearer {k}")); }
        for (k, v) in &self.header_tambahan { req = req.set(k, v); }
        req
    }
}

/// Badan chat/completions bersama (OpenAI-compat + Azure).
pub(crate) fn badan_openai(model: &str, pesan: &[Pesan], tools: &[DefinisiTool],
                           stream: bool) -> Value {
    let mut badan = json!({
        "model": model,
        "messages": pesan.iter().map(pesan_ke_json).collect::<Vec<_>>(),
    });
    if stream { badan["stream"] = json!(true); }
    if !tools.is_empty() {
        badan["tools"] = Value::Array(tools.iter().map(|t| json!({
            "type": "function",
            "function": { "name": t.name, "description": t.description, "parameters": t.parameters }
        })).collect());
    }
    badan
}

fn pesan_ke_json(p: &Pesan) -> Value {
    let peran = match p.role {
        Peran::System => "system", Peran::User => "user",
        Peran::Assistant => "assistant", Peran::Tool => "tool",
    };
    let mut v = json!({ "role": peran, "content": p.content });
    if !p.tool_calls.is_empty() {
        v["tool_calls"] = Value::Array(p.tool_calls.iter().map(|t| json!({
            "id": t.id, "type": "function",
            "function": { "name": t.name, "arguments": t.arguments.to_string() }
        })).collect());
    }
    if let Some(id) = &p.tool_call_id { v["tool_call_id"] = json!(id); }
    v
}

pub fn urai_respons(v: &Value) -> Hasil<ResponsModel> {
    let pilihan = v.get("choices").and_then(|c| c.get(0))
        .ok_or_else(|| format!("Respons provider tanpa choices: {v}"))?;
    let msg = pilihan.get("message").cloned().unwrap_or(Value::Null);
    let content = msg.get("content").and_then(|c| c.as_str()).unwrap_or("").to_string();
    let mut tool_calls = vec![];
    if let Some(daftar) = msg.get("tool_calls").and_then(|t| t.as_array()) {
        for (i, t) in daftar.iter().enumerate() {
            let f = t.get("function").cloned().unwrap_or(Value::Null);
            let argumen_mentah = f.get("arguments").and_then(|a| a.as_str()).unwrap_or("{}");
            tool_calls.push(PanggilanTool {
                id: t.get("id").and_then(|x| x.as_str()).unwrap_or(&format!("call_{i}")).into(),
                name: f.get("name").and_then(|x| x.as_str()).unwrap_or("").into(),
                arguments: serde_json::from_str(argumen_mentah).unwrap_or_else(|_| json!({})),
            });
        }
    }
    Ok(ResponsModel {
        content, tool_calls,
        finish_reason: pilihan.get("finish_reason").and_then(|f| f.as_str()).unwrap_or("").into(),
    })
}

impl ProviderOpenAiKompatibel {
    fn chat_responses(&self, model: &str, pesan: &[Pesan],
                      tools: &[DefinisiTool]) -> Hasil<ResponsModel> {
        let resp = self.permintaan_ke("/responses")
            .send_json(responses::badan_responses(model, pesan, tools, false))
            .map_err(|e| galat_http(&self.nama, e))?;
        let v: Value = resp.into_json()
            .map_err(|e| format!("Respons provider bukan JSON: {e}"))?;
        responses::urai_respons_api(&v)
    }
    fn chat_stream_responses(&self, model: &str, pesan: &[Pesan],
                             tools: &[DefinisiTool],
                             on_delta: &mut dyn FnMut(&str)) -> Hasil<ResponsModel> {
        let resp = self.permintaan_ke("/responses")
            .send_json(responses::badan_responses(model, pesan, tools, true))
            .map_err(|e| galat_http(&self.nama, e))?;
        responses::baca_stream_responses(resp.into_reader(), on_delta)
    }
}

/// Provider menolak chat/completions dan mewajibkan Responses API?
fn completions_dimatikan(teks_galat: &str) -> bool {
    teks_galat.contains("chat_completions_disabled")
}

impl Provider for ProviderOpenAiKompatibel {
    fn nama(&self) -> &str { &self.nama }
    fn chat(&self, model: &str, pesan: &[Pesan], tools: &[DefinisiTool]) -> Hasil<ResponsModel> {
        if self.pakai_responses {
            return self.chat_responses(model, pesan, tools);
        }
        match self.permintaan().send_json(badan_openai(model, pesan, tools, false)) {
            Ok(resp) => {
                let v: Value = resp.into_json()
                    .map_err(|e| format!("Respons provider bukan JSON: {e}"))?;
                urai_respons(&v)
            }
            Err(ureq::Error::Status(kode, r)) => {
                let teks = r.into_string().unwrap_or_default();
                if completions_dimatikan(&teks) {
                    return self.chat_responses(model, pesan, tools);
                }
                Err(format!("Provider {} HTTP {kode}: {}",
                    self.nama, teks.chars().take(300).collect::<String>()))
            }
            Err(e) => Err(galat_http(&self.nama, e)),
        }
    }
    fn chat_stream(&self, model: &str, pesan: &[Pesan], tools: &[DefinisiTool],
                   on_delta: &mut dyn FnMut(&str)) -> Hasil<ResponsModel> {
        if self.pakai_responses {
            return self.chat_stream_responses(model, pesan, tools, on_delta);
        }
        match self.permintaan().send_json(badan_openai(model, pesan, tools, true)) {
            Ok(resp) => baca_stream_openai(resp.into_reader(), on_delta),
            Err(ureq::Error::Status(kode, r)) => {
                let teks = r.into_string().unwrap_or_default();
                if completions_dimatikan(&teks) {
                    return self.chat_stream_responses(model, pesan, tools, on_delta);
                }
                Err(format!("Provider {} HTTP {kode}: {}",
                    self.nama, teks.chars().take(300).collect::<String>()))
            }
            Err(e) => Err(galat_http(&self.nama, e)),
        }
    }
}

/// Provider mock deterministik untuk tes & mode tanpa API key.
/// Jika pesan terakhir memuat "pakai tool <nama>", ia memanggil tool itu sekali.
pub struct ProviderMock;
impl Provider for ProviderMock {
    fn nama(&self) -> &str { "mock" }
    fn chat(&self, _model: &str, pesan: &[Pesan], tools: &[DefinisiTool]) -> Hasil<ResponsModel> {
        let terakhir = pesan.last().cloned();
        if let Some(p) = &terakhir {
            if p.role == Peran::Tool {
                return Ok(ResponsModel {
                    content: format!("Hasil tool {}: {}", p.name.clone().unwrap_or_default(), p.content),
                    tool_calls: vec![], finish_reason: "stop".into(),
                });
            }
            if let Some(sisa) = p.content.strip_prefix("pakai tool ") {
                let nama = sisa.split_whitespace().next().unwrap_or("");
                if tools.iter().any(|t| t.name == nama) {
                    let argumen = sisa[nama.len()..].trim();
                    return Ok(ResponsModel {
                        content: String::new(),
                        tool_calls: vec![PanggilanTool {
                            id: "call_mock_1".into(), name: nama.into(),
                            arguments: serde_json::from_str(argumen).unwrap_or_else(|_| json!({})),
                        }],
                        finish_reason: "tool_calls".into(),
                    });
                }
            }
        }
        let isi = terakhir.map(|p| p.content).unwrap_or_default();
        Ok(ResponsModel {
            content: format!("[mock] Halo! Kamu bilang: {isi}"),
            tool_calls: vec![], finish_reason: "stop".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pisah_dan_urai() {
        assert_eq!(pisah_model("ollama/llama3.1"), ("ollama".into(), "llama3.1".into()));
        assert_eq!(pisah_model("gpt-4o"), ("openai".into(), "gpt-4o".into()));
        let r = urai_respons(&json!({"choices":[{"finish_reason":"tool_calls","message":{
            "content":"","tool_calls":[{"id":"c1","function":{"name":"exec","arguments":"{\"command\":\"ls\"}"}}]}}]}))
            .unwrap();
        assert_eq!(r.tool_calls[0].name, "exec");
        assert_eq!(r.tool_calls[0].arguments["command"], "ls");
    }
    #[test]
    fn mock_tool_lalu_jawab() {
        let m = ProviderMock;
        let tools = vec![DefinisiTool { name: "exec".into(), description: "".into(), parameters: json!({}) }];
        let r = m.chat("x", &[Pesan::pengguna("pakai tool exec {\"command\":\"ls\"}")], &tools).unwrap();
        assert_eq!(r.tool_calls.len(), 1);
        let r2 = m.chat("x", &[Pesan::hasil_tool("c1", "exec", "file.txt")], &tools).unwrap();
        assert!(r2.content.contains("file.txt"));
    }
}

// ---------- Streaming, Anthropic native, Google native, failover ----------

use std::io::{BufRead, BufReader};

/// Urai satu baris SSE OpenAI-compatible -> potongan teks delta.
pub fn urai_sse_openai(baris: &str) -> Option<String> {
    let data = baris.trim().strip_prefix("data:")?.trim();
    if data == "[DONE]" || data.is_empty() { return None; }
    let v: Value = serde_json::from_str(data).ok()?;
    v.pointer("/choices/0/delta/content").and_then(|c| c.as_str()).map(String::from)
}

/// Urai satu baris SSE Anthropic Messages -> potongan teks delta.
pub fn urai_sse_anthropic(baris: &str) -> Option<String> {
    let data = baris.trim().strip_prefix("data:")?.trim();
    let v: Value = serde_json::from_str(data).ok()?;
    if v.get("type").and_then(|t| t.as_str()) == Some("content_block_delta") {
        return v.pointer("/delta/text").and_then(|c| c.as_str()).map(String::from);
    }
    None
}

#[derive(Default)]
struct ToolCallSebagian { id: String, name: String, arguments: String }

/// Perakit stream SSE OpenAI-compatible: menggabungkan delta teks dan
/// potongan tool call (`delta.tool_calls[].function.arguments` datang
/// sepotong-sepotong per `index`) menjadi satu ResponsModel utuh.
/// Juga menangani `delta.function_call` gaya lama.
#[derive(Default)]
pub struct PerakitStreamOpenAi {
    content: String,
    tool_calls: BTreeMap<usize, ToolCallSebagian>,
    finish_reason: String,
    selesai: bool,
}

impl PerakitStreamOpenAi {
    pub fn baru() -> Self { Self::default() }

    /// Terima satu baris SSE; kembalikan potongan teks baru bila ada.
    pub fn terima_baris(&mut self, baris: &str) -> Option<String> {
        let data = baris.trim().strip_prefix("data:")?.trim();
        if data == "[DONE]" { self.selesai = true; return None; }
        if data.is_empty() { return None; }
        let v: Value = serde_json::from_str(data).ok()?;
        let pilihan = v.pointer("/choices/0")?;
        if let Some(fr) = pilihan.get("finish_reason").and_then(|f| f.as_str()) {
            self.finish_reason = fr.into();
        }
        let delta = pilihan.get("delta")?;
        if let Some(daftar) = delta.get("tool_calls").and_then(|t| t.as_array()) {
            for t in daftar {
                let indeks = t.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                let sebagian = self.tool_calls.entry(indeks).or_default();
                if let Some(id) = t.get("id").and_then(|x| x.as_str()) {
                    if !id.is_empty() { sebagian.id = id.into(); }
                }
                if let Some(f) = t.get("function") {
                    if let Some(n) = f.get("name").and_then(|x| x.as_str()) {
                        sebagian.name.push_str(n);
                    }
                    if let Some(a) = f.get("arguments").and_then(|x| x.as_str()) {
                        sebagian.arguments.push_str(a);
                    }
                }
            }
        }
        if let Some(fc) = delta.get("function_call") {
            let sebagian = self.tool_calls.entry(0).or_default();
            if let Some(n) = fc.get("name").and_then(|x| x.as_str()) { sebagian.name.push_str(n); }
            if let Some(a) = fc.get("arguments").and_then(|x| x.as_str()) {
                sebagian.arguments.push_str(a);
            }
        }
        let teks = delta.get("content").and_then(|c| c.as_str())?;
        if teks.is_empty() { return None; }
        self.content.push_str(teks);
        Some(teks.to_string())
    }

    pub fn selesai(self) -> ResponsModel {
        let tool_calls = self.tool_calls.into_iter()
            .filter(|(_, t)| !t.name.is_empty())
            .map(|(i, t)| PanggilanTool {
                id: if t.id.is_empty() { format!("call_{i}") } else { t.id },
                name: t.name,
                arguments: serde_json::from_str(&t.arguments).unwrap_or_else(|_| json!({})),
            }).collect::<Vec<_>>();
        let finish_reason = if !self.finish_reason.is_empty() {
            self.finish_reason
        } else if tool_calls.is_empty() { "stop".into() } else { "tool_calls".into() };
        ResponsModel { content: self.content, tool_calls, finish_reason }
    }
}

/// Baca badan SSE OpenAI-compatible sampai habis, kirim delta teks ke
/// on_delta, kembalikan respons terakit (teks + tool call).
pub(crate) fn baca_stream_openai<R: std::io::Read>(pembaca: R,
    on_delta: &mut dyn FnMut(&str)) -> Hasil<ResponsModel> {
    let mut perakit = PerakitStreamOpenAi::baru();
    for baris in BufReader::new(pembaca).lines() {
        let baris = baris.map_err(|e| e.to_string())?;
        if let Some(d) = perakit.terima_baris(&baris) { on_delta(&d); }
    }
    Ok(perakit.selesai())
}

/// Perakit stream SSE Anthropic Messages: text_delta + tool_use
/// (content_block_start membawa id/nama, input_json_delta membawa
/// potongan partial_json argumen).
#[derive(Default)]
pub struct PerakitStreamAnthropic {
    content: String,
    blok_tool: BTreeMap<usize, ToolCallSebagian>,
    finish_reason: String,
}

impl PerakitStreamAnthropic {
    pub fn baru() -> Self { Self::default() }

    pub fn terima_baris(&mut self, baris: &str) -> Option<String> {
        let data = baris.trim().strip_prefix("data:")?.trim();
        if data.is_empty() { return None; }
        let v: Value = serde_json::from_str(data).ok()?;
        let indeks = v.get("index").and_then(|i| i.as_u64()).unwrap_or(0) as usize;
        match v.get("type").and_then(|t| t.as_str()) {
            Some("content_block_start") => {
                let blok = v.get("content_block")?;
                if blok.get("type").and_then(|t| t.as_str()) == Some("tool_use") {
                    let sebagian = self.blok_tool.entry(indeks).or_default();
                    sebagian.id = blok.get("id").and_then(|x| x.as_str()).unwrap_or("").into();
                    sebagian.name = blok.get("name").and_then(|x| x.as_str()).unwrap_or("").into();
                }
                None
            }
            Some("content_block_delta") => {
                let delta = v.get("delta")?;
                match delta.get("type").and_then(|t| t.as_str()) {
                    Some("text_delta") => {
                        let teks = delta.get("text").and_then(|t| t.as_str())?;
                        if teks.is_empty() { return None; }
                        self.content.push_str(teks);
                        Some(teks.to_string())
                    }
                    Some("input_json_delta") => {
                        if let Some(p) = delta.get("partial_json").and_then(|x| x.as_str()) {
                            self.blok_tool.entry(indeks).or_default().arguments.push_str(p);
                        }
                        None
                    }
                    _ => None,
                }
            }
            Some("message_delta") => {
                if let Some(sr) = v.pointer("/delta/stop_reason").and_then(|s| s.as_str()) {
                    self.finish_reason = sr.into();
                }
                None
            }
            _ => None,
        }
    }

    pub fn selesai(self) -> ResponsModel {
        let tool_calls = self.blok_tool.into_values()
            .filter(|t| !t.name.is_empty())
            .enumerate()
            .map(|(i, t)| PanggilanTool {
                id: if t.id.is_empty() { format!("call_{i}") } else { t.id },
                name: t.name,
                arguments: serde_json::from_str(&t.arguments).unwrap_or_else(|_| json!({})),
            }).collect::<Vec<_>>();
        let finish_reason = if !self.finish_reason.is_empty() {
            self.finish_reason
        } else if tool_calls.is_empty() { "stop".into() } else { "tool_use".into() };
        ResponsModel { content: self.content, tool_calls, finish_reason }
    }
}

/// Urai respons Google Gemini generateContent.
pub fn urai_respons_google(v: &Value) -> Hasil<ResponsModel> {
    let bagian = v.pointer("/candidates/0/content/parts")
        .and_then(|p| p.as_array())
        .ok_or_else(|| format!("Respons Google tanpa candidates: {v}"))?;
    let mut content = String::new();
    let mut tool_calls = vec![];
    for (i, b) in bagian.iter().enumerate() {
        if let Some(t) = b.get("text").and_then(|t| t.as_str()) { content.push_str(t); }
        if let Some(fc) = b.get("functionCall") {
            tool_calls.push(PanggilanTool {
                id: format!("call_google_{i}"),
                name: fc.get("name").and_then(|n| n.as_str()).unwrap_or("").into(),
                arguments: fc.get("args").cloned().unwrap_or_else(|| json!({})),
            });
        }
    }
    Ok(ResponsModel { content, tool_calls, finish_reason: "stop".into() })
}

/// Urai respons Anthropic Messages native.
pub fn urai_respons_anthropic(v: &Value) -> Hasil<ResponsModel> {
    let blok = v.get("content").and_then(|c| c.as_array())
        .ok_or_else(|| format!("Respons Anthropic tanpa content: {v}"))?;
    let mut content = String::new();
    let mut tool_calls = vec![];
    for b in blok {
        match b.get("type").and_then(|t| t.as_str()) {
            Some("text") => content.push_str(b.get("text").and_then(|t| t.as_str()).unwrap_or("")),
            Some("tool_use") => tool_calls.push(PanggilanTool {
                id: b.get("id").and_then(|x| x.as_str()).unwrap_or("call").into(),
                name: b.get("name").and_then(|x| x.as_str()).unwrap_or("").into(),
                arguments: b.get("input").cloned().unwrap_or_else(|| json!({})),
            }),
            _ => {}
        }
    }
    Ok(ResponsModel {
        content, tool_calls,
        finish_reason: v.get("stop_reason").and_then(|s| s.as_str()).unwrap_or("").into(),
    })
}

fn kunci_dari_config(config: &Config, nama: &str) -> Hasil<(String, Option<String>)> {
    let p = config.provider(nama);
    let base = p.base_url.ok_or_else(|| format!("Provider \"{nama}\" belum punya base_url"))?;
    let kunci = p.api_key_env.as_ref().and_then(|e| std::env::var(e).ok())
        .filter(|k| !k.trim().is_empty());
    if p.api_key_env.is_some() && kunci.is_none() {
        return Err(format!("API key provider \"{nama}\" kosong: isi variabel {}", p.api_key_env.unwrap()));
    }
    Ok((base.trim_end_matches('/').into(), kunci))
}

pub(crate) fn galat_http(nama: &str, e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(kode, r) => format!("Provider {nama} HTTP {kode}: {}",
            r.into_string().unwrap_or_default().chars().take(300).collect::<String>()),
        lain => format!("Provider {nama} gagal dihubungi: {lain}"),
    }
}

/// Anthropic Messages API native (x-api-key + anthropic-version, tool_use).
pub struct ProviderAnthropic { base_url: String, api_key: Option<String> }
impl ProviderAnthropic {
    pub fn dari_config(config: &Config) -> Hasil<Self> {
        let (base_url, api_key) = kunci_dari_config(config, "anthropic")?;
        Ok(Self { base_url, api_key })
    }
    fn badan(&self, model: &str, pesan: &[Pesan], tools: &[DefinisiTool], stream: bool) -> Value {
        let sistem: Vec<String> = pesan.iter().filter(|p| p.role == Peran::System)
            .map(|p| p.content.clone()).collect();
        let mut msgs = vec![];
        for p in pesan.iter().filter(|p| p.role != Peran::System) {
            match p.role {
                Peran::Tool => msgs.push(json!({"role":"user","content":[
                    {"type":"tool_result","tool_use_id":p.tool_call_id.clone().unwrap_or_default(),
                     "content":p.content}]})),
                Peran::Assistant if !p.tool_calls.is_empty() => {
                    let mut blok = vec![];
                    if !p.content.is_empty() { blok.push(json!({"type":"text","text":p.content})); }
                    for t in &p.tool_calls {
                        blok.push(json!({"type":"tool_use","id":t.id,"name":t.name,"input":t.arguments}));
                    }
                    msgs.push(json!({"role":"assistant","content":blok}));
                }
                Peran::Assistant => msgs.push(json!({"role":"assistant","content":p.content})),
                _ => msgs.push(json!({"role":"user","content":p.content})),
            }
        }
        let mut badan = json!({"model":model,"max_tokens":4096,"messages":msgs,"stream":stream});
        if !sistem.is_empty() { badan["system"] = json!(sistem.join("\n")); }
        if !tools.is_empty() {
            badan["tools"] = Value::Array(tools.iter().map(|t| json!({
                "name":t.name,"description":t.description,"input_schema":t.parameters})).collect());
        }
        badan
    }
    fn permintaan(&self) -> ureq::Request {
        let url = format!("{}/messages", self.base_url);
        let mut req = monclaw_core::agen_http(&url, None).post(&url)
            .set("Content-Type", "application/json")
            .set("anthropic-version", "2023-06-01");
        if let Some(k) = &self.api_key { req = req.set("x-api-key", k); }
        req
    }
}
impl Provider for ProviderAnthropic {
    fn nama(&self) -> &str { "anthropic" }
    fn chat(&self, model: &str, pesan: &[Pesan], tools: &[DefinisiTool]) -> Hasil<ResponsModel> {
        let resp = self.permintaan().send_json(self.badan(model, pesan, tools, false))
            .map_err(|e| galat_http("anthropic", e))?;
        let v: Value = resp.into_json().map_err(|e| format!("Respons Anthropic bukan JSON: {e}"))?;
        urai_respons_anthropic(&v)
    }
    fn chat_stream(&self, model: &str, pesan: &[Pesan], tools: &[DefinisiTool],
                   on_delta: &mut dyn FnMut(&str)) -> Hasil<ResponsModel> {
        let resp = self.permintaan().send_json(self.badan(model, pesan, tools, true))
            .map_err(|e| galat_http("anthropic", e))?;
        let mut perakit = PerakitStreamAnthropic::baru();
        for baris in BufReader::new(resp.into_reader()).lines() {
            let baris = baris.map_err(|e| e.to_string())?;
            if let Some(d) = perakit.terima_baris(&baris) { on_delta(&d); }
        }
        Ok(perakit.selesai())
    }
}

/// Google Gemini generateContent native (functionDeclarations/functionCall).
pub struct ProviderGoogle { base_url: String, api_key: Option<String> }
impl ProviderGoogle {
    pub fn dari_config(config: &Config) -> Hasil<Self> {
        let (base_url, api_key) = kunci_dari_config(config, "google")?;
        Ok(Self { base_url, api_key })
    }
    /// Konstruktor langsung (uji server tiruan / pemanggil lain).
    pub fn baru(base_url: impl Into<String>, api_key: Option<String>) -> Self {
        Self { base_url: base_url.into().trim_end_matches('/').to_string(), api_key }
    }
    fn badan(&self, pesan: &[Pesan], tools: &[DefinisiTool]) -> Value {
        let sistem: Vec<String> = pesan.iter().filter(|p| p.role == Peran::System)
            .map(|p| p.content.clone()).collect();
        let mut contents = vec![];
        for p in pesan.iter().filter(|p| p.role != Peran::System) {
            match p.role {
                Peran::Tool => contents.push(json!({"role":"user","parts":[
                    {"functionResponse":{"name":p.name.clone().unwrap_or_default(),
                     "response":{"result":p.content}}}]})),
                Peran::Assistant if !p.tool_calls.is_empty() => {
                    let parts: Vec<Value> = p.tool_calls.iter().map(|t| json!({
                        "functionCall":{"name":t.name,"args":t.arguments}})).collect();
                    contents.push(json!({"role":"model","parts":parts}));
                }
                Peran::Assistant => contents.push(json!({"role":"model","parts":[{"text":p.content}]})),
                _ => contents.push(json!({"role":"user","parts":[{"text":p.content}]})),
            }
        }
        let mut badan = json!({"contents":contents});
        if !sistem.is_empty() {
            badan["systemInstruction"] = json!({"parts":[{"text":sistem.join("\n")}]});
        }
        if !tools.is_empty() {
            badan["tools"] = json!([{"functionDeclarations": tools.iter().map(|t| json!({
                "name":t.name,"description":t.description,"parameters":t.parameters
            })).collect::<Vec<_>>() }]);
        }
        badan
    }
}
/// Baca SSE Gemini `streamGenerateContent?alt=sse`: tiap baris `data:`
/// adalah potongan generateContent utuh (parts text/functionCall);
/// teks digabung + dikirim per potongan, functionCall dikumpulkan.
pub fn baca_stream_google<R: std::io::Read>(pembaca: R,
    on_delta: &mut dyn FnMut(&str)) -> Hasil<ResponsModel> {
    let mut hasil = ResponsModel { finish_reason: "stop".into(), ..Default::default() };
    for baris in BufReader::new(pembaca).lines() {
        let baris = baris.map_err(|e| e.to_string())?;
        let Some(data) = baris.trim().strip_prefix("data:").map(str::trim) else { continue };
        if data.is_empty() { continue; }
        let v: Value = serde_json::from_str(data)
            .map_err(|e| format!("Potongan stream Google bukan JSON: {e}"))?;
        if let Some(galat) = v.pointer("/error/message").and_then(|m| m.as_str()) {
            return Err(format!("Google stream: {galat}"));
        }
        if v.pointer("/candidates/0/content/parts").is_none() { continue; } // mis. usage saja
        let potong = urai_respons_google(&v)?;
        if !potong.content.is_empty() {
            on_delta(&potong.content);
            hasil.content.push_str(&potong.content);
        }
        hasil.tool_calls.extend(potong.tool_calls);
        if let Some(fr) = v.pointer("/candidates/0/finishReason").and_then(|f| f.as_str()) {
            hasil.finish_reason = fr.into();
        }
    }
    Ok(hasil)
}

impl Provider for ProviderGoogle {
    fn nama(&self) -> &str { "google" }
    fn chat(&self, model: &str, pesan: &[Pesan], tools: &[DefinisiTool]) -> Hasil<ResponsModel> {
        let url = format!("{}/models/{}:generateContent", self.base_url, model);
        let mut req = monclaw_core::agen_http(&url, None).post(&url).set("Content-Type", "application/json");
        if let Some(k) = &self.api_key { req = req.set("x-goog-api-key", k); }
        let resp = req.send_json(self.badan(pesan, tools)).map_err(|e| galat_http("google", e))?;
        let v: Value = resp.into_json().map_err(|e| format!("Respons Google bukan JSON: {e}"))?;
        urai_respons_google(&v)
    }
    fn chat_stream(&self, model: &str, pesan: &[Pesan], tools: &[DefinisiTool],
                   on_delta: &mut dyn FnMut(&str)) -> Hasil<ResponsModel> {
        let url = format!("{}/models/{}:streamGenerateContent?alt=sse", self.base_url, model);
        let mut req = monclaw_core::agen_http(&url, None).post(&url).set("Content-Type", "application/json");
        if let Some(k) = &self.api_key { req = req.set("x-goog-api-key", k); }
        let resp = req.send_json(self.badan(pesan, tools)).map_err(|e| galat_http("google", e))?;
        baca_stream_google(resp.into_reader(), on_delta)
    }
}

/// Failover: coba provider/model utama, lalu cadangan berurutan.
pub struct ProviderFailover {
    pub rantai: Vec<(Box<dyn Provider>, String)>, // (provider, model)
}
impl Provider for ProviderFailover {
    fn nama(&self) -> &str { "failover" }
    fn chat(&self, _model: &str, pesan: &[Pesan], tools: &[DefinisiTool]) -> Hasil<ResponsModel> {
        let mut galat = vec![];
        for (provider, model) in &self.rantai {
            match provider.chat(model, pesan, tools) {
                Ok(r) => return Ok(r),
                Err(e) => galat.push(format!("{}/{model}: {e}", provider.nama())),
            }
        }
        Err(format!("Semua provider gagal: {}", galat.join(" | ")))
    }
    fn chat_stream(&self, _model: &str, pesan: &[Pesan], tools: &[DefinisiTool],
                   on_delta: &mut dyn FnMut(&str)) -> Hasil<ResponsModel> {
        let mut galat = vec![];
        for (provider, model) in &self.rantai {
            let mut sudah_kirim = false;
            let hasil = provider.chat_stream(model, pesan, tools, &mut |d| {
                sudah_kirim = true;
                on_delta(d);
            });
            match hasil {
                Ok(r) => return Ok(r),
                Err(e) => {
                    if sudah_kirim { return Err(e); } // jangan dobel stream
                    galat.push(format!("{}/{model}: {e}", provider.nama()));
                }
            }
        }
        Err(format!("Semua provider gagal: {}", galat.join(" | ")))
    }
}

/// Pabrik provider dari nama: mock/anthropic/google/azure/bedrock native,
/// preset kompatibel (mistral/groq/deepseek/openrouter/cohere/dll) dan nama
/// lain lewat OpenAI-compat dengan base_url config.
pub fn buat_provider(config: &Config, nama: &str) -> Hasil<Box<dyn Provider>> {
    Ok(match nama {
        "mock" => Box::new(ProviderMock),
        "anthropic" => Box::new(ProviderAnthropic::dari_config(config)?),
        "google" | "gemini" => Box::new(ProviderGoogle::dari_config(config)?),
        "azure" | "azure-openai" => Box::new(ProviderAzureOpenAi::dari_config(config)?),
        "bedrock" | "amazon-bedrock" => Box::new(ProviderBedrock::dari_config(config)?),
        lain => Box::new(ProviderOpenAiKompatibel::dari_config(config, lain)?),
    })
}

/// Provider utama + fallback_models config -> satu Provider (failover bila >1).
pub fn buat_provider_dengan_failover(config: &Config) -> Hasil<(Box<dyn Provider>, String)> {
    let (nama, model) = pisah_model(&config.agents.model);
    let mut rantai = vec![(buat_provider(config, &nama)?, model.clone())];
    for cadangan in &config.agents.fallback_models {
        let (n, m) = pisah_model(cadangan);
        // Cadangan yang key-nya kosong dilewati, bukan menggagalkan utama.
        if let Ok(p) = buat_provider(config, &n) { rantai.push((p, m)); }
    }
    if rantai.len() == 1 {
        let (p, m) = rantai.into_iter().next().unwrap();
        Ok((p, m))
    } else {
        Ok((Box::new(ProviderFailover { rantai }), model))
    }
}

#[cfg(test)]
mod tests_native {
    use super::*;
    #[test]
    fn urai_anthropic_dan_google_dan_sse() {
        let a = urai_respons_anthropic(&json!({"stop_reason":"tool_use","content":[
            {"type":"text","text":"cek dulu "},
            {"type":"tool_use","id":"t1","name":"exec","input":{"command":"ls"}}]})).unwrap();
        assert_eq!(a.content, "cek dulu ");
        assert_eq!(a.tool_calls[0].arguments["command"], "ls");
        let g = urai_respons_google(&json!({"candidates":[{"content":{"parts":[
            {"text":"halo"},{"functionCall":{"name":"read","args":{"path":"a.txt"}}}]}}]})).unwrap();
        assert_eq!(g.content, "halo");
        assert_eq!(g.tool_calls[0].name, "read");
        assert_eq!(urai_sse_openai(r#"data: {"choices":[{"delta":{"content":"ha"}}]}"#).as_deref(), Some("ha"));
        assert_eq!(urai_sse_openai("data: [DONE]"), None);
        assert_eq!(urai_sse_anthropic(
            r#"data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"lo"}}"#).as_deref(),
            Some("lo"));
    }
    struct Gagal;
    impl Provider for Gagal {
        fn nama(&self) -> &str { "gagal" }
        fn chat(&self, _m: &str, _p: &[Pesan], _t: &[DefinisiTool]) -> Hasil<ResponsModel> {
            Err("mati".into())
        }
    }
    #[test]
    fn failover_ke_cadangan() {
        let f = ProviderFailover { rantai: vec![
            (Box::new(Gagal), "x".into()), (Box::new(ProviderMock), "mock".into())] };
        let r = f.chat("x", &[Pesan::pengguna("halo")], &[]).unwrap();
        assert!(r.content.contains("halo"));
    }
}

#[cfg(test)]
mod tests_stream_dan_preset {
    use super::*;

    #[test]
    fn rakit_stream_openai_tool_call_terfragmentasi() {
        let baris = [
            r#"data: {"choices":[{"delta":{"role":"assistant","content":"cek "},"finish_reason":null}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","type":"function","function":{"name":"exec","arguments":""}}]},"finish_reason":null}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":1,"id":"call_2","type":"function","function":{"name":"read","arguments":"{\"path\":"}}]},"finish_reason":null}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"command\":\"ls"}}]},"finish_reason":null}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":1,"function":{"arguments":"\"a.txt\"}"}},{"index":0,"function":{"arguments":" -la\"}"}}]},"finish_reason":null}]}"#,
            r#"data: {"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
            "data: [DONE]",
        ];
        let mut perakit = PerakitStreamOpenAi::baru();
        let mut delta = String::new();
        for b in baris {
            if let Some(d) = perakit.terima_baris(b) { delta.push_str(&d); }
        }
        assert_eq!(delta, "cek ");
        let r = perakit.selesai();
        assert_eq!(r.content, "cek ");
        assert_eq!(r.finish_reason, "tool_calls");
        assert_eq!(r.tool_calls.len(), 2);
        assert_eq!(r.tool_calls[0].id, "call_1");
        assert_eq!(r.tool_calls[0].name, "exec");
        assert_eq!(r.tool_calls[0].arguments["command"], "ls -la");
        assert_eq!(r.tool_calls[1].name, "read");
        assert_eq!(r.tool_calls[1].arguments["path"], "a.txt");
    }

    #[test]
    fn rakit_stream_anthropic_tool_use() {
        let baris = [
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"halo "}}"#,
            r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"exec","input":{}}}"#,
            r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"command\":"}}"#,
            r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"\"pwd\"}"}}"#,
            r#"data: {"type":"message_delta","delta":{"stop_reason":"tool_use"}}"#,
        ];
        let mut perakit = PerakitStreamAnthropic::baru();
        let mut delta = String::new();
        for b in baris {
            if let Some(d) = perakit.terima_baris(b) { delta.push_str(&d); }
        }
        assert_eq!(delta, "halo ");
        let r = perakit.selesai();
        assert_eq!(r.finish_reason, "tool_use");
        assert_eq!(r.tool_calls[0].id, "toolu_1");
        assert_eq!(r.tool_calls[0].arguments["command"], "pwd");
    }

    #[test]
    fn preset_registri_dan_config() {
        for nama in ["mistral", "groq", "deepseek", "openrouter", "cohere"] {
            assert!(preset_kompatibel(nama).is_some(), "preset {nama} hilang");
        }
        assert_eq!(preset_kompatibel("cohere").unwrap().0,
                   "https://api.cohere.ai/compatibility/v1");
        assert!(preset_kompatibel("tidak-ada").is_none());

        // Preset tanpa key: galat menyebut variabel yang harus diisi.
        std::env::remove_var("GROQ_API_KEY");
        let galat = ProviderOpenAiKompatibel::dari_config(&Config::default(), "groq")
            .err().expect("groq tanpa key harus gagal");
        assert!(galat.contains("GROQ_API_KEY"), "{galat}");

        // Preset dengan key dari lingkungan: base_url preset dipakai.
        std::env::set_var("MISTRAL_API_KEY", "kunci-uji-preset");
        let p = ProviderOpenAiKompatibel::dari_config(&Config::default(), "mistral").unwrap();
        assert_eq!(p.base_url, "https://api.mistral.ai/v1");
        assert_eq!(p.nama(), "mistral");
        std::env::remove_var("MISTRAL_API_KEY");

        // Config menimpa preset (base_url lokal tanpa key untuk ollama).
        let config: Config = serde_json::from_str(
            r#"{"models":{"providers":{"ollama":{"base_url":"http://127.0.0.1:9999/v1/"}}}}"#)
            .unwrap();
        let p = ProviderOpenAiKompatibel::dari_config(&config, "ollama").unwrap();
        assert_eq!(p.base_url, "http://127.0.0.1:9999/v1");
    }

    #[test]
    fn stream_kompatibel_lawan_server_tiruan() {
        use std::io::Write;
        use std::net::TcpListener;
        let pendengar = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = pendengar.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = pendengar.accept() else { return };
            let mut buf = [0u8; 8192];
            let _ = std::io::Read::read(&mut stream, &mut buf);
            let isi = concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"ha\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c1\",",
                "\"function\":{\"name\":\"exec\",\"arguments\":\"{\\\"command\\\":\\\"ls\\\"}\"}}]}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
                "data: [DONE]\n\n");
            let _ = stream.write_all(format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{isi}",
                isi.len()).as_bytes());
        });
        let p = ProviderOpenAiKompatibel::baru(
            "mistral", format!("http://127.0.0.1:{port}/v1"), Some("kunci-uji".into()));
        let mut delta = String::new();
        let r = p.chat_stream("mistral-small", &[Pesan::pengguna("halo")], &[],
                              &mut |d| delta.push_str(d)).unwrap();
        assert_eq!(delta, "ha");
        assert_eq!(r.tool_calls[0].arguments["command"], "ls");
        assert_eq!(r.finish_reason, "tool_calls");
    }

    #[test]
    fn preset_baru_unik_dan_masuk_akal() {
        let mut nama: Vec<&str> = PRESET_KOMPATIBEL.iter().map(|(n, _, _)| *n).collect();
        let jumlah = nama.len();
        nama.sort_unstable();
        nama.dedup();
        assert_eq!(nama.len(), jumlah, "nama preset dobel");
        for (n, base, env) in PRESET_KOMPATIBEL {
            assert!(base.starts_with("https://") || base.starts_with("http://127.0.0.1"),
                    "{n}: base_url {base}");
            assert!(!base.ends_with('/'), "{n}: base_url berujung garis miring");
            if !base.contains("127.0.0.1") {
                assert!(env.is_some_and(|e| e.ends_with("_API_KEY") || e == "HF_TOKEN"),
                        "{n}: variabel key {env:?}");
            }
        }
        for n in ["baseten", "byteplus", "chutes", "featherless", "gmi", "kilocode",
                  "longcat", "opencode", "particle", "qianfan", "requesty", "stepfun",
                  "volcengine", "xiaomi", "arcee", "abliteration", "stencil",
                  "tencent-tokenhub"] {
            assert!(preset_kompatibel(n).is_some(), "preset {n} hilang");
        }
        assert_eq!(preset_kompatibel("stepfun").unwrap(),
                   ("https://api.stepfun.ai/v1", Some("STEPFUN_API_KEY")));
        assert_eq!(preset_kompatibel("xiaomi").unwrap().0, "https://api.xiaomimimo.com/v1");
        // Preset baru tanpa key: galat menyebut variabelnya, sama seperti lama.
        std::env::remove_var("STEPFUN_API_KEY");
        let galat = ProviderOpenAiKompatibel::dari_config(&Config::default(), "stepfun")
            .err().expect("stepfun tanpa key harus gagal");
        assert!(galat.contains("STEPFUN_API_KEY"), "{galat}");
    }

    #[test]
    fn stream_google_lawan_server_tiruan() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::mpsc;
        let pendengar = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = pendengar.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = pendengar.accept() else { return };
            let mut buf = [0u8; 8192];
            let n = stream.read(&mut buf).unwrap_or(0);
            let _ = tx.send(String::from_utf8_lossy(&buf[..n]).into_owned());
            let isi = concat!(
                "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"ha\"}]}}]}\r\n\r\n",
                "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"lo\"},",
                "{\"functionCall\":{\"name\":\"exec\",\"args\":{\"command\":\"ls\"}}}]},",
                "\"finishReason\":\"STOP\"}]}\r\n\r\n",
                "data: {\"usageMetadata\":{\"totalTokenCount\":9}}\r\n\r\n");
            let _ = stream.write_all(format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{isi}",
                isi.len()).as_bytes());
        });
        let p = ProviderGoogle::baru(format!("http://127.0.0.1:{port}/v1beta"),
                                     Some("kunci-uji".into()));
        let mut delta = String::new();
        let r = p.chat_stream("gemini-uji", &[Pesan::pengguna("halo")], &[],
                              &mut |d| delta.push_str(d)).unwrap();
        assert_eq!(delta, "halo");
        assert_eq!(r.content, "halo");
        assert_eq!(r.finish_reason, "STOP");
        assert_eq!(r.tool_calls[0].name, "exec");
        assert_eq!(r.tool_calls[0].arguments["command"], "ls");
        let req = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        assert!(req.contains("/v1beta/models/gemini-uji:streamGenerateContent?alt=sse"), "{req}");
        assert!(req.to_ascii_lowercase().contains("x-goog-api-key: kunci-uji"), "{req}");
    }

    #[test]
    fn failover_stream_sebelum_dan_sesudah_delta() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        struct GagalStream { delta_dulu: bool, panggilan: Arc<AtomicUsize> }
        impl Provider for GagalStream {
            fn nama(&self) -> &str { "gagal-stream" }
            fn chat(&self, _m: &str, _p: &[Pesan], _t: &[DefinisiTool]) -> Hasil<ResponsModel> {
                Err("mati".into())
            }
            fn chat_stream(&self, _m: &str, _p: &[Pesan], _t: &[DefinisiTool],
                           on_delta: &mut dyn FnMut(&str)) -> Hasil<ResponsModel> {
                self.panggilan.fetch_add(1, Ordering::SeqCst);
                if self.delta_dulu { on_delta("sebagian"); }
                Err("putus".into())
            }
        }
        struct HitungMock(Arc<AtomicUsize>);
        impl Provider for HitungMock {
            fn nama(&self) -> &str { "mock" }
            fn chat(&self, m: &str, p: &[Pesan], t: &[DefinisiTool]) -> Hasil<ResponsModel> {
                self.0.fetch_add(1, Ordering::SeqCst);
                ProviderMock.chat(m, p, t)
            }
        }

        // Gagal sebelum delta apa pun -> cadangan dipakai.
        let (a, b) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let f = ProviderFailover { rantai: vec![
            (Box::new(GagalStream { delta_dulu: false, panggilan: a.clone() }), "x".into()),
            (Box::new(HitungMock(b.clone())), "mock".into())] };
        let mut delta = String::new();
        let r = f.chat_stream("x", &[Pesan::pengguna("halo")], &[],
                              &mut |d| delta.push_str(d)).unwrap();
        assert!(r.content.contains("halo") && delta.contains("halo"));
        assert_eq!((a.load(Ordering::SeqCst), b.load(Ordering::SeqCst)), (1, 1));

        // Gagal sesudah delta terkirim -> TIDAK failover (anti dobel stream),
        // cadangan tidak boleh dipanggil.
        let (a, b) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let f = ProviderFailover { rantai: vec![
            (Box::new(GagalStream { delta_dulu: true, panggilan: a.clone() }), "x".into()),
            (Box::new(HitungMock(b.clone())), "mock".into())] };
        let mut delta = String::new();
        let galat = f.chat_stream("x", &[Pesan::pengguna("halo")], &[],
                                  &mut |d| delta.push_str(d)).unwrap_err();
        assert_eq!(delta, "sebagian");
        assert!(galat.contains("putus"), "{galat}");
        assert_eq!((a.load(Ordering::SeqCst), b.load(Ordering::SeqCst)), (1, 0));

        // Semua gagal (chat biasa): galat menggabungkan tiap provider/model.
        let f = ProviderFailover { rantai: vec![
            (Box::new(GagalStream { delta_dulu: false, panggilan: Arc::new(AtomicUsize::new(0)) }),
             "m1".into())] };
        let galat = f.chat("x", &[Pesan::pengguna("halo")], &[]).unwrap_err();
        assert!(galat.contains("gagal-stream/m1") && galat.contains("mati"), "{galat}");
    }
}

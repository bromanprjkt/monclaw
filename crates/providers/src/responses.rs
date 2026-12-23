//! OpenAI Responses API (`POST /v1/responses`): format input/output
//! dan stream SSE-nya beda dari chat/completions. Sebagian provider
//! kompatibel mematikan chat/completions dan mewajibkan jalur ini
//! (galat `chat_completions_disabled`), jadi provider OpenAI-compat
//! bisa memilihnya lewat config `models.providers.<nama>.api =
//! "openai-responses"` atau jatuh ke sini otomatis saat galat itu.

use crate::{DefinisiTool, ResponsModel};
use monclaw_core::{Hasil, PanggilanTool, Pesan, Peran};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};

/// Badan permintaan Responses API.
pub fn badan_responses(model: &str, pesan: &[Pesan], tools: &[DefinisiTool],
                       stream: bool) -> Value {
    let mut input = Vec::new();
    let mut instruksi = Vec::new();
    for p in pesan {
        match p.role {
            Peran::System => instruksi.push(p.content.clone()),
            Peran::Tool => input.push(json!({
                "type": "function_call_output",
                "call_id": p.tool_call_id.clone().unwrap_or_default(),
                "output": p.content,
            })),
            Peran::User => input.push(json!({
                "role": "user",
                "content": [{ "type": "input_text", "text": p.content }],
            })),
            Peran::Assistant => {
                if !p.content.is_empty() {
                    input.push(json!({
                        "role": "assistant",
                        "content": [{ "type": "output_text", "text": p.content }],
                    }));
                }
                for t in &p.tool_calls {
                    input.push(json!({
                        "type": "function_call",
                        "call_id": t.id,
                        "name": t.name,
                        "arguments": t.arguments.to_string(),
                    }));
                }
            }
        }
    }
    if input.is_empty() {
        input.push(json!({
            "role": "user",
            "content": [{ "type": "input_text", "text": " " }],
        }));
    }
    let mut badan = json!({ "model": model, "input": input, "store": false });
    if !instruksi.is_empty() {
        badan["instructions"] = json!(instruksi.join("\n\n"));
    }
    if stream { badan["stream"] = json!(true); }
    if !tools.is_empty() {
        badan["tools"] = Value::Array(tools.iter().map(|t| json!({
            "type": "function",
            "name": t.name,
            "description": t.description,
            "parameters": t.parameters,
        })).collect());
    }
    badan
}

/// Urai respons utuh Responses API (`output[]`).
pub fn urai_respons_api(v: &Value) -> Hasil<ResponsModel> {
    if let Some(galat) = v.get("error").filter(|e| !e.is_null()) {
        return Err(format!("Provider Responses menolak permintaan: {galat}"));
    }
    let keluaran = v.get("output").and_then(|o| o.as_array())
        .ok_or_else(|| format!("Respons Responses API tanpa output: {v}"))?;
    let mut content = String::new();
    let mut tool_calls = Vec::new();
    for item in keluaran {
        match item.get("type").and_then(|t| t.as_str()) {
            Some("message") => {
                if let Some(bagian) = item.get("content").and_then(|c| c.as_array()) {
                    for b in bagian {
                        if matches!(b.get("type").and_then(|t| t.as_str()),
                                    Some("output_text") | Some("text"))
                        {
                            if let Some(teks) = b.get("text").and_then(|t| t.as_str()) {
                                content.push_str(teks);
                            }
                        }
                    }
                }
            }
            Some("function_call") => {
                let argumen = item.get("arguments").and_then(|a| a.as_str())
                    .unwrap_or("{}");
                tool_calls.push(PanggilanTool {
                    id: item.get("call_id").and_then(|x| x.as_str())
                        .or_else(|| item.get("id").and_then(|x| x.as_str()))
                        .unwrap_or("call_0").into(),
                    name: item.get("name").and_then(|x| x.as_str())
                        .unwrap_or("").into(),
                    arguments: serde_json::from_str(argumen)
                        .unwrap_or_else(|_| json!({})),
                });
            }
            _ => {}
        }
    }
    let finish_reason = if !tool_calls.is_empty() {
        "tool_calls".into()
    } else if v.get("status").and_then(|s| s.as_str()) == Some("incomplete") {
        v.pointer("/incomplete_details/reason").and_then(|r| r.as_str())
            .unwrap_or("incomplete").into()
    } else {
        "stop".into()
    };
    Ok(ResponsModel { content, tool_calls, finish_reason })
}

#[derive(Default)]
struct PanggilanSebagian { id: String, name: String, arguments: String }

/// Perakit stream SSE Responses API: `response.output_text.delta`
/// untuk teks, `response.function_call_arguments.delta` per
/// `output_index` untuk argumen tool, `response.completed` penutup
/// (bila delta kosong, teks diambil dari respons utuh di event itu).
#[derive(Default)]
pub struct PerakitStreamResponses {
    content: String,
    panggilan: BTreeMap<usize, PanggilanSebagian>,
    selesai: Option<ResponsModel>,
}

impl PerakitStreamResponses {
    pub fn baru() -> Self { Self::default() }

    pub fn terima_baris(&mut self, baris: &str) -> Option<String> {
        let data = baris.trim().strip_prefix("data:")?.trim();
        if data.is_empty() || data == "[DONE]" { return None; }
        let v: Value = serde_json::from_str(data).ok()?;
        match v.get("type").and_then(|t| t.as_str()) {
            Some("response.output_text.delta") => {
                let delta = v.get("delta").and_then(|d| d.as_str())?;
                if delta.is_empty() { return None; }
                self.content.push_str(delta);
                Some(delta.to_string())
            }
            Some("response.output_item.added") => {
                let item = v.get("item")?;
                if item.get("type").and_then(|t| t.as_str()) == Some("function_call") {
                    let indeks = v.get("output_index")
                        .and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                    let sebagian = self.panggilan.entry(indeks).or_default();
                    sebagian.id = item.get("call_id").and_then(|x| x.as_str())
                        .or_else(|| item.get("id").and_then(|x| x.as_str()))
                        .unwrap_or("").into();
                    sebagian.name = item.get("name")
                        .and_then(|x| x.as_str()).unwrap_or("").into();
                }
                None
            }
            Some("response.function_call_arguments.delta") => {
                let indeks = v.get("output_index")
                    .and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                if let Some(delta) = v.get("delta").and_then(|d| d.as_str()) {
                    self.panggilan.entry(indeks).or_default()
                        .arguments.push_str(delta);
                }
                None
            }
            Some("response.function_call_arguments.done") => {
                let indeks = v.get("output_index")
                    .and_then(|i| i.as_u64()).unwrap_or(0) as usize;
                if let Some(argumen) = v.get("arguments").and_then(|a| a.as_str()) {
                    self.panggilan.entry(indeks).or_default()
                        .arguments = argumen.to_string();
                }
                None
            }
            Some("response.completed") | Some("response.incomplete") => {
                if let Some(respons) = v.get("response") {
                    if let Ok(utuh) = urai_respons_api(respons) {
                        self.selesai = Some(utuh);
                    }
                }
                None
            }
            _ => None,
        }
    }

    pub fn selesai(self) -> ResponsModel {
        // Delta yang terkumpul lebih dipercaya untuk teks; respons utuh
        // dipakai bila stream tidak mengirim delta sama sekali.
        if self.content.is_empty() && self.panggilan.is_empty() {
            if let Some(utuh) = self.selesai {
                return utuh;
            }
        }
        let mut tool_calls: Vec<PanggilanTool> = self.panggilan.into_iter()
            .filter(|(_, t)| !t.name.is_empty())
            .map(|(i, t)| PanggilanTool {
                id: if t.id.is_empty() { format!("call_{i}") } else { t.id },
                name: t.name,
                arguments: serde_json::from_str(&t.arguments)
                    .unwrap_or_else(|_| json!({})),
            }).collect();
        if tool_calls.is_empty() {
            if let Some(utuh) = &self.selesai {
                tool_calls = utuh.tool_calls.clone();
            }
        }
        let finish_reason = if tool_calls.is_empty() {
            "stop".into()
        } else {
            "tool_calls".into()
        };
        ResponsModel { content: self.content, tool_calls, finish_reason }
    }
}

pub fn baca_stream_responses<R: std::io::Read>(pembaca: R,
    on_delta: &mut dyn FnMut(&str)) -> Hasil<ResponsModel> {
    let mut perakit = PerakitStreamResponses::baru();
    for baris in BufReader::new(pembaca).lines() {
        let baris = baris.map_err(|e| e.to_string())?;
        if let Some(d) = perakit.terima_baris(&baris) { on_delta(&d); }
    }
    Ok(perakit.selesai())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badan_dan_urai_responses() {
        let pesan = vec![
            Pesan::sistem("Kamu MonClaw."),
            Pesan::pengguna("halo"),
            Pesan::hasil_tool("call_1", "exec", "isi berkas"),
        ];
        let badan = badan_responses("m", &pesan, &[], false);
        assert_eq!(badan["instructions"], "Kamu MonClaw.");
        assert_eq!(badan["input"][0]["content"][0]["type"], "input_text");
        assert_eq!(badan["input"][1]["type"], "function_call_output");
        assert_eq!(badan["input"][1]["call_id"], "call_1");

        let r = urai_respons_api(&json!({
            "status": "completed",
            "output": [
                { "type": "reasoning", "summary": [] },
                { "type": "message", "content": [
                    { "type": "output_text", "text": "OK" }] },
                { "type": "function_call", "call_id": "c9", "name": "exec",
                  "arguments": "{\"command\":\"ls\"}" },
            ],
        })).unwrap();
        assert_eq!(r.content, "OK");
        assert_eq!(r.tool_calls[0].id, "c9");
        assert_eq!(r.tool_calls[0].arguments["command"], "ls");
        assert_eq!(r.finish_reason, "tool_calls");
    }

    #[test]
    fn stream_responses_delta_dan_tool() {
        let mut p = PerakitStreamResponses::baru();
        let mut teks = String::new();
        for baris in [
            r#"data: {"type":"response.output_item.added","output_index":1,"item":{"type":"function_call","call_id":"c1","name":"exec"}}"#,
            r#"data: {"type":"response.output_text.delta","delta":"Ha"}"#,
            r#"data: {"type":"response.output_text.delta","delta":"lo"}"#,
            r#"data: {"type":"response.function_call_arguments.delta","output_index":1,"delta":"{\"command\":"}"#,
            r#"data: {"type":"response.function_call_arguments.done","output_index":1,"arguments":"{\"command\":\"ls\"}"}"#,
            r#"data: {"type":"response.completed","response":{"status":"completed","output":[]}}"#,
        ] {
            if let Some(d) = p.terima_baris(baris) { teks.push_str(&d); }
        }
        assert_eq!(teks, "Halo");
        let r = p.selesai();
        assert_eq!(r.content, "Halo");
        assert_eq!(r.tool_calls[0].name, "exec");
        assert_eq!(r.tool_calls[0].arguments["command"], "ls");
    }
}

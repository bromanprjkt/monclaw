//! Katalog ekstensi bundled yang tertanam (embedded), dihasilkan
//! otomatis dari inventaris `extensions/` MonClaw TS. JANGAN edit
//! tangan; hasilkan ulang dengan:
//!
//! ```text
//! python3 crates/extensions/tools/generate_catalog.py [dir-extensions]
//! ```
//!
//! Total 198 entri non-hidden di `extensions/` (provider 107, channel 28, tool 21, other 42).
//! `other` termasuk berkas lepas non-ekstensi (tsconfig, AGENTS.md,
//! tes lepas) dan direktori tanpa `monclaw.plugin.json`. Aturan
//! klasifikasi lengkap ada di kepala skrip generator dan
//! `docs/GAP-INVENTORY.md`. Katalog ini metadata saja: tercantum di
//! sini TIDAK berarti implementasi Rust-nya ada (lihat GAP-INVENTORY).

use serde::{Deserialize, Serialize};

/// Jenis utama satu ekstensi bundled (saling eksklusif).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JenisEkstensi {
    Provider,
    Channel,
    Tool,
    Other,
}

impl JenisEkstensi {
    pub fn nama(&self) -> &'static str {
        match self {
            JenisEkstensi::Provider => "provider",
            JenisEkstensi::Channel => "channel",
            JenisEkstensi::Tool => "tool",
            JenisEkstensi::Other => "other",
        }
    }
}

/// Satu baris katalog: nama direktori/berkas di `extensions/`, jenis
/// utama, dan jalur entry relatif terhadap `extensions/` (kosong bila
/// tidak ada entry, mis. direktori pendukung tes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct EntriKatalog {
    pub name: &'static str,
    pub kind: JenisEkstensi,
    pub entry: &'static str,
    /// Punya `monclaw.plugin.json` yang terbaca.
    pub manifest: bool,
    pub categories: &'static [&'static str],
    pub channels: &'static [&'static str],
    pub providers: &'static [&'static str],
    pub tools: &'static [&'static str],
}

pub const KATALOG_EKSTENSI: &[EntriKatalog] = &[
    EntriKatalog { name: "ACTIVITY_ICON_SOURCES.md", kind: JenisEkstensi::Other, entry: "ACTIVITY_ICON_SOURCES.md", manifest: false, categories: &[], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "AGENTS.md", kind: JenisEkstensi::Other, entry: "AGENTS.md", manifest: false, categories: &[], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "ICON_SOURCES.md", kind: JenisEkstensi::Other, entry: "ICON_SOURCES.md", manifest: false, categories: &[], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "a2a", kind: JenisEkstensi::Channel, entry: "a2a/index.ts", manifest: true, categories: &["agent-orchestration"], channels: &["a2a"], providers: &[], tools: &[] },
    EntriKatalog { name: "abliteration", kind: JenisEkstensi::Provider, entry: "abliteration/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["abliteration"], tools: &[] },
    EntriKatalog { name: "acpx", kind: JenisEkstensi::Other, entry: "acpx/index.ts", manifest: true, categories: &["agent-runtimes"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "active-memory", kind: JenisEkstensi::Other, entry: "active-memory/index.ts", manifest: true, categories: &["memory"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "admin-http-rpc", kind: JenisEkstensi::Other, entry: "admin-http-rpc/index.ts", manifest: true, categories: &["infrastructure"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "advisor", kind: JenisEkstensi::Other, entry: "advisor/index.ts", manifest: true, categories: &["agent-orchestration"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "agent-guidance", kind: JenisEkstensi::Other, entry: "agent-guidance/index.ts", manifest: true, categories: &["other"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "agentsapi", kind: JenisEkstensi::Other, entry: "agentsapi/index.ts", manifest: true, categories: &["agent-runtimes"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "alibaba", kind: JenisEkstensi::Provider, entry: "alibaba/index.ts", manifest: true, categories: &["media"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "amazon-bedrock", kind: JenisEkstensi::Provider, entry: "amazon-bedrock/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["amazon-bedrock"], tools: &[] },
    EntriKatalog { name: "amazon-bedrock-mantle", kind: JenisEkstensi::Provider, entry: "amazon-bedrock-mantle/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["amazon-bedrock-mantle"], tools: &[] },
    EntriKatalog { name: "anthropic", kind: JenisEkstensi::Provider, entry: "anthropic/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["anthropic"], tools: &[] },
    EntriKatalog { name: "anthropic-vertex", kind: JenisEkstensi::Provider, entry: "anthropic-vertex/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["anthropic-vertex"], tools: &[] },
    EntriKatalog { name: "apple-fm", kind: JenisEkstensi::Provider, entry: "apple-fm/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["apple-fm"], tools: &[] },
    EntriKatalog { name: "arcee", kind: JenisEkstensi::Provider, entry: "arcee/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["arcee"], tools: &[] },
    EntriKatalog { name: "autoreview", kind: JenisEkstensi::Tool, entry: "autoreview/index.ts", manifest: true, categories: &["developer-tools"], channels: &[], providers: &[], tools: &["autoreview"] },
    EntriKatalog { name: "azure-speech", kind: JenisEkstensi::Provider, entry: "azure-speech/index.ts", manifest: true, categories: &["voice"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "baseten", kind: JenisEkstensi::Provider, entry: "baseten/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["baseten"], tools: &[] },
    EntriKatalog { name: "beam", kind: JenisEkstensi::Other, entry: "beam/index.ts", manifest: true, categories: &["developer-tools"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "bifrost", kind: JenisEkstensi::Provider, entry: "bifrost/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["bifrost"], tools: &[] },
    EntriKatalog { name: "bonjour", kind: JenisEkstensi::Other, entry: "bonjour/index.ts", manifest: true, categories: &["infrastructure"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "brave", kind: JenisEkstensi::Provider, entry: "brave/index.ts", manifest: true, categories: &["web"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "browser", kind: JenisEkstensi::Tool, entry: "browser/index.ts", manifest: true, categories: &["web"], channels: &[], providers: &[], tools: &["browser"] },
    EntriKatalog { name: "buzz", kind: JenisEkstensi::Channel, entry: "buzz/index.ts", manifest: true, categories: &["channels"], channels: &["buzz"], providers: &[], tools: &[] },
    EntriKatalog { name: "byteplus", kind: JenisEkstensi::Provider, entry: "byteplus/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["byteplus", "byteplus-plan"], tools: &[] },
    EntriKatalog { name: "canvas", kind: JenisEkstensi::Tool, entry: "canvas/index.ts", manifest: true, categories: &["documents-files"], channels: &[], providers: &[], tools: &["canvas"] },
    EntriKatalog { name: "celeris", kind: JenisEkstensi::Provider, entry: "celeris/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["celeris"], tools: &[] },
    EntriKatalog { name: "cerebras", kind: JenisEkstensi::Provider, entry: "cerebras/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["cerebras"], tools: &[] },
    EntriKatalog { name: "chutes", kind: JenisEkstensi::Provider, entry: "chutes/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["chutes"], tools: &[] },
    EntriKatalog { name: "clawrouter", kind: JenisEkstensi::Provider, entry: "clawrouter/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["clawrouter"], tools: &[] },
    EntriKatalog { name: "clickclack", kind: JenisEkstensi::Channel, entry: "clickclack/index.ts", manifest: true, categories: &["channels"], channels: &["clickclack"], providers: &[], tools: &["discussion"] },
    EntriKatalog { name: "cloudflare", kind: JenisEkstensi::Provider, entry: "cloudflare/index.ts", manifest: true, categories: &["infrastructure"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "cloudflare-ai-gateway", kind: JenisEkstensi::Provider, entry: "cloudflare-ai-gateway/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["cloudflare-ai-gateway"], tools: &[] },
    EntriKatalog { name: "code-mode-quickjs", kind: JenisEkstensi::Other, entry: "code-mode-quickjs/index.ts", manifest: true, categories: &["infrastructure"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "codex", kind: JenisEkstensi::Provider, entry: "codex/index.ts", manifest: true, categories: &["agent-runtimes"], channels: &[], providers: &["codex"], tools: &["codex_threads", "codex_plugins", "codex_endpoint_probe", "codex_sessions_list", "codex_session_read", "codex_session_send", "codex_session_interrupt"] },
    EntriKatalog { name: "cohere", kind: JenisEkstensi::Provider, entry: "cohere/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["cohere"], tools: &[] },
    EntriKatalog { name: "comfy", kind: JenisEkstensi::Provider, entry: "comfy/index.ts", manifest: true, categories: &["media"], channels: &[], providers: &["comfy"], tools: &[] },
    EntriKatalog { name: "copilot", kind: JenisEkstensi::Other, entry: "copilot/index.ts", manifest: true, categories: &["agent-runtimes"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "copilot-proxy", kind: JenisEkstensi::Provider, entry: "copilot-proxy/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["copilot-proxy"], tools: &[] },
    EntriKatalog { name: "crabbox", kind: JenisEkstensi::Provider, entry: "crabbox/index.ts", manifest: true, categories: &["infrastructure"], channels: &[], providers: &[], tools: &["crabbox", "crabbox_fleet", "crabbox_lease", "crabbox_run", "crabbox_history", "crabbox_access", "crabbox_desktop", "crabbox_artifacts", "crabbox_storage", "crabbox_automation", "crabbox_pool", "crabbox_admin", "crabbox_hosts", "crabbox_setup", "crabbox_guide", "crabbox_activity", "crabbox_overview"] },
    EntriKatalog { name: "cua-computer", kind: JenisEkstensi::Other, entry: "cua-computer/index.ts", manifest: true, categories: &["computer-use"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "deep-research", kind: JenisEkstensi::Tool, entry: "deep-research/index.ts", manifest: true, categories: &["agent-orchestration"], channels: &[], providers: &[], tools: &["deep_research"] },
    EntriKatalog { name: "deepgram", kind: JenisEkstensi::Provider, entry: "deepgram/index.ts", manifest: true, categories: &["voice"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "deepinfra", kind: JenisEkstensi::Provider, entry: "deepinfra/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["deepinfra"], tools: &[] },
    EntriKatalog { name: "deepseek", kind: JenisEkstensi::Provider, entry: "deepseek/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["deepseek"], tools: &[] },
    EntriKatalog { name: "device-pair", kind: JenisEkstensi::Other, entry: "device-pair/index.ts", manifest: true, categories: &["security"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "diagnostics-otel", kind: JenisEkstensi::Other, entry: "diagnostics-otel/index.ts", manifest: true, categories: &["infrastructure"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "diagnostics-prometheus", kind: JenisEkstensi::Other, entry: "diagnostics-prometheus/index.ts", manifest: true, categories: &["infrastructure"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "diffs", kind: JenisEkstensi::Tool, entry: "diffs/index.ts", manifest: true, categories: &["developer-tools"], channels: &[], providers: &[], tools: &["diffs"] },
    EntriKatalog { name: "diffs-language-pack", kind: JenisEkstensi::Other, entry: "diffs-language-pack/index.ts", manifest: true, categories: &["developer-tools"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "discord", kind: JenisEkstensi::Channel, entry: "discord/index.ts", manifest: true, categories: &["channels"], channels: &["discord"], providers: &[], tools: &[] },
    EntriKatalog { name: "document-extract", kind: JenisEkstensi::Other, entry: "document-extract/index.ts", manifest: true, categories: &["documents-files"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "duckduckgo", kind: JenisEkstensi::Provider, entry: "duckduckgo/index.ts", manifest: true, categories: &["web"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "elevenlabs", kind: JenisEkstensi::Provider, entry: "elevenlabs/index.ts", manifest: true, categories: &["voice"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "exa", kind: JenisEkstensi::Provider, entry: "exa/index.ts", manifest: true, categories: &["web"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "facetime", kind: JenisEkstensi::Tool, entry: "facetime/index.ts", manifest: true, categories: &["voice"], channels: &[], providers: &[], tools: &["facetime_call"] },
    EntriKatalog { name: "fal", kind: JenisEkstensi::Provider, entry: "fal/index.ts", manifest: true, categories: &["media"], channels: &[], providers: &["fal"], tools: &[] },
    EntriKatalog { name: "fastino", kind: JenisEkstensi::Provider, entry: "fastino/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["fastino"], tools: &[] },
    EntriKatalog { name: "featherless", kind: JenisEkstensi::Provider, entry: "featherless/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["featherless"], tools: &[] },
    EntriKatalog { name: "feishu", kind: JenisEkstensi::Channel, entry: "feishu/index.ts", manifest: true, categories: &["channels"], channels: &["feishu"], providers: &[], tools: &["feishu_app_scopes", "feishu_bitable_create_app", "feishu_bitable_create_field", "feishu_bitable_create_record", "feishu_bitable_get_meta", "feishu_bitable_get_record", "feishu_bitable_list_fields", "feishu_bitable_list_records", "feishu_bitable_update_record", "feishu_chat", "feishu_doc", "feishu_drive", "feishu_perm", "feishu_wiki"] },
    EntriKatalog { name: "file-transfer", kind: JenisEkstensi::Tool, entry: "file-transfer/index.ts", manifest: true, categories: &["documents-files"], channels: &[], providers: &[], tools: &["file_fetch", "dir_list", "dir_fetch", "file_write"] },
    EntriKatalog { name: "firecrawl", kind: JenisEkstensi::Provider, entry: "firecrawl/index.ts", manifest: true, categories: &["web"], channels: &[], providers: &[], tools: &["firecrawl_search", "firecrawl_scrape"] },
    EntriKatalog { name: "fireworks", kind: JenisEkstensi::Provider, entry: "fireworks/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["fireworks"], tools: &[] },
    EntriKatalog { name: "fish-audio-speech", kind: JenisEkstensi::Provider, entry: "fish-audio-speech/index.ts", manifest: true, categories: &["voice"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "geolocation", kind: JenisEkstensi::Other, entry: "geolocation/index.ts", manifest: true, categories: &["infrastructure"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "github", kind: JenisEkstensi::Tool, entry: "github/index.ts", manifest: true, categories: &["developer-tools"], channels: &[], providers: &[], tools: &["github_read", "github_search"] },
    EntriKatalog { name: "github-copilot", kind: JenisEkstensi::Provider, entry: "github-copilot/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["github-copilot"], tools: &[] },
    EntriKatalog { name: "gmi", kind: JenisEkstensi::Provider, entry: "gmi/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["gmi", "gmi-cloud", "gmicloud"], tools: &[] },
    EntriKatalog { name: "google", kind: JenisEkstensi::Provider, entry: "google/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["google", "google-gemini-cli", "google-vertex"], tools: &[] },
    EntriKatalog { name: "google-meet", kind: JenisEkstensi::Provider, entry: "google-meet/index.ts", manifest: true, categories: &["voice"], channels: &[], providers: &[], tools: &["google_meet"] },
    EntriKatalog { name: "googlechat", kind: JenisEkstensi::Channel, entry: "googlechat/index.ts", manifest: true, categories: &["channels"], channels: &["googlechat"], providers: &[], tools: &[] },
    EntriKatalog { name: "gradium", kind: JenisEkstensi::Provider, entry: "gradium/index.ts", manifest: true, categories: &["voice"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "groq", kind: JenisEkstensi::Provider, entry: "groq/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["groq"], tools: &[] },
    EntriKatalog { name: "huggingface", kind: JenisEkstensi::Provider, entry: "huggingface/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["huggingface"], tools: &[] },
    EntriKatalog { name: "image-generation-core", kind: JenisEkstensi::Other, entry: "", manifest: false, categories: &[], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "imap", kind: JenisEkstensi::Other, entry: "imap/index.ts", manifest: true, categories: &["inbox-collaboration"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "imessage", kind: JenisEkstensi::Channel, entry: "imessage/index.ts", manifest: true, categories: &["channels"], channels: &["imessage"], providers: &[], tools: &[] },
    EntriKatalog { name: "inworld", kind: JenisEkstensi::Provider, entry: "inworld/index.ts", manifest: true, categories: &["voice"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "irc", kind: JenisEkstensi::Channel, entry: "irc/index.ts", manifest: true, categories: &["channels"], channels: &["irc"], providers: &[], tools: &[] },
    EntriKatalog { name: "kie", kind: JenisEkstensi::Provider, entry: "kie/index.ts", manifest: true, categories: &["media"], channels: &[], providers: &["kie"], tools: &[] },
    EntriKatalog { name: "kilocode", kind: JenisEkstensi::Provider, entry: "kilocode/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["kilocode"], tools: &[] },
    EntriKatalog { name: "kimi-coding", kind: JenisEkstensi::Provider, entry: "kimi-coding/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["kimi", "kimi-code", "kimi-coding"], tools: &[] },
    EntriKatalog { name: "knowledge", kind: JenisEkstensi::Tool, entry: "knowledge/index.ts", manifest: true, categories: &["memory"], channels: &[], providers: &[], tools: &["knowledge_grep", "knowledge_record", "knowledge_remember", "knowledge_correct", "knowledge_lookup", "knowledge_source_check", "knowledge_status", "knowledge_mutation", "knowledge_ontology", "knowledge_annotate", "knowledge_attach", "knowledge_attach_file", "knowledge_attachment", "knowledge_connections", "knowledge_create_claim", "knowledge_create_relationship", "knowledge_edit_body", "knowledge_evidence_read", "knowledge_extract_section", "knowledge_finish_conversation", "knowledge_history", "knowledge_memory_import_progress", "knowledge_merge", "knowledge_plan_conversations", "knowledge_publish_batch", "knowledge_recall", "knowledge_reconcile_evidence", "knowledge_records", "knowledge_relink", "knowledge_resume", "knowledge_save_page", "knowledge_scribe_checkpoint", "knowledge_supersede", "knowledge_timeline", "knowledge_verify", "knowledge_withdraw"] },
    EntriKatalog { name: "levanto", kind: JenisEkstensi::Provider, entry: "levanto/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["levanto"], tools: &[] },
    EntriKatalog { name: "line", kind: JenisEkstensi::Channel, entry: "line/index.ts", manifest: true, categories: &["channels"], channels: &["line"], providers: &[], tools: &[] },
    EntriKatalog { name: "linux-node", kind: JenisEkstensi::Other, entry: "linux-node/index.ts", manifest: true, categories: &["infrastructure"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "liquid-ai", kind: JenisEkstensi::Provider, entry: "liquid-ai/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["liquid-ai"], tools: &[] },
    EntriKatalog { name: "litellm", kind: JenisEkstensi::Provider, entry: "litellm/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["litellm"], tools: &[] },
    EntriKatalog { name: "llama-cpp", kind: JenisEkstensi::Provider, entry: "llama-cpp/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["llama-cpp", "llama-app"], tools: &["local_image"] },
    EntriKatalog { name: "llm-task", kind: JenisEkstensi::Tool, entry: "llm-task/index.ts", manifest: true, categories: &["agent-orchestration"], channels: &[], providers: &[], tools: &["llm-task"] },
    EntriKatalog { name: "llmman", kind: JenisEkstensi::Provider, entry: "llmman/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["llmman"], tools: &[] },
    EntriKatalog { name: "lmstudio", kind: JenisEkstensi::Provider, entry: "lmstudio/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["lmstudio"], tools: &[] },
    EntriKatalog { name: "lobster", kind: JenisEkstensi::Tool, entry: "lobster/index.ts", manifest: true, categories: &["agent-orchestration"], channels: &[], providers: &[], tools: &["lobster"] },
    EntriKatalog { name: "logbook", kind: JenisEkstensi::Other, entry: "logbook/index.ts", manifest: true, categories: &["productivity"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "longcat", kind: JenisEkstensi::Provider, entry: "longcat/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["longcat"], tools: &[] },
    EntriKatalog { name: "matrix", kind: JenisEkstensi::Channel, entry: "matrix/index.ts", manifest: true, categories: &["channels"], channels: &["matrix"], providers: &[], tools: &[] },
    EntriKatalog { name: "mattermost", kind: JenisEkstensi::Channel, entry: "mattermost/index.ts", manifest: true, categories: &["channels"], channels: &["mattermost"], providers: &[], tools: &[] },
    EntriKatalog { name: "mcp-events", kind: JenisEkstensi::Tool, entry: "mcp-events/index.ts", manifest: true, categories: &["scheduling"], channels: &[], providers: &[], tools: &["mcp_events"] },
    EntriKatalog { name: "mcp-relay", kind: JenisEkstensi::Other, entry: "mcp-relay/index.ts", manifest: true, categories: &["infrastructure"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "memory-core", kind: JenisEkstensi::Tool, entry: "memory-core/index.ts", manifest: true, categories: &["memory"], channels: &[], providers: &[], tools: &["intent", "memory_get", "memory_search"] },
    EntriKatalog { name: "memory-lancedb", kind: JenisEkstensi::Tool, entry: "memory-lancedb/index.ts", manifest: true, categories: &["memory"], channels: &[], providers: &[], tools: &["memory_forget", "memory_recall", "memory_store"] },
    EntriKatalog { name: "memory-wiki", kind: JenisEkstensi::Tool, entry: "memory-wiki/index.ts", manifest: true, categories: &["memory"], channels: &[], providers: &[], tools: &["wiki_apply", "wiki_get", "wiki_lint", "wiki_search", "wiki_status"] },
    EntriKatalog { name: "meta", kind: JenisEkstensi::Provider, entry: "meta/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["meta"], tools: &[] },
    EntriKatalog { name: "microsoft", kind: JenisEkstensi::Provider, entry: "microsoft/index.ts", manifest: true, categories: &["voice"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "microsoft-foundry", kind: JenisEkstensi::Provider, entry: "microsoft-foundry/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["microsoft-foundry"], tools: &[] },
    EntriKatalog { name: "migrate-claude", kind: JenisEkstensi::Provider, entry: "migrate-claude/index.ts", manifest: true, categories: &["integrations"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "migrate-hermes", kind: JenisEkstensi::Provider, entry: "migrate-hermes/index.ts", manifest: true, categories: &["integrations"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "minimax", kind: JenisEkstensi::Provider, entry: "minimax/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["minimax", "minimax-portal"], tools: &[] },
    EntriKatalog { name: "mistral", kind: JenisEkstensi::Provider, entry: "mistral/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["mistral"], tools: &[] },
    EntriKatalog { name: "moonshot", kind: JenisEkstensi::Provider, entry: "moonshot/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["moonshot"], tools: &[] },
    EntriKatalog { name: "msteams", kind: JenisEkstensi::Channel, entry: "msteams/index.ts", manifest: true, categories: &["channels"], channels: &["msteams"], providers: &[], tools: &[] },
    EntriKatalog { name: "muse", kind: JenisEkstensi::Other, entry: "muse/index.ts", manifest: true, categories: &["agent-runtimes"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "music-generation-providers.live.test.ts", kind: JenisEkstensi::Other, entry: "music-generation-providers.live.test.ts", manifest: false, categories: &[], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "mxc", kind: JenisEkstensi::Other, entry: "mxc/index.ts", manifest: true, categories: &["security"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "nace", kind: JenisEkstensi::Provider, entry: "nace/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["nace"], tools: &[] },
    EntriKatalog { name: "nextcloud-talk", kind: JenisEkstensi::Channel, entry: "nextcloud-talk/index.ts", manifest: true, categories: &["channels"], channels: &["nextcloud-talk"], providers: &[], tools: &[] },
    EntriKatalog { name: "nostr", kind: JenisEkstensi::Channel, entry: "nostr/index.ts", manifest: true, categories: &["channels"], channels: &["nostr"], providers: &[], tools: &[] },
    EntriKatalog { name: "novita", kind: JenisEkstensi::Provider, entry: "novita/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["novita", "novita-ai", "novitaai"], tools: &[] },
    EntriKatalog { name: "nvidia", kind: JenisEkstensi::Provider, entry: "nvidia/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["nvidia"], tools: &[] },
    EntriKatalog { name: "oc-path", kind: JenisEkstensi::Other, entry: "oc-path/index.ts", manifest: true, categories: &["documents-files"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "ollama", kind: JenisEkstensi::Provider, entry: "ollama/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["ollama", "ollama-cloud"], tools: &["node_inference"] },
    EntriKatalog { name: "omlx", kind: JenisEkstensi::Provider, entry: "omlx/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["omlx"], tools: &[] },
    EntriKatalog { name: "onepassword", kind: JenisEkstensi::Tool, entry: "onepassword/index.ts", manifest: true, categories: &["security"], channels: &[], providers: &[], tools: &["onepassword"] },
    EntriKatalog { name: "onnx", kind: JenisEkstensi::Provider, entry: "onnx/index.ts", manifest: true, categories: &["developer-tools"], channels: &[], providers: &["onnx"], tools: &[] },
    EntriKatalog { name: "openai", kind: JenisEkstensi::Provider, entry: "openai/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["openai"], tools: &[] },
    EntriKatalog { name: "opencode", kind: JenisEkstensi::Provider, entry: "opencode/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["opencode"], tools: &[] },
    EntriKatalog { name: "opencode-go", kind: JenisEkstensi::Provider, entry: "opencode-go/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["opencode-go"], tools: &[] },
    EntriKatalog { name: "openrouter", kind: JenisEkstensi::Provider, entry: "openrouter/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["openrouter"], tools: &[] },
    EntriKatalog { name: "openshell", kind: JenisEkstensi::Other, entry: "openshell/index.ts", manifest: true, categories: &["security"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "parallel", kind: JenisEkstensi::Provider, entry: "parallel/index.ts", manifest: true, categories: &["web"], channels: &[], providers: &["parallel"], tools: &[] },
    EntriKatalog { name: "particle", kind: JenisEkstensi::Provider, entry: "particle/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["particle"], tools: &[] },
    EntriKatalog { name: "perplexity", kind: JenisEkstensi::Provider, entry: "perplexity/index.ts", manifest: true, categories: &["web"], channels: &[], providers: &["perplexity-decisions"], tools: &[] },
    EntriKatalog { name: "pixverse", kind: JenisEkstensi::Provider, entry: "pixverse/index.ts", manifest: true, categories: &["media"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "plugin-entry.cli-laziness.test.ts", kind: JenisEkstensi::Other, entry: "plugin-entry.cli-laziness.test.ts", manifest: false, categories: &[], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "policy", kind: JenisEkstensi::Other, entry: "policy/index.ts", manifest: true, categories: &["security"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "qa-channel", kind: JenisEkstensi::Channel, entry: "qa-channel/index.ts", manifest: true, categories: &["developer-tools"], channels: &["qa-channel"], providers: &[], tools: &[] },
    EntriKatalog { name: "qa-lab", kind: JenisEkstensi::Provider, entry: "qa-lab/index.ts", manifest: true, categories: &["developer-tools"], channels: &[], providers: &[], tools: &["qa_restart_wait", "qa_restart_unsafe_probe"] },
    EntriKatalog { name: "qianfan", kind: JenisEkstensi::Provider, entry: "qianfan/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["qianfan"], tools: &[] },
    EntriKatalog { name: "qwen", kind: JenisEkstensi::Provider, entry: "qwen/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["qwen", "qwencloud", "modelstudio", "dashscope", "qwen-token-plan", "bailian-token-plan"], tools: &[] },
    EntriKatalog { name: "radius", kind: JenisEkstensi::Provider, entry: "radius/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["radius"], tools: &[] },
    EntriKatalog { name: "raft", kind: JenisEkstensi::Channel, entry: "raft/index.ts", manifest: true, categories: &["channels"], channels: &["raft"], providers: &[], tools: &[] },
    EntriKatalog { name: "reef", kind: JenisEkstensi::Channel, entry: "reef/index.ts", manifest: true, categories: &["agent-orchestration"], channels: &["reef"], providers: &[], tools: &[] },
    EntriKatalog { name: "requesty", kind: JenisEkstensi::Provider, entry: "requesty/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["requesty"], tools: &[] },
    EntriKatalog { name: "rerank", kind: JenisEkstensi::Provider, entry: "rerank/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["rerank"], tools: &[] },
    EntriKatalog { name: "runway", kind: JenisEkstensi::Provider, entry: "runway/index.ts", manifest: true, categories: &["media"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "searxng", kind: JenisEkstensi::Provider, entry: "searxng/index.ts", manifest: true, categories: &["web"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "senseaudio", kind: JenisEkstensi::Provider, entry: "senseaudio/index.ts", manifest: true, categories: &["voice"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "session-share", kind: JenisEkstensi::Other, entry: "session-share/index.ts", manifest: true, categories: &["inbox-collaboration"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "sglang", kind: JenisEkstensi::Provider, entry: "sglang/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["sglang"], tools: &[] },
    EntriKatalog { name: "signal", kind: JenisEkstensi::Channel, entry: "signal/index.ts", manifest: true, categories: &["channels"], channels: &["signal"], providers: &[], tools: &[] },
    EntriKatalog { name: "skill-workshop", kind: JenisEkstensi::Tool, entry: "skill-workshop/index.ts", manifest: true, categories: &["agent-orchestration"], channels: &[], providers: &[], tools: &["skill_workshop"] },
    EntriKatalog { name: "slack", kind: JenisEkstensi::Channel, entry: "slack/index.ts", manifest: true, categories: &["channels"], channels: &["slack"], providers: &[], tools: &[] },
    EntriKatalog { name: "slack-huddles", kind: JenisEkstensi::Provider, entry: "slack-huddles/index.ts", manifest: true, categories: &["voice"], channels: &[], providers: &[], tools: &["slack_huddles"] },
    EntriKatalog { name: "sms", kind: JenisEkstensi::Channel, entry: "sms/index.ts", manifest: true, categories: &["channels"], channels: &["sms"], providers: &[], tools: &[] },
    EntriKatalog { name: "stencil", kind: JenisEkstensi::Provider, entry: "stencil/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["stencil"], tools: &[] },
    EntriKatalog { name: "stepfun", kind: JenisEkstensi::Provider, entry: "stepfun/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["stepfun", "stepfun-plan"], tools: &[] },
    EntriKatalog { name: "subq", kind: JenisEkstensi::Provider, entry: "subq/index.ts", manifest: true, categories: &["developer-tools"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "synology-chat", kind: JenisEkstensi::Channel, entry: "synology-chat/index.ts", manifest: true, categories: &["channels"], channels: &["synology-chat"], providers: &[], tools: &[] },
    EntriKatalog { name: "synthetic", kind: JenisEkstensi::Provider, entry: "synthetic/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["synthetic"], tools: &[] },
    EntriKatalog { name: "talk-voice", kind: JenisEkstensi::Tool, entry: "talk-voice/index.ts", manifest: true, categories: &["voice"], channels: &[], providers: &[], tools: &["talk_voice"] },
    EntriKatalog { name: "tavily", kind: JenisEkstensi::Provider, entry: "tavily/index.ts", manifest: true, categories: &["web"], channels: &[], providers: &[], tools: &["tavily_search", "tavily_extract"] },
    EntriKatalog { name: "team-reports", kind: JenisEkstensi::Other, entry: "team-reports/index.ts", manifest: true, categories: &["data-analytics"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "teams-meetings", kind: JenisEkstensi::Provider, entry: "teams-meetings/index.ts", manifest: true, categories: &["voice"], channels: &[], providers: &[], tools: &["teams_meetings"] },
    EntriKatalog { name: "telegram", kind: JenisEkstensi::Channel, entry: "telegram/index.ts", manifest: true, categories: &["channels"], channels: &["telegram"], providers: &[], tools: &[] },
    EntriKatalog { name: "tencent", kind: JenisEkstensi::Provider, entry: "tencent/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["tencent-tokenhub", "tencent-tokenplan"], tools: &[] },
    EntriKatalog { name: "test-support", kind: JenisEkstensi::Other, entry: "", manifest: false, categories: &[], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "tlon", kind: JenisEkstensi::Channel, entry: "tlon/index.ts", manifest: true, categories: &["channels"], channels: &["tlon"], providers: &[], tools: &[] },
    EntriKatalog { name: "together", kind: JenisEkstensi::Provider, entry: "together/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["together"], tools: &[] },
    EntriKatalog { name: "tokenjuice", kind: JenisEkstensi::Other, entry: "tokenjuice/index.ts", manifest: true, categories: &["context"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "tsconfig.json", kind: JenisEkstensi::Other, entry: "tsconfig.json", manifest: false, categories: &[], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "tsconfig.package-boundary.base.json", kind: JenisEkstensi::Other, entry: "tsconfig.package-boundary.base.json", manifest: false, categories: &[], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "tsconfig.package-boundary.paths.json", kind: JenisEkstensi::Other, entry: "tsconfig.package-boundary.paths.json", manifest: false, categories: &[], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "tts-local-cli", kind: JenisEkstensi::Provider, entry: "tts-local-cli/index.ts", manifest: true, categories: &["voice"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "twitch", kind: JenisEkstensi::Channel, entry: "twitch/index.ts", manifest: true, categories: &["channels"], channels: &["twitch"], providers: &[], tools: &[] },
    EntriKatalog { name: "typesafe", kind: JenisEkstensi::Provider, entry: "typesafe/index.ts", manifest: true, categories: &["developer-tools"], channels: &[], providers: &["typesafe"], tools: &[] },
    EntriKatalog { name: "vault", kind: JenisEkstensi::Other, entry: "vault/index.ts", manifest: true, categories: &["security"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "venice", kind: JenisEkstensi::Provider, entry: "venice/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["venice"], tools: &[] },
    EntriKatalog { name: "vercel-ai-gateway", kind: JenisEkstensi::Provider, entry: "vercel-ai-gateway/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["vercel-ai-gateway"], tools: &[] },
    EntriKatalog { name: "video-generation-providers.live.test.ts", kind: JenisEkstensi::Other, entry: "video-generation-providers.live.test.ts", manifest: false, categories: &[], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "visitor-access", kind: JenisEkstensi::Tool, entry: "visitor-access/index.ts", manifest: true, categories: &["security"], channels: &[], providers: &[], tools: &["visitor_invite", "visitor_revoke", "visitor_list"] },
    EntriKatalog { name: "vllm", kind: JenisEkstensi::Provider, entry: "vllm/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["vllm"], tools: &[] },
    EntriKatalog { name: "voice-call", kind: JenisEkstensi::Tool, entry: "voice-call/index.ts", manifest: true, categories: &["voice"], channels: &[], providers: &[], tools: &["voice_call"] },
    EntriKatalog { name: "volcengine", kind: JenisEkstensi::Provider, entry: "volcengine/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["volcengine", "volcengine-plan"], tools: &[] },
    EntriKatalog { name: "voyage", kind: JenisEkstensi::Provider, entry: "voyage/index.ts", manifest: true, categories: &["memory"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "vydra", kind: JenisEkstensi::Provider, entry: "vydra/index.ts", manifest: true, categories: &["media"], channels: &[], providers: &["vydra"], tools: &[] },
    EntriKatalog { name: "web-readability", kind: JenisEkstensi::Other, entry: "web-readability/index.ts", manifest: true, categories: &["web"], channels: &[], providers: &[], tools: &[] },
    EntriKatalog { name: "whatsapp", kind: JenisEkstensi::Channel, entry: "whatsapp/index.ts", manifest: true, categories: &["channels"], channels: &["whatsapp"], providers: &[], tools: &["whatsapp_call", "whatsapp_login"] },
    EntriKatalog { name: "workboard", kind: JenisEkstensi::Tool, entry: "workboard/index.ts", manifest: true, categories: &["productivity"], channels: &[], providers: &[], tools: &["workboard_list", "workboard_create", "workboard_link", "workboard_read", "workboard_claim", "workboard_heartbeat", "workboard_complete", "workboard_attachment_add", "workboard_attachment_read", "workboard_attachment_delete", "workboard_block", "workboard_boards", "workboard_board_create", "workboard_board_archive", "workboard_board_delete", "workboard_sessions_board_read", "workboard_sessions_board_update", "workboard_sessions_board_move", "workboard_stats", "workboard_runs", "workboard_specify", "workboard_decompose", "workboard_notify_subscribe", "workboard_notify_list", "workboard_notify_events", "workboard_notify_advance", "workboard_notify_unsubscribe", "workboard_promote", "workboard_reassign", "workboard_reclaim", "workboard_dispatch", "workboard_release", "workboard_comment", "workboard_proof", "workboard_verify", "workboard_worker_log", "workboard_protocol_violation", "workboard_unblock", "workboard_move"] },
    EntriKatalog { name: "x", kind: JenisEkstensi::Channel, entry: "x/index.ts", manifest: true, categories: &["channels"], channels: &["x"], providers: &[], tools: &[] },
    EntriKatalog { name: "xai", kind: JenisEkstensi::Provider, entry: "xai/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["xai"], tools: &["code_execution", "x_search"] },
    EntriKatalog { name: "xiaomi", kind: JenisEkstensi::Provider, entry: "xiaomi/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["xiaomi", "xiaomi-token-plan"], tools: &[] },
    EntriKatalog { name: "zai", kind: JenisEkstensi::Provider, entry: "zai/index.ts", manifest: true, categories: &["models"], channels: &[], providers: &["zai"], tools: &[] },
    EntriKatalog { name: "zalo", kind: JenisEkstensi::Channel, entry: "zalo/index.ts", manifest: true, categories: &["channels"], channels: &["zalo"], providers: &[], tools: &[] },
    EntriKatalog { name: "zalouser", kind: JenisEkstensi::Channel, entry: "zalouser/index.ts", manifest: true, categories: &["channels"], channels: &["zalouser"], providers: &[], tools: &["zalouser"] },
    EntriKatalog { name: "zoom-meetings", kind: JenisEkstensi::Provider, entry: "zoom-meetings/index.ts", manifest: true, categories: &["voice"], channels: &[], providers: &[], tools: &["zoom_meetings"] },
];

/// Cari entri katalog menurut nama direktori (persis, peka huruf).
pub fn cari_katalog(nama: &str) -> Option<&'static EntriKatalog> {
    KATALOG_EKSTENSI.iter().find(|e| e.name == nama)
}

/// Semua entri berjenis tertentu, urutan katalog (alfabetis).
pub fn katalog_per_jenis(jenis: JenisEkstensi) -> Vec<&'static EntriKatalog> {
    KATALOG_EKSTENSI.iter().filter(|e| e.kind == jenis).collect()
}

/// (provider, channel, tool, other).
pub fn hitung_katalog() -> (usize, usize, usize, usize) {
    let mut h = (0, 0, 0, 0);
    for e in KATALOG_EKSTENSI {
        match e.kind {
            JenisEkstensi::Provider => h.0 += 1,
            JenisEkstensi::Channel => h.1 += 1,
            JenisEkstensi::Tool => h.2 += 1,
            JenisEkstensi::Other => h.3 += 1,
        }
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn katalog_lengkap_198_dan_terhitung() {
        assert_eq!(KATALOG_EKSTENSI.len(), 198);
        assert_eq!(hitung_katalog(), (107, 28, 21, 42));
        let nama: HashSet<&str> = KATALOG_EKSTENSI.iter().map(|e| e.name).collect();
        assert_eq!(nama.len(), KATALOG_EKSTENSI.len(), "nama katalog ganda");
        // Terurut alfabetis supaya diff hasil generate stabil.
        let mut terurut: Vec<&str> = KATALOG_EKSTENSI.iter().map(|e| e.name).collect();
        terurut.sort_unstable();
        assert!(KATALOG_EKSTENSI.iter().map(|e| e.name).eq(terurut));
    }

    #[test]
    fn katalog_jenis_dan_entry_masuk_akal() {
        for nama in ["line", "mattermost", "googlechat", "feishu", "imessage"] {
            let e = cari_katalog(nama).unwrap();
            assert_eq!(e.kind, JenisEkstensi::Channel, "{nama}");
            assert_eq!(e.entry, format!("{nama}/index.ts"));
            assert!(e.channels.contains(&nama));
        }
        assert_eq!(cari_katalog("anthropic").unwrap().kind, JenisEkstensi::Provider);
        assert_eq!(cari_katalog("browser").unwrap().kind, JenisEkstensi::Tool);
        // Berkas lepas dan direktori tanpa manifest: other, jujur.
        let tsconfig = cari_katalog("tsconfig.json").unwrap();
        assert_eq!(tsconfig.kind, JenisEkstensi::Other);
        assert!(!tsconfig.manifest);
        assert!(!cari_katalog("test-support").unwrap().manifest);
        assert!(cari_katalog("tidak-ada").is_none());
        // Setiap channel katalog mendeklarasikan minimal satu channel id,
        // dan entry-nya menunjuk ke dalam direktorinya sendiri.
        for e in katalog_per_jenis(JenisEkstensi::Channel) {
            assert!(!e.channels.is_empty(), "{}", e.name);
            assert!(e.entry.starts_with(&format!("{}/", e.name)), "{}", e.name);
        }
    }
}

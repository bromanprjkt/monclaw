//! Bundel ekstensi: peta cakupan native atas katalog 198, manifest
//! bundel yang bisa dihasilkan dari katalog, dan validasi manifest.
//!
//! Katalog ([`crate::katalog`]) adalah metadata inventaris TS; modul ini
//! menjawab pertanyaan berikutnya: entri mana yang sudah punya
//! implementasi Rust native (di crate mana), mana yang hanya preset
//! kompatibel-OpenAI, mana yang jembatan/sebagian, dan mana yang masih
//! katalog saja. Peta ini sengaja eksplisit per nama supaya tidak ada
//! klaim cakupan yang mengambang: nama di luar tabel = katalog saja
//! (atau bukan ekstensi), dan tes memastikan setiap nama tabel ada di
//! katalog, tanpa duplikat, dan total ringkasan = 198.
//!
//! [`manifest_bundel`] menghasilkan `monclaw.plugin.json` dari satu
//! entri katalog (id/nama/kategori/channel/provider/tool/env var +
//! blok `monclawRust` berisi status native), dan
//! [`tulis_manifest_bundel`] menuliskannya untuk semua entri
//! bermanifest ke `<dir>/<nama>/monclaw.plugin.json` — bentuk bundel
//! yang kemudian bisa ditemukan [`crate::pasang::temukan_ekstensi`]
//! dan dipasang [`crate::pasang::pasang_ekstensi`]. Manifest bundel
//! adalah metadata: ia tidak mengarang entry/command yang tidak ada.

use crate::katalog::{cari_katalog, EntriKatalog, JenisEkstensi, KATALOG_EKSTENSI};
use monclaw_core::Hasil;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// Seberapa jauh satu entri katalog sudah terimplementasi native.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StatusNative {
    /// Implementasi Rust native ada (crate disebut di catatan).
    Native,
    /// Sebagian permukaan native; sisanya belum (catatan menyebut batas).
    NativeSebagian,
    /// Provider model lewat preset kompatibel-OpenAI
    /// (`monclaw-providers::PRESET_KOMPATIBEL`), bukan klien khusus.
    PresetKompatibel,
    /// Jembatan ke proses/layanan luar (mis. bridge iMessage di Mac).
    Jembatan,
    /// Sengaja tidak diimplementasikan (alasan di catatan).
    SengajaTidak,
    /// Baru katalog + loader plugin TS generik.
    KatalogSaja,
    /// Berkas lepas / direktori pendukung, bukan ekstensi.
    BukanEkstensi,
}

impl StatusNative {
    pub fn nama(&self) -> &'static str {
        match self {
            StatusNative::Native => "native",
            StatusNative::NativeSebagian => "native-sebagian",
            StatusNative::PresetKompatibel => "preset-kompatibel",
            StatusNative::Jembatan => "jembatan",
            StatusNative::SengajaTidak => "sengaja-tidak",
            StatusNative::KatalogSaja => "katalog-saja",
            StatusNative::BukanEkstensi => "bukan-ekstensi",
        }
    }
}

/// Cakupan native satu entri katalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CakupanNative {
    pub nama: &'static str,
    pub status: StatusNative,
    /// Crate/modul Rust pemilik implementasi ("" bila tidak ada).
    pub pemilik: &'static str,
    pub catatan: &'static str,
}

use StatusNative::*;

/// Tabel cakupan eksplisit. Entri katalog di luar tabel ini berstatus
/// `KatalogSaja` (bermanifest) atau `BukanEkstensi` (tanpa manifest).
/// Provider preset mengikuti `PRESET_KOMPATIBEL` di crate providers;
/// channel mengikuti `kanal_dari_env` di crate channels; tool mengikuti
/// `RegistriTool::bawaan` di crate tools; pencarian web + GitHub ada di
/// crate ini (`pencarian_web`, `github`).
pub const CAKUPAN_NATIVE: &[CakupanNative] = &[
    // ---- Channel (28): semua native teks kecuali disebut lain ----
    CakupanNative { nama: "a2a", status: Native, pemilik: "monclaw-channels::a2a", catatan: "agent card + JSON-RPC SendMessage/GetTask" },
    CakupanNative { nama: "buzz", status: Native, pemilik: "monclaw-channels::buzz", catatan: "kind 9 di relay Nostr" },
    CakupanNative { nama: "clickclack", status: Native, pemilik: "monclaw-channels::clickclack", catatan: "REST bearer + polling; tool discussion belum" },
    CakupanNative { nama: "discord", status: Native, pemilik: "monclaw-channels::discord", catatan: "kirim/terima teks" },
    CakupanNative { nama: "feishu", status: NativeSebagian, pemilik: "monclaw-channels::feishu", catatan: "channel teks native; 14 tool Bitable/Doc/Drive/Wiki belum" },
    CakupanNative { nama: "googlechat", status: Native, pemilik: "monclaw-channels::google_chat", catatan: "webhook space atau Chat API; refresh OAuth tidak diurus" },
    CakupanNative { nama: "imessage", status: Jembatan, pemilik: "monclaw-channels::imessage", catatan: "tidak ada API publik; butuh bridge di Mac yang sudah login" },
    CakupanNative { nama: "irc", status: Native, pemilik: "monclaw-channels::irc", catatan: "kirim/terima teks" },
    CakupanNative { nama: "line", status: Native, pemilik: "monclaw-channels::line", catatan: "push/reply + verifikasi X-Line-Signature" },
    CakupanNative { nama: "matrix", status: Native, pemilik: "monclaw-channels::matrix", catatan: "kirim/terima teks" },
    CakupanNative { nama: "mattermost", status: Native, pemilik: "monclaw-channels::mattermost", catatan: "REST v4 + outgoing webhook" },
    CakupanNative { nama: "msteams", status: NativeSebagian, pemilik: "monclaw-channels::ekstra", catatan: "incoming/outgoing webhook, bukan Bot Framework penuh" },
    CakupanNative { nama: "nextcloud-talk", status: Native, pemilik: "monclaw-channels::ekstra", catatan: "OCS chat + bot webhook bertanda tangan" },
    CakupanNative { nama: "nostr", status: Native, pemilik: "monclaw-channels::nostr", catatan: "BIP-340 + NIP-04, relay WS + AUTH NIP-42" },
    CakupanNative { nama: "qa-channel", status: Native, pemilik: "monclaw-channels::qa_channel", catatan: "bus QA loopback saja" },
    CakupanNative { nama: "raft", status: NativeSebagian, pemilik: "monclaw-channels::raft", catatan: "wake bridge terverifikasi token; kirim galat jujur sesuai desain TS" },
    CakupanNative { nama: "reef", status: NativeSebagian, pemilik: "monclaw-channels::reef", catatan: "E2E Ed25519/X25519 + guard wajib; inbox WS relay belum, polling saja" },
    CakupanNative { nama: "signal", status: Native, pemilik: "monclaw-channels::signal", catatan: "kirim/terima teks" },
    CakupanNative { nama: "slack", status: Native, pemilik: "monclaw-channels::slack", catatan: "kirim/terima teks" },
    CakupanNative { nama: "sms", status: Native, pemilik: "monclaw-channels::ekstra", catatan: "Twilio Messages + verifikasi X-Twilio-Signature" },
    CakupanNative { nama: "synology-chat", status: Native, pemilik: "monclaw-channels::ekstra", catatan: "incoming/outgoing webhook bot" },
    CakupanNative { nama: "telegram", status: Native, pemilik: "monclaw-channels::telegram", catatan: "kirim/terima teks" },
    CakupanNative { nama: "tlon", status: Native, pemilik: "monclaw-channels::tlon", catatan: "login Eyrie + poke DM/grup" },
    CakupanNative { nama: "twitch", status: Native, pemilik: "monclaw-channels::ekstra", catatan: "Helix chat + EventSub terverifikasi HMAC" },
    CakupanNative { nama: "whatsapp", status: NativeSebagian, pemilik: "monclaw-channels::whatsapp", catatan: "channel teks native; tool whatsapp_call/login belum" },
    CakupanNative { nama: "x", status: Native, pemilik: "monclaw-channels::x", catatan: "API v2 post/DM/CRC" },
    CakupanNative { nama: "zalo", status: NativeSebagian, pemilik: "monclaw-channels::ekstra", catatan: "OA message/cs; refresh token OA tidak diurus" },
    CakupanNative { nama: "zalouser", status: SengajaTidak, pemilik: "", catatan: "sesi Zalo pribadi tidak resmi; risiko ToS/keamanan, pakai zalo OA" },
    // ---- Provider model native khusus ----
    CakupanNative { nama: "anthropic", status: Native, pemilik: "monclaw-providers::ProviderAnthropic", catatan: "Messages API + streaming; Claude CLI/session catalog belum" },
    CakupanNative { nama: "google", status: NativeSebagian, pemilik: "monclaw-providers::ProviderGoogle", catatan: "Gemini native; google-gemini-cli/google-vertex belum" },
    CakupanNative { nama: "amazon-bedrock", status: Native, pemilik: "monclaw-providers::cloud", catatan: "Converse + SigV4 + event-stream" },
    // ---- Provider preset kompatibel-OpenAI (42 preset; tencent via id provider) ----
    CakupanNative { nama: "openai", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "chat/completions + Responses API via config" },
    CakupanNative { nama: "openrouter", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset + header atribusi opsional" },
    CakupanNative { nama: "mistral", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "groq", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset; transkripsi Whisper ada di tools media_lanjut" },
    CakupanNative { nama: "deepseek", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "cohere", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset compatibility endpoint" },
    CakupanNative { nama: "xai", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset; tool code_execution/x_search belum" },
    CakupanNative { nama: "together", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "perplexity", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset model; webSearch/decision provider belum" },
    CakupanNative { nama: "fireworks", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "cerebras", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "nvidia", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "huggingface", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset router kompatibel-OpenAI" },
    CakupanNative { nama: "moonshot", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "deepinfra", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "novita", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset; alias novita-ai/novitaai belum dipetakan" },
    CakupanNative { nama: "venice", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "zai", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "qwen", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset DashScope; alias lain belum dipetakan" },
    CakupanNative { nama: "abliteration", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "arcee", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "baseten", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "byteplus", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset; byteplus-plan belum" },
    CakupanNative { nama: "chutes", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "featherless", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "gmi", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset; alias gmi-cloud/gmicloud belum dipetakan" },
    CakupanNative { nama: "kilocode", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "longcat", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "opencode", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "opencode-go", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "particle", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "qianfan", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "requesty", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "stepfun", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset; stepfun-plan belum" },
    CakupanNative { nama: "stencil", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset kompatibel-OpenAI" },
    CakupanNative { nama: "tencent", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset sebagai id provider tencent-tokenhub; tokenplan belum" },
    CakupanNative { nama: "volcengine", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset; volcengine-plan belum" },
    CakupanNative { nama: "xiaomi", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset; xiaomi-token-plan belum" },
    CakupanNative { nama: "ollama", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset lokal 127.0.0.1:11434; ollama-cloud/tool node_inference belum" },
    CakupanNative { nama: "lmstudio", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset lokal 127.0.0.1:1234" },
    CakupanNative { nama: "vllm", status: PresetKompatibel, pemilik: "monclaw-providers::PRESET_KOMPATIBEL", catatan: "preset lokal 127.0.0.1:8000" },
    // ---- Provider pencarian web native (crate ini) ----
    CakupanNative { nama: "duckduckgo", status: Native, pemilik: "monclaw-extensions::pencarian_web", catatan: "webSearchProviders: HTML endpoint, tanpa kunci" },
    CakupanNative { nama: "brave", status: Native, pemilik: "monclaw-extensions::pencarian_web", catatan: "webSearchProviders: Brave Search API, BRAVE_API_KEY" },
    CakupanNative { nama: "exa", status: Native, pemilik: "monclaw-extensions::pencarian_web", catatan: "webSearchProviders: Exa /search, EXA_API_KEY" },
    CakupanNative { nama: "tavily", status: NativeSebagian, pemilik: "monclaw-extensions::pencarian_web", catatan: "tavily_search native; tavily_extract belum" },
    CakupanNative { nama: "firecrawl", status: NativeSebagian, pemilik: "monclaw-extensions::pencarian_web", catatan: "firecrawl_search native; scrape/webFetch belum" },
    CakupanNative { nama: "searxng", status: Native, pemilik: "monclaw-extensions::pencarian_web", catatan: "webSearchProviders: instance sendiri, SEARXNG_BASE_URL" },
    // ---- Provider media/suara sebagian lewat tools ----
    CakupanNative { nama: "fal", status: NativeSebagian, pemilik: "monclaw-tools::media_gen/media_lanjut", catatan: "generate_image/video/speech/music jalur fal; permukaan provider penuh belum" },
    CakupanNative { nama: "deepgram", status: NativeSebagian, pemilik: "monclaw-tools::media_lanjut", catatan: "transcribe_audio jalur Deepgram; realtime belum" },
    // ---- Tool (21) ----
    CakupanNative { nama: "browser", status: Native, pemilik: "monclaw-tools::browser", catatan: "tool browser CDP native" },
    CakupanNative { nama: "github", status: NativeSebagian, pemilik: "monclaw-extensions::github", catatan: "github_search + github_read (repo/berkas publik, token opsional); link-reader UI belum" },
    CakupanNative { nama: "memory-core", status: NativeSebagian, pemilik: "monclaw-tools::tools_baru", catatan: "memory_store/memory_search workspace; memory_get/intent/dreaming belum" },
    CakupanNative { nama: "memory-lancedb", status: NativeSebagian, pemilik: "monclaw-tools::tools_baru", catatan: "memory_store/search JSONL; vektor LanceDB + memory_forget/recall belum" },
    CakupanNative { nama: "knowledge", status: NativeSebagian, pemilik: "monclaw-tools::tools_baru", catatan: "knowledge_search saja dari 36 tool knowledge_*" },
    CakupanNative { nama: "diffs", status: NativeSebagian, pemilik: "monclaw-tools::tools_baru", catatan: "diff_text unified; viewer/render diff belum" },
    CakupanNative { nama: "file-transfer", status: NativeSebagian, pemilik: "monclaw-tools::tools_baru", catatan: "file_copy/file_move dalam workspace; file_fetch/dir_fetch antar-node belum" },
    CakupanNative { nama: "workboard", status: NativeSebagian, pemilik: "monclaw-tools::tools_baru", catatan: "satu tool workboard JSON; 40 tool workboard_* + dispatch belum" },
    // ---- Other dengan padanan native sebagian ----
    CakupanNative { nama: "web-readability", status: NativeSebagian, pemilik: "monclaw-tools::web_fetch", catatan: "web_fetch ambil+bersihkan teks; ekstraktor readability penuh belum" },
    CakupanNative { nama: "memory-wiki", status: NativeSebagian, pemilik: "monclaw-tools::tools_baru", catatan: "knowledge_search atas berkas; wiki_apply/get/lint/status belum" },
];

/// Cakupan native satu nama katalog. Nama tak dikenal = `None`;
/// nama dikenal di luar tabel eksplisit = katalog saja / bukan ekstensi.
pub fn cakupan_native(nama: &str) -> Option<CakupanNative> {
    let entri = cari_katalog(nama)?;
    Some(cakupan_entri(entri))
}

/// Seperti [`cakupan_native`], dari entri katalog langsung.
pub fn cakupan_entri(entri: &EntriKatalog) -> CakupanNative {
    if let Some(c) = CAKUPAN_NATIVE.iter().find(|c| c.nama == entri.name) {
        return *c;
    }
    if entri.manifest {
        CakupanNative {
            nama: entri.name,
            status: KatalogSaja,
            pemilik: "",
            catatan: "katalog + loader plugin TS generik; belum ada implementasi Rust",
        }
    } else {
        CakupanNative {
            nama: entri.name,
            status: BukanEkstensi,
            pemilik: "",
            catatan: "berkas lepas/direktori pendukung tanpa manifest",
        }
    }
}

/// Ringkasan cakupan atas seluruh katalog: (status, jumlah), urutan tetap.
/// Totalnya selalu sama dengan jumlah entri katalog (198).
pub fn ringkasan_cakupan() -> Vec<(StatusNative, usize)> {
    let urutan = [
        Native,
        NativeSebagian,
        PresetKompatibel,
        Jembatan,
        SengajaTidak,
        KatalogSaja,
        BukanEkstensi,
    ];
    urutan
        .iter()
        .map(|s| {
            (
                *s,
                KATALOG_EKSTENSI
                    .iter()
                    .filter(|e| cakupan_entri(e).status == *s)
                    .count(),
            )
        })
        .collect()
}

/// Semua entri katalog berstatus tertentu, urutan katalog.
pub fn katalog_per_status(status: StatusNative) -> Vec<&'static EntriKatalog> {
    KATALOG_EKSTENSI
        .iter()
        .filter(|e| cakupan_entri(e).status == status)
        .collect()
}

/// Hasilkan manifest bundel (`monclaw.plugin.json`) dari entri katalog.
///
/// Bentuknya mengikuti manifest TS: `id`, `name`, `description`,
/// `categories`, `activation.onStartup`, `enabledByDefault` (bila
/// dinyatakan), `channels`/`providers`/`contracts.tools` (bila ada),
/// `setup.providers[].envVars` (nama saja), `configSchema` objek
/// kosong, plus blok `monclawRust` (status native, pemilik, entry TS
/// asal). Tidak mengarang `entry`/`command`: bundel metadata saja
/// sampai implementasi/entry sungguhan dipasang di direktorinya.
pub fn manifest_bundel(entri: &EntriKatalog) -> Value {
    let cakupan = cakupan_entri(entri);
    let mut m = json!({
        "id": entri.id,
        "name": if entri.display_name.is_empty() { entri.name } else { entri.display_name },
        "description": entri.description,
        "categories": entri.categories,
        "activation": { "onStartup": entri.on_startup },
        "configSchema": { "type": "object", "additionalProperties": false, "properties": {} },
        "monclawRust": {
            "catalogName": entri.name,
            "kind": entri.kind.nama(),
            "tsEntry": entri.entry,
            "nativeStatus": cakupan.status.nama(),
            "nativeOwner": cakupan.pemilik,
            "nativeNote": cakupan.catatan,
        },
    });
    if let Some(aktif) = entri.enabled_by_default {
        m["enabledByDefault"] = json!(aktif);
    }
    if !entri.channels.is_empty() {
        m["channels"] = json!(entri.channels);
    }
    if !entri.providers.is_empty() {
        m["providers"] = json!(entri.providers);
    }
    if !entri.tools.is_empty() {
        m["contracts"] = json!({ "tools": entri.tools });
    }
    if !entri.env_vars.is_empty() {
        m["setup"] = json!({ "providers": [{ "id": entri.id, "envVars": entri.env_vars }] });
    }
    m
}

/// Validasi satu manifest bundel/plugin (nilai JSON hasil urai).
/// Mengembalikan daftar masalah; kosong = valid. Memeriksa: objek,
/// `id` aman (huruf kecil/angka/`-`/`_`/`.`), tipe field daftar,
/// `configSchema`/`activation` objek, dan `entry`/`extensions` tidak
/// keluar direktori plugin (`..` ditolak).
pub fn validasi_manifest(manifest: &Value) -> Vec<String> {
    let mut masalah = Vec::new();
    let Some(objek) = manifest.as_object() else {
        return vec!["manifest bukan objek JSON".into()];
    };
    match objek.get("id").and_then(Value::as_str) {
        Some(id) if id_aman(id) => {}
        Some(id) => masalah.push(format!("id \"{id}\" tidak aman (pakai [a-z0-9._-], tanpa awalan titik)")),
        None => masalah.push("manifest tanpa \"id\" string".into()),
    }
    for kunci in ["categories", "channels", "providers"] {
        if let Some(v) = objek.get(kunci) {
            let ok = v
                .as_array()
                .map(|a| a.iter().all(|i| i.as_str().map(|s| !s.trim().is_empty()).unwrap_or(false)))
                .unwrap_or(false);
            if !ok {
                masalah.push(format!("\"{kunci}\" harus array string non-kosong"));
            }
        }
    }
    if let Some(contracts) = objek.get("contracts") {
        match contracts.as_object() {
            Some(c) => {
                if let Some(tools) = c.get("tools") {
                    let ok = tools
                        .as_array()
                        .map(|a| a.iter().all(Value::is_string))
                        .unwrap_or(false);
                    if !ok {
                        masalah.push("\"contracts.tools\" harus array string".into());
                    }
                }
            }
            None => masalah.push("\"contracts\" harus objek".into()),
        }
    }
    for kunci in ["configSchema", "activation"] {
        if let Some(v) = objek.get(kunci) {
            if !v.is_object() {
                masalah.push(format!("\"{kunci}\" harus objek"));
            }
        }
    }
    let mut jalur_entry: Vec<&str> = Vec::new();
    if let Some(e) = objek.get("entry").and_then(Value::as_str) {
        jalur_entry.push(e);
    }
    match objek.get("extensions") {
        Some(Value::String(s)) => jalur_entry.push(s),
        Some(Value::Array(a)) => jalur_entry.extend(a.iter().filter_map(Value::as_str)),
        _ => {}
    }
    for jalur in jalur_entry {
        if jalur_keluar_direktori(jalur) {
            masalah.push(format!("entry \"{jalur}\" keluar direktori plugin"));
        }
    }
    masalah
}

/// Id ekstensi aman sebagai nama direktori: `[a-z0-9._-]`, tidak kosong,
/// tidak diawali titik/strip, tanpa `..`.
pub fn id_aman(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with(['.', '-'])
        && !id.contains("..")
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.'))
}

/// Jalur relatif yang keluar dari direktori plugin (`..`, absolut).
pub fn jalur_keluar_direktori(jalur: &str) -> bool {
    let p = Path::new(jalur);
    p.is_absolute()
        || p.components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
}

/// Tulis manifest bundel semua entri bermanifest (187) ke
/// `<dir>/<nama>/monclaw.plugin.json`. Berkas yang sudah ada dengan isi
/// sama dilewati; isi beda hanya ditimpa bila `timpa`. Mengembalikan
/// jalur yang ditulis (bukan yang dilewati).
pub fn tulis_manifest_bundel(dir: &Path, timpa: bool) -> Hasil<Vec<PathBuf>> {
    let mut ditulis = Vec::new();
    for entri in KATALOG_EKSTENSI.iter().filter(|e| e.manifest) {
        let tujuan_dir = dir.join(entri.name);
        let tujuan = tujuan_dir.join(crate::plugin::NAMA_MANIFEST_PLUGIN);
        let isi = serde_json::to_string_pretty(&manifest_bundel(entri))
            .map_err(|e| e.to_string())?
            + "\n";
        if let Ok(lama) = fs::read_to_string(&tujuan) {
            if lama == isi {
                continue;
            }
            if !timpa {
                return Err(format!(
                    "Manifest bundel {} sudah ada dengan isi beda; pakai timpa untuk mengganti",
                    tujuan.display()
                ));
            }
        }
        fs::create_dir_all(&tujuan_dir).map_err(|e| format!("Buat {}: {e}", tujuan_dir.display()))?;
        fs::write(&tujuan, isi).map_err(|e| format!("Tulis {}: {e}", tujuan.display()))?;
        ditulis.push(tujuan);
    }
    Ok(ditulis)
}

/// Jenis katalog sebagai teks untuk tampilan ringkas.
pub fn label_jenis(jenis: JenisEkstensi) -> &'static str {
    jenis.nama()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn tabel_cakupan_valid_dan_total_198() {
        let mut terlihat = HashSet::new();
        for c in CAKUPAN_NATIVE {
            assert!(terlihat.insert(c.nama), "duplikat tabel: {}", c.nama);
            assert!(cari_katalog(c.nama).is_some(), "nama asing di tabel: {}", c.nama);
            assert!(!c.catatan.is_empty(), "{}", c.nama);
            if matches!(c.status, Native | NativeSebagian | PresetKompatibel | Jembatan) {
                assert!(!c.pemilik.is_empty(), "pemilik kosong: {}", c.nama);
            }
        }
        let ringkasan = ringkasan_cakupan();
        assert_eq!(ringkasan.iter().map(|(_, n)| n).sum::<usize>(), 198);
        let ambil = |s: StatusNative| ringkasan.iter().find(|(x, _)| *x == s).unwrap().1;
        // 27 channel native/sebagian/jembatan + anthropic/bedrock +
        // 4 pencarian web penuh + browser = native; zalouser sengaja tidak.
        assert_eq!(ambil(SengajaTidak), 1);
        assert_eq!(ambil(Jembatan), 1);
        assert_eq!(ambil(BukanEkstensi), 11); // 9 berkas lepas + 2 dir tanpa manifest
        assert!(ambil(PresetKompatibel) >= 40, "{ringkasan:?}");
        assert!(ambil(Native) >= 25, "{ringkasan:?}");
        assert_eq!(cakupan_native("zalouser").unwrap().status, SengajaTidak);
        assert_eq!(cakupan_native("imessage").unwrap().status, Jembatan);
        assert_eq!(cakupan_native("openai").unwrap().status, PresetKompatibel);
        assert_eq!(cakupan_native("duckduckgo").unwrap().status, Native);
        assert_eq!(cakupan_native("tsconfig.json").unwrap().status, BukanEkstensi);
        assert!(cakupan_native("tidak-ada").is_none());
        // Setiap channel katalog terklasifikasi eksplisit, bukan katalog-saja.
        for e in crate::katalog::katalog_per_jenis(JenisEkstensi::Channel) {
            assert_ne!(cakupan_entri(e).status, KatalogSaja, "{}", e.name);
        }
    }

    #[test]
    fn manifest_bundel_dari_katalog_valid() {
        for entri in KATALOG_EKSTENSI.iter().filter(|e| e.manifest) {
            let m = manifest_bundel(entri);
            assert_eq!(validasi_manifest(&m), Vec::<String>::new(), "{}", entri.name);
            assert_eq!(m["id"], entri.id);
            assert_eq!(m["monclawRust"]["catalogName"], entri.name);
        }
        let kimi = manifest_bundel(cari_katalog("kimi-coding").unwrap());
        assert_eq!(kimi["id"], "kimi");
        let feishu = manifest_bundel(cari_katalog("feishu").unwrap());
        assert_eq!(feishu["channels"], json!(["feishu"]));
        assert_eq!(feishu["contracts"]["tools"].as_array().unwrap().len(), 14);
        assert_eq!(feishu["monclawRust"]["nativeStatus"], "native-sebagian");
    }

    #[test]
    fn validasi_manifest_menolak_yang_rusak() {
        assert!(!validasi_manifest(&json!({"name": "x"})).is_empty());
        assert!(!validasi_manifest(&json!({"id": "../jahat"})).is_empty());
        assert!(!validasi_manifest(&json!({"id": "ok", "channels": "line"})).is_empty());
        assert!(!validasi_manifest(&json!({"id": "ok", "entry": "../luar.js"})).is_empty());
        assert!(!validasi_manifest(&json!({"id": "ok", "configSchema": []})).is_empty());
        assert!(validasi_manifest(&json!({"id": "ok-1", "entry": "./index.js"})).is_empty());
        assert!(id_aman("memory-core"));
        assert!(!id_aman(""));
        assert!(!id_aman(".tersembunyi"));
        assert!(!id_aman("a/b"));
        assert!(!id_aman("HurufBesar"));
    }

    #[test]
    fn tulis_manifest_bundel_187_dan_idempoten() {
        let dir = std::env::temp_dir().join(format!(
            "monclaw-extensions-test-bundel-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let ditulis = tulis_manifest_bundel(&dir, false).unwrap();
        assert_eq!(ditulis.len(), 187);
        assert!(dir.join("telegram/monclaw.plugin.json").is_file());
        assert!(!dir.join("tsconfig.json").exists());
        // Jalan kedua: semua sama, tidak ada yang ditulis ulang.
        assert!(tulis_manifest_bundel(&dir, false).unwrap().is_empty());
        // Isi beda tanpa timpa = galat; dengan timpa = ditulis.
        fs::write(dir.join("telegram/monclaw.plugin.json"), "{}").unwrap();
        assert!(tulis_manifest_bundel(&dir, false).is_err());
        assert_eq!(tulis_manifest_bundel(&dir, true).unwrap().len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}

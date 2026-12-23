//! MonClaw core: jalur state, konfigurasi, profil, memori, sesi.
//! Semantik profil mengikuti versi TypeScript: profil "default" di
//! ~/.monclaw, profil bernama di ~/.monclaw-<nama>.


/// Versi MonClaw tertanam saat build (tag rilis bila ada, selain itu Cargo.toml).
pub const VERSI: &str = env!("MONCLAW_VERSION");
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub mod http;
pub mod semantic;
pub mod sqlite;
pub mod ts_import;
pub use http::{agen_http, host_dari_url, host_dilewati_proxy, proxy_untuk_url, sambung_tcp_untuk_url};
pub use semantic::{
    kolom_rahasia, ringkasan_pemetaan, salinan_arsip_aman, tabel_arsip_saja,
    target_semantik, PEMETAAN_SEMANTIK,
};
pub use sqlite::{BasisData, LaporanMigrasi};
pub use ts_import::{
    buat_ddl_postgres, buat_ddl_sqlite, klasifikasi_tabel, urai_skema_postgres,
    KategoriTabel, KolomPg, LaporanImporTs, PekerjaanCron, TabelPg, TABEL_TS_DIKENAL,
};

pub type Hasil<T> = Result<T, String>;

/// Peristiwa eksekusi tool selama satu putaran agen, untuk kartu
/// aktivitas/progres di kanal pesan (mis. Telegram): tool mulai jalan,
/// lalu selesai (atau gagal) dengan durasinya.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeristiwaTool {
    /// Nama tool, mis. "exec", "read", "web_search".
    pub nama: String,
    /// Ringkasan argumen yang aman ditampilkan, mis. perintah exec
    /// atau jalur berkas (sudah dipotong pendek).
    pub ringkasan: String,
    /// False = baru mulai jalan; true = sudah selesai.
    pub selesai: bool,
    /// True bila hasil tool adalah galat (hanya bermakna saat selesai).
    pub galat: bool,
    /// Durasi eksekusi (hanya bermakna saat selesai).
    pub durasi_ms: u64,
}


pub fn sekarang_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn direktori_rumah() -> Hasil<PathBuf> {
    rumah_dari_env(|nama| std::env::var_os(nama).map(|v| v.to_string_lossy().into_owned()))
}

/// Urutan: HOME (Unix; juga ada di sebagian shell Windows), lalu
/// USERPROFILE, lalu HOMEDRIVE+HOMEPATH (bawaan Windows — HOME sering
/// tidak ada di cmd/PowerShell, dulu setup gagal total di sana).
pub fn rumah_dari_env(ambil: impl Fn(&str) -> Option<String>) -> Hasil<PathBuf> {
    for nama in ["HOME", "USERPROFILE"] {
        if let Some(v) = ambil(nama) {
            let v = v.trim();
            if !v.is_empty() {
                return Ok(PathBuf::from(v));
            }
        }
    }
    if let (Some(drive), Some(path)) = (ambil("HOMEDRIVE"), ambil("HOMEPATH")) {
        let (drive, path) = (drive.trim(), path.trim());
        if !drive.is_empty() && !path.is_empty() {
            return Ok(PathBuf::from(format!("{drive}{path}")));
        }
    }
    Err("Direktori rumah tidak ditemukan: variabel HOME/USERPROFILE/HOMEDRIVE+HOMEPATH semuanya kosong.".into())
}

/// Direktori state profil aktif. Urutan: MONCLAW_STATE_DIR, MONCLAW_HOME,
/// lalu ~/.monclaw[-<profil>] dari MONCLAW_PROFILE.
pub fn direktori_state() -> Hasil<PathBuf> {
    if let Ok(v) = std::env::var("MONCLAW_STATE_DIR") {
        if !v.trim().is_empty() { return Ok(PathBuf::from(v)); }
    }
    if let Ok(v) = std::env::var("MONCLAW_HOME") {
        if !v.trim().is_empty() { return Ok(PathBuf::from(v)); }
    }
    Ok(direktori_state_profil(&nama_profil_aktif(), &direktori_rumah()?))
}

pub fn nama_profil_aktif() -> String {
    std::env::var("MONCLAW_PROFILE").ok().map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty()).unwrap_or_else(|| "default".into())
}

pub fn direktori_state_profil(nama: &str, rumah: &Path) -> PathBuf {
    if nama == "default" { rumah.join(".monclaw") }
    else { rumah.join(format!(".monclaw-{nama}")) }
}

pub fn jalur_config() -> Hasil<PathBuf> {
    if let Ok(v) = std::env::var("MONCLAW_CONFIG_PATH") {
        if !v.trim().is_empty() { return Ok(PathBuf::from(v)); }
    }
    Ok(direktori_state()?.join("monclaw.json"))
}

// ---------- Konfigurasi ----------

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Config {
    #[serde(default)] pub agents: AgentsConfig,
    #[serde(default)] pub models: ModelsConfig,
    #[serde(default)] pub gateway: GatewayConfig,
    #[serde(default)] pub tools: ToolsConfig,
    /// Server MCP: nama -> perintah stdio.
    #[serde(default)] pub mcp_servers: BTreeMap<String, McpServerConfig>,
    /// Kunci lain dipertahankan apa adanya (kompatibel config lama).
    #[serde(flatten)] pub lain: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentsConfig {
    #[serde(default = "model_bawaan")] pub model: String,
    #[serde(default)] pub workspace: Option<String>,
    #[serde(default = "maks_iterasi_bawaan")] pub max_iterations: usize,
    /// Model cadangan failover, format provider/model.
    #[serde(default)] pub fallback_models: Vec<String>,
}
impl Default for AgentsConfig {
    fn default() -> Self { Self { model: model_bawaan(), workspace: None, max_iterations: maks_iterasi_bawaan(), fallback_models: vec![] } }
}
fn model_bawaan() -> String { "openai/gpt-4o-mini".into() }
fn maks_iterasi_bawaan() -> usize { 25 }

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ModelsConfig {
    #[serde(default)] pub providers: BTreeMap<String, ProviderConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProviderConfig {
    #[serde(default)] pub base_url: Option<String>,
    /// Nama variabel lingkungan yang memuat API key (bukan key itu sendiri).
    #[serde(default)] pub api_key_env: Option<String>,
    /// Jenis API: "openai-completions" (bawaan) atau "openai-responses".
    #[serde(default)] pub api: Option<String>,
    #[serde(default)] pub models: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GatewayConfig {
    #[serde(default = "port_bawaan")] pub port: u16,
    #[serde(default = "host_bawaan")] pub host: String,
    #[serde(default)] pub token_env: Option<String>,
    /// Direktori UI web bawaan (dist/control-ui versi TS) yang disajikan gateway.
    #[serde(default)] pub ui_dir: Option<String>,
}
impl Default for GatewayConfig {
    fn default() -> Self { Self { port: port_bawaan(), host: host_bawaan(), token_env: None, ui_dir: None } }
}
fn port_bawaan() -> u16 { 18789 }
fn host_bawaan() -> String { "127.0.0.1".into() }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolsConfig {
    #[serde(default = "benar")] pub exec_enabled: bool,
    #[serde(default = "timeout_bawaan")] pub exec_timeout_secs: u64,
}
impl Default for ToolsConfig {
    fn default() -> Self { Self { exec_enabled: true, exec_timeout_secs: timeout_bawaan() } }
}
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct McpServerConfig {
    #[serde(default)] pub command: Vec<String>,
}

fn benar() -> bool { true }
fn timeout_bawaan() -> u64 { 60 }

impl Config {
    pub fn muat() -> Hasil<Self> { Self::muat_dari(&jalur_config()?) }
    pub fn muat_dari(jalur: &Path) -> Hasil<Self> {
        if !jalur.exists() { return Ok(Self::default()); }
        let isi = fs::read_to_string(jalur).map_err(|e| format!("Baca {}: {e}", jalur.display()))?;
        if isi.trim().is_empty() { return Ok(Self::default()); }
        serde_json::from_str(&isi).map_err(|e| format!("Config {} tidak valid: {e}", jalur.display()))
    }
    pub fn simpan_ke(&self, jalur: &Path) -> Hasil<()> {
        if let Some(induk) = jalur.parent() {
            fs::create_dir_all(induk).map_err(|e| e.to_string())?;
        }
        let isi = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        tulis_aman(jalur, &(isi + "\n"))
    }
    /// Provider bawaan dikenal: openai, anthropic (lewat endpoint kompatibel),
    /// openrouter, ollama. Config pengguna menimpa nilai bawaan.
    pub fn provider(&self, nama: &str) -> ProviderConfig {
        let mut p = match nama {
            "openai" => ProviderConfig { base_url: Some("https://api.openai.com/v1".into()),
                api_key_env: Some("OPENAI_API_KEY".into()), api: None, models: vec!["gpt-4o-mini".into(), "gpt-4o".into()] },
            "openrouter" => ProviderConfig { base_url: Some("https://openrouter.ai/api/v1".into()),
                api_key_env: Some("OPENROUTER_API_KEY".into()), api: None, models: vec![] },
            "ollama" => ProviderConfig { base_url: Some("http://127.0.0.1:11434/v1".into()),
                api_key_env: None, api: None, models: vec!["llama3.1".into()] },
            "anthropic" => ProviderConfig { base_url: Some("https://api.anthropic.com/v1".into()),
                api_key_env: Some("ANTHROPIC_API_KEY".into()), api: None, models: vec!["claude-sonnet-4-5".into()] },
            "google" => ProviderConfig { base_url: Some("https://generativelanguage.googleapis.com/v1beta".into()),
                api_key_env: Some("GEMINI_API_KEY".into()), api: None, models: vec!["gemini-2.5-flash".into()] },
            _ => ProviderConfig::default(),
        };
        if let Some(timpa) = self.models.providers.get(nama) {
            if timpa.base_url.is_some() { p.base_url = timpa.base_url.clone(); }
            if timpa.api_key_env.is_some() { p.api_key_env = timpa.api_key_env.clone(); }
            if timpa.api.is_some() { p.api = timpa.api.clone(); }
            if !timpa.models.is_empty() { p.models = timpa.models.clone(); }
        }
        p
    }
}

pub fn tulis_aman(jalur: &Path, isi: &str) -> Hasil<()> {
    fs::write(jalur, isi).map_err(|e| format!("Tulis {}: {e}", jalur.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(jalur, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

// ---------- Profil ----------

#[derive(Debug, Clone, Serialize)]
pub struct InfoProfil {
    pub name: String,
    #[serde(rename = "stateDir")] pub state_dir: String,
    pub active: bool,
    #[serde(rename = "hasConfig")] pub has_config: bool,
}

pub fn nama_profil_valid(nama: &str) -> bool {
    !nama.is_empty() && nama.len() <= 64
        && nama.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        && !nama.starts_with('-')
}

fn pastikan_nama_profil(nama: &str) -> Hasil<String> {
    let n = nama.trim();
    if !nama_profil_valid(n) || n.eq_ignore_ascii_case("default") {
        return Err(format!("Nama profil tidak valid: {nama:?}. Gunakan huruf, angka, \"_\" atau \"-\", dan bukan \"default\"."));
    }
    Ok(n.to_string())
}

fn info_profil(nama: &str, rumah: &Path) -> InfoProfil {
    let dir = direktori_state_profil(nama, rumah);
    InfoProfil {
        name: nama.into(),
        has_config: dir.join("monclaw.json").is_file(),
        active: nama == nama_profil_aktif(),
        state_dir: dir.display().to_string(),
    }
}

pub fn daftar_profil(rumah: &Path) -> Vec<InfoProfil> {
    let mut nama: Vec<String> = vec!["default".into()];
    if let Ok(entri) = fs::read_dir(rumah) {
        for e in entri.flatten() {
            let fnama = e.file_name().to_string_lossy().to_string();
            if let Some(sisa) = fnama.strip_prefix(".monclaw-") {
                if nama_profil_valid(sisa) && !nama.iter().any(|n| n == sisa) {
                    nama.push(sisa.to_string());
                }
            }
        }
    }
    nama.sort_by(|a, b| match (a == "default", b == "default") {
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        _ => a.cmp(b),
    });
    nama.iter().map(|n| info_profil(n, rumah)).collect()
}

pub fn buat_profil(nama: &str, rumah: &Path) -> Hasil<InfoProfil> {
    let nama = pastikan_nama_profil(nama)?;
    let dir = direktori_state_profil(&nama, rumah);
    if dir.exists() { return Err(format!("Profil \"{nama}\" sudah ada di {}.", dir.display())); }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    }
    tulis_aman(&dir.join("monclaw.json"), "{}\n")?;
    Ok(info_profil(&nama, rumah))
}

fn kunci_sensitif(kunci: &str) -> bool {
    let k = kunci.to_ascii_lowercase();
    ["token", "secret", "password", "api_key", "api-key", "apikey", "credential"]
        .iter().any(|p| k.contains(p))
}

/// Buang nilai kredensial secara rekursif (klon profil tidak membawa token).
pub fn buang_nilai_sensitif(v: &Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.iter().map(buang_nilai_sensitif).collect()),
        Value::Object(o) => Value::Object(o.iter()
            .filter(|(k, _)| !kunci_sensitif(k))
            .map(|(k, v)| (k.clone(), buang_nilai_sensitif(v))).collect()),
        lain => lain.clone(),
    }
}

pub fn klon_profil(sumber: &str, target: &str, rumah: &Path) -> Hasil<InfoProfil> {
    let sumber = if sumber.trim().is_empty() { "default" } else { sumber.trim() };
    let dir_sumber = direktori_state_profil(sumber, rumah);
    if !dir_sumber.is_dir() {
        return Err(format!("Profil sumber \"{sumber}\" tidak ditemukan di {}.", dir_sumber.display()));
    }
    let dibuat = buat_profil(target, rumah)?;
    let dir_target = PathBuf::from(&dibuat.state_dir);
    if let Ok(isi) = fs::read_to_string(dir_sumber.join("monclaw.json")) {
        if let Ok(v) = serde_json::from_str::<Value>(&isi) {
            let bersih = buang_nilai_sensitif(&v);
            let _ = tulis_aman(&dir_target.join("monclaw.json"),
                &(serde_json::to_string_pretty(&bersih).unwrap_or_else(|_| "{}".into()) + "\n"));
        }
    }
    let ws = dir_sumber.join("workspace");
    if ws.is_dir() { salin_rekursif(&ws, &dir_target.join("workspace"))?; }
    Ok(info_profil(&dibuat.name, rumah))
}

fn salin_rekursif(sumber: &Path, target: &Path) -> Hasil<()> {
    fs::create_dir_all(target).map_err(|e| e.to_string())?;
    for entri in fs::read_dir(sumber).map_err(|e| e.to_string())?.flatten() {
        let nama = entri.file_name();
        if nama == ".git" || nama == "node_modules" { continue; }
        let dari = entri.path();
        let ke = target.join(&nama);
        if dari.is_dir() { salin_rekursif(&dari, &ke)?; }
        else if dari.is_file() { fs::copy(&dari, &ke).map_err(|e| e.to_string())?; }
    }
    Ok(())
}

pub fn hapus_profil(nama: &str, paksa: bool, rumah: &Path) -> Hasil<()> {
    if nama.trim().eq_ignore_ascii_case("default") {
        return Err("Profil \"default\" tidak boleh dihapus.".into());
    }
    let nama = pastikan_nama_profil(nama)?;
    if !paksa { return Err("Penghapusan profil butuh --force.".into()); }
    let dir = direktori_state_profil(&nama, rumah);
    // Penjaga jalur: hanya direktori .monclaw-<nama> persis di rumah.
    if dir.parent() != Some(rumah) || !dir.file_name().map(|n| n.to_string_lossy().starts_with(".monclaw-")).unwrap_or(false) {
        return Err("Jalur profil tidak aman, penghapusan ditolak.".into());
    }
    if !dir.exists() { return Err(format!("Profil \"{nama}\" tidak ditemukan.")); }
    fs::remove_dir_all(&dir).map_err(|e| e.to_string())
}

// ---------- Memori ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatatanMemori {
    pub id: u64,
    pub text: String,
    #[serde(default)] pub tags: Vec<String>,
    pub created_at: u64,
}

/// Memori persisten sederhana: JSONL di <state>/memory.jsonl.
pub struct Memori { jalur: PathBuf }

impl Memori {
    pub fn baru(state: &Path) -> Self { Self { jalur: state.join("memory.jsonl") } }
    pub fn semua(&self) -> Vec<CatatanMemori> {
        let Ok(isi) = fs::read_to_string(&self.jalur) else { return vec![] };
        isi.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }
    pub fn tambah(&self, teks: &str, tags: Vec<String>) -> Hasil<CatatanMemori> {
        if let Some(induk) = self.jalur.parent() { fs::create_dir_all(induk).map_err(|e| e.to_string())?; }
        let catatan = CatatanMemori {
            id: self.semua().iter().map(|c| c.id).max().unwrap_or(0) + 1,
            text: teks.into(), tags, created_at: sekarang_unix(),
        };
        let baris = serde_json::to_string(&catatan).map_err(|e| e.to_string())?;
        use std::io::Write;
        let mut f = fs::OpenOptions::new().create(true).append(true).open(&self.jalur)
            .map_err(|e| e.to_string())?;
        writeln!(f, "{baris}").map_err(|e| e.to_string())?;
        Ok(catatan)
    }
    /// Cari kata (semua kata harus muncul), urut skor kemunculan.
    pub fn cari(&self, kueri: &str) -> Vec<CatatanMemori> {
        let kata: Vec<String> = kueri.to_ascii_lowercase().split_whitespace().map(String::from).collect();
        if kata.is_empty() { return vec![]; }
        let mut hasil: Vec<(usize, CatatanMemori)> = self.semua().into_iter().filter_map(|c| {
            let rendah = c.text.to_ascii_lowercase();
            let skor: usize = kata.iter().map(|k| rendah.matches(k.as_str()).count()).sum();
            if kata.iter().all(|k| rendah.contains(k.as_str())) { Some((skor, c)) } else { None }
        }).collect();
        hasil.sort_by(|a, b| b.0.cmp(&a.0));
        hasil.into_iter().map(|(_, c)| c).collect()
    }
}

// ---------- Pesan & sesi ----------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Peran { System, User, Assistant, Tool }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PanggilanTool {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pesan {
    pub role: Peran,
    #[serde(default)] pub content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub tool_calls: Vec<PanggilanTool>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub name: Option<String>,
}

impl Pesan {
    pub fn sistem(isi: impl Into<String>) -> Self { Self::baru(Peran::System, isi) }
    pub fn pengguna(isi: impl Into<String>) -> Self { Self::baru(Peran::User, isi) }
    pub fn asisten(isi: impl Into<String>) -> Self { Self::baru(Peran::Assistant, isi) }
    fn baru(role: Peran, isi: impl Into<String>) -> Self {
        Self { role, content: isi.into(), tool_calls: vec![], tool_call_id: None, name: None }
    }
    pub fn hasil_tool(id: &str, nama: &str, isi: impl Into<String>) -> Self {
        Self { role: Peran::Tool, content: isi.into(), tool_calls: vec![],
            tool_call_id: Some(id.into()), name: Some(nama.into()) }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sesi {
    pub id: String,
    pub created_at: u64,
    pub messages: Vec<Pesan>,
}

impl Sesi {
    pub fn baru(id: &str) -> Self {
        Self { id: id.into(), created_at: sekarang_unix(), messages: vec![] }
    }
    pub fn jalur(state: &Path, id: &str) -> PathBuf {
        let aman: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
        state.join("sessions").join(format!("{aman}.json"))
    }
    pub fn muat(state: &Path, id: &str) -> Self {
        fs::read_to_string(Self::jalur(state, id)).ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| Self::baru(id))
    }
    pub fn simpan(&self, state: &Path) -> Hasil<()> {
        let jalur = Self::jalur(state, &self.id);
        if let Some(induk) = jalur.parent() { fs::create_dir_all(induk).map_err(|e| e.to_string())?; }
        tulis_aman(&jalur, &serde_json::to_string_pretty(self).map_err(|e| e.to_string())?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rumah_sementara(nama: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("monclaw-rust-test-{nama}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    #[test]
    fn profil_buat_daftar_klon_hapus() {
        let rumah = rumah_sementara("profil");
        fs::create_dir_all(rumah.join(".monclaw")).unwrap();
        tulis_aman(&rumah.join(".monclaw/monclaw.json"),
            r#"{"gateway":{"token":"rahasia","port":1},"agents":{"model":"x"}}"#).unwrap();
        let dibuat = buat_profil("kerja", &rumah).unwrap();
        assert!(dibuat.has_config);
        assert!(buat_profil("kerja", &rumah).is_err());
        assert!(buat_profil("default", &rumah).is_err());
        assert!(buat_profil("../jahat", &rumah).is_err());
        let klon = klon_profil("default", "salinan", &rumah).unwrap();
        let isi = fs::read_to_string(Path::new(&klon.state_dir).join("monclaw.json")).unwrap();
        assert!(!isi.contains("rahasia"), "token harus dibuang: {isi}");
        assert!(isi.contains("\"model\""));
        let daftar = daftar_profil(&rumah);
        assert_eq!(daftar[0].name, "default");
        assert_eq!(daftar.len(), 3);
        assert!(hapus_profil("salinan", false, &rumah).is_err());
        assert!(hapus_profil("default", true, &rumah).is_err());
        hapus_profil("salinan", true, &rumah).unwrap();
        let _ = fs::remove_dir_all(&rumah);
    }
    #[test]
    fn config_bawaan_dan_timpa() {
        let c = Config::default();
        assert_eq!(c.gateway.port, 18789);
        assert_eq!(c.provider("openai").api_key_env.as_deref(), Some("OPENAI_API_KEY"));
        let c2: Config = serde_json::from_str(
            r#"{"agents":{"model":"ollama/llama3.1"},"kunciLama":{"x":1}}"#).unwrap();
        assert_eq!(c2.agents.model, "ollama/llama3.1");
        assert!(c2.lain.contains_key("kunciLama"));
    }
    #[test]
    fn memori_tambah_cari() {
        let rumah = rumah_sementara("memori");
        let m = Memori::baru(&rumah);
        m.tambah("Emman suka kopi pagi", vec![]).unwrap();
        m.tambah("Kopi kopi kopi sore", vec![]).unwrap();
        let hasil = m.cari("kopi");
        assert_eq!(hasil.len(), 2);
        assert!(hasil[0].text.contains("sore"));
        assert_eq!(m.cari("kopi pagi").len(), 1);
        let _ = fs::remove_dir_all(&rumah);
    }
    #[test]
    fn rumah_fallback_windows() {
        let dari = |pasangan: &[(&str, &str)]| {
            let peta: std::collections::HashMap<String, String> =
                pasangan.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
            rumah_dari_env(|n| peta.get(n).cloned())
        };
        assert_eq!(dari(&[("HOME", "/home/x")]).unwrap(), PathBuf::from("/home/x"));
        assert_eq!(dari(&[("HOME", "  "), ("USERPROFILE", "C:\\Users\\emman")]).unwrap(),
            PathBuf::from("C:\\Users\\emman"));
        assert_eq!(dari(&[("HOMEDRIVE", "C:"), ("HOMEPATH", "\\Users\\emman")]).unwrap(),
            PathBuf::from("C:\\Users\\emman"));
        assert!(dari(&[]).is_err());
    }
    #[test]
    fn sesi_simpan_muat() {
        let rumah = rumah_sementara("sesi");
        let mut s = Sesi::baru("utama");
        s.messages.push(Pesan::pengguna("halo"));
        s.simpan(&rumah).unwrap();
        let m = Sesi::muat(&rumah, "utama");
        assert_eq!(m.messages.len(), 1);
        assert_eq!(Sesi::muat(&rumah, "belum-ada").messages.len(), 0);
        let _ = fs::remove_dir_all(&rumah);
    }
}

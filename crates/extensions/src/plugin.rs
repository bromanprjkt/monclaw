//! Plugin eksternal: proses anak yang dideklarasikan lewat manifest
//! `monclaw.plugin.json` di direktori pluginnya:
//!
//! ```json
//! {
//!   "name": "cuaca",
//!   "version": "0.1.0",
//!   "description": "Prakiraan cuaca",
//!   "command": ["python3", "cuaca.py"],
//!   "tools": [
//!     {"name": "prakiraan", "description": "Cuaca kota",
//!      "parameters": {"type": "object", "properties": {}}}
//!   ]
//! }
//! ```
//!
//! Menjalankan tool: perintah di-spawn dengan direktori kerja = direktori
//! plugin, menerima satu baris JSON `{"tool": "...", "arguments": {...}}`
//! di stdin, lalu stdout-nya menjadi hasil. Stdout boleh teks biasa atau
//! JSON; JSON objek dengan kunci `result` dibuka isinya, kunci `error`
//! (bukan null) menjadi kesalahan.

use monclaw_core::Hasil;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Batas waktu bawaan satu panggilan tool plugin.
pub const BATAS_WAKTU_PLUGIN: Duration = Duration::from_secs(30);

/// Nama berkas manifest di direktori plugin.
pub const NAMA_MANIFEST_PLUGIN: &str = "monclaw.plugin.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolPlugin {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Skema JSON Schema parameter; bawaan objek kosong bila tidak ditulis.
    #[serde(default = "parameter_kosong")]
    pub parameters: Value,
}

fn parameter_kosong() -> Value {
    json!({"type": "object", "properties": {}})
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Plugin {
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    /// Perintah + argumennya, mis. `["python3", "cuaca.py"]`.
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub tools: Vec<ToolPlugin>,
    /// Direktori plugin (induk manifest); diisi penemu, bukan dari manifest.
    #[serde(skip)]
    pub dir: PathBuf,
    /// Jalur berkas manifest; diisi penemu, bukan dari manifest.
    #[serde(skip)]
    pub jalur_manifest: PathBuf,
}

impl Plugin {
    pub fn tool(&self, nama: &str) -> Option<&ToolPlugin> {
        self.tools.iter().find(|t| t.name == nama)
    }
}

/// Muat satu manifest plugin dari jalur berkasnya.
pub fn muat_plugin_dari_manifest(jalur: &Path) -> Hasil<Plugin> {
    let isi = fs::read_to_string(jalur)
        .map_err(|e| format!("Baca manifest {}: {e}", jalur.display()))?;
    let mut plugin: Plugin = serde_json::from_str(&isi)
        .map_err(|e| format!("Manifest {} tidak valid: {e}", jalur.display()))?;
    if plugin.name.trim().is_empty() {
        return Err(format!("Manifest {}: \"name\" kosong", jalur.display()));
    }
    if plugin.command.first().map(|c| c.trim().is_empty()).unwrap_or(true) {
        return Err(format!(
            "Manifest {}: \"command\" kosong",
            jalur.display()
        ));
    }
    plugin.dir = jalur.parent().map(Path::to_path_buf).unwrap_or_default();
    plugin.jalur_manifest = jalur.to_path_buf();
    Ok(plugin)
}

/// Temukan plugin di direktori-direktori yang diberikan.
///
/// Setiap direktori dipindai sebagai induk: subdirektori yang memuat
/// `monclaw.plugin.json` menjadi plugin. Direktori yang sendirinya memuat
/// manifest juga diterima. Manifest rusak/tidak lengkap dilewati diam-diam,
/// begitu pula direktori yang tidak ada. Urutan hasil deterministik
/// (direktori sesuai urutan argumen, subdirektori terurut nama); bila dua
/// plugin bernama sama, yang pertama ditemukan menang.
pub fn muat_plugin(dirs: &[PathBuf]) -> Vec<Plugin> {
    let mut hasil: Vec<Plugin> = Vec::new();
    for dir in dirs {
        for jalur in kandidat_manifest(dir) {
            if let Ok(plugin) = muat_plugin_dari_manifest(&jalur) {
                if !hasil.iter().any(|p| p.name == plugin.name) {
                    hasil.push(plugin);
                }
            }
        }
    }
    hasil
}

fn kandidat_manifest(dir: &Path) -> Vec<PathBuf> {
    let mut kandidat = Vec::new();
    let langsung = dir.join(NAMA_MANIFEST_PLUGIN);
    if langsung.is_file() {
        kandidat.push(langsung);
    }
    if let Ok(entri) = fs::read_dir(dir) {
        let mut sub: Vec<PathBuf> = entri
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        sub.sort();
        for s in sub {
            let jalur = s.join(NAMA_MANIFEST_PLUGIN);
            if jalur.is_file() {
                kandidat.push(jalur);
            }
        }
    }
    kandidat
}

/// Jalankan satu tool plugin dengan batas waktu bawaan
/// ([`BATAS_WAKTU_PLUGIN`], 30 detik).
pub fn jalankan_tool_plugin(plugin: &Plugin, tool: &str, argumen: &Value) -> Hasil<String> {
    jalankan_tool_plugin_dengan_timeout(plugin, tool, argumen, BATAS_WAKTU_PLUGIN)
}

/// Seperti [`jalankan_tool_plugin`], dengan batas waktu eksplisit.
/// Proses yang melewati batas waktu dibunuh dan hasilnya kesalahan.
///
/// Bila manifest mendeklarasikan tool, nama tool yang tidak dikenal
/// ditolak sebelum spawn; plugin tanpa daftar tool menerima nama apa pun.
pub fn jalankan_tool_plugin_dengan_timeout(
    plugin: &Plugin,
    tool: &str,
    argumen: &Value,
    batas_waktu: Duration,
) -> Hasil<String> {
    let Some((program, sisa_argumen)) = plugin.command.split_first() else {
        return Err(format!("Plugin \"{}\" tidak punya command", plugin.name));
    };
    if !plugin.tools.is_empty() && plugin.tool(tool).is_none() {
        let tersedia: Vec<&str> = plugin.tools.iter().map(|t| t.name.as_str()).collect();
        return Err(format!(
            "Plugin \"{}\" tidak punya tool \"{tool}\" (tersedia: {})",
            plugin.name,
            tersedia.join(", ")
        ));
    }

    let muatan = json!({"tool": tool, "arguments": argumen}).to_string();
    let mut perintah = Command::new(program);
    perintah
        .args(sisa_argumen)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if plugin.dir.is_dir() {
        perintah.current_dir(&plugin.dir);
    }
    let mut anak = perintah.spawn().map_err(|e| {
        format!(
            "Jalankan plugin \"{}\" ({program}): {e}",
            plugin.name
        )
    })?;

    // Tulis stdin dan baca stdout/stderr di thread terpisah supaya pipa
    // yang penuh tidak membuat proses anak dan induk saling menunggu.
    let mut stdin = anak.stdin.take();
    let penulis = std::thread::spawn(move || {
        if let Some(s) = stdin.as_mut() {
            let _ = s.write_all(muatan.as_bytes());
            let _ = s.write_all(b"\n");
        }
    });
    let mut stdout = anak.stdout.take();
    let pembaca_stdout = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(s) = stdout.as_mut() {
            let _ = s.read_to_end(&mut buf);
        }
        buf
    });
    let mut stderr = anak.stderr.take();
    let pembaca_stderr = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(s) = stderr.as_mut() {
            let _ = s.read_to_end(&mut buf);
        }
        buf
    });

    let tenggat = Instant::now() + batas_waktu;
    let status = loop {
        match anak.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= tenggat {
                    let _ = anak.kill();
                    let _ = anak.wait();
                    let _ = penulis.join();
                    let _ = pembaca_stdout.join();
                    let _ = pembaca_stderr.join();
                    return Err(format!(
                        "Plugin \"{}\" tool \"{tool}\" melebihi batas waktu {batas_waktu:?} (timeout), proses dihentikan",
                        plugin.name
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => {
                return Err(format!(
                    "Tunggu plugin \"{}\" tool \"{tool}\": {e}",
                    plugin.name
                ));
            }
        }
    };
    let _ = penulis.join();
    let keluaran = String::from_utf8_lossy(&pembaca_stdout.join().unwrap_or_default()).to_string();
    let galat = String::from_utf8_lossy(&pembaca_stderr.join().unwrap_or_default()).to_string();

    if !status.success() {
        let rincian = if galat.trim().is_empty() {
            keluaran.trim()
        } else {
            galat.trim()
        };
        return Err(format!(
            "Plugin \"{}\" tool \"{tool}\" gagal ({status}): {}",
            plugin.name,
            potong(rincian, 500)
        ));
    }

    let teks = keluaran.trim();
    if let Ok(nilai) = serde_json::from_str::<Value>(teks) {
        if let Some(objek) = nilai.as_object() {
            if let Some(error) = objek.get("error") {
                if !error.is_null() {
                    let pesan = error
                        .as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| error.to_string());
                    return Err(format!(
                        "Plugin \"{}\" tool \"{tool}\" melaporkan error: {}",
                        plugin.name,
                        potong(&pesan, 500)
                    ));
                }
            }
            if let Some(result) = objek.get("result") {
                return Ok(result
                    .as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| result.to_string()));
            }
        }
    }
    Ok(teks.to_string())
}

fn potong(teks: &str, maks: usize) -> String {
    if teks.chars().count() <= maks {
        teks.to_string()
    } else {
        let awal: String = teks.chars().take(maks).collect();
        format!("{awal}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir_sementara(nama: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "monclaw-extensions-test-{nama}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn tulis_manifest(dir: &Path, isi: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(NAMA_MANIFEST_PLUGIN), isi).unwrap();
    }

    #[test]
    fn muat_plugin_memindai_manifest() {
        let akar = dir_sementara("plugin-pindai");
        tulis_manifest(
            &akar.join("cuaca"),
            r#"{"name":"cuaca","version":"0.1.0","description":"Prakiraan",
                "command":["python3","cuaca.py"],
                "tools":[{"name":"prakiraan","description":"Cuaca kota"}]}"#,
        );
        // Manifest rusak dan manifest tanpa command dilewati.
        tulis_manifest(&akar.join("rusak"), "{bukan json");
        tulis_manifest(&akar.join("tanpa-command"), r#"{"name":"x","command":[]}"#);
        fs::create_dir_all(akar.join("bukan-plugin")).unwrap();

        let plugins = muat_plugin(&[akar.clone(), akar.join("tidak-ada")]);
        assert_eq!(plugins.len(), 1);
        let p = &plugins[0];
        assert_eq!(p.name, "cuaca");
        assert_eq!(p.version, "0.1.0");
        assert_eq!(p.command, vec!["python3", "cuaca.py"]);
        assert_eq!(p.dir, akar.join("cuaca"));
        assert_eq!(p.tools.len(), 1);
        assert_eq!(p.tools[0].name, "prakiraan");
        // parameters yang tidak ditulis menjadi skema objek kosong.
        assert_eq!(p.tools[0].parameters["type"], "object");
        let _ = fs::remove_dir_all(&akar);
    }

    #[test]
    fn muat_plugin_nama_ganda_yang_pertama_menang() {
        let akar = dir_sementara("plugin-ganda");
        tulis_manifest(
            &akar.join("satu").join("cuaca"),
            r#"{"name":"cuaca","version":"1","command":["a"]}"#,
        );
        tulis_manifest(
            &akar.join("dua").join("cuaca"),
            r#"{"name":"cuaca","version":"2","command":["b"]}"#,
        );
        let plugins = muat_plugin(&[akar.join("satu"), akar.join("dua")]);
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].version, "1");
        let _ = fs::remove_dir_all(&akar);
    }

    #[cfg(unix)]
    fn plugin_sh(perintah: &str) -> Plugin {
        Plugin {
            name: "uji".into(),
            version: "0.1.0".into(),
            description: String::new(),
            command: vec!["sh".into(), "-c".into(), perintah.into()],
            tools: vec![ToolPlugin {
                name: "echo".into(),
                description: String::new(),
                parameters: parameter_kosong(),
            }],
            dir: PathBuf::new(),
            jalur_manifest: PathBuf::new(),
        }
    }

    #[cfg(unix)]
    #[test]
    fn jalankan_tool_plugin_echo() {
        let plugin = plugin_sh("cat");
        let hasil =
            jalankan_tool_plugin(&plugin, "echo", &json!({"halo": "dunia"})).unwrap();
        let nilai: Value = serde_json::from_str(&hasil).unwrap();
        assert_eq!(nilai["tool"], "echo");
        assert_eq!(nilai["arguments"]["halo"], "dunia");
    }

    #[cfg(unix)]
    #[test]
    fn jalankan_tool_plugin_result_dan_error_json() {
        let plugin = plugin_sh(r#"printf '%s' '{"result":"halo"}'"#);
        assert_eq!(
            jalankan_tool_plugin(&plugin, "echo", &json!({})).unwrap(),
            "halo"
        );
        let plugin = plugin_sh(r#"printf '%s' '{"error":"kota tidak dikenal"}'"#);
        let err = jalankan_tool_plugin(&plugin, "echo", &json!({})).unwrap_err();
        assert!(err.contains("kota tidak dikenal"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn jalankan_tool_plugin_gagal_dan_tool_asing() {
        let plugin = plugin_sh("echo rusak >&2; exit 3");
        let err = jalankan_tool_plugin(&plugin, "echo", &json!({})).unwrap_err();
        assert!(err.contains("rusak"), "{err}");
        let err = jalankan_tool_plugin(&plugin, "tidak-ada", &json!({})).unwrap_err();
        assert!(err.contains("tidak punya tool"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn jalankan_tool_plugin_timeout() {
        let plugin = plugin_sh("sleep 5");
        let err = jalankan_tool_plugin_dengan_timeout(
            &plugin,
            "echo",
            &json!({}),
            Duration::from_millis(100),
        )
        .unwrap_err();
        assert!(err.contains("timeout"), "{err}");
    }
}

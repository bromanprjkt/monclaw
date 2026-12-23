//! Lapisan kompatibilitas SDK plugin TypeScript/JavaScript gaya OpenClaw.
//!
//! Penemuan: direktori plugin memuat `monclaw.plugin.json` /
//! `openclaw.plugin.json` dan/atau `package.json` dengan field
//! `monclaw` / `openclaw` (mis.
//! `{"monclaw": {"extensions": ["./index.ts"]}}`), jadi ekstensi
//! bundled MonClaw TS ikut terdiscover. Entry diambil dari
//! `entry`/`main`/`extensions` manifest atau package, lalu `main`
//! package, lalu `index.ts|js` / `src/index.ts|js`.
//!
//! Menjalankan: entry dijalankan proses `node` dengan shim yang
//! dihasilkan crate ini. Shim menyediakan API plugin minimal —
//! `registerTool`, `registerChannel`, `registerCommand`,
//! `registerService`, `on`/`registerHook`, `logger`, `config` — dan
//! berbicara JSON per baris lewat stdin/stdout (RPC). Entry boleh
//! mengekspor fungsi `default(api)`, objek `{register(api)}` /
//! `{activate(api)}`, atau hasil `definePluginEntry(...)` dari
//! `openclaw/plugin-sdk` (specifier itu diarahkan ke SDK shim lokal).
//! Tool dipanggil sebagai `execute(id, params)` gaya OpenClaw, atau
//! `execute(params)` bila fungsinya berargumen satu; hasil
//! `{content: [{type: "text", text}]}` dibuka menjadi teks.
//!
//! Batasan jujur:
//! - Entry `.ts` dijalankan dengan `node --experimental-strip-types`
//!   (Node ≥ 22.6, sintaks TS yang bisa dihapus saja — `enum`/`namespace`
//!   tidak didukung strip-types). Tidak ada transpilasi/bundling sendiri;
//!   plugin yang butuh build step harus menunjuk entry hasil build-nya.
//! - `registerChannel` mencatat metadata channel; metadata itu masuk
//!   registri channel lewat `PemuatPlugin`/`SesiPluginTs::metadata_kanal`
//!   (modul `registri_kanal`), tetapi siklus hidup channel-nya sendiri
//!   (gateway, inbound/outbound plugin TS) tidak dijalankan di sini —

//!   kirim/terima native ada di crate `monclaw-channels`.
//! - Entry bundled `defineBundledChannelEntry({id, name, registerFull})`
//!   diterjemahkan shim menjadi registerChannel; `registerFull` yang
//!   memakai API di luar shim dicatat sebagai galat di `lainnya`, bukan
//!   menggagalkan pendaftaran metadata channel-nya.
//! - API OpenClaw di luar yang disebut di atas tidak tersedia; plugin
//!   yang memakainya akan gagal saat register/panggil, dengan galat
//!   dari shim/stderr diteruskan ke pemanggil.

use monclaw_core::Hasil;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

/// Batas waktu bawaan handshake/panggilan plugin TS.
pub const BATAS_WAKTU_PLUGIN_TS: Duration = Duration::from_secs(30);
/// Nama manifest plugin gaya OpenClaw.
pub const NAMA_MANIFEST_OPENCLAW: &str = "openclaw.plugin.json";
/// Nama manifest plugin MonClaw (ekstensi bundled).
pub const NAMA_MANIFEST_MONCLAW: &str = "monclaw.plugin.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PluginTs {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    /// Direktori plugin.
    pub dir: PathBuf,
    /// Berkas entry JS/TS yang dijalankan node.
    pub entry: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jalur_manifest: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_schema: Option<Value>,
}

impl PluginTs {
    pub fn entry_typescript(&self) -> bool {
        matches!(
            self.entry.extension().and_then(|e| e.to_str()),
            Some("ts" | "mts" | "cts")
        )
    }
}

/// Temukan plugin TS/JS gaya OpenClaw di direktori-direktori induk yang
/// diberikan (direktori itu sendiri dan subdirektorinya dipindai).
/// Manifest rusak / entry tidak ada dilewati; id ganda: yang pertama menang.
pub fn temukan_plugin_ts(dirs: &[PathBuf]) -> Vec<PluginTs> {
    let mut hasil: Vec<PluginTs> = Vec::new();
    for dir in dirs {
        let mut kandidat = vec![dir.clone()];
        if let Ok(entri) = fs::read_dir(dir) {
            let mut sub: Vec<PathBuf> = entri
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            sub.sort();
            kandidat.extend(sub);
        }
        for k in kandidat {
            if let Some(plugin) = baca_plugin_ts(&k) {
                if !hasil.iter().any(|p| p.id == plugin.id) {
                    hasil.push(plugin);
                }
            }
        }
    }
    hasil
}

fn baca_json(jalur: &Path) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(jalur).ok()?).ok()
}

fn teks(nilai: &Value, kunci: &str) -> Option<String> {
    nilai
        .get(kunci)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Ambil calon entry dari nilai `entry`/`main`/`extensions` sebuah objek.
fn calon_entry_dari(objek: &Value, keluar: &mut Vec<String>) {
    for kunci in ["entry", "main"] {
        if let Some(s) = teks(objek, kunci) {
            keluar.push(s);
        }
    }
    match objek.get("extensions") {
        Some(Value::String(s)) => keluar.push(s.clone()),
        Some(Value::Array(larik)) => {
            for item in larik {
                if let Some(s) = item.as_str() {
                    keluar.push(s.to_string());
                }
            }
        }
        _ => {}
    }
}

fn baca_plugin_ts(dir: &Path) -> Option<PluginTs> {
    let jalur_manifest = [NAMA_MANIFEST_MONCLAW, NAMA_MANIFEST_OPENCLAW]
        .iter()
        .map(|nama| dir.join(nama))
        .find(|jalur| jalur.is_file())
        .unwrap_or_else(|| dir.join(NAMA_MANIFEST_MONCLAW));
    let manifest = if jalur_manifest.is_file() {
        Some(baca_json(&jalur_manifest)?)
    } else {
        None
    };
    let paket = baca_json(&dir.join("package.json"));
    let field_openclaw = paket.as_ref().and_then(|p| {
        p.get("monclaw")
            .cloned()
            .or_else(|| p.get("openclaw").cloned())
    });
    if manifest.is_none() && field_openclaw.is_none() {
        return None;
    }

    let mut calon: Vec<String> = Vec::new();
    if let Some(m) = &manifest {
        calon_entry_dari(m, &mut calon);
    }
    match &field_openclaw {
        Some(Value::String(s)) => calon.push(s.clone()),
        Some(Value::Array(larik)) => {
            for item in larik {
                if let Some(s) = item.as_str() {
                    calon.push(s.to_string());
                }
            }
        }
        Some(objek) => calon_entry_dari(objek, &mut calon),
        None => {}
    }
    if let Some(p) = &paket {
        if let Some(s) = teks(p, "main") {
            calon.push(s);
        }
    }
    for bawaan in [
        "index.ts",
        "index.js",
        "index.mts",
        "index.mjs",
        "src/index.ts",
        "src/index.js",
    ] {
        calon.push(bawaan.to_string());
    }
    let entry = calon
        .iter()
        .map(|c| dir.join(c))
        .find(|jalur| jalur.is_file())?;

    let dari = |kunci: &str| {
        manifest
            .as_ref()
            .and_then(|m| teks(m, kunci))
            .or_else(|| paket.as_ref().and_then(|p| teks(p, kunci)))
    };
    let nama_dir = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let id = manifest
        .as_ref()
        .and_then(|m| teks(m, "id").or_else(|| teks(m, "name")))
        .or_else(|| dari("name"))
        .unwrap_or_else(|| nama_dir.clone());
    Some(PluginTs {
        name: dari("name").unwrap_or_else(|| id.clone()),
        id,
        version: dari("version").unwrap_or_default(),
        description: dari("description").unwrap_or_default(),
        dir: dir.to_path_buf(),
        entry,
        jalur_manifest: manifest.as_ref().map(|_| jalur_manifest),
        config_schema: manifest
            .as_ref()
            .and_then(|m| m.get("configSchema").cloned()),
    })
}

// ---------- Shim node ----------

const SHIM_SDK: &str = r##"
// SDK shim minimal untuk specifier openclaw/plugin-sdk.
export function definePluginEntry(definisi) { return definisi; }
export function defineChannelPluginEntry(definisi) { return definisi; }
export function defineBundledChannelEntry(definisi) { return definisi; }
export function defineSingleProviderPluginEntry(definisi) { return definisi; }
export function defineSetupPluginEntry(definisi) { return definisi; }
export function loadBundledEntryExportSync() {
  throw new Error("loadBundledEntryExportSync tidak didukung shim MonClaw Rust");
}
export function emptyPluginConfigSchema() {
  return { type: "object", additionalProperties: false, properties: {} };
}
export function buildChannelConfigSchema(schema) { return schema; }
export default { definePluginEntry, defineChannelPluginEntry, defineBundledChannelEntry, defineSingleProviderPluginEntry, emptyPluginConfigSchema };
"##;

const SHIM_HOOKS: &str = r##"
export async function resolve(specifier, context, nextResolve) {
  if (
    specifier === "openclaw/plugin-sdk" ||
    specifier.startsWith("openclaw/plugin-sdk/") ||
    specifier === "monclaw/plugin-sdk" ||
    specifier.startsWith("monclaw/plugin-sdk/") ||
    specifier.startsWith("@monclaw/plugin-sdk") ||
    specifier.startsWith("@openclaw/plugin-sdk")
  ) {
    return { url: new URL("./sdk.mjs", import.meta.url).href, shortCircuit: true };
  }
  return nextResolve(specifier, context);
}
"##;

const SHIM_UTAMA: &str = r##"
import { createInterface } from "node:readline";
import { register as registerHooks } from "node:module";
import { pathToFileURL } from "node:url";
import path from "node:path";

// stdout khusus RPC: log plugin dialihkan ke stderr.
for (const nama of ["log", "info", "debug"]) {
  console[nama] = (...args) => console.error(...args);
}
process.on("unhandledRejection", (e) => console.error("unhandledRejection:", e));

const entry = process.argv[2];
const config = JSON.parse(process.env.MONCLAW_PLUGIN_CONFIG || "{}");
const pluginDir = process.env.MONCLAW_PLUGIN_DIR || process.cwd();

const tools = new Map();
const commands = new Map();
const channels = [];
const services = [];
const hooks = new Map();
const lainnya = [];

function meta(objek, kunci) {
  const hasil = {};
  for (const k of kunci) {
    const v = objek?.[k];
    if (typeof v === "string" || typeof v === "number" || typeof v === "boolean") hasil[k] = v;
  }
  return hasil;
}

function daftarkanTool(tool, opts) {
  if (typeof tool === "function") tool = tool({});
  if (Array.isArray(tool)) { for (const t of tool) daftarkanTool(t, opts); return; }
  if (!tool || typeof tool !== "object") throw new Error("registerTool: tool tidak valid");
  const name = tool.name || opts?.name;
  if (!name) throw new Error("registerTool: tool tanpa name");
  tools.set(name, tool);
}

const api = {
  id: process.env.MONCLAW_PLUGIN_ID || "plugin",
  name: process.env.MONCLAW_PLUGIN_NAME || "plugin",
  source: entry,
  registrationMode: "full",
  config,
  pluginConfig: config,
  runtime: {},
  logger: {
    info: (...a) => console.error("[info]", ...a),
    warn: (...a) => console.error("[warn]", ...a),
    error: (...a) => console.error("[error]", ...a),
    debug: (...a) => console.error("[debug]", ...a),
  },
  resolvePath: (p) => path.resolve(pluginDir, p),
  registerTool: daftarkanTool,
  registerChannel(channel) {
    // Bentuk {plugin: {...}} dan defineBundledChannelEntry
    // {id, name, plugin: {specifier, exportName}} sama-sama diterima:
    // id di level luar menang atas objek plugin bersarang.
    const plugin = channel?.id ? channel : (channel?.plugin ?? channel);
    channels.push(meta(plugin, ["id", "name", "label", "description"]));
  },
  registerCommand(command) {
    if (!command?.name) throw new Error("registerCommand: tanpa name");
    commands.set(command.name, command);
  },
  registerService(service) {
    if (!service?.id) throw new Error("registerService: tanpa id");
    services.push(service);
  },
  on(event, handler) {
    for (const e of Array.isArray(event) ? event : [event]) {
      if (!hooks.has(e)) hooks.set(e, []);
      hooks.get(e).push(handler);
    }
  },
  registerHook(event, handler) { api.on(event, handler); },
  registerProvider(p) { lainnya.push({ jenis: "provider", ...meta(p, ["id", "name"]) }); },
  registerHttpRoute() { lainnya.push({ jenis: "http-route" }); },
  registerGatewayMethod(name) { lainnya.push({ jenis: "gateway-method", name }); },
};
// API register* lain di luar shim dicatat, bukan melempar: plugin bundled
// mendaftarkan banyak permukaan (cli, gateway, node policy, ...) yang
// belum dijalankan di sini, dan itu tidak boleh menggagalkan metadata
// channel/tool yang memang didukung.
const apiProxy = new Proxy(api, {
  get(target, prop) {
    if (prop in target) return target[prop];
    if (typeof prop === "string" && prop.startsWith("register")) {
      return (...args) => { lainnya.push({ jenis: prop, name: args[0]?.name ?? args[0]?.id }); };
    }
    return undefined;
  },
});

function kirim(objek) {
  process.stdout.write(JSON.stringify(objek, (k, v) =>
    typeof v === "bigint" ? v.toString() : v) + "\n");
}

async function muat() {
  try { registerHooks("./hooks.mjs", import.meta.url); } catch {}
  const mod = await import(pathToFileURL(entry).href);
  const kandidat = [mod.default, mod];
  let terdaftar = false;
  for (const k of kandidat) {
    if (typeof k === "function") { await k(apiProxy); terdaftar = true; break; }
    if (!k || typeof k !== "object") continue;
    // defineBundledChannelEntry / defineChannelPluginEntry:
    // {id, name, description, plugin: {specifier, exportName}, registerFull}
    if (typeof k.id === "string" && (k.plugin || k.registerFull || k.channels)) {
      api.registerChannel(k);
      terdaftar = true;
      if (typeof k.registerFull === "function") {
        try { await k.registerFull(apiProxy); }
        catch (e) { lainnya.push({ jenis: "register-full-error", error: String(e?.message || e) }); }
      }
      break;
    }
    const fn = k.register ?? k.activate ?? k.registerFull;
    if (typeof fn === "function") { await fn.call(k, apiProxy); terdaftar = true; break; }
  }
  if (!terdaftar) {
    throw new Error("entry plugin tidak mengekspor fungsi default/register/activate");
  }
  for (const service of services) {
    try { await service.start?.({ config, logger: api.logger }); }
    catch (e) { console.error(`service ${service.id} gagal start:`, e); }
  }
}

async function tangani(pesan) {
  const { id, method, params } = pesan;
  try {
    let result;
    if (method === "invoke_tool") {
      const tool = tools.get(params.name);
      if (!tool) throw new Error(`tool "${params.name}" tidak terdaftar`);
      const fn = tool.execute ?? tool.run ?? tool.handler;
      if (typeof fn !== "function") throw new Error(`tool "${params.name}" tanpa execute`);
      result = fn.length >= 2
        ? await fn.call(tool, params.callId || "call-1", params.arguments ?? {}, undefined, undefined)
        : await fn.call(tool, params.arguments ?? {});
    } else if (method === "invoke_command") {
      const command = commands.get(params.name);
      if (!command) throw new Error(`command "${params.name}" tidak terdaftar`);
      const fn = command.handler ?? command.execute ?? command.run;
      if (typeof fn !== "function") throw new Error(`command "${params.name}" tanpa handler`);
      result = await fn.call(command, {
        args: params.arguments?.args ?? "",
        params: params.arguments ?? {},
        commandBody: params.arguments?.args ?? "",
        config,
      });
    } else if (method === "emit_hook") {
      const hasil = [];
      for (const event of [params.event, "*"]) {
        for (const handler of hooks.get(event) ?? []) {
          hasil.push(await handler(params.payload ?? {}, { event: params.event }));
        }
      }
      result = hasil;
    } else if (method === "shutdown") {
      for (const service of [...services].reverse()) {
        try { await service.stop?.({ config, logger: api.logger }); } catch {}
      }
      kirim({ id, ok: true, result: null });
      process.exit(0);
    } else {
      throw new Error(`method RPC tidak dikenal: ${method}`);
    }
    kirim({ id, ok: true, result: result === undefined ? null : result });
  } catch (e) {
    kirim({ id, ok: false, error: String(e?.stack || e) });
  }
}

try {
  await muat();
  kirim({
    type: "ready",
    tools: [...tools.values()].map((t) => ({
      name: t.name,
      description: t.description || t.label || "",
      parameters: t.parameters ?? { type: "object", properties: {} },
    })),
    commands: [...commands.values()].map((c) => meta(c, ["name", "description"])),
    channels,
    services: services.map((s) => meta(s, ["id", "name"])),
    hooks: [...hooks.keys()],
    lainnya,
  });
} catch (e) {
  kirim({ type: "error", error: String(e?.stack || e) });
  process.exit(1);
}

const rl = createInterface({ input: process.stdin });
let antre = Promise.resolve();
rl.on("line", (baris) => {
  if (!baris.trim()) return;
  let pesan;
  try { pesan = JSON.parse(baris); } catch { return; }
  antre = antre.then(() => tangani(pesan));
});
"##;

// ---------- Sesi plugin berjalan ----------

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolPluginTs {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub parameters: Value,
}

static PENCOUNTER_SHIM: AtomicU64 = AtomicU64::new(0);

/// Sesi plugin TS/JS yang sedang berjalan sebagai proses node.
/// Menutup sesi (atau Drop) menghentikan prosesnya.
pub struct SesiPluginTs {
    plugin: PluginTs,
    anak: Mutex<Option<Child>>,
    stdin: Mutex<Option<std::process::ChildStdin>>,
    penerima: Mutex<mpsc::Receiver<String>>,
    stderr: Arc<Mutex<Vec<String>>>,
    kunci_panggil: Mutex<()>,
    id_berikut: AtomicU64,
    dir_shim: PathBuf,
    tools: Vec<ToolPluginTs>,
    commands: Vec<Value>,
    channels: Vec<Value>,
    services: Vec<Value>,
    hooks: Vec<String>,
}

impl SesiPluginTs {
    /// Mulai plugin dengan `node` dari PATH dan batas waktu bawaan.
    pub fn mulai(plugin: &PluginTs, config: &Value) -> Hasil<Self> {
        Self::mulai_dengan(plugin, config, "node", BATAS_WAKTU_PLUGIN_TS)
    }

    pub fn mulai_dengan(
        plugin: &PluginTs,
        config: &Value,
        node: &str,
        batas_waktu: Duration,
    ) -> Hasil<Self> {
        let n = PENCOUNTER_SHIM.fetch_add(1, Ordering::Relaxed);
        let dir_shim = std::env::temp_dir().join(format!(
            "monclaw-plugin-shim-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir_shim);
        fs::create_dir_all(&dir_shim).map_err(|e| e.to_string())?;
        let hasil = Self::spawn(plugin, config, node, batas_waktu, &dir_shim);
        if hasil.is_err() {
            let _ = fs::remove_dir_all(&dir_shim);
        }
        hasil
    }

    fn spawn(
        plugin: &PluginTs,
        config: &Value,
        node: &str,
        batas_waktu: Duration,
        dir_shim: &Path,
    ) -> Hasil<Self> {
        fs::write(dir_shim.join("sdk.mjs"), SHIM_SDK).map_err(|e| e.to_string())?;
        fs::write(dir_shim.join("hooks.mjs"), SHIM_HOOKS).map_err(|e| e.to_string())?;
        fs::write(dir_shim.join("shim.mjs"), SHIM_UTAMA).map_err(|e| e.to_string())?;

        let mut perintah = Command::new(node);
        if plugin.entry_typescript() {
            // Node >= 22.6; sintaks TS yang bisa dihapus saja.
            perintah.arg("--experimental-strip-types");
        }
        perintah
            .arg(dir_shim.join("shim.mjs"))
            .arg(&plugin.entry)
            .env("MONCLAW_PLUGIN_CONFIG", config.to_string())
            .env("MONCLAW_PLUGIN_ID", &plugin.id)
            .env("MONCLAW_PLUGIN_NAME", &plugin.name)
            .env("MONCLAW_PLUGIN_DIR", &plugin.dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if plugin.dir.is_dir() {
            perintah.current_dir(&plugin.dir);
        }
        let mut anak = perintah.spawn().map_err(|e| {
            format!(
                "Jalankan plugin TS \"{}\" dengan {node}: {e} (node terpasang?)",
                plugin.id
            )
        })?;

        let stdin = anak.stdin.take();
        let (pengirim, penerima) = mpsc::channel::<String>();
        if let Some(stdout) = anak.stdout.take() {
            std::thread::spawn(move || {
                for baris in BufReader::new(stdout).lines() {
                    match baris {
                        Ok(b) => {
                            if pengirim.send(b).is_err() {
                                break;
                            }
                        }
                        Err(_) => break,
                    }
                }
            });
        }
        let stderr: Arc<Mutex<Vec<String>>> = Arc::default();
        if let Some(err) = anak.stderr.take() {
            let salinan = stderr.clone();
            std::thread::spawn(move || {
                for baris in BufReader::new(err).lines().map_while(Result::ok) {
                    let mut buf = salinan.lock().unwrap_or_else(|e| e.into_inner());
                    buf.push(baris);
                    if buf.len() > 100 {
                        buf.remove(0);
                    }
                }
            });
        }

        let mut sesi = Self {
            plugin: plugin.clone(),
            anak: Mutex::new(Some(anak)),
            stdin: Mutex::new(stdin),
            penerima: Mutex::new(penerima),
            stderr,
            kunci_panggil: Mutex::new(()),
            id_berikut: AtomicU64::new(1),
            dir_shim: dir_shim.to_path_buf(),
            tools: Vec::new(),
            commands: Vec::new(),
            channels: Vec::new(),
            services: Vec::new(),
            hooks: Vec::new(),
        };

        let baris = sesi.terima(batas_waktu).map_err(|e| {
            format!(
                "Plugin TS \"{}\" gagal mulai: {e}{}",
                plugin.id,
                sesi.petunjuk_ts()
            )
        })?;
        let siap: Value = serde_json::from_str(&baris).map_err(|e| {
            format!("Plugin TS \"{}\" handshake tidak valid: {e}", plugin.id)
        })?;
        if siap.get("type").and_then(Value::as_str) != Some("ready") {
            let galat = siap
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("tanpa pesan");
            return Err(format!(
                "Plugin TS \"{}\" gagal register: {}{}",
                plugin.id,
                potong(galat, 800),
                sesi.petunjuk_ts()
            ));
        }
        sesi.tools = serde_json::from_value(siap["tools"].clone()).unwrap_or_default();
        sesi.commands = siap["commands"].as_array().cloned().unwrap_or_default();
        sesi.channels = siap["channels"].as_array().cloned().unwrap_or_default();
        sesi.services = siap["services"].as_array().cloned().unwrap_or_default();
        sesi.hooks = siap["hooks"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        Ok(sesi)
    }

    fn petunjuk_ts(&self) -> String {
        let ekor = self.ekor_stderr();
        let ts = if self.plugin.entry_typescript() {
            " Entry .ts butuh Node >= 22.6 (--experimental-strip-types, \
             sintaks yang bisa dihapus saja); plugin yang butuh transpilasi \
             penuh harus menunjuk entry hasil build."
        } else {
            ""
        };
        format!("{ts}{ekor}")
    }

    fn ekor_stderr(&self) -> String {
        // Beri thread stderr kesempatan menguras pipa.
        std::thread::sleep(Duration::from_millis(30));
        let buf = self.stderr.lock().unwrap_or_else(|e| e.into_inner());
        if buf.is_empty() {
            String::new()
        } else {
            format!(" stderr: {}", potong(&buf.join("\n"), 500))
        }
    }

    fn terima(&self, batas_waktu: Duration) -> Hasil<String> {
        self.penerima
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .recv_timeout(batas_waktu)
            .map_err(|e| match e {
                mpsc::RecvTimeoutError::Timeout => {
                    format!("melebihi batas waktu {batas_waktu:?} (timeout)")
                }
                mpsc::RecvTimeoutError::Disconnected => {
                    "proses node berhenti sebelum menjawab".to_string()
                }
            })
    }

    fn panggil(&self, method: &str, params: Value, batas_waktu: Duration) -> Hasil<Value> {
        let _penjaga = self.kunci_panggil.lock().unwrap_or_else(|e| e.into_inner());
        let id = self.id_berikut.fetch_add(1, Ordering::Relaxed);
        let pesan = json!({"id": id, "method": method, "params": params}).to_string();
        {
            let mut stdin = self.stdin.lock().unwrap_or_else(|e| e.into_inner());
            let Some(s) = stdin.as_mut() else {
                return Err(format!("Sesi plugin TS \"{}\" sudah ditutup", self.plugin.id));
            };
            writeln!(s, "{pesan}")
                .and_then(|_| s.flush())
                .map_err(|e| format!("Kirim RPC ke plugin \"{}\": {e}", self.plugin.id))?;
        }
        let baris = match self.terima(batas_waktu) {
            Ok(b) => b,
            Err(e) => {
                // Sesi tidak bisa dipercaya lagi sesudah timeout/putus.
                self.bunuh();
                return Err(format!(
                    "Plugin TS \"{}\" {method}: {e}{}",
                    self.plugin.id,
                    self.ekor_stderr()
                ));
            }
        };
        let jawaban: Value = serde_json::from_str(&baris)
            .map_err(|e| format!("Jawaban RPC plugin \"{}\" tidak valid: {e}", self.plugin.id))?;
        if jawaban.get("ok").and_then(Value::as_bool) == Some(true) {
            Ok(jawaban.get("result").cloned().unwrap_or(Value::Null))
        } else {
            let galat = jawaban
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("tanpa pesan");
            Err(format!(
                "Plugin TS \"{}\" {method} gagal: {}",
                self.plugin.id,
                potong(galat, 800)
            ))
        }
    }

    fn bunuh(&self) {
        if let Some(mut anak) = self
            .anak
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = anak.kill();
            let _ = anak.wait();
        }
        *self.stdin.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn plugin(&self) -> &PluginTs {
        &self.plugin
    }
    pub fn tools(&self) -> &[ToolPluginTs] {
        &self.tools
    }
    pub fn commands(&self) -> &[Value] {
        &self.commands
    }
    pub fn channels(&self) -> &[Value] {
        &self.channels
    }

    /// Metadata channel hasil `registerChannel` sesi ini, siap masuk
    /// `RegistriKanalPlugin` (lihat `PemuatPlugin::muat_ts`).
    pub fn metadata_kanal(&self) -> Hasil<Vec<crate::registri_kanal::MetadataKanal>> {
        self.channels
            .iter()
            .map(|c| crate::registri_kanal::MetadataKanal::dari_json(c, &self.plugin.id))
            .collect()
    }
    pub fn services(&self) -> &[Value] {
        &self.services
    }
    pub fn hooks(&self) -> &[String] {
        &self.hooks
    }

    /// Panggil tool terdaftar; hasil mentah JSON dari plugin.
    pub fn jalankan_tool_json(
        &self,
        tool: &str,
        argumen: &Value,
        batas_waktu: Duration,
    ) -> Hasil<Value> {
        self.panggil(
            "invoke_tool",
            json!({"name": tool, "arguments": argumen}),
            batas_waktu,
        )
    }

    /// Panggil tool terdaftar; hasil `{content:[{type:"text",text}]}`
    /// dibuka menjadi teks, string apa adanya, selain itu JSON.
    pub fn jalankan_tool(&self, tool: &str, argumen: &Value) -> Hasil<String> {
        let hasil = self.jalankan_tool_json(tool, argumen, BATAS_WAKTU_PLUGIN_TS)?;
        Ok(teks_hasil_tool(&hasil))
    }

    pub fn jalankan_perintah(&self, perintah: &str, argumen: &Value) -> Hasil<Value> {
        self.panggil(
            "invoke_command",
            json!({"name": perintah, "arguments": argumen}),
            BATAS_WAKTU_PLUGIN_TS,
        )
    }

    /// Picu hook terdaftar untuk `event` (plus hook `"*"`).
    pub fn picu_hook(&self, event: &str, muatan: &Value) -> Hasil<Value> {
        self.panggil(
            "emit_hook",
            json!({"event": event, "payload": muatan}),
            BATAS_WAKTU_PLUGIN_TS,
        )
    }

    /// Tutup sesi: service `stop` dipanggil shim, proses diakhiri.
    pub fn tutup(&self) {
        let _ = self.panggil("shutdown", json!({}), Duration::from_secs(5));
        self.bunuh();
        let _ = fs::remove_dir_all(&self.dir_shim);
    }
}

impl Drop for SesiPluginTs {
    fn drop(&mut self) {
        self.bunuh();
        let _ = fs::remove_dir_all(&self.dir_shim);
    }
}

/// Buka hasil tool gaya OpenClaw menjadi teks.
pub fn teks_hasil_tool(hasil: &Value) -> String {
    if let Some(teks) = hasil.as_str() {
        return teks.to_string();
    }
    if let Some(isi) = hasil.get("content").and_then(Value::as_array) {
        let bagian: Vec<&str> = isi
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .collect();
        if !bagian.is_empty() {
            return bagian.join("\n");
        }
    }
    if let Some(rincian) = hasil.get("details") {
        if let Some(teks) = rincian.as_str() {
            return teks.to_string();
        }
    }
    hasil.to_string()
}

/// Sekali jalan: mulai plugin, panggil satu tool, tutup.
pub fn jalankan_tool_plugin_ts(
    plugin: &PluginTs,
    config: &Value,
    tool: &str,
    argumen: &Value,
) -> Hasil<String> {
    let sesi = SesiPluginTs::mulai(plugin, config)?;
    let hasil = sesi.jalankan_tool(tool, argumen);
    sesi.tutup();
    hasil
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

    fn node_tersedia() -> bool {
        Command::new("node")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    fn versi_node_mayor() -> u32 {
        Command::new("node")
            .arg("--version")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .and_then(|v| {
                v.trim()
                    .trim_start_matches('v')
                    .split('.')
                    .next()
                    .and_then(|m| m.parse().ok())
            })
            .unwrap_or(0)
    }

    #[test]
    fn temukan_plugin_ts_manifest_dan_package() {
        let akar = dir_sementara("plugin-ts-temukan");
        // Gaya manifest openclaw.plugin.json + package.json openclaw field.
        let a = akar.join("tambah");
        fs::create_dir_all(&a).unwrap();
        fs::write(
            a.join("openclaw.plugin.json"),
            r#"{"id":"tambah","name":"Tambah","version":"1.0.0",
                "description":"Penjumlahan","configSchema":{"type":"object"}}"#,
        )
        .unwrap();
        fs::write(
            a.join("package.json"),
            r#"{"name":"tambah","version":"1.0.0","type":"module",
                "openclaw":{"extensions":["./index.js"]}}"#,
        )
        .unwrap();
        fs::write(a.join("index.js"), "export default () => {};").unwrap();
        // Hanya package.json dengan field openclaw, entry .ts.
        let b = akar.join("sapa");
        fs::create_dir_all(b.join("src")).unwrap();
        fs::write(
            b.join("package.json"),
            r#"{"name":"sapa","openclaw":{"extensions":["./src/index.ts"]}}"#,
        )
        .unwrap();
        fs::write(b.join("src/index.ts"), "export default () => {};").unwrap();
        // Bukan plugin dan plugin tanpa entry: dilewati.
        let c = akar.join("bukan");
        fs::create_dir_all(&c).unwrap();
        fs::write(c.join("package.json"), r#"{"name":"bukan"}"#).unwrap();
        let d = akar.join("tanpa-entry");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("openclaw.plugin.json"), r#"{"id":"tanpa-entry"}"#).unwrap();

        let plugins = temukan_plugin_ts(&[akar.clone()]);
        assert_eq!(plugins.len(), 2);
        assert_eq!(plugins[0].id, "sapa"); // subdirektori terurut nama
        assert!(plugins[0].entry_typescript());
        assert_eq!(plugins[1].id, "tambah");
        assert_eq!(plugins[1].entry, a.join("index.js"));
        assert!(plugins[1].config_schema.is_some());
        let _ = fs::remove_dir_all(&akar);
    }

    #[test]
    fn plugin_js_register_tool_ujung_ke_ujung() {
        if !node_tersedia() {
            return; // node tidak ada di mesin ini: lewati, bukan gagal.
        }
        let akar = dir_sementara("plugin-ts-js");
        let dir = akar.join("tambah");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("openclaw.plugin.json"),
            r#"{"id":"tambah","name":"Tambah","version":"1.0.0"}"#,
        )
        .unwrap();
        fs::write(
            dir.join("package.json"),
            r#"{"name":"tambah","type":"module",
                "openclaw":{"extensions":["./index.js"]}}"#,
        )
        .unwrap();
        fs::write(
            dir.join("index.js"),
            r#"
            import { definePluginEntry } from "openclaw/plugin-sdk";
            export default definePluginEntry({
              id: "tambah",
              name: "Tambah",
              register(api) {
                api.registerTool({
                  name: "tambah",
                  description: "Jumlahkan a dan b",
                  parameters: { type: "object", properties: {
                    a: { type: "number" }, b: { type: "number" } } },
                  async execute(_id, params) {
                    return { content: [{ type: "text",
                      text: String(params.a + params.b) }] };
                  },
                });
                api.registerChannel({ id: "kanal-uji", name: "Kanal Uji" });
                api.registerCommand({
                  name: "halo",
                  description: "Sapa",
                  handler: (ctx) => ({ text: `halo ${ctx.args}` }),
                });
                api.registerService({ id: "layanan-uji", start() {}, stop() {} });
                api.on("pesan_masuk", (muatan) => `terima:${muatan.teks}`);
              },
            });
            "#,
        )
        .unwrap();

        let plugins = temukan_plugin_ts(&[akar.clone()]);
        assert_eq!(plugins.len(), 1);
        let sesi = SesiPluginTs::mulai(&plugins[0], &json!({})).unwrap();
        assert_eq!(sesi.tools().len(), 1);
        assert_eq!(sesi.tools()[0].name, "tambah");
        assert_eq!(sesi.channels()[0]["id"], "kanal-uji");
        assert_eq!(sesi.services()[0]["id"], "layanan-uji");
        assert_eq!(sesi.hooks(), ["pesan_masuk"]);
        assert_eq!(
            sesi.jalankan_tool("tambah", &json!({"a": 2, "b": 40})).unwrap(),
            "42"
        );
        assert!(sesi.jalankan_tool("tidak-ada", &json!({})).is_err());
        assert_eq!(
            sesi.jalankan_perintah("halo", &json!({"args": "dunia"})).unwrap()["text"],
            "halo dunia"
        );
        assert_eq!(
            sesi.picu_hook("pesan_masuk", &json!({"teks": "hai"})).unwrap(),
            json!(["terima:hai"])
        );
        sesi.tutup();

        // Sekali jalan lewat helper.
        assert_eq!(
            jalankan_tool_plugin_ts(&plugins[0], &json!({}), "tambah", &json!({"a": 1, "b": 1}))
                .unwrap(),
            "2"
        );
        let _ = fs::remove_dir_all(&akar);
    }

    #[test]
    fn plugin_ts_entry_typescript_strip_types() {
        if !node_tersedia() || versi_node_mayor() < 23 {
            // Strip-types stabil sejak Node 23 (eksperimental 22.6);
            // di node lama jalur ini memang tidak dijanjikan.
            return;
        }
        let akar = dir_sementara("plugin-ts-ts");
        let dir = akar.join("sapa");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("package.json"),
            r#"{"name":"sapa","type":"module",
                "openclaw":{"extensions":["./index.ts"]}}"#,
        )
        .unwrap();
        fs::write(
            dir.join("index.ts"),
            r#"
            interface Params { nama: string }
            export default function register(api: any): void {
              api.registerTool({
                name: "sapa",
                description: "Sapa seseorang",
                parameters: { type: "object", properties: { nama: { type: "string" } } },
                async execute(_id: string, params: Params): Promise<object> {
                  const sapaan: string = `halo ${params.nama}`;
                  return { content: [{ type: "text", text: sapaan }] };
                },
              });
            }
            "#,
        )
        .unwrap();
        let plugins = temukan_plugin_ts(&[akar.clone()]);
        assert_eq!(plugins.len(), 1);
        assert_eq!(
            jalankan_tool_plugin_ts(&plugins[0], &json!({}), "sapa", &json!({"nama": "Emman"}))
                .unwrap(),
            "halo Emman"
        );
        let _ = fs::remove_dir_all(&akar);
    }


    #[test]
    fn plugin_bundled_channel_masuk_registri_lalu_dicabut() {
        if !node_tersedia() {
            return;
        }
        let akar = dir_sementara("plugin-ts-bundled-channel");
        let dir = akar.join("line-uji");
        fs::create_dir_all(&dir).unwrap();
        // Manifest + field package gaya MonClaw bundled (bukan openclaw).
        fs::write(
            dir.join("monclaw.plugin.json"),
            r#"{"id":"line-uji","name":"LINE Uji","channels":["line-uji"]}"#,
        )
        .unwrap();
        fs::write(
            dir.join("package.json"),
            r#"{"name":"line-uji","type":"module",
                "monclaw":{"extensions":["./index.js"]}}"#,
        )
        .unwrap();
        fs::write(
            dir.join("index.js"),
            r#"
            import { defineBundledChannelEntry } from "monclaw/plugin-sdk/channel-entry-contract";
            export default defineBundledChannelEntry({
              id: "line-uji",
              name: "LINE Uji",
              description: "channel uji",
              plugin: { specifier: "./channel-plugin-api.js", exportName: "ujiPlugin" },
              registerFull(api) {
                api.registerHttpRoute({ path: "/uji" });
                api.registerSesuatuYangBelumAda({ name: "nanti" });
              },
            });
            "#,
        )
        .unwrap();

        let plugins = temukan_plugin_ts(&[akar.clone()]);
        assert_eq!(plugins.len(), 1, "manifest monclaw harus terdiscover");
        assert_eq!(plugins[0].id, "line-uji");

        let mut pemuat = crate::registri_kanal::PemuatPlugin::baru();
        let sesi = pemuat.muat_ts(&plugins[0], &json!({})).unwrap();
        let metadata = pemuat.registri.cari("line-uji").unwrap();
        assert_eq!(metadata.name, "LINE Uji");
        assert_eq!(
            metadata.status,
            crate::registri_kanal::StatusKanal::Aktif
        );
        assert_eq!(pemuat.tutup_sesi(&sesi), 1);
        assert!(pemuat.registri.cari("line-uji").is_none());
        let _ = fs::remove_dir_all(&akar);
    }

    #[test]
    fn teks_hasil_tool_membuka_content() {
        assert_eq!(teks_hasil_tool(&json!("langsung")), "langsung");
        assert_eq!(
            teks_hasil_tool(&json!({"content": [
                {"type": "text", "text": "satu"},
                {"type": "image", "data": "x"},
                {"type": "text", "text": "dua"}]})),
            "satu\ndua"
        );
        assert_eq!(teks_hasil_tool(&json!({"x": 1})), r#"{"x":1}"#);
    }
}

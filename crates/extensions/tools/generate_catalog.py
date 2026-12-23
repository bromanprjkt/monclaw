#!/usr/bin/env python3
"""Generate the embedded bundled-extension catalog (src/katalog.rs).

Usage:
    python3 crates/extensions/tools/generate_catalog.py [extensions-dir]

Default extensions dir: ~/workspace/monclaw/extensions
Output: ../src/katalog.rs relative to this script. Deterministic:
entries sorted by name, no timestamps.

Inventory scope: every non-hidden entry directly under extensions/
(directories AND loose files), so the count matches `ls extensions | wc -l`.
Hidden entries (e.g. .npmignore) are excluded.

Primary kind (mutually exclusive), by manifest evidence, in priority order:
  channel  - manifest `channels` non-empty, or category `channels`
  provider - manifest providers/providerNames/modelCatalog/providerCatalogEntry/
             capabilityCatalogEntry, or any contracts key containing "Provider"
             (model, speech, search, embedding, media, decision, ...)
  tool     - contracts.tools non-empty, or toolMetadata present
  other    - everything else, including loose files and dirs without a
             monclaw.plugin.json manifest
Secondary capabilities are preserved in the categories/channels/providers/tools
fields, so e.g. a channel that also ships tools keeps its tool list.
Bundle-manifest metadata is embedded too: manifest `id` (may differ from the
directory name, e.g. kimi-coding -> kimi), display name, description,
enabledByDefault, activation.onStartup, setup env var names (names only,
never values), and contract keys.
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, "..", "src", "katalog.rs")


def load_json(path):
    try:
        with open(path, encoding="utf-8") as fh:
            return json.load(fh)
    except Exception:
        return None


def str_list(value):
    if isinstance(value, list):
        return [v for v in value if isinstance(v, str) and v]
    if isinstance(value, str) and value:
        return [value]
    return []


def entry_of(root, name):
    """Entry path relative to extensions/, '' when there is none."""
    path = os.path.join(root, name)
    if not os.path.isdir(path):
        return name  # loose file: it is its own entry
    pkg = load_json(os.path.join(path, "package.json")) or {}
    for field in ("monclaw", "openclaw"):
        meta = pkg.get(field)
        if isinstance(meta, dict):
            exts = str_list(meta.get("extensions"))
            if exts:
                rel = exts[0].lstrip("./")
                if os.path.isfile(os.path.join(path, rel)):
                    return f"{name}/{rel}"
    for cand in ("index.ts", "index.js", "index.mts", "index.mjs",
                 "src/index.ts", "src/index.js"):
        if os.path.isfile(os.path.join(path, cand)):
            return f"{name}/{cand}"
    return ""


def classify(root, name, manifest):
    if not os.path.isdir(os.path.join(root, name)) or manifest is None:
        return "Other"
    contracts = manifest.get("contracts") or {}
    if not isinstance(contracts, dict):
        contracts = {}
    categories = str_list(manifest.get("categories"))
    if str_list(manifest.get("channels")) or "channels" in categories:
        return "Channel"
    if (str_list(manifest.get("providers"))
            or manifest.get("providerNames")
            or manifest.get("modelCatalog")
            or manifest.get("providerCatalogEntry")
            or manifest.get("capabilityCatalogEntry")
            or any("Provider" in k for k in contracts)):
        return "Provider"
    if str_list(contracts.get("tools")) or manifest.get("toolMetadata"):
        return "Tool"
    return "Other"


def rust_str(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


def rust_slice(items):
    if not items:
        return "&[]"
    return "&[" + ", ".join(rust_str(i) for i in items) + "]"


def main():
    root = os.path.expanduser(sys.argv[1] if len(sys.argv) > 1
                               else "~/workspace/monclaw/extensions")
    names = sorted(e for e in os.listdir(root) if not e.startswith("."))
    rows = []
    counts = {"Provider": 0, "Channel": 0, "Tool": 0, "Other": 0}
    for name in names:
        manifest = load_json(os.path.join(root, name, "monclaw.plugin.json"))
        kind = classify(root, name, manifest)
        counts[kind] += 1
        contracts = (manifest or {}).get("contracts") or {}
        if not isinstance(contracts, dict):
            contracts = {}
        m = manifest or {}
        env_vars = []
        setup = m.get("setup") or {}
        if isinstance(setup, dict):
            for prov in setup.get("providers") or []:
                if isinstance(prov, dict):
                    for var in str_list(prov.get("envVars")):
                        if var not in env_vars:
                            env_vars.append(var)
        activation = m.get("activation") or {}
        rows.append({
            "name": name,
            "id": m.get("id") if isinstance(m.get("id"), str) and m.get("id") else name,
            "kind": kind,
            "entry": entry_of(root, name),
            "manifest": manifest is not None,
            "display_name": m.get("name") if isinstance(m.get("name"), str) else "",
            "description": m.get("description") if isinstance(m.get("description"), str) else "",
            "enabled_by_default": m.get("enabledByDefault") if isinstance(m.get("enabledByDefault"), bool) else None,
            "on_startup": bool(activation.get("onStartup")) if isinstance(activation, dict) else False,
            "categories": str_list(m.get("categories")),
            "channels": str_list(m.get("channels")),
            "providers": str_list(m.get("providers")),
            "tools": str_list(contracts.get("tools")),
            "contracts": sorted(contracts.keys()),
            "env_vars": env_vars,
        })

    lines = [
        "//! Katalog ekstensi bundled yang tertanam (embedded), dihasilkan",
        "//! otomatis dari inventaris `extensions/` MonClaw TS. JANGAN edit",
        "//! tangan; hasilkan ulang dengan:",
        "//!",
        "//! ```text",
        "//! python3 crates/extensions/tools/generate_catalog.py [dir-extensions]",
        "//! ```",
        "//!",
        f"//! Total {len(rows)} entri non-hidden di `extensions/` "
        f"(provider {counts['Provider']}, channel {counts['Channel']}, "
        f"tool {counts['Tool']}, other {counts['Other']}).",
        "//! `other` termasuk berkas lepas non-ekstensi (tsconfig, AGENTS.md,",
        "//! tes lepas) dan direktori tanpa `monclaw.plugin.json`. Aturan",
        "//! klasifikasi lengkap ada di kepala skrip generator dan",
        "//! `docs/GAP-INVENTORY.md`. Katalog ini metadata saja: tercantum di",
        "//! sini TIDAK berarti implementasi Rust-nya ada (lihat GAP-INVENTORY).",
        "",
        "use serde::{Deserialize, Serialize};",
        "",
        "/// Jenis utama satu ekstensi bundled (saling eksklusif).",
        "#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]",
        "#[serde(rename_all = \"lowercase\")]",
        "pub enum JenisEkstensi {",
        "    Provider,",
        "    Channel,",
        "    Tool,",
        "    Other,",
        "}",
        "",
        "impl JenisEkstensi {",
        "    pub fn nama(&self) -> &'static str {",
        "        match self {",
        "            JenisEkstensi::Provider => \"provider\",",
        "            JenisEkstensi::Channel => \"channel\",",
        "            JenisEkstensi::Tool => \"tool\",",
        "            JenisEkstensi::Other => \"other\",",
        "        }",
        "    }",
        "}",
        "",
        "/// Satu baris katalog: nama direktori/berkas di `extensions/`, jenis",
        "/// utama, dan jalur entry relatif terhadap `extensions/` (kosong bila",
        "/// tidak ada entry, mis. direktori pendukung tes). Field manifest",
        "/// (`id`, `display_name`, dst.) kosong/None untuk entri tanpa manifest.",
        "#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]",
        "pub struct EntriKatalog {",
        "    pub name: &'static str,",
        "    /// `id` manifest; bisa beda dari nama direktori (kimi-coding -> kimi).",
        "    pub id: &'static str,",
        "    pub kind: JenisEkstensi,",
        "    pub entry: &'static str,",
        "    /// Punya `monclaw.plugin.json` yang terbaca.",
        "    pub manifest: bool,",
        "    pub display_name: &'static str,",
        "    pub description: &'static str,",
        "    /// `enabledByDefault` manifest; None = tidak dinyatakan.",
        "    pub enabled_by_default: Option<bool>,",
        "    /// `activation.onStartup` manifest.",
        "    pub on_startup: bool,",
        "    pub categories: &'static [&'static str],",
        "    pub channels: &'static [&'static str],",
        "    pub providers: &'static [&'static str],",
        "    pub tools: &'static [&'static str],",
        "    /// Kunci `contracts` manifest (tools, webSearchProviders, ...).",
        "    pub contracts: &'static [&'static str],",
        "    /// Nama variabel env dari `setup.providers[].envVars` (nama saja).",
        "    pub env_vars: &'static [&'static str],",
        "}",
        "",
        "pub const KATALOG_EKSTENSI: &[EntriKatalog] = &[",
    ]
    for r in rows:
        enabled = {True: "Some(true)", False: "Some(false)", None: "None"}[r["enabled_by_default"]]
        lines.append(
            "    EntriKatalog { name: %s, id: %s, kind: JenisEkstensi::%s, entry: %s, "
            "manifest: %s, display_name: %s, description: %s, "
            "enabled_by_default: %s, on_startup: %s, categories: %s, "
            "channels: %s, providers: %s, tools: %s, contracts: %s, env_vars: %s },"
            % (rust_str(r["name"]), rust_str(r["id"]), r["kind"], rust_str(r["entry"]),
               "true" if r["manifest"] else "false",
               rust_str(r["display_name"]), rust_str(r["description"]),
               enabled, "true" if r["on_startup"] else "false",
               rust_slice(r["categories"]), rust_slice(r["channels"]),
               rust_slice(r["providers"]), rust_slice(r["tools"]),
               rust_slice(r["contracts"]), rust_slice(r["env_vars"])))
    lines += [
        "];",
        "",
        "/// Cari entri katalog menurut nama direktori (persis, peka huruf).",
        "pub fn cari_katalog(nama: &str) -> Option<&'static EntriKatalog> {",
        "    KATALOG_EKSTENSI.iter().find(|e| e.name == nama)",
        "}",
        "",
        "/// Cari menurut `id` manifest (atau nama direktori bila sama).",
        "pub fn cari_katalog_id(id: &str) -> Option<&'static EntriKatalog> {",
        "    KATALOG_EKSTENSI.iter().find(|e| e.id == id)",
        "}",
        "",
        "/// Cari menurut id provider/channel/tool yang dideklarasikan entri.",
        "pub fn cari_katalog_kemampuan(id: &str) -> Option<&'static EntriKatalog> {",
        "    KATALOG_EKSTENSI.iter().find(|e| {",
        "        e.providers.contains(&id) || e.channels.contains(&id) || e.tools.contains(&id)",
        "    })",
        "}",
        "",
        "/// Entri yang mendeklarasikan kunci kontrak tertentu, mis.",
        "/// `webSearchProviders` atau `speechProviders`.",
        "pub fn katalog_per_kontrak(kontrak: &str) -> Vec<&'static EntriKatalog> {",
        "    KATALOG_EKSTENSI.iter().filter(|e| e.contracts.contains(&kontrak)).collect()",
        "}",
        "",
        "/// Semua entri berjenis tertentu, urutan katalog (alfabetis).",
        "pub fn katalog_per_jenis(jenis: JenisEkstensi) -> Vec<&'static EntriKatalog> {",
        "    KATALOG_EKSTENSI.iter().filter(|e| e.kind == jenis).collect()",
        "}",
        "",
        "/// (provider, channel, tool, other).",
        "pub fn hitung_katalog() -> (usize, usize, usize, usize) {",
        "    let mut h = (0, 0, 0, 0);",
        "    for e in KATALOG_EKSTENSI {",
        "        match e.kind {",
        "            JenisEkstensi::Provider => h.0 += 1,",
        "            JenisEkstensi::Channel => h.1 += 1,",
        "            JenisEkstensi::Tool => h.2 += 1,",
        "            JenisEkstensi::Other => h.3 += 1,",
        "        }",
        "    }",
        "    h",
        "}",
        "",
        "#[cfg(test)]",
        "mod tests {",
        "    use super::*;",
        "    use std::collections::HashSet;",
        "",
        "    #[test]",
        "    fn katalog_lengkap_198_dan_terhitung() {",
        f"        assert_eq!(KATALOG_EKSTENSI.len(), {len(rows)});",
        f"        assert_eq!(hitung_katalog(), ({counts['Provider']}, {counts['Channel']}, {counts['Tool']}, {counts['Other']}));",
        "        let nama: HashSet<&str> = KATALOG_EKSTENSI.iter().map(|e| e.name).collect();",
        "        assert_eq!(nama.len(), KATALOG_EKSTENSI.len(), \"nama katalog ganda\");",
        "        // Terurut alfabetis supaya diff hasil generate stabil.",
        "        let mut terurut: Vec<&str> = KATALOG_EKSTENSI.iter().map(|e| e.name).collect();",
        "        terurut.sort_unstable();",
        "        assert!(KATALOG_EKSTENSI.iter().map(|e| e.name).eq(terurut));",
        "    }",
        "",
        "    #[test]",
        "    fn katalog_jenis_dan_entry_masuk_akal() {",
        "        for nama in [\"line\", \"mattermost\", \"googlechat\", \"feishu\", \"imessage\"] {",
        "            let e = cari_katalog(nama).unwrap();",
        "            assert_eq!(e.kind, JenisEkstensi::Channel, \"{nama}\");",
        "            assert_eq!(e.entry, format!(\"{nama}/index.ts\"));",
        "            assert!(e.channels.contains(&nama));",
        "        }",
        "        assert_eq!(cari_katalog(\"anthropic\").unwrap().kind, JenisEkstensi::Provider);",
        "        // id manifest bisa beda dari nama direktori; keduanya bisa dicari.",
        "        assert_eq!(cari_katalog(\"kimi-coding\").unwrap().id, \"kimi\");",
        "        assert_eq!(cari_katalog_id(\"kimi\").unwrap().name, \"kimi-coding\");",
        "        assert_eq!(cari_katalog_kemampuan(\"tavily_search\").unwrap().name, \"tavily\");",
        "        assert!(katalog_per_kontrak(\"webSearchProviders\").len() >= 10);",
        "        let anthropic = cari_katalog(\"anthropic\").unwrap();",
        "        assert_eq!(anthropic.display_name, \"Anthropic\");",
        "        assert_eq!(anthropic.enabled_by_default, Some(true));",
        "        assert!(anthropic.on_startup);",
        "        assert!(anthropic.env_vars.contains(&\"ANTHROPIC_API_KEY\"));",
        "        assert_eq!(cari_katalog(\"browser\").unwrap().kind, JenisEkstensi::Tool);",
        "        // Berkas lepas dan direktori tanpa manifest: other, jujur.",
        "        let tsconfig = cari_katalog(\"tsconfig.json\").unwrap();",
        "        assert_eq!(tsconfig.kind, JenisEkstensi::Other);",
        "        assert!(!tsconfig.manifest);",
        "        assert!(!cari_katalog(\"test-support\").unwrap().manifest);",
        "        assert!(cari_katalog(\"tidak-ada\").is_none());",
        "        // Setiap channel katalog mendeklarasikan minimal satu channel id,",
        "        // dan entry-nya menunjuk ke dalam direktorinya sendiri.",
        "        for e in katalog_per_jenis(JenisEkstensi::Channel) {",
        "            assert!(!e.channels.is_empty(), \"{}\", e.name);",
        "            assert!(e.entry.starts_with(&format!(\"{}/\", e.name)), \"{}\", e.name);",
        "        }",
        "    }",
        "}",
        "",
    ]
    with open(OUT, "w", encoding="utf-8") as fh:
        fh.write("\n".join(lines))
    print(f"{len(rows)} entries -> {os.path.normpath(OUT)} counts={counts}")


if __name__ == "__main__":
    main()

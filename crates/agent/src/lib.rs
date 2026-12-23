//! Loop agen: kirim pesan ke provider, jalankan tool yang diminta model,
//! ulangi sampai model menjawab final atau batas iterasi tercapai.
//!
//! Registri tool agen = tool bawaan crate tools + tool ekstensi native
//! (`web_search`, `github_search`, `github_read` dari crate extensions;
//! crate tools tidak bergantung ke extensions, jadi pendaftarannya di
//! sini) + tool plugin/MCP dari config.

pub mod persona;
pub use persona::{
    baca_berkas_bootstrap, prompt_sistem_bawaan, susun_prompt_sistem, BERKAS_BOOTSTRAP,
    TEMPLATE_AGENTS_MD, TEMPLATE_BOOTSTRAP_MD, TEMPLATE_HEARTBEAT_MD, TEMPLATE_IDENTITY_MD,
    TEMPLATE_MEMORY_MD, TEMPLATE_SOUL_MD, TEMPLATE_USER_MD, TEMPLATE_WORKSPACE,
};

use monclaw_core::{Config, Hasil, Memori, PeristiwaTool, Pesan, Sesi};
use monclaw_providers::{buat_provider_dengan_failover, DefinisiTool, Provider};
use monclaw_tools::{KonteksTool, RegistriTool, Tool};
use std::path::PathBuf;

pub struct Agen {
    provider: Box<dyn Provider>,
    model: String,
    tools: RegistriTool,
    ctx: KonteksTool,
    maks_iterasi: usize,
    prompt_sistem: String,
}

pub struct HasilPutaran {
    pub jawaban: String,
    pub iterasi: usize,
    pub tool_dipakai: Vec<String>,
}

impl Agen {
    pub fn dari_config(config: &Config, state_dir: &std::path::Path) -> Hasil<Self> {
        let (provider, model) = buat_provider_dengan_failover(config)?;
        let workspace = config.agents.workspace.as_ref().map(PathBuf::from)
            .unwrap_or_else(|| state_dir.join("workspace"));
        let _ = std::fs::create_dir_all(&workspace);
        // Plugin + MCP + skills dari state/workspace.
        let mut tools = registri_tool_bawaan();
        let dirs_plugin = vec![state_dir.join("plugins"), workspace.join("plugins")];
        // Diagnostik penemuan ekstensi: manifest rusak/ganda tidak lagi
        // hilang diam-diam (pemuat plugin di bawah tetap yang memuat).
        for masalah in monclaw_extensions::temukan_ekstensi(&dirs_plugin).masalah {
            eprintln!("[monclaw] ekstensi {}: {}", masalah.dir.display(), masalah.pesan);
        }
        for plugin in monclaw_extensions::muat_plugin(&dirs_plugin) {
            for t in &plugin.tools {
                tools.daftar(Box::new(ToolPluginDinamis {
                    nama: format!("plugin_{}_{}", plugin.name, t.name),
                    deskripsi: t.description.clone(),
                    skema: t.parameters.clone(),
                    plugin: plugin.clone(),
                    tool_asli: t.name.clone(),
                }));
            }
        }
        // Plugin TS/JS gaya OpenClaw: daftarkan tool-nya (sesi node dibuka
        // sekali untuk daftar tool, tiap panggilan membuka sesi baru).
        for plugin in monclaw_extensions::temukan_plugin_ts(&dirs_plugin) {
            match monclaw_extensions::SesiPluginTs::mulai(&plugin, &serde_json::json!({})) {
                Ok(sesi) => {
                    let daftar = sesi.tools().to_vec();
                    sesi.tutup();
                    for t in daftar {
                        tools.daftar(Box::new(ToolPluginTsDinamis {
                            nama: format!("plugin_{}_{}", plugin.id, t.name),
                            deskripsi: t.description.clone(),
                            skema: if t.parameters.is_null() { serde_json::json!({"type":"object"}) } else { t.parameters.clone() },
                            plugin: plugin.clone(), tool_asli: t.name.clone(),
                        }));
                    }
                }
                Err(e) => eprintln!("[monclaw] plugin TS {} dilewati: {e}", plugin.id),
            }
        }
        for (nama_server, srv) in &config.mcp_servers {
            if let Err(e) = tools.daftar_mcp(nama_server, srv.command.clone()) {
                eprintln!("[monclaw] MCP {nama_server} dilewati: {e}");
            }
        }
        let dirs_skill = vec![state_dir.join("skills"), workspace.join("skills")];
        let skills = monclaw_extensions::muat_skill(&dirs_skill);
        // Persona natural + berkas bootstrap workspace (AGENTS/SOUL/
        // IDENTITY/USER/BOOTSTRAP/MEMORY) + skill, satu penyusun.
        let daftar_skill: Vec<(String, String)> = skills
            .iter()
            .map(|sk| (sk.name.clone(), sk.description.clone()))
            .collect();
        let prompt = susun_prompt_sistem(&workspace, &daftar_skill);
        Ok(Self {
            provider, model,
            tools,
            ctx: KonteksTool {
                workspace,
                exec_enabled: config.tools.exec_enabled,
                exec_timeout_secs: config.tools.exec_timeout_secs,
            },
            maks_iterasi: config.agents.max_iterations.max(1),
            prompt_sistem: prompt,
        })
    }

    pub fn dengan_provider(provider: Box<dyn Provider>, workspace: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&workspace);
        let prompt = susun_prompt_sistem(&workspace, &[]);
        Self {
            provider, model: "mock".into(), tools: registri_tool_bawaan(),
            ctx: KonteksTool { workspace, exec_enabled: true, exec_timeout_secs: 30 },
            maks_iterasi: 10, prompt_sistem: prompt,
        }
    }

    fn definisi_tool(&self) -> Vec<DefinisiTool> {
        self.tools.definisi_mentah().into_iter()
            .map(|(name, description, parameters)| DefinisiTool { name, description, parameters })
            .collect()
    }

    /// Satu putaran percakapan di dalam sesi (sesi dimutasi & pemanggil menyimpan).
    pub fn putaran(&self, sesi: &mut Sesi, masukan: &str) -> Hasil<HasilPutaran> {
        self.putaran_dalam(sesi, masukan, None, None)
    }

    /// Seperti putaran, tapi potongan teks jawaban dialirkan ke on_delta.
    pub fn putaran_stream(&self, sesi: &mut Sesi, masukan: &str,
                          on_delta: &mut dyn FnMut(&str)) -> Hasil<HasilPutaran> {
        self.putaran_dalam(sesi, masukan, Some(on_delta), None)
    }

    /// Seperti putaran, tapi tiap eksekusi tool dilaporkan ke
    /// on_progres (mulai + selesai/gagal + durasi) untuk kartu
    /// aktivitas di kanal pesan.
    pub fn putaran_dengan_progres(&self, sesi: &mut Sesi, masukan: &str,
                                  on_progres: &mut dyn FnMut(&PeristiwaTool))
        -> Hasil<HasilPutaran> {
        self.putaran_dalam(sesi, masukan, None, Some(on_progres))
    }

    fn putaran_dalam(&self, sesi: &mut Sesi, masukan: &str,
                     mut on_delta: Option<&mut dyn FnMut(&str)>,
                     mut on_progres: Option<&mut dyn FnMut(&PeristiwaTool)>)
        -> Hasil<HasilPutaran> {
        if sesi.messages.is_empty() {
            sesi.messages.push(Pesan::sistem(self.prompt_sistem.clone()));
        }
        sesi.messages.push(Pesan::pengguna(masukan));
        let definisi = self.definisi_tool();
        let mut tool_dipakai = vec![];
        for iterasi in 1..=self.maks_iterasi {
            let respons = match on_delta.as_deref_mut() {
                Some(cb) => self.provider.chat_stream(&self.model, &sesi.messages, &definisi, cb)?,
                None => self.provider.chat(&self.model, &sesi.messages, &definisi)?,
            };
            if respons.tool_calls.is_empty() {
                sesi.messages.push(Pesan::asisten(respons.content.clone()));
                return Ok(HasilPutaran { jawaban: respons.content, iterasi, tool_dipakai });
            }
            let mut pesan_asisten = Pesan::asisten(respons.content);
            pesan_asisten.tool_calls = respons.tool_calls.clone();
            sesi.messages.push(pesan_asisten);
            for panggilan in &respons.tool_calls {
                tool_dipakai.push(panggilan.name.clone());
                let ringkasan = ringkasan_tool(&panggilan.name, &panggilan.arguments);
                if let Some(cb) = on_progres.as_deref_mut() {
                    cb(&PeristiwaTool {
                        nama: panggilan.name.clone(),
                        ringkasan: ringkasan.clone(),
                        selesai: false,
                        galat: false,
                        durasi_ms: 0,
                    });
                }
                let mulai = std::time::Instant::now();
                let hasil = self.tools.jalankan(&panggilan.name, &panggilan.arguments, &self.ctx);
                if let Some(cb) = on_progres.as_deref_mut() {
                    cb(&PeristiwaTool {
                        nama: panggilan.name.clone(),
                        ringkasan,
                        selesai: true,
                        galat: hasil.starts_with("Error:"),
                        durasi_ms: mulai.elapsed().as_millis() as u64,
                    });
                }
                sesi.messages.push(Pesan::hasil_tool(&panggilan.id, &panggilan.name, hasil));
            }
        }
        let jawaban = format!("Batas {} iterasi tool tercapai, berhenti.", self.maks_iterasi);
        sesi.messages.push(Pesan::asisten(jawaban.clone()));
        Ok(HasilPutaran { jawaban, iterasi: self.maks_iterasi, tool_dipakai })
    }
}

/// Ringkasan argumen tool untuk kartu aktivitas: perintah untuk exec,
/// jalur untuk read/write, URL/query untuk web, selain itu nilai teks
/// pertama. Dipotong 120 karakter, satu baris.
pub fn ringkasan_tool(nama: &str, argumen: &serde_json::Value) -> String {
    let kunci_utama: &[&str] = match nama {
        "exec" => &["command", "cmd"],
        "read" | "write" | "edit" => &["path", "file", "jalur"],
        "web_fetch" | "browser" => &["url"],
        "web_search" | "github_search" | "search" | "grep" => &["query", "pattern", "q"],
        _ => &["command", "path", "url", "query", "name", "text", "prompt"],
    };
    let mut teks = kunci_utama
        .iter()
        .find_map(|k| argumen.get(k).and_then(|v| v.as_str()))
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            argumen
                .as_object()
                .and_then(|o| o.values().find_map(|v| v.as_str()))
                .unwrap_or("")
                .to_string()
        });
    teks = teks.split_whitespace().collect::<Vec<_>>().join(" ");
    if teks.chars().count() > 120 {
        teks = format!("{}…", teks.chars().take(119).collect::<String>());
    }
    teks
}

/// Sisipkan catatan memori relevan ke masukan (pencarian kata sederhana).
pub fn dengan_memori(memori: &Memori, masukan: &str) -> String {
    let relevan = memori.cari(masukan);
    if relevan.is_empty() { return masukan.into(); }
    let daftar: Vec<String> = relevan.iter().take(5).map(|c| format!("- {}", c.text)).collect();
    format!("{masukan}\n\n[Memori relevan]\n{}", daftar.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use monclaw_providers::ProviderMock;
    fn agen_mock() -> (PathBuf, Agen) {
        // Unik per panggilan: tes berjalan paralel dalam proses sama.
        static URUT: std::sync::atomic::AtomicUsize =
            std::sync::atomic::AtomicUsize::new(0);
        let n = URUT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let d = std::env::temp_dir().join(format!(
            "monclaw-agent-test-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        (d.clone(), Agen::dengan_provider(Box::new(ProviderMock), d))
    }
    #[test]
    fn putaran_biasa_dan_tool() {
        let (d, agen) = agen_mock();
        let mut sesi = Sesi::baru("tes");
        let h = agen.putaran(&mut sesi, "halo").unwrap();
        assert!(h.jawaban.contains("halo"));
        let h2 = agen.putaran(&mut sesi, "pakai tool exec {\"command\":\"echo dari-tool\"}").unwrap();
        assert_eq!(h2.tool_dipakai, vec!["exec".to_string()]);
        assert!(h2.jawaban.contains("dari-tool"), "{}", h2.jawaban);
        let _ = std::fs::remove_dir_all(&d);
    }
#[test]
    fn progres_tool_mulai_dan_selesai() {
        let (_d, agen) = agen_mock();
        let mut sesi = Sesi::baru("progres");
        let mut peristiwa = Vec::new();
        let h = agen
            .putaran_dengan_progres(
                &mut sesi,
                "pakai tool exec {\"command\":\"echo dari-tool\"}",
                &mut |e| peristiwa.push(e.clone()),
            )
            .unwrap();
        assert!(h.jawaban.contains("dari-tool"));
        assert_eq!(peristiwa.len(), 2, "{peristiwa:?}");
        assert_eq!(peristiwa[0].nama, "exec");
        assert_eq!(peristiwa[0].ringkasan, "echo dari-tool");
        assert!(!peristiwa[0].selesai);
        assert!(peristiwa[1].selesai && !peristiwa[1].galat);
        assert_eq!(
            ringkasan_tool("read", &serde_json::json!({"path": "src/main.rs"})),
            "src/main.rs"
        );
        assert!(ringkasan_tool("exec", &serde_json::json!({"command": "x".repeat(200)}))
            .chars()
            .count()
            <= 120);
    }

    #[test]
    fn tool_ekstensi_native_terdaftar() {
        let (d, agen) = agen_mock();
        let nama: Vec<String> = agen.definisi_tool().into_iter().map(|t| t.name).collect();
        for wajib in ["web_search", "github_search", "github_read", "web_fetch"] {
            assert!(nama.contains(&wajib.to_string()), "{wajib} tidak terdaftar: {nama:?}");
        }
        // Galat argumen tanpa jaringan: provider tak dikenal, kueri
        // kosong, owner tak valid — semua ditolak sebelum HTTP.
        let ctx = &agen.ctx;
        assert!(agen.tools.jalankan("web_search",
            &serde_json::json!({"query":"x","provider":"tidak-ada"}), ctx)
            .contains("tidak dikenal"));
        assert!(agen.tools.jalankan("web_search",
            &serde_json::json!({}), ctx).contains("wajib ada"));
        assert!(agen.tools.jalankan("github_search",
            &serde_json::json!({"query":"  "}), ctx).contains("wajib ada"));
        assert!(agen.tools.jalankan("github_read",
            &serde_json::json!({"owner":"../jahat","repo":"x"}), ctx)
            .contains("tidak valid"));
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn memori_disipkan() {
        let d = std::env::temp_dir().join(format!("monclaw-agent-mem-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let m = Memori::baru(&d);
        m.tambah("kopi favorit Emman tanpa gula", vec![]).unwrap();
        assert!(dengan_memori(&m, "kopi").contains("tanpa gula"));
        assert_eq!(dengan_memori(&m, "teh"), "teh");
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// Subagen: jalankan tugas di sesi terpisah dengan agen baru dari config sama,
/// kembalikan jawaban finalnya. Dipakai CLI `subagent` dan tool spawn.
pub fn jalankan_subagen(config: &Config, state_dir: &std::path::Path, tugas: &str)
    -> Hasil<HasilPutaran> {
    let agen = Agen::dari_config(config, state_dir)?;
    let id = format!("subagen-{}", monclaw_core::sekarang_unix());
    let mut sesi = Sesi::baru(&id);
    let hasil = agen.putaran(&mut sesi, tugas)?;
    sesi.simpan(state_dir)?;
    Ok(hasil)
}

/// Registri tool bawaan agen: tool inti crate tools + tool ekstensi
/// native. Dipakai `Agen` dan CLI `monclaw tools`/`capability` supaya
/// daftar yang ditampilkan sama dengan yang benar-benar bisa dipanggil
/// model (plugin/MCP dari config ditambah di `Agen::dari_config`).
pub fn registri_tool_bawaan() -> RegistriTool {
    let mut tools = RegistriTool::bawaan();
    daftar_tool_ekstensi(&mut tools);
    tools
}

/// Daftarkan tool ekstensi native (`web_search`, `github_search`,
/// `github_read`) ke registri yang ada. Nama sama menimpa yang lama,
/// jadi plugin tidak bisa menyamar sebagai tool native ini kecuali
/// didaftarkan sesudahnya secara eksplisit.
pub fn daftar_tool_ekstensi(tools: &mut RegistriTool) {
    tools.daftar(Box::new(ToolWebSearch));
    tools.daftar(Box::new(ToolGithubSearch));
    tools.daftar(Box::new(ToolGithubRead));
}

fn ambil_teks_wajib<'a>(a: &'a serde_json::Value, kunci: &[&str]) -> Hasil<&'a str> {
    for k in kunci {
        if let Some(v) = a.get(k).and_then(|v| v.as_str()) {
            if !v.trim().is_empty() {
                return Ok(v);
            }
        }
    }
    Err(format!("Argumen \"{}\" (string) wajib ada", kunci[0]))
}

fn ambil_teks_opsional<'a>(a: &'a serde_json::Value, kunci: &[&str]) -> Option<&'a str> {
    kunci.iter().find_map(|k| {
        a.get(k)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|v| !v.is_empty())
    })
}

fn ambil_maks(a: &serde_json::Value, bawaan: usize) -> usize {
    ["count", "max_results", "maxResults", "maks"]
        .iter()
        .find_map(|k| a.get(k).and_then(|v| v.as_u64()))
        .map(|v| v as usize)
        .unwrap_or(bawaan)
}

/// Provider pencarian bawaan: argumen eksplisit, lalu
/// `MONCLAW_WEB_SEARCH_PROVIDER`, lalu provider berkunci pertama yang
/// env kuncinya terisi, SearXNG bila `SEARXNG_BASE_URL` terisi, dan
/// terakhir DuckDuckGo (tanpa kunci).
fn penyedia_pencarian_bawaan(
    diminta: Option<&str>,
) -> Hasil<monclaw_extensions::PenyediaPencarian> {
    use monclaw_extensions::PenyediaPencarian as P;
    if let Some(nama) = diminta {
        return P::dari_nama(nama).ok_or_else(|| {
            format!(
                "Provider pencarian \"{nama}\" tidak dikenal (duckduckgo|brave|exa|tavily|firecrawl|searxng)"
            )
        });
    }
    if let Ok(nama) = std::env::var("MONCLAW_WEB_SEARCH_PROVIDER") {
        if !nama.trim().is_empty() {
            return P::dari_nama(&nama).ok_or_else(|| {
                format!("MONCLAW_WEB_SEARCH_PROVIDER \"{nama}\" tidak dikenal (duckduckgo|brave|exa|tavily|firecrawl|searxng)")
            });
        }
    }
    for p in [P::Brave, P::Exa, P::Tavily, P::Firecrawl] {
        if let Some(env) = p.env_kunci() {
            if std::env::var(env).map(|v| !v.trim().is_empty()).unwrap_or(false) {
                return Ok(p);
            }
        }
    }
    if std::env::var("SEARXNG_BASE_URL")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false)
    {
        return Ok(P::Searxng);
    }
    Ok(P::DuckDuckGo)
}

struct ToolWebSearch;
impl Tool for ToolWebSearch {
    fn nama(&self) -> &str { "web_search" }
    fn deskripsi(&self) -> &str {
        "Cari di web (DuckDuckGo tanpa kunci; Brave/Exa/Tavily/Firecrawl/SearXNG \
         bila kunci/env-nya terisi atau provider disebut eksplisit)"
    }
    fn skema(&self) -> serde_json::Value {
        serde_json::json!({"type":"object","properties":{
            "query":{"type":"string"},
            "provider":{"type":"string","enum":["duckduckgo","brave","exa","tavily","firecrawl","searxng"]},
            "count":{"type":"integer","minimum":1,"maximum":20}},
            "required":["query"]})
    }
    fn jalankan(&self, a: &serde_json::Value, _ctx: &KonteksTool) -> Hasil<String> {
        let kueri = ambil_teks_wajib(a, &["query", "q"])?;
        let penyedia = penyedia_pencarian_bawaan(ambil_teks_opsional(a, &["provider"]))?;
        let hasil = monclaw_extensions::cari_web(
            penyedia,
            kueri,
            ambil_maks(a, 5),
            &monclaw_extensions::OpsiPencarian::default(),
        )?;
        if hasil.is_empty() {
            return Ok(format!(
                "Tidak ada hasil {} untuk \"{kueri}\".",
                penyedia.nama()
            ));
        }
        let mut baris = vec![format!("Hasil {} untuk \"{kueri}\":", penyedia.nama())];
        for (i, h) in hasil.iter().enumerate() {
            baris.push(format!("{}. {} — {}", i + 1, h.title, h.url));
            if !h.snippet.is_empty() {
                baris.push(format!("   {}", h.snippet));
            }
        }
        Ok(baris.join("\n"))
    }
}

struct ToolGithubSearch;
impl Tool for ToolGithubSearch {
    fn nama(&self) -> &str { "github_search" }
    fn deskripsi(&self) -> &str {
        "Cari repositori (atau kode, type=code) publik di GitHub; GITHUB_TOKEN opsional"
    }
    fn skema(&self) -> serde_json::Value {
        serde_json::json!({"type":"object","properties":{
            "query":{"type":"string"},
            "type":{"type":"string","enum":["repositories","code"]},
            "count":{"type":"integer","minimum":1,"maximum":30}},
            "required":["query"]})
    }
    fn jalankan(&self, a: &serde_json::Value, _ctx: &KonteksTool) -> Hasil<String> {
        let kueri = ambil_teks_wajib(a, &["query", "q"])?;
        let hasil = monclaw_extensions::github_search(
            kueri,
            ambil_teks_opsional(a, &["type", "jenis"]),
            ambil_maks(a, 5),
            &monclaw_extensions::OpsiGithub::default(),
        )?;
        if hasil.is_empty() {
            return Ok(format!("Tidak ada hasil GitHub untuk \"{kueri}\"."));
        }
        let mut baris = vec![format!("Hasil GitHub untuk \"{kueri}\":")];
        for (i, h) in hasil.iter().enumerate() {
            let bintang = h.stars.map(|s| format!(" ({s} bintang)")).unwrap_or_default();
            let path = if h.path.is_empty() {
                String::new()
            } else {
                format!(" {}", h.path)
            };
            baris.push(format!("{}. {}{path}{bintang} — {}", i + 1, h.full_name, h.url));
            if !h.description.is_empty() {
                baris.push(format!("   {}", h.description));
            }
        }
        Ok(baris.join("\n"))
    }
}

struct ToolGithubRead;
impl Tool for ToolGithubRead {
    fn nama(&self) -> &str { "github_read" }
    fn deskripsi(&self) -> &str {
        "Baca metadata repo GitHub publik, atau isi berkas/direktori repo bila path diisi"
    }
    fn skema(&self) -> serde_json::Value {
        serde_json::json!({"type":"object","properties":{
            "owner":{"type":"string"},
            "repo":{"type":"string"},
            "path":{"type":"string"},
            "ref":{"type":"string"}},
            "required":["owner","repo"]})
    }
    fn jalankan(&self, a: &serde_json::Value, _ctx: &KonteksTool) -> Hasil<String> {
        let owner = ambil_teks_wajib(a, &["owner"])?;
        // Terima juga owner="owner/repo" tanpa repo terpisah.
        let (owner, repo) = match (owner.split_once('/'), ambil_teks_opsional(a, &["repo"])) {
            (Some((o, r)), None) => (o, r),
            _ => (owner, ambil_teks_wajib(a, &["repo"])?),
        };
        monclaw_extensions::github_read(
            owner,
            repo,
            ambil_teks_opsional(a, &["path"]),
            ambil_teks_opsional(a, &["ref"]),
            &monclaw_extensions::OpsiGithub::default(),
        )
    }
}

struct ToolPluginDinamis {
    nama: String,
    deskripsi: String,
    skema: serde_json::Value,
    plugin: monclaw_extensions::Plugin,
    tool_asli: String,
}
impl Tool for ToolPluginDinamis {
    fn nama(&self) -> &str { &self.nama }
    fn deskripsi(&self) -> &str { &self.deskripsi }
    fn skema(&self) -> serde_json::Value { self.skema.clone() }
    fn jalankan(&self, argumen: &serde_json::Value, _ctx: &KonteksTool) -> Hasil<String> {
        monclaw_extensions::jalankan_tool_plugin(&self.plugin, &self.tool_asli, argumen)
    }
}

struct ToolPluginTsDinamis { nama: String, deskripsi: String, skema: serde_json::Value,
    plugin: monclaw_extensions::PluginTs, tool_asli: String }
impl Tool for ToolPluginTsDinamis {
    fn nama(&self) -> &str { &self.nama }
    fn deskripsi(&self) -> &str { &self.deskripsi }
    fn skema(&self) -> serde_json::Value { self.skema.clone() }
    fn jalankan(&self, argumen: &serde_json::Value, _ctx: &KonteksTool) -> Hasil<String> {
        monclaw_extensions::jalankan_tool_plugin_ts(&self.plugin, &serde_json::json!({}), &self.tool_asli, argumen)
    }
}

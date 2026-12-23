//! Loop agen: kirim pesan ke provider, jalankan tool yang diminta model,
//! ulangi sampai model menjawab final atau batas iterasi tercapai.

use monclaw_core::{Config, Hasil, Memori, Pesan, Sesi};
use monclaw_providers::{buat_provider_dengan_failover, DefinisiTool, Provider, ProviderMock};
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
        let mut tools = RegistriTool::bawaan();
        let dirs_plugin = vec![state_dir.join("plugins"), workspace.join("plugins")];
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
        let mut prompt = prompt_sistem_bawaan();
        if !skills.is_empty() {
            prompt.push_str("\n\nSkill tersedia:\n");
            for sk in &skills {
                prompt.push_str(&format!("- {}: {}\n", sk.name, sk.description));
            }
        }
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
        Self {
            provider, model: "mock".into(), tools: RegistriTool::bawaan(),
            ctx: KonteksTool { workspace, exec_enabled: true, exec_timeout_secs: 30 },
            maks_iterasi: 10, prompt_sistem: prompt_sistem_bawaan(),
        }
    }

    fn definisi_tool(&self) -> Vec<DefinisiTool> {
        self.tools.definisi_mentah().into_iter()
            .map(|(name, description, parameters)| DefinisiTool { name, description, parameters })
            .collect()
    }

    /// Satu putaran percakapan di dalam sesi (sesi dimutasi & pemanggil menyimpan).
    pub fn putaran(&self, sesi: &mut Sesi, masukan: &str) -> Hasil<HasilPutaran> {
        self.putaran_dalam(sesi, masukan, None)
    }

    /// Seperti putaran, tapi potongan teks jawaban dialirkan ke on_delta.
    pub fn putaran_stream(&self, sesi: &mut Sesi, masukan: &str,
                          on_delta: &mut dyn FnMut(&str)) -> Hasil<HasilPutaran> {
        self.putaran_dalam(sesi, masukan, Some(on_delta))
    }

    fn putaran_dalam(&self, sesi: &mut Sesi, masukan: &str,
                     mut on_delta: Option<&mut dyn FnMut(&str)>) -> Hasil<HasilPutaran> {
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
                let hasil = self.tools.jalankan(&panggilan.name, &panggilan.arguments, &self.ctx);
                sesi.messages.push(Pesan::hasil_tool(&panggilan.id, &panggilan.name, hasil));
            }
        }
        let jawaban = format!("Batas {} iterasi tool tercapai, berhenti.", self.maks_iterasi);
        sesi.messages.push(Pesan::asisten(jawaban.clone()));
        Ok(HasilPutaran { jawaban, iterasi: self.maks_iterasi, tool_dipakai })
    }
}

pub fn prompt_sistem_bawaan() -> String {
    "Kamu MonClaw, agen AI pribadi. Jawab dalam Bahasa Indonesia kecuali pengguna \
     memakai bahasa lain. Gunakan tool bila perlu memeriksa atau mengubah berkas. \
     Jawab ringkas dan jujur soal batas kemampuanmu.".into()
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
    fn agen_mock() -> (PathBuf, Agen) {
        let d = std::env::temp_dir().join(format!("monclaw-agent-test-{}", std::process::id()));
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

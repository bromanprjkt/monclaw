//! Tool native tambahan (tahap 5): memori workspace, diff teks,
//! workboard, pencarian pengetahuan, dan transfer berkas dalam workspace.
//! Semua state disimpan di `<workspace>/.monclaw/` agar portabel dan
//! tidak menyentuh jalur di luar workspace.

use super::{ambil_str, jalur_dalam_workspace, KonteksTool, Tool};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn dir_state(ctx: &KonteksTool) -> Hasil<PathBuf> {
    let d = ctx.workspace.join(".monclaw");
    fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    Ok(d)
}
fn sekarang() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
fn baca_jsonl(p: &Path) -> Vec<Value> {
    fs::read_to_string(p).unwrap_or_default().lines()
        .filter_map(|l| serde_json::from_str(l).ok()).collect()
}

// --- memory_store / memory_search -------------------------------------------
pub struct MemoryStore;
impl Tool for MemoryStore {
    fn nama(&self) -> &str { "memory_store" }
    fn deskripsi(&self) -> &str { "Simpan catatan memori agen (teks + tag opsional) di workspace" }
    fn skema(&self) -> Value { json!({"type":"object","properties":{"text":{"type":"string"},"tags":{"type":"array","items":{"type":"string"}}},"required":["text"]}) }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let teks = ambil_str(a, "text")?;
        if teks.trim().is_empty() { return Err("text kosong".into()); }
        let tags: Vec<String> = a.get("tags").and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(|v| v.as_str().map(String::from)).collect())
            .unwrap_or_default();
        let p = dir_state(ctx)?.join("memory.jsonl");
        let mut f = fs::OpenOptions::new().create(true).append(true).open(&p)
            .map_err(|e| e.to_string())?;
        writeln!(f, "{}", json!({"ts": sekarang(), "text": teks, "tags": tags}))
            .map_err(|e| e.to_string())?;
        Ok(format!("Memori tersimpan ({} catatan total).", baca_jsonl(&p).len()))
    }
}
pub struct MemorySearch;
impl Tool for MemorySearch {
    fn nama(&self) -> &str { "memory_search" }
    fn deskripsi(&self) -> &str { "Cari catatan memori agen berdasarkan kata kunci/tag" }
    fn skema(&self) -> Value { json!({"type":"object","properties":{"query":{"type":"string"}},"required":["query"]}) }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let q = ambil_str(a, "query")?.to_lowercase();
        let p = ctx.workspace.join(".monclaw/memory.jsonl");
        let hasil: Vec<String> = baca_jsonl(&p).iter().filter(|e| {
            e.to_string().to_lowercase().contains(&q)
        }).map(|e| format!("- {}", e["text"].as_str().unwrap_or(""))).collect();
        if hasil.is_empty() { Ok("Tidak ada memori cocok.".into()) }
        else { Ok(hasil.join("\n")) }
    }
}

// --- diff_text (LCS per baris, unified sederhana) ----------------------------
pub struct DiffText;
impl Tool for DiffText {
    fn nama(&self) -> &str { "diff_text" }
    fn deskripsi(&self) -> &str { "Diff unified dua teks (atau dua berkas workspace via path_a/path_b)" }
    fn skema(&self) -> Value { json!({"type":"object","properties":{"a":{"type":"string"},"b":{"type":"string"},"path_a":{"type":"string"},"path_b":{"type":"string"}}}) }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let ambil = |teks: &str, jalur: &str| -> Hasil<String> {
            if let Some(p) = a.get(jalur).and_then(|v| v.as_str()) {
                fs::read_to_string(jalur_dalam_workspace(ctx, p)?).map_err(|e| e.to_string())
            } else {
                a.get(teks).and_then(|v| v.as_str()).map(String::from)
                    .ok_or_else(|| format!("Argumen \"{teks}\" atau \"{jalur}\" wajib ada"))
            }
        };
        let (ta, tb) = (ambil("a", "path_a")?, ambil("b", "path_b")?);
        Ok(diff_baris(&ta, &tb))
    }
}
pub fn diff_baris(a: &str, b: &str) -> String {
    let la: Vec<&str> = a.lines().collect();
    let lb: Vec<&str> = b.lines().collect();
    // LCS DP; batasi ukuran agar tidak meledak.
    if la.len() > 2000 || lb.len() > 2000 {
        return "Diff ditolak: teks lebih dari 2000 baris.".into();
    }
    let mut dp = vec![vec![0usize; lb.len() + 1]; la.len() + 1];
    for i in (0..la.len()).rev() {
        for j in (0..lb.len()).rev() {
            dp[i][j] = if la[i] == lb[j] { dp[i + 1][j + 1] + 1 }
                else { dp[i + 1][j].max(dp[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, String::from("--- a\n+++ b\n"));
    while i < la.len() && j < lb.len() {
        if la[i] == lb[j] { out.push_str(&format!(" {}\n", la[i])); i += 1; j += 1; }
        else if dp[i + 1][j] >= dp[i][j + 1] { out.push_str(&format!("-{}\n", la[i])); i += 1; }
        else { out.push_str(&format!("+{}\n", lb[j])); j += 1; }
    }
    while i < la.len() { out.push_str(&format!("-{}\n", la[i])); i += 1; }
    while j < lb.len() { out.push_str(&format!("+{}\n", lb[j])); j += 1; }
    out
}

// --- workboard ---------------------------------------------------------------
fn baca_board(ctx: &KonteksTool) -> Hasil<(PathBuf, Vec<Value>)> {
    let p = dir_state(ctx)?.join("workboard.json");
    let isi = fs::read_to_string(&p).unwrap_or_else(|_| "[]".into());
    Ok((p, serde_json::from_str(&isi).unwrap_or_default()))
}
fn tulis_board(p: &Path, v: &[Value]) -> Hasil<()> {
    fs::write(p, serde_json::to_string_pretty(v).unwrap()).map_err(|e| e.to_string())
}
pub struct Workboard;
impl Tool for Workboard {
    fn nama(&self) -> &str { "workboard" }
    fn deskripsi(&self) -> &str { "Papan tugas workspace: action add|list|done|remove, title untuk add, id untuk done/remove" }
    fn skema(&self) -> Value { json!({"type":"object","properties":{"action":{"type":"string","enum":["add","list","done","remove"]},"title":{"type":"string"},"id":{"type":"integer"}},"required":["action"]}) }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let (p, mut board) = baca_board(ctx)?;
        match ambil_str(a, "action")? {
            "add" => {
                let judul = ambil_str(a, "title")?;
                let id = board.iter().filter_map(|t| t["id"].as_u64()).max().unwrap_or(0) + 1;
                board.push(json!({"id": id, "title": judul, "done": false, "ts": sekarang()}));
                tulis_board(&p, &board)?;
                Ok(format!("Tugas #{id} ditambah: {judul}"))
            }
            "list" => {
                if board.is_empty() { return Ok("Workboard kosong.".into()); }
                Ok(board.iter().map(|t| format!("#{} [{}] {}",
                    t["id"], if t["done"].as_bool().unwrap_or(false) { "x" } else { " " },
                    t["title"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n"))
            }
            aksi @ ("done" | "remove") => {
                let id = a.get("id").and_then(|v| v.as_u64())
                    .ok_or("Argumen \"id\" (integer) wajib ada")?;
                if aksi == "done" {
                    let t = board.iter_mut().find(|t| t["id"].as_u64() == Some(id))
                        .ok_or_else(|| format!("Tugas #{id} tidak ditemukan"))?;
                    t["done"] = json!(true);
                } else {
                    let sebelum = board.len();
                    board.retain(|t| t["id"].as_u64() != Some(id));
                    if board.len() == sebelum { return Err(format!("Tugas #{id} tidak ditemukan")); }
                }
                tulis_board(&p, &board)?;
                Ok(format!("Tugas #{id} {}.", if aksi == "done" { "selesai" } else { "dihapus" }))
            }
            lain => Err(format!("action tidak dikenal: {lain}")),
        }
    }
}

// --- knowledge_search ---------------------------------------------------------
pub struct KnowledgeSearch;
impl Tool for KnowledgeSearch {
    fn nama(&self) -> &str { "knowledge_search" }
    fn deskripsi(&self) -> &str { "Cari di dokumen pengetahuan workspace (.md/.txt) + memori agen, berperingkat jumlah kecocokan" }
    fn skema(&self) -> Value { json!({"type":"object","properties":{"query":{"type":"string"}},"required":["query"]}) }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let q = ambil_str(a, "query")?.to_lowercase();
        let kata: Vec<&str> = q.split_whitespace().collect();
        let mut skor: Vec<(usize, String)> = vec![];
        fn jalan(dir: &Path, kata: &[&str], skor: &mut Vec<(usize, String)>, dalam: usize) {
            if dalam > 6 { return; }
            let Ok(entri) = fs::read_dir(dir) else { return };
            for e in entri.flatten() {
                let p = e.path();
                let nama = e.file_name().to_string_lossy().to_string();
                if nama == ".git" || nama == "node_modules" || nama == "target" { continue; }
                if p.is_dir() { jalan(&p, kata, skor, dalam + 1); }
                else if p.extension().map(|x| x == "md" || x == "txt").unwrap_or(false) {
                    if let Ok(isi) = fs::read_to_string(&p) {
                        let rendah = isi.to_lowercase();
                        let n: usize = kata.iter().map(|k| rendah.matches(k).count()).sum();
                        if n > 0 {
                            let cuplikan = isi.lines()
                                .find(|l| kata.iter().any(|k| l.to_lowercase().contains(k)))
                                .unwrap_or("").trim().chars().take(160).collect::<String>();
                            skor.push((n, format!("{} (skor {n}): {cuplikan}", p.display())));
                        }
                    }
                }
            }
        }
        jalan(&ctx.workspace, &kata, &mut skor, 0);
        for e in baca_jsonl(&ctx.workspace.join(".monclaw/memory.jsonl")) {
            let teks = e["text"].as_str().unwrap_or("");
            let n: usize = kata.iter().map(|k| teks.to_lowercase().matches(k).count()).sum();
            if n > 0 { skor.push((n, format!("[memori] (skor {n}): {teks}"))); }
        }
        skor.sort_by(|x, y| y.0.cmp(&x.0));
        if skor.is_empty() { Ok("Tidak ditemukan di pengetahuan workspace.".into()) }
        else { Ok(skor.into_iter().take(10).map(|(_, s)| s).collect::<Vec<_>>().join("\n")) }
    }
}

// --- file_copy / file_move ----------------------------------------------------
pub struct FileTransfer { pub pindah: bool }
impl Tool for FileTransfer {
    fn nama(&self) -> &str { if self.pindah { "file_move" } else { "file_copy" } }
    fn deskripsi(&self) -> &str { "Salin/pindah berkas di dalam workspace (from -> to)" }
    fn skema(&self) -> Value { json!({"type":"object","properties":{"from":{"type":"string"},"to":{"type":"string"}},"required":["from","to"]}) }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let dari = jalur_dalam_workspace(ctx, ambil_str(a, "from")?)?;
        let ke = jalur_dalam_workspace(ctx, ambil_str(a, "to")?)?;
        if !dari.is_file() { return Err(format!("Berkas asal tidak ada: {}", dari.display())); }
        if let Some(induk) = ke.parent() { fs::create_dir_all(induk).map_err(|e| e.to_string())?; }
        if self.pindah {
            fs::rename(&dari, &ke).or_else(|_| {
                fs::copy(&dari, &ke).and_then(|_| fs::remove_file(&dari))
            }).map_err(|e| e.to_string())?;
            Ok(format!("Dipindah: {} -> {}", dari.display(), ke.display()))
        } else {
            let n = fs::copy(&dari, &ke).map_err(|e| e.to_string())?;
            Ok(format!("Disalin {n} byte: {} -> {}", dari.display(), ke.display()))
        }
    }
}

#[cfg(test)]
mod tes {
    use super::*;
    fn ctx() -> (PathBuf, KonteksTool) {
        let d = std::env::temp_dir().join(format!("monclaw-tools-baru-{}-{}",
            std::process::id(), sekarang() * 1000 + (std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH).unwrap().subsec_nanos() % 100000) as u64));
        fs::create_dir_all(&d).unwrap();
        (d.clone(), KonteksTool { workspace: d, exec_enabled: false, exec_timeout_secs: 5 })
    }
    #[test]
    fn memori_simpan_dan_cari() {
        let (_d, c) = ctx();
        MemoryStore.jalankan(&json!({"text":"Emman suka kopi","tags":["preferensi"]}), &c).unwrap();
        MemoryStore.jalankan(&json!({"text":"Rapat besok"}), &c).unwrap();
        let h = MemorySearch.jalankan(&json!({"query":"kopi"}), &c).unwrap();
        assert!(h.contains("Emman suka kopi") && !h.contains("Rapat"));
    }
    #[test]
    fn diff_baris_benar() {
        let d = diff_baris("a\nb\nc", "a\nx\nc\nd");
        assert!(d.contains("-b") && d.contains("+x") && d.contains("+d") && d.contains(" a"));
    }
    #[test]
    fn workboard_alur() {
        let (_d, c) = ctx();
        Workboard.jalankan(&json!({"action":"add","title":"Tulis tes"}), &c).unwrap();
        Workboard.jalankan(&json!({"action":"done","id":1}), &c).unwrap();
        let h = Workboard.jalankan(&json!({"action":"list"}), &c).unwrap();
        assert!(h.contains("[x] Tulis tes"));
        assert!(Workboard.jalankan(&json!({"action":"done","id":99}), &c).is_err());
    }
    #[test]
    fn knowledge_dan_transfer() {
        let (d, c) = ctx();
        fs::write(d.join("catatan.md"), "MonClaw Rust gateway metode\nlain").unwrap();
        let h = KnowledgeSearch.jalankan(&json!({"query":"gateway"}), &c).unwrap();
        assert!(h.contains("catatan.md"));
        FileTransfer { pindah: false }
            .jalankan(&json!({"from":"catatan.md","to":"sub/salinan.md"}), &c).unwrap();
        assert!(d.join("sub/salinan.md").exists());
        FileTransfer { pindah: true }
            .jalankan(&json!({"from":"sub/salinan.md","to":"pindah.md"}), &c).unwrap();
        assert!(d.join("pindah.md").exists() && !d.join("sub/salinan.md").exists());
        // Keluar workspace ditolak.
        assert!(FileTransfer { pindah: false }
            .jalankan(&json!({"from":"catatan.md","to":"../keluar.md"}), &c).is_err());
    }
}

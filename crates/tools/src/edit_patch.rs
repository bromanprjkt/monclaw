//! Tool `edit` (ganti teks persis, wajib unik) dan `apply_patch`
//! (unified diff multi-berkas: ubah/buat/hapus/rename) di workspace.
//!
//! Keduanya menolak jalur di luar workspace — termasuk lewat symlink —
//! dan memvalidasi seluruh perubahan di memori sebelum menulis apa pun,
//! jadi kegagalan di tengah tidak meninggalkan berkas setengah berubah.

use crate::{jalur_dalam_workspace, KonteksTool, Tool};
use monclaw_core::Hasil;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

/// Seperti `jalur_dalam_workspace`, plus penjaga symlink: leluhur
/// terdekat yang sudah ada (atau berkasnya sendiri) harus terkanonikalisasi
/// ke dalam workspace terkanonikalisasi.
fn jalur_aman(ctx: &KonteksTool, jalur: &str) -> Hasil<PathBuf> {
    let p = jalur_dalam_workspace(ctx, jalur)?;
    let Ok(ws) = ctx.workspace.canonicalize() else {
        return Ok(p); // workspace belum ada: penjaga leksikal saja
    };
    let mut cek = p.clone();
    loop {
        if let Ok(canon) = cek.canonicalize() {
            if !canon.starts_with(&ws) {
                return Err(format!(
                    "Jalur di luar workspace ditolak (symlink): {jalur}"));
            }
            break;
        }
        if !cek.pop() { break; }
    }
    Ok(p)
}

fn str_dari<'a>(a: &'a Value, kunci: &[&str]) -> Option<&'a str> {
    kunci.iter().find_map(|k| a.get(k).and_then(Value::as_str))
}

// ---------------------------------------------------------------------------
// edit
// ---------------------------------------------------------------------------

pub struct EditBerkas;

/// Jumlah kemunculan (termasuk tumpang tindih) `jarum` di `jerami`.
fn hitung_kemunculan(jerami: &str, jarum: &str) -> usize {
    if jarum.is_empty() || jerami.len() < jarum.len() { return 0; }
    jerami.as_bytes().windows(jarum.len())
        .filter(|w| *w == jarum.as_bytes()).count()
}

impl Tool for EditBerkas {
    fn nama(&self) -> &str { "edit" }
    fn deskripsi(&self) -> &str {
        "Ganti teks persis di berkas workspace. oldText wajib muncul tepat \
         sekali (tambah konteks bila ambigu), kecuali replaceAll=true. \
         Bisa beberapa edit sekaligus lewat edits:[{oldText,newText}]."
    }
    fn skema(&self) -> Value {
        json!({"type":"object","properties":{
            "path":{"type":"string"},
            "oldText":{"type":"string","description":"Teks lama persis, wajib unik"},
            "newText":{"type":"string","description":"Teks pengganti (boleh kosong)"},
            "edits":{"type":"array","items":{"type":"object","properties":{
                "oldText":{"type":"string"},"newText":{"type":"string"},
                "replaceAll":{"type":"boolean"}},
                "required":["oldText","newText"]}},
            "replaceAll":{"type":"boolean","description":"Ganti semua kemunculan"}
        },"required":["path"]})
    }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let jalur_arg = str_dari(a, &["path", "file"])
            .ok_or("Argumen \"path\" (string) wajib ada")?;
        let jalur = jalur_aman(ctx, jalur_arg)?;
        // Kumpulkan edit: larik `edits` (gaya OpenClaw) atau pasangan tunggal.
        let mut edits: Vec<(String, String, bool)> = Vec::new();
        if let Some(larik) = a.get("edits").and_then(Value::as_array) {
            if larik.is_empty() { return Err("edits kosong".into()); }
            for (i, e) in larik.iter().enumerate() {
                let lama = str_dari(e, &["oldText", "old_text", "old"])
                    .ok_or_else(|| format!("edits[{i}].oldText wajib ada"))?;
                let baru = str_dari(e, &["newText", "new_text", "new"])
                    .ok_or_else(|| format!("edits[{i}].newText wajib ada"))?;
                let semua = e.get("replaceAll").and_then(Value::as_bool)
                    .unwrap_or(false);
                edits.push((lama.into(), baru.into(), semua));
            }
        } else {
            let lama = str_dari(a, &["oldText", "old_text", "old"])
                .ok_or("Argumen \"oldText\" (string) wajib ada")?;
            let baru = str_dari(a, &["newText", "new_text", "new"])
                .ok_or("Argumen \"newText\" (string) wajib ada")?;
            let semua = a.get("replaceAll").or_else(|| a.get("replace_all"))
                .and_then(Value::as_bool).unwrap_or(false);
            edits.push((lama.into(), baru.into(), semua));
        }
        let mut isi = fs::read_to_string(&jalur)
            .map_err(|e| format!("Baca {}: {e}", jalur.display()))?;
        let mut total_ganti = 0usize;
        for (lama, baru, semua) in &edits {
            if lama.is_empty() {
                return Err("oldText tidak boleh kosong".into());
            }
            if lama == baru {
                return Err("oldText dan newText sama; tidak ada yang diubah".into());
            }
            let jumlah = hitung_kemunculan(&isi, lama);
            if jumlah == 0 {
                return Err(format!(
                    "oldText tidak ditemukan di {jalur_arg}: {:?}",
                    lama.chars().take(80).collect::<String>()));
            }
            if jumlah > 1 && !semua {
                return Err(format!(
                    "oldText muncul {jumlah} kali di {jalur_arg}; edit ditolak \
                     agar tidak salah sasaran. Tambahkan konteks di sekitarnya \
                     supaya unik, atau set replaceAll=true."));
            }
            if *semua {
                isi = isi.replace(lama.as_str(), baru.as_str());
                total_ganti += jumlah;
            } else {
                let pos = isi.find(lama.as_str()).unwrap();
                isi.replace_range(pos..pos + lama.len(), baru);
                total_ganti += 1;
            }
        }
        fs::write(&jalur, &isi).map_err(|e| format!("Tulis {}: {e}", jalur.display()))?;
        Ok(format!(
            "Teredit: {} ({} edit, {} penggantian)",
            jalur.display(), edits.len(), total_ganti))
    }
}

// ---------------------------------------------------------------------------
// apply_patch (unified diff)
// ---------------------------------------------------------------------------

pub struct ApplyPatch;

#[derive(Debug, Default)]
struct Hunk {
    lama_mulai: usize,
    lama_jumlah: usize,
    baru_jumlah: usize,
    /// (jenis, isi) dengan jenis ' ' konteks, '-' hapus, '+' tambah.
    baris: Vec<(char, String)>,
    /// Some(true) = sisi baru tanpa newline akhir; Some(false) = dengan.
    tanpa_newline_baru: Option<bool>,
}

#[derive(Debug, Default)]
struct BerkasPatch {
    /// None = /dev/null (berkas dibuat).
    lama: Option<String>,
    /// None = /dev/null (berkas dihapus).
    baru: Option<String>,
    hunks: Vec<Hunk>,
}

/// Jalur dari baris `---`/`+++`: buang timestamp (tab), tanda kutip, dan
/// awalan `a/`/`b/`. `/dev/null` -> None.
fn jalur_patch(sisa: &str) -> Option<String> {
    let mut s = sisa.trim();
    if let Some((depan, _)) = s.split_once('\t') { s = depan.trim(); }
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s = &s[1..s.len() - 1];
    }
    if s == "/dev/null" { return None; }
    let s = s.strip_prefix("a/").or_else(|| s.strip_prefix("b/"))
        .unwrap_or(s);
    let s = s.strip_prefix("./").unwrap_or(s);
    Some(s.to_string())
}

fn parse_kepala_hunk(baris: &str) -> Hasil<Hunk> {
    // @@ -lama[,jumlah] +baru[,jumlah] @@ ...
    let mut hunk = Hunk::default();
    let mut dapat_lama = false;
    let mut dapat_baru = false;
    // Hanya rentang di antara dua "@@"; konteks sesudahnya bisa memuat
    // token berawalan -/+ yang bukan rentang baris.
    let rentang = baris.strip_prefix("@@").unwrap_or(baris);
    let rentang = rentang.split("@@").next().unwrap_or(rentang);
    for token in rentang.split_whitespace() {
        if let Some(sisa) = token.strip_prefix('-') {
            if sisa.is_empty() { continue; }
            let (mulai, jumlah) = match sisa.split_once(',') {
                Some((m, j)) => (m, j),
                None => (sisa, "1"),
            };
            hunk.lama_mulai = mulai.parse()
                .map_err(|_| format!("Kepala hunk tidak valid: {baris}"))?;
            hunk.lama_jumlah = jumlah.parse()
                .map_err(|_| format!("Kepala hunk tidak valid: {baris}"))?;
            dapat_lama = true;
        } else if let Some(sisa) = token.strip_prefix('+') {
            if sisa.is_empty() { continue; }
            let jumlah = match sisa.split_once(',') {
                Some((_, j)) => j,
                None => "1",
            };
            hunk.baru_jumlah = jumlah.parse()
                .map_err(|_| format!("Kepala hunk tidak valid: {baris}"))?;
            dapat_baru = true;
        }
    }
    if !dapat_lama || !dapat_baru {
        return Err(format!("Kepala hunk tidak valid: {baris}"));
    }
    Ok(hunk)
}

fn parse_patch(teks: &str) -> Hasil<Vec<BerkasPatch>> {
    let baris: Vec<&str> = teks.lines().collect();
    let mut hasil: Vec<BerkasPatch> = Vec::new();
    let mut i = 0;
    while i < baris.len() {
        let b = baris[i];
        if b.starts_with("Binary files ") || b.starts_with("GIT binary patch") {
            return Err("apply_patch: patch biner tidak didukung".into());
        }
        if let Some(sisa) = b.strip_prefix("diff --git ") {
            // Jalur cadangan dari "a/x b/y"; ---/+++ di bawah menimpanya.
            let mut berkas = BerkasPatch::default();
            let mut bagian = sisa.split_whitespace();
            if let (Some(x), Some(y)) = (bagian.next(), bagian.next()) {
                berkas.lama = jalur_patch(x);
                berkas.baru = jalur_patch(y);
            }
            hasil.push(berkas);
            i += 1;
            continue;
        }
        if let Some(sisa) = b.strip_prefix("rename from ") {
            hasil.last_mut().map(|f| f.lama = jalur_patch(sisa));
            i += 1;
            continue;
        }
        if let Some(sisa) = b.strip_prefix("rename to ") {
            hasil.last_mut().map(|f| f.baru = jalur_patch(sisa));
            i += 1;
            continue;
        }
        if let Some(sisa) = b.strip_prefix("--- ") {
            // Entri baru bila belum ada entri diff --git yang menunggu,
            // atau entri terakhir sudah punya hunk/jalur lengkap.
            let perlu_baru = match hasil.last() {
                None => true,
                Some(f) => !f.hunks.is_empty(),
            };
            if perlu_baru { hasil.push(BerkasPatch::default()); }
            hasil.last_mut().unwrap().lama = jalur_patch(sisa);
            i += 1;
            let Some(sisa_baru) = baris.get(i).and_then(|l| l.strip_prefix("+++ "))
            else {
                return Err(format!(
                    "apply_patch: baris \"---\" tanpa \"+++\" sesudahnya: {b}"));
            };
            hasil.last_mut().unwrap().baru = jalur_patch(sisa_baru);
            i += 1;
            continue;
        }
        if b.starts_with("@@ ") || b == "@@" {
            let Some(berkas) = hasil.last_mut() else {
                return Err("apply_patch: hunk tanpa berkas (---/+++ atau diff --git)".into());
            };
            let mut hunk = parse_kepala_hunk(b)?;
            i += 1;
            let (mut sisa_lama, mut sisa_baru) = (hunk.lama_jumlah, hunk.baru_jumlah);
            let mut jenis_terakhir = ' ';
            while sisa_lama > 0 || sisa_baru > 0 {
                let Some(&isi) = baris.get(i) else {
                    return Err(format!(
                        "apply_patch: hunk terpotong, kurang {sisa_lama} baris lama \
                         dan {sisa_baru} baris baru"));
                };
                if let Some(penanda) = isi.strip_prefix('\\') {
                    if penanda.trim_start().starts_with("No newline") {
                        hunk.tanpa_newline_baru = Some(jenis_terakhir != '-');
                    }
                    i += 1;
                    continue;
                }
                let (jenis, teks_baris) = if isi.is_empty() {
                    (' ', "") // baris kosong = konteks kosong (diff longgar)
                } else {
                    (isi.chars().next().unwrap(), &isi[1..])
                };
                match jenis {
                    ' ' => {
                        if sisa_lama == 0 || sisa_baru == 0 {
                            return Err("apply_patch: baris konteks melebihi jumlah hunk".into());
                        }
                        sisa_lama -= 1; sisa_baru -= 1;
                    }
                    '-' => {
                        if sisa_lama == 0 {
                            return Err("apply_patch: baris '-' melebihi jumlah hunk".into());
                        }
                        sisa_lama -= 1;
                    }
                    '+' => {
                        if sisa_baru == 0 {
                            return Err("apply_patch: baris '+' melebihi jumlah hunk".into());
                        }
                        sisa_baru -= 1;
                    }
                    lain => return Err(format!(
                        "apply_patch: baris hunk tidak dikenal (awalan {lain:?}): {isi}")),
                }
                jenis_terakhir = jenis;
                hunk.baris.push((jenis, teks_baris.to_string()));
                i += 1;
            }
            // Penanda "\ No newline" bisa muncul setelah hitungan penuh.
            if let Some(penanda) = baris.get(i).and_then(|l| l.strip_prefix('\\')) {
                if penanda.trim_start().starts_with("No newline") {
                    hunk.tanpa_newline_baru = Some(jenis_terakhir != '-');
                    i += 1;
                }
            }
            berkas.hunks.push(hunk);
            continue;
        }
        // Baris metadata git lain (index, mode, similarity, --- pemisah
        // commit, teks bebas di luar hunk) diabaikan.
        i += 1;
    }
    hasil.retain(|f| f.lama.is_some() || f.baru.is_some());
    if hasil.is_empty() {
        return Err("apply_patch: tidak ada berkas di patch (butuh unified diff \
                    dengan ---/+++ atau diff --git)".into());
    }
    Ok(hasil)
}

/// Terapkan hunk ke isi teks. Konteks/baris hapus wajib cocok persis;
/// posisi boleh bergeser dari kepala hunk asal cocok di tepat satu tempat.
fn terapkan_hunks(isi: &str, hunks: &[Hunk], nama: &str) -> Hasil<String> {
    let mut akhir_newline = isi.is_empty() || isi.ends_with('\n');
    let mut baris: Vec<String> = if isi.is_empty() {
        Vec::new()
    } else {
        let mut v: Vec<String> = isi.split('\n').map(String::from).collect();
        if akhir_newline { v.pop(); }
        v
    };
    let mut delta: i64 = 0;
    for hunk in hunks {
        let lama_seq: Vec<&str> = hunk.baris.iter()
            .filter(|(j, _)| *j != '+').map(|(_, t)| t.as_str()).collect();
        let baru_seq: Vec<String> = hunk.baris.iter()
            .filter(|(j, _)| *j != '-').map(|(_, t)| t.clone()).collect();
        let harapan = (if hunk.lama_jumlah == 0 {
            hunk.lama_mulai as i64
        } else {
            hunk.lama_mulai.saturating_sub(1) as i64
        }) + delta;
        let posisi = if lama_seq.is_empty() {
            if harapan < 0 || harapan as usize > baris.len() {
                return Err(format!(
                    "apply_patch {nama}: posisi sisip baris {} di luar berkas \
                     ({} baris)", hunk.lama_mulai, baris.len()));
            }
            harapan as usize
        } else {
            let cocok: Vec<usize> = if lama_seq.len() > baris.len() {
                Vec::new()
            } else {
                (0..=baris.len() - lama_seq.len())
                    .filter(|&p| baris[p..p + lama_seq.len()].iter()
                        .map(String::as_str).eq(lama_seq.iter().copied()))
                    .collect()
            };
            if harapan >= 0 && cocok.contains(&(harapan as usize)) {
                harapan as usize
            } else if cocok.len() == 1 {
                cocok[0]
            } else if cocok.is_empty() {
                return Err(format!(
                    "apply_patch {nama}: konteks hunk (baris {}) tidak cocok \
                     dengan isi berkas, diawali: {:?}",
                    hunk.lama_mulai,
                    lama_seq.first().map(|s| s.chars().take(80).collect::<String>())
                        .unwrap_or_default()));
            } else {
                return Err(format!(
                    "apply_patch {nama}: konteks hunk cocok di {} tempat dan \
                     tidak di posisi kepala hunk (baris {}); patch ambigu",
                    cocok.len(), hunk.lama_mulai));
            }
        };
        delta += baru_seq.len() as i64 - lama_seq.len() as i64;
        baris.splice(posisi..posisi + lama_seq.len(), baru_seq);
        if let Some(tanpa) = hunk.tanpa_newline_baru {
            akhir_newline = !tanpa;
        }
    }
    if baris.is_empty() {
        return Ok(String::new());
    }
    let mut hasil = baris.join("\n");
    if akhir_newline { hasil.push('\n'); }
    Ok(hasil)
}

impl Tool for ApplyPatch {
    fn nama(&self) -> &str { "apply_patch" }
    fn deskripsi(&self) -> &str {
        "Terapkan unified diff (multi-berkas) di workspace: ubah, buat \
         (--- /dev/null), hapus (+++ /dev/null), rename. Konteks wajib \
         cocok persis; semua berkas divalidasi dulu, gagal = tidak ada \
         yang ditulis. Jalur di luar workspace ditolak."
    }
    fn skema(&self) -> Value {
        json!({"type":"object","properties":{
            "patch":{"type":"string","description":"Unified diff lengkap"}
        },"required":["patch"]})
    }
    fn jalankan(&self, a: &Value, ctx: &KonteksTool) -> Hasil<String> {
        let teks = str_dari(a, &["patch", "input", "diff"])
            .ok_or("Argumen \"patch\" (string unified diff) wajib ada")?;
        if teks.trim().is_empty() {
            return Err("apply_patch: patch kosong".into());
        }
        let daftar = parse_patch(teks)?;
        // Rencana: jalur absolut -> Some(isi baru) | None (hapus).
        let mut rencana: BTreeMap<PathBuf, Option<String>> = BTreeMap::new();
        let mut ringkasan: Vec<String> = Vec::new();
        let isi_saat_ini = |rencana: &BTreeMap<PathBuf, Option<String>>,
                            jalur: &PathBuf| -> Hasil<Option<String>> {
            if let Some(isi) = rencana.get(jalur) {
                return Ok(isi.clone());
            }
            if jalur.is_file() {
                fs::read_to_string(jalur)
                    .map(Some)
                    .map_err(|e| format!(
                        "Baca {} (patch hanya untuk berkas teks UTF-8): {e}",
                        jalur.display()))
            } else {
                Ok(None)
            }
        };
        for berkas in &daftar {
            let lama_abs = berkas.lama.as_deref()
                .map(|p| jalur_aman(ctx, p)).transpose()?;
            let baru_abs = berkas.baru.as_deref()
                .map(|p| jalur_aman(ctx, p)).transpose()?;
            match (&lama_abs, &baru_abs) {
                (None, None) => return Err(
                    "apply_patch: berkas tanpa jalur lama maupun baru".into()),
                (None, Some(baru)) => {
                    if isi_saat_ini(&rencana, baru)?.is_some() {
                        return Err(format!(
                            "apply_patch: {} sudah ada, patch membuat berkas baru",
                            berkas.baru.as_deref().unwrap_or("")));
                    }
                    let isi = terapkan_hunks("", &berkas.hunks,
                        berkas.baru.as_deref().unwrap_or(""))?;
                    rencana.insert(baru.clone(), Some(isi));
                    ringkasan.push(format!("create {}",
                        berkas.baru.as_deref().unwrap_or("")));
                }
                (Some(lama), None) => {
                    let isi = isi_saat_ini(&rencana, lama)?.ok_or_else(|| format!(
                        "apply_patch: {} tidak ada, patch menghapusnya",
                        berkas.lama.as_deref().unwrap_or("")))?;
                    if !berkas.hunks.is_empty() {
                        let sisa = terapkan_hunks(&isi, &berkas.hunks,
                            berkas.lama.as_deref().unwrap_or(""))?;
                        if !sisa.is_empty() {
                            return Err(format!(
                                "apply_patch: patch hapus {} menyisakan isi; \
                                 hunk tidak menghapus seluruh berkas",
                                berkas.lama.as_deref().unwrap_or("")));
                        }
                    }
                    rencana.insert(lama.clone(), None);
                    ringkasan.push(format!("delete {}",
                        berkas.lama.as_deref().unwrap_or("")));
                }
                (Some(lama), Some(baru)) => {
                    let isi = isi_saat_ini(&rencana, lama)?.ok_or_else(|| format!(
                        "apply_patch: {} tidak ada",
                        berkas.lama.as_deref().unwrap_or("")))?;
                    if berkas.hunks.is_empty() && lama == baru {
                        return Err(format!(
                            "apply_patch: {} tanpa hunk; tidak ada perubahan",
                            berkas.lama.as_deref().unwrap_or("")));
                    }
                    let hasil = terapkan_hunks(&isi, &berkas.hunks,
                        berkas.lama.as_deref().unwrap_or(""))?;
                    if lama != baru {
                        if isi_saat_ini(&rencana, baru)?.is_some()
                            && !rencana.contains_key(baru)
                        {
                            return Err(format!(
                                "apply_patch: tujuan rename {} sudah ada",
                                berkas.baru.as_deref().unwrap_or("")));
                        }
                        rencana.insert(lama.clone(), None);
                        ringkasan.push(format!("rename {} -> {}",
                            berkas.lama.as_deref().unwrap_or(""),
                            berkas.baru.as_deref().unwrap_or("")));
                    } else {
                        ringkasan.push(format!("modify {}",
                            berkas.baru.as_deref().unwrap_or("")));
                    }
                    rencana.insert(baru.clone(), Some(hasil));
                }
            }
        }
        // Semua valid: baru tulis/hapus.
        for (jalur, isi) in &rencana {
            match isi {
                Some(teks) => {
                    if let Some(induk) = jalur.parent() {
                        fs::create_dir_all(induk).map_err(|e| e.to_string())?;
                    }
                    fs::write(jalur, teks)
                        .map_err(|e| format!("Tulis {}: {e}", jalur.display()))?;
                }
                None => {
                    if jalur.exists() {
                        fs::remove_file(jalur).map_err(|e| {
                            format!("Hapus {}: {e}", jalur.display())
                        })?;
                    }
                }
            }
        }
        Ok(format!("apply_patch: {} berkas\n{}",
            ringkasan.len(), ringkasan.join("\n")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RegistriTool;

    fn ctx(nama: &str) -> (PathBuf, KonteksTool) {
        let d = std::env::temp_dir().join(format!(
            "monclaw-edit-patch-test-{nama}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        (d.clone(), KonteksTool {
            workspace: d, exec_enabled: false, exec_timeout_secs: 5,
        })
    }

    #[test]
    fn edit_unik_ambigu_tidak_ada_dan_replace_all() {
        let (d, c) = ctx("edit");
        fs::write(d.join("a.txt"), "satu dua satu\n").unwrap();
        let r = RegistriTool::bawaan();
        assert!(r.nama_semua().contains(&"edit".to_string()));
        assert!(r.nama_semua().contains(&"apply_patch".to_string()));
        // Ambigu: ditolak, berkas utuh.
        let hasil = r.jalankan("edit", &json!({
            "path": "a.txt", "oldText": "satu", "newText": "SATU"}), &c);
        assert!(hasil.contains("muncul 2 kali"), "{hasil}");
        assert_eq!(fs::read_to_string(d.join("a.txt")).unwrap(), "satu dua satu\n");
        // Tidak ditemukan.
        let hasil = r.jalankan("edit", &json!({
            "path": "a.txt", "oldText": "tiga", "newText": "TIGA"}), &c);
        assert!(hasil.contains("tidak ditemukan"), "{hasil}");
        // Unik dengan konteks.
        let hasil = r.jalankan("edit", &json!({
            "path": "a.txt", "oldText": "dua satu", "newText": "dua SATU"}), &c);
        assert!(hasil.contains("Teredit"), "{hasil}");
        assert_eq!(fs::read_to_string(d.join("a.txt")).unwrap(), "satu dua SATU\n");
        // edits[] multi + replaceAll.
        fs::write(d.join("b.txt"), "x x y\n").unwrap();
        let hasil = r.jalankan("edit", &json!({
            "path": "b.txt",
            "edits": [
                {"oldText": "x", "newText": "z", "replaceAll": true},
                {"oldText": "y", "newText": "w"},
            ]}), &c);
        assert!(hasil.contains("3 penggantian"), "{hasil}");
        assert_eq!(fs::read_to_string(d.join("b.txt")).unwrap(), "z z w\n");
        // Gagal di edit kedua: tidak ada yang ditulis.
        let hasil = r.jalankan("edit", &json!({
            "path": "b.txt",
            "edits": [
                {"oldText": "z z", "newText": "q"},
                {"oldText": "tidak-ada", "newText": "w"},
            ]}), &c);
        assert!(hasil.contains("tidak ditemukan"), "{hasil}");
        assert_eq!(fs::read_to_string(d.join("b.txt")).unwrap(), "z z w\n");
        // Traversal + oldText kosong/sama.
        assert!(r.jalankan("edit", &json!({
            "path": "../luar.txt", "oldText": "a", "newText": "b"}), &c)
            .contains("di luar workspace"));
        assert!(r.jalankan("edit", &json!({
            "path": "a.txt", "oldText": "", "newText": "b"}), &c)
            .contains("tidak boleh kosong"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn patch_ubah_buat_hapus_rename_multi_berkas() {
        let (d, c) = ctx("patch");
        fs::write(d.join("a.txt"), "baris1\nbaris2\nbaris3\n").unwrap();
        fs::write(d.join("hapus.txt"), "pergi\n").unwrap();
        fs::write(d.join("lama.txt"), "isi lama\n").unwrap();
        let r = RegistriTool::bawaan();
        let patch = "\
diff --git a/a.txt b/a.txt
--- a/a.txt
+++ b/a.txt
@@ -1,3 +1,3 @@
 baris1
-baris2
+BARIS DUA
 baris3
diff --git a/sub/baru.txt b/sub/baru.txt
new file mode 100644
--- /dev/null
+++ b/sub/baru.txt
@@ -0,0 +1,2 @@
+halo
+dunia
diff --git a/hapus.txt b/hapus.txt
deleted file mode 100644
--- a/hapus.txt
+++ /dev/null
@@ -1 +0,0 @@
-pergi
diff --git a/lama.txt b/anyar.txt
similarity index 100%
rename from lama.txt
rename to anyar.txt
";
        let hasil = r.jalankan("apply_patch", &json!({"patch": patch}), &c);
        assert!(hasil.contains("4 berkas"), "{hasil}");
        assert!(hasil.contains("modify a.txt"), "{hasil}");
        assert!(hasil.contains("create sub/baru.txt"), "{hasil}");
        assert!(hasil.contains("delete hapus.txt"), "{hasil}");
        assert!(hasil.contains("rename lama.txt -> anyar.txt"), "{hasil}");
        assert_eq!(fs::read_to_string(d.join("a.txt")).unwrap(),
                   "baris1\nBARIS DUA\nbaris3\n");
        assert_eq!(fs::read_to_string(d.join("sub/baru.txt")).unwrap(),
                   "halo\ndunia\n");
        assert!(!d.join("hapus.txt").exists());
        assert!(!d.join("lama.txt").exists());
        assert_eq!(fs::read_to_string(d.join("anyar.txt")).unwrap(), "isi lama\n");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn patch_gagal_tidak_menulis_apa_pun_dan_traversal() {
        let (d, c) = ctx("patch-gagal");
        fs::write(d.join("a.txt"), "tetap\n").unwrap();
        fs::write(d.join("b.txt"), "juga tetap\n").unwrap();
        let r = RegistriTool::bawaan();
        // Berkas pertama valid, kedua konteksnya salah: nol tulisan.
        let patch = "\
--- a/a.txt
+++ b/a.txt
@@ -1 +1 @@
-tetap
+berubah
--- a/b.txt
+++ b/b.txt
@@ -1 +1 @@
-bukan isi b
+berubah
";
        let hasil = r.jalankan("apply_patch", &json!({"patch": patch}), &c);
        assert!(hasil.contains("tidak cocok"), "{hasil}");
        assert_eq!(fs::read_to_string(d.join("a.txt")).unwrap(), "tetap\n");
        assert_eq!(fs::read_to_string(d.join("b.txt")).unwrap(), "juga tetap\n");
        // Traversal lewat ../ dan jalur absolut luar workspace.
        for jahat in ["--- a/../luar.txt\n+++ b/../luar.txt\n@@ -1 +1 @@\n-x\n+y\n",
                      "--- /dev/null\n+++ b/../../luar.txt\n@@ -0,0 +1 @@\n+x\n"] {
            let hasil = r.jalankan("apply_patch", &json!({"patch": jahat}), &c);
            assert!(hasil.contains("di luar workspace"), "{hasil}");
        }
        // Buat berkas yang sudah ada / ubah yang tidak ada / patch kosong.
        let hasil = r.jalankan("apply_patch", &json!({"patch":
            "--- /dev/null\n+++ b/a.txt\n@@ -0,0 +1 @@\n+x\n"}), &c);
        assert!(hasil.contains("sudah ada"), "{hasil}");
        let hasil = r.jalankan("apply_patch", &json!({"patch":
            "--- a/gaib.txt\n+++ b/gaib.txt\n@@ -1 +1 @@\n-x\n+y\n"}), &c);
        assert!(hasil.contains("tidak ada"), "{hasil}");
        assert!(r.jalankan("apply_patch", &json!({"patch": "  "}), &c)
            .contains("kosong"));
        assert!(r.jalankan("apply_patch", &json!({"patch": "bukan diff"}), &c)
            .contains("tidak ada berkas"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn patch_offset_hunk_dan_tanpa_newline() {
        let (d, c) = ctx("patch-offset");
        // Kepala hunk bilang baris 1, konteks uniknya di baris 3: tetap jalan.
        fs::write(d.join("a.txt"), "satu\ndua\ntiga\nempat\n").unwrap();
        let r = RegistriTool::bawaan();
        let hasil = r.jalankan("apply_patch", &json!({"patch":
            "--- a/a.txt\n+++ b/a.txt\n@@ -1,2 +1,2 @@\n tiga\n-empat\n+EMPAT\n"}), &c);
        assert!(hasil.contains("modify a.txt"), "{hasil}");
        assert_eq!(fs::read_to_string(d.join("a.txt")).unwrap(),
                   "satu\ndua\ntiga\nEMPAT\n");
        // \ No newline at end of file dihormati dua arah.
        fs::write(d.join("b.txt"), "tanpa newline").unwrap();
        let hasil = r.jalankan("apply_patch", &json!({"patch":
            "--- a/b.txt\n+++ b/b.txt\n@@ -1 +1 @@\n-tanpa newline\n\
             \\ No newline at end of file\n+dengan newline\n"}), &c);
        assert!(hasil.contains("modify b.txt"), "{hasil}");
        assert_eq!(fs::read_to_string(d.join("b.txt")).unwrap(),
                   "dengan newline\n");
        let hasil = r.jalankan("apply_patch", &json!({"patch":
            "--- a/b.txt\n+++ b/b.txt\n@@ -1 +1 @@\n-dengan newline\n\
             +tanpa lagi\n\\ No newline at end of file\n"}), &c);
        assert!(hasil.contains("modify b.txt"), "{hasil}");
        assert_eq!(fs::read_to_string(d.join("b.txt")).unwrap(), "tanpa lagi");
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_keluar_workspace_ditolak() {
        let (d, c) = ctx("symlink");
        let luar = std::env::temp_dir().join(format!(
            "monclaw-edit-patch-luar-{}", std::process::id()));
        let _ = fs::remove_dir_all(&luar);
        fs::create_dir_all(&luar).unwrap();
        fs::write(luar.join("rahasia.txt"), "rahasia\n").unwrap();
        std::os::unix::fs::symlink(&luar, d.join("tautan")).unwrap();
        let r = RegistriTool::bawaan();
        let hasil = r.jalankan("edit", &json!({
            "path": "tautan/rahasia.txt", "oldText": "rahasia",
            "newText": "bocor"}), &c);
        assert!(hasil.contains("di luar workspace"), "{hasil}");
        let hasil = r.jalankan("apply_patch", &json!({"patch":
            "--- a/tautan/rahasia.txt\n+++ b/tautan/rahasia.txt\n\
             @@ -1 +1 @@\n-rahasia\n+bocor\n"}), &c);
        assert!(hasil.contains("di luar workspace"), "{hasil}");
        assert_eq!(fs::read_to_string(luar.join("rahasia.txt")).unwrap(),
                   "rahasia\n");
        let _ = fs::remove_dir_all(&d);
        let _ = fs::remove_dir_all(&luar);
    }
}

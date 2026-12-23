//! Skill: instruksi Markdown di `SKILL.md` dalam direktori skillnya,
//! dengan frontmatter YAML sederhana:
//!
//! ```markdown
//! ---
//! name: ringkas-artikel
//! description: "Meringkas artikel panjang jadi poin-poin"
//! ---
//! Isi instruksi untuk agen…
//! ```
//!
//! Hanya `name` dan `description` yang dibaca dari frontmatter (nilai
//! boleh berkutip, atau blok lipat `>`/`|`); kunci lain diabaikan.
//! Tanpa frontmatter, nama diambil dari nama direktori dan deskripsi
//! dari baris isi pertama yang berarti.

use monclaw_core::Hasil;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Nama berkas skill di direktori skill.
pub const NAMA_BERKAS_SKILL: &str = "SKILL.md";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    /// Badan Markdown setelah frontmatter (tepi kosong dipangkas).
    pub isi: String,
    /// Direktori skill (induk `SKILL.md`); diisi pemuat.
    #[serde(skip)]
    pub dir: PathBuf,
    /// Jalur berkas `SKILL.md`; diisi pemuat.
    #[serde(skip)]
    pub jalur: PathBuf,
}

/// Muat satu skill dari jalur berkas `SKILL.md`-nya.
pub fn muat_skill_dari_berkas(jalur: &Path) -> Hasil<Skill> {
    let teks = fs::read_to_string(jalur)
        .map_err(|e| format!("Baca skill {}: {e}", jalur.display()))?;
    let dir = jalur.parent().map(Path::to_path_buf).unwrap_or_default();
    let nama_cadangan = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "skill".to_string());
    let (name, description, isi) = urai_skill(&teks, &nama_cadangan);
    Ok(Skill {
        name,
        description,
        isi,
        dir,
        jalur: jalur.to_path_buf(),
    })
}

/// Temukan skill di direktori-direktori yang diberikan.
///
/// Setiap direktori dipindai sebagai induk: subdirektori yang memuat
/// `SKILL.md` menjadi skill. Direktori yang sendirinya memuat `SKILL.md`
/// juga diterima. Berkas yang tidak terbaca dan direktori yang tidak ada
/// dilewati diam-diam. Urutan hasil deterministik (direktori sesuai
/// urutan argumen, subdirektori terurut nama); bila dua skill bernama
/// sama, yang pertama ditemukan menang.
pub fn muat_skill(dirs: &[PathBuf]) -> Vec<Skill> {
    let mut hasil: Vec<Skill> = Vec::new();
    for dir in dirs {
        for jalur in kandidat_skill(dir) {
            if let Ok(skill) = muat_skill_dari_berkas(&jalur) {
                if !hasil.iter().any(|s| s.name == skill.name) {
                    hasil.push(skill);
                }
            }
        }
    }
    hasil
}

fn kandidat_skill(dir: &Path) -> Vec<PathBuf> {
    let mut kandidat = Vec::new();
    let langsung = dir.join(NAMA_BERKAS_SKILL);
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
            let jalur = s.join(NAMA_BERKAS_SKILL);
            if jalur.is_file() {
                kandidat.push(jalur);
            }
        }
    }
    kandidat
}

/// Urai teks `SKILL.md` menjadi (name, description, isi).
fn urai_skill(teks: &str, nama_cadangan: &str) -> (String, String, String) {
    let teks = teks.replace("\r\n", "\n");
    let mut baris: Vec<&str> = teks.lines().collect();

    let mut name = String::new();
    let mut description = String::new();

    if baris.first().map(|b| b.trim()) == Some("---") {
        if let Some(penutup) = baris[1..]
            .iter()
            .position(|b| matches!(b.trim(), "---" | "..."))
            .map(|i| i + 1)
        {
            let depan: Vec<&str> = baris.drain(..=penutup).collect();
            // depan[0] dan depan[terakhir] adalah pagar "---".
            urai_frontmatter(&depan[1..depan.len() - 1], &mut name, &mut description);
        }
    }

    let isi = baris.join("\n").trim().to_string();
    if name.trim().is_empty() {
        name = nama_cadangan.to_string();
    }
    if description.trim().is_empty() {
        description = isi
            .lines()
            .map(|b| b.trim().trim_start_matches('#').trim())
            .find(|b| !b.is_empty())
            .map(|b| potong(b, 200))
            .unwrap_or_default();
    }
    (name.trim().to_string(), description.trim().to_string(), isi)
}

fn urai_frontmatter(baris: &[&str], name: &mut String, description: &mut String) {
    let mut i = 0;
    while i < baris.len() {
        let b = baris[i];
        i += 1;
        // Baris menjorok adalah lanjutan nilai sebelumnya, bukan kunci.
        if b.starts_with(|c| c == ' ' || c == '\t') {
            continue;
        }
        let Some((kunci, nilai)) = b.split_once(':') else {
            continue;
        };
        let kunci = kunci.trim().to_ascii_lowercase();
        if kunci != "name" && kunci != "description" {
            continue;
        }
        let mut nilai = nilai.trim().to_string();
        if matches!(nilai.as_str(), "" | ">" | "|" | ">-" | "|-" | ">+" | "|+") {
            // Nilai blok: baris menjorok berikutnya, digabung spasi.
            let mut bagian: Vec<&str> = Vec::new();
            while i < baris.len()
                && (baris[i].starts_with(|c| c == ' ' || c == '\t')
                    || baris[i].trim().is_empty())
            {
                if !baris[i].trim().is_empty() {
                    bagian.push(baris[i].trim());
                }
                i += 1;
            }
            nilai = bagian.join(" ");
        }
        let nilai = lepas_kutip(&nilai);
        if kunci == "name" {
            *name = nilai;
        } else {
            *description = nilai;
        }
    }
}

fn lepas_kutip(nilai: &str) -> String {
    let v = nilai.trim();
    let bytes = v.as_bytes();
    if v.len() >= 2
        && ((bytes[0] == b'"' && bytes[v.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[v.len() - 1] == b'\''))
    {
        v[1..v.len() - 1].to_string()
    } else {
        v.to_string()
    }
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

    fn tulis_skill(dir: &Path, isi: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join(NAMA_BERKAS_SKILL), isi).unwrap();
    }

    #[test]
    fn urai_skill_frontmatter() {
        let (name, description, isi) = urai_skill(
            "---\nname: ringkas-artikel\ndescription: \"Meringkas artikel: jadi poin\"\nversi: 3\n---\n\n# Ringkas\n\nBaca artikelnya dulu.\n",
            "cadangan",
        );
        assert_eq!(name, "ringkas-artikel");
        assert_eq!(description, "Meringkas artikel: jadi poin");
        assert_eq!(isi, "# Ringkas\n\nBaca artikelnya dulu.");
    }

    #[test]
    fn urai_skill_frontmatter_blok_dan_kutip_tunggal() {
        let (name, description, isi) = urai_skill(
            "---\nname: 'cuaca'\ndescription: >\n  Prakiraan cuaca\n  untuk kota mana pun\n---\nIsi skill.\n",
            "cadangan",
        );
        assert_eq!(name, "cuaca");
        assert_eq!(description, "Prakiraan cuaca untuk kota mana pun");
        assert_eq!(isi, "Isi skill.");
    }

    #[test]
    fn urai_skill_tanpa_frontmatter() {
        let (name, description, isi) =
            urai_skill("# Judul Skill\n\nLakukan sesuatu.\n", "dari-direktori");
        assert_eq!(name, "dari-direktori");
        assert_eq!(description, "Judul Skill");
        assert!(isi.starts_with("# Judul Skill"));
        // Frontmatter tanpa pagar penutup diperlakukan sebagai isi biasa.
        let (name, _, _) = urai_skill("---\nname: x\ntanpa penutup\n", "cadangan");
        assert_eq!(name, "cadangan");
    }

    #[test]
    fn muat_skill_memindai_direktori() {
        let akar = dir_sementara("skill-pindai");
        tulis_skill(
            &akar.join("ringkas"),
            "---\nname: ringkas\ndescription: Meringkas\n---\nIsi ringkas.\n",
        );
        // Tanpa frontmatter: nama dari direktori.
        tulis_skill(&akar.join("polos"), "Instruksi polos.\n");
        fs::create_dir_all(akar.join("kosong")).unwrap();

        let skills = muat_skill(&[akar.clone(), akar.join("tidak-ada")]);
        assert_eq!(skills.len(), 2);
        // Subdirektori terurut nama: polos sebelum ringkas.
        assert_eq!(skills[0].name, "polos");
        assert_eq!(skills[0].description, "Instruksi polos.");
        assert_eq!(skills[1].name, "ringkas");
        assert_eq!(skills[1].isi, "Isi ringkas.");
        assert_eq!(skills[1].dir, akar.join("ringkas"));
        assert_eq!(skills[1].jalur, akar.join("ringkas").join("SKILL.md"));
        let _ = fs::remove_dir_all(&akar);
    }

    #[test]
    fn muat_skill_nama_ganda_yang_pertama_menang() {
        let akar = dir_sementara("skill-ganda");
        tulis_skill(
            &akar.join("satu").join("sama"),
            "---\nname: sama\ndescription: pertama\n---\nSatu.\n",
        );
        tulis_skill(
            &akar.join("dua").join("sama"),
            "---\nname: sama\ndescription: kedua\n---\nDua.\n",
        );
        let skills = muat_skill(&[akar.join("satu"), akar.join("dua")]);
        assert_eq!(skills.len(), 1);
        assert_eq!(skills[0].description, "pertama");
        let _ = fs::remove_dir_all(&akar);
    }
}

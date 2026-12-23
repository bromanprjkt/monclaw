//! Pasang/copot/temukan ekstensi di direktori plugin lokal.
//!
//! Melengkapi penemuan lama ([`crate::muat_plugin`],
//! [`crate::temukan_plugin_ts`]) yang melewati manifest rusak
//! diam-diam: [`temukan_ekstensi`] mengembalikan laporan berisi
//! ekstensi yang ditemukan (perintah native / entry TS / bundel
//! metadata) plus diagnostik untuk yang rusak, ganda, atau tanpa
//! entry — dan ikut memindai tata letak bundel `<dir>/extensions/*`
//! (mis. akar repo MonClaw TS) selain `<dir>` dan `<dir>/*`.
//!
//! [`pasang_ekstensi`] menyalin direktori ekstensi lokal ke
//! `<induk>/<id>` secara aman: id divalidasi, symlink ditolak,
//! `node_modules`/`.git`/`target` serta berkas `.env*` (kredensial
//! tidak boleh ikut terpasang) dilewati, batas berkas/byte,
//! penyalinan lewat direktori staging lalu rename (gagal di tengah
//! tidak meninggalkan instalasi setengah), dan tanda terima
//! `.monclaw-install.json` ditulis. Menimpa instalasi lama hanya
//! dengan `timpa: true`. [`copot_ekstensi`] hanya menghapus direktori
//! yang manifest/tanda terimanya cocok dengan id yang diminta.
//! Tidak ada unduhan jaringan di sini: sumber adalah direktori lokal.

use crate::bundel::{cakupan_native, id_aman, validasi_manifest, StatusNative};
use crate::katalog::{cari_katalog, cari_katalog_id, JenisEkstensi};
use crate::plugin::NAMA_MANIFEST_PLUGIN;
use crate::plugin_ts::NAMA_MANIFEST_OPENCLAW;
use monclaw_core::Hasil;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// Nama berkas tanda terima instalasi di direktori ekstensi terpasang.
pub const NAMA_TANDA_TERIMA: &str = ".monclaw-install.json";

/// Bentuk ekstensi yang ditemukan di disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BentukEkstensi {
    /// Manifest `command` + `tools` (proses anak JSON).
    PerintahNative,
    /// Entry JS/TS gaya OpenClaw/MonClaw (shim node).
    PluginTs,
    /// Manifest bundel metadata saja (tanpa command/entry).
    BundelMetadata,
}

/// Satu ekstensi yang ditemukan/terpasang.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EkstensiDitemukan {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub dir: PathBuf,
    pub bentuk: BentukEkstensi,
    /// Entry JS/TS relatif terhadap `dir`, bila ada.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channels: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<String>,
    /// Jenis katalog bundled bila id/nama dikenal katalog 198.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub jenis_katalog: Option<JenisEkstensi>,
    /// Status native katalog bila dikenal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_native: Option<StatusNative>,
    /// Terpasang lewat [`pasang_ekstensi`] (ada tanda terima cocok).
    pub terpasang: bool,
}

/// Masalah penemuan satu direktori kandidat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MasalahPenemuan {
    pub dir: PathBuf,
    pub pesan: String,
}

/// Laporan [`temukan_ekstensi`]: yang ditemukan + yang bermasalah.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LaporanPenemuan {
    pub ekstensi: Vec<EkstensiDitemukan>,
    pub masalah: Vec<MasalahPenemuan>,
}

/// Temukan ekstensi di direktori-direktori induk yang diberikan.
///
/// Kandidat per direktori: direktori itu sendiri, subdirektorinya,
/// dan subdirektori `extensions/`-nya (tata letak bundel repo TS).
/// Direktori tanpa manifest/`package.json` berfield plugin diabaikan
/// diam-diam (bukan ekstensi); yang berniat jadi ekstensi tapi rusak
/// (JSON tidak valid, id tidak aman, entry dinyatakan tapi tidak ada,
/// id ganda) masuk `masalah`. Id ganda: yang pertama menang, sesuai
/// urutan direktori argumen lalu nama subdirektori.
pub fn temukan_ekstensi(dirs: &[PathBuf]) -> LaporanPenemuan {
    let mut laporan = LaporanPenemuan::default();
    let mut dir_terlihat: Vec<PathBuf> = Vec::new();
    for dir in dirs {
        for kandidat in kandidat_dir(dir) {
            let kunci = fs::canonicalize(&kandidat).unwrap_or_else(|_| kandidat.clone());
            if dir_terlihat.contains(&kunci) {
                continue;
            }
            dir_terlihat.push(kunci);
            match baca_ekstensi_dir(&kandidat) {
                Ok(Some(ekstensi)) => {
                    if laporan.ekstensi.iter().any(|e| e.id == ekstensi.id) {
                        laporan.masalah.push(MasalahPenemuan {
                            dir: kandidat,
                            pesan: format!(
                                "id ekstensi \"{}\" ganda; yang pertama ditemukan menang",
                                ekstensi.id
                            ),
                        });
                    } else {
                        laporan.ekstensi.push(ekstensi);
                    }
                }
                Ok(None) => {}
                Err(pesan) => laporan.masalah.push(MasalahPenemuan {
                    dir: kandidat,
                    pesan,
                }),
            }
        }
    }
    laporan
}

fn kandidat_dir(dir: &Path) -> Vec<PathBuf> {
    let mut kandidat = vec![dir.to_path_buf()];
    let mut tambah_sub = |induk: &Path| {
        if let Ok(entri) = fs::read_dir(induk) {
            let mut sub: Vec<PathBuf> = entri
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect();
            sub.sort();
            kandidat.extend(sub);
        }
    };
    tambah_sub(dir);
    let bundel = dir.join("extensions");
    if bundel.is_dir() {
        tambah_sub(&bundel);
    }
    kandidat
}

fn baca_json(jalur: &Path) -> Hasil<Option<Value>> {
    if !jalur.is_file() {
        return Ok(None);
    }
    let isi = fs::read_to_string(jalur)
        .map_err(|e| format!("Baca {}: {e}", jalur.display()))?;
    serde_json::from_str(&isi)
        .map(Some)
        .map_err(|e| format!("{} tidak valid: {e}", jalur.display()))
}

fn daftar_string(nilai: Option<&Value>) -> Vec<String> {
    match nilai {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        Some(Value::String(s)) => vec![s.clone()],
        _ => Vec::new(),
    }
}

fn teks(nilai: &Value, kunci: &str) -> Option<String> {
    nilai
        .get(kunci)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Baca satu direktori ekstensi. `Ok(None)` = bukan ekstensi.
pub fn baca_ekstensi_dir(dir: &Path) -> Hasil<Option<EkstensiDitemukan>> {
    if !dir.is_dir() {
        return Ok(None);
    }
    let jalur_manifest = [NAMA_MANIFEST_PLUGIN, NAMA_MANIFEST_OPENCLAW]
        .iter()
        .map(|n| dir.join(n))
        .find(|j| j.is_file());
    let manifest = match &jalur_manifest {
        Some(j) => baca_json(j)?,
        None => None,
    };
    let paket = baca_json(&dir.join("package.json"))?;
    let field_paket = paket.as_ref().and_then(|p| {
        p.get("monclaw")
            .cloned()
            .or_else(|| p.get("openclaw").cloned())
    });
    // Field monclaw/openclaw di package.json akar workspace adalah
    // konfigurasi, bukan plugin: hanya hitung bila ia mendeklarasikan
    // entry/extensions (string, array, atau objek ber-entry).
    let field_plugin = match &field_paket {
        Some(Value::String(_)) | Some(Value::Array(_)) => true,
        Some(Value::Object(o)) => {
            o.contains_key("extensions") || o.contains_key("entry") || o.contains_key("main")
        }
        _ => false,
    };
    if manifest.is_none() && !field_plugin {
        return Ok(None);
    }
    let kosong = json!({});
    let m = manifest.as_ref().unwrap_or(&kosong);
    let nama_dir = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let id = teks(m, "id")
        .or_else(|| teks(m, "name"))
        .or_else(|| paket.as_ref().and_then(|p| teks(p, "name")))
        .unwrap_or_else(|| nama_dir.clone());
    if !id_aman(&id) {
        return Err(format!(
            "id ekstensi \"{id}\" tidak aman (pakai [a-z0-9._-])"
        ));
    }
    if let Some(manifest) = &manifest {
        // Manifest perintah native lama memakai name+command tanpa id;
        // validasi penuh hanya bila id memang dinyatakan.
        if manifest.get("id").is_some() {
            let masalah = validasi_manifest(manifest);
            if !masalah.is_empty() {
                return Err(format!("manifest tidak valid: {}", masalah.join("; ")));
            }
        }
    }

    let command = daftar_string(m.get("command"));
    let tools_manifest: Vec<String> = m
        .get("tools")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|t| t.get("name").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let tools_kontrak = daftar_string(m.pointer("/contracts/tools"));
    let tools = if tools_manifest.is_empty() {
        tools_kontrak
    } else {
        tools_manifest
    };

    // Calon entry: manifest, field package, main package, index bawaan.
    let mut calon: Vec<String> = Vec::new();
    for sumber in [Some(m), field_paket.as_ref(), paket.as_ref()] {
        let Some(sumber) = sumber else { continue };
        for kunci in ["entry", "main", "extensions"] {
            calon.extend(daftar_string(sumber.get(kunci)));
        }
    }
    let entry_dinyatakan = !calon.is_empty();
    for bawaan in ["index.ts", "index.js", "index.mts", "index.mjs", "src/index.ts", "src/index.js"] {
        calon.push(bawaan.to_string());
    }
    let entry = calon
        .iter()
        .map(PathBuf::from)
        .find(|rel| dir.join(rel).is_file());

    let bentuk = if !command.is_empty() {
        BentukEkstensi::PerintahNative
    } else if entry.is_some() {
        BentukEkstensi::PluginTs
    } else if entry_dinyatakan {
        return Err(format!(
            "entry ekstensi \"{id}\" dinyatakan ({}) tapi berkasnya tidak ada",
            calon[0]
        ));
    } else {
        BentukEkstensi::BundelMetadata
    };

    let entri_katalog = cari_katalog_id(&id).or_else(|| cari_katalog(&nama_dir));
    let tanda = baca_json(&dir.join(NAMA_TANDA_TERIMA)).ok().flatten();
    let terpasang = tanda
        .as_ref()
        .and_then(|t| teks(t, "id"))
        .map(|t| t == id)
        .unwrap_or(false);

    Ok(Some(EkstensiDitemukan {
        name: teks(m, "name")
            .or_else(|| paket.as_ref().and_then(|p| teks(p, "name")))
            .unwrap_or_else(|| id.clone()),
        version: teks(m, "version")
            .or_else(|| paket.as_ref().and_then(|p| teks(p, "version")))
            .unwrap_or_default(),
        description: teks(m, "description")
            .or_else(|| paket.as_ref().and_then(|p| teks(p, "description")))
            .unwrap_or_default(),
        id,
        dir: dir.to_path_buf(),
        bentuk,
        entry,
        tools,
        channels: daftar_string(m.get("channels")),
        providers: daftar_string(m.get("providers")),
        jenis_katalog: entri_katalog.map(|e| e.kind),
        status_native: entri_katalog.and_then(|e| cakupan_native(e.name)).map(|c| c.status),
        terpasang,
    }))
}

/// Opsi [`pasang_ekstensi`].
#[derive(Debug, Clone)]
pub struct OpsiPasang {
    /// Timpa instalasi lama dengan id sama.
    pub timpa: bool,
    pub maks_berkas: usize,
    pub maks_byte: u64,
}

impl Default for OpsiPasang {
    fn default() -> Self {
        Self {
            timpa: false,
            maks_berkas: 2_000,
            maks_byte: 64 * 1024 * 1024,
        }
    }
}

/// Hasil pemasangan: ekstensi + statistik penyalinan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HasilPasang {
    pub ekstensi: EkstensiDitemukan,
    pub berkas_disalin: usize,
    pub byte_disalin: u64,
    pub menimpa: bool,
}

const DIR_DILEWATI: &[&str] = &["node_modules", ".git", "target", ".monclaw-staging"];

/// Pasang ekstensi dari direktori lokal `sumber` ke `<induk>/<id>`.
pub fn pasang_ekstensi(
    sumber: &Path,
    induk: &Path,
    opsi: &OpsiPasang,
) -> Hasil<HasilPasang> {
    let ekstensi = baca_ekstensi_dir(sumber)?
        .ok_or_else(|| format!("{} bukan direktori ekstensi (tanpa manifest)", sumber.display()))?;
    let tujuan = induk.join(&ekstensi.id);
    let sumber_kanon = fs::canonicalize(sumber).unwrap_or_else(|_| sumber.to_path_buf());
    if let Ok(tujuan_kanon) = fs::canonicalize(&tujuan) {
        if tujuan_kanon == sumber_kanon {
            return Err(format!("Ekstensi \"{}\" sudah terpasang di tempatnya", ekstensi.id));
        }
    }
    let menimpa = tujuan.exists();
    if menimpa && !opsi.timpa {
        return Err(format!(
            "Ekstensi \"{}\" sudah ada di {}; pakai timpa untuk mengganti",
            ekstensi.id,
            tujuan.display()
        ));
    }
    fs::create_dir_all(induk).map_err(|e| format!("Buat {}: {e}", induk.display()))?;
    let staging = induk.join(format!(".monclaw-staging-{}-{}", ekstensi.id, std::process::id()));
    let _ = fs::remove_dir_all(&staging);
    let hasil_salin = salin_direktori(sumber, &staging, opsi).and_then(|(berkas, byte)| {
        let tanda = json!({
            "id": ekstensi.id,
            "version": ekstensi.version,
            "bentuk": ekstensi.bentuk,
            "berkas": berkas,
            "byte": byte,
        });
        fs::write(
            staging.join(NAMA_TANDA_TERIMA),
            serde_json::to_string_pretty(&tanda).unwrap_or_default() + "\n",
        )
        .map_err(|e| format!("Tulis tanda terima: {e}"))?;
        Ok((berkas, byte))
    });
    let (berkas, byte) = match hasil_salin {
        Ok(v) => v,
        Err(e) => {
            let _ = fs::remove_dir_all(&staging);
            return Err(e);
        }
    };

    // Tukar staging -> tujuan; instalasi lama disimpan sampai tukar berhasil.
    let cadangan = induk.join(format!(".monclaw-cadangan-{}-{}", ekstensi.id, std::process::id()));
    let _ = fs::remove_dir_all(&cadangan);
    if menimpa {
        fs::rename(&tujuan, &cadangan)
            .map_err(|e| format!("Geser instalasi lama {}: {e}", tujuan.display()))?;
    }
    match fs::rename(&staging, &tujuan) {
        Ok(()) => {
            let _ = fs::remove_dir_all(&cadangan);
        }
        Err(e) => {
            if menimpa {
                let _ = fs::rename(&cadangan, &tujuan);
            }
            let _ = fs::remove_dir_all(&staging);
            return Err(format!("Pasang ke {}: {e}", tujuan.display()));
        }
    }

    let terpasang = baca_ekstensi_dir(&tujuan)?
        .ok_or_else(|| format!("Ekstensi terpasang {} tidak terbaca ulang", tujuan.display()))?;
    Ok(HasilPasang {
        ekstensi: terpasang,
        berkas_disalin: berkas,
        byte_disalin: byte,
        menimpa,
    })
}

fn salin_direktori(sumber: &Path, tujuan: &Path, opsi: &OpsiPasang) -> Hasil<(usize, u64)> {
    fs::create_dir_all(tujuan).map_err(|e| format!("Buat {}: {e}", tujuan.display()))?;
    let mut berkas = 0usize;
    let mut byte = 0u64;
    let mut tumpukan = vec![(sumber.to_path_buf(), tujuan.to_path_buf())];
    while let Some((dari, ke)) = tumpukan.pop() {
        let mut entri: Vec<PathBuf> = fs::read_dir(&dari)
            .map_err(|e| format!("Baca {}: {e}", dari.display()))?
            .flatten()
            .map(|e| e.path())
            .collect();
        entri.sort();
        for jalur in entri {
            let nama = jalur
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let meta = fs::symlink_metadata(&jalur)
                .map_err(|e| format!("Periksa {}: {e}", jalur.display()))?;
            if meta.file_type().is_symlink() {
                return Err(format!(
                    "Symlink ditolak saat memasang ekstensi: {}",
                    jalur.display()
                ));
            }
            // Kredensial dan catatan instalasi lama tidak pernah ikut
            // tersalin (sejalan penyalin paket CLI).
            if nama == ".env"
                || nama.starts_with(".env.")
                || nama == ".monclaw-source.json"
            {
                continue;
            }
            if meta.is_dir() {
                if DIR_DILEWATI.contains(&nama.as_str()) {
                    continue;
                }
                let sub = ke.join(&nama);
                fs::create_dir_all(&sub)
                    .map_err(|e| format!("Buat {}: {e}", sub.display()))?;
                tumpukan.push((jalur, sub));
            } else if meta.is_file() {
                berkas += 1;
                byte += meta.len();
                if berkas > opsi.maks_berkas || byte > opsi.maks_byte {
                    return Err(format!(
                        "Ekstensi melebihi batas pasang ({} berkas / {} byte)",
                        opsi.maks_berkas, opsi.maks_byte
                    ));
                }
                fs::copy(&jalur, ke.join(&nama))
                    .map_err(|e| format!("Salin {}: {e}", jalur.display()))?;
            }
        }
    }
    Ok((berkas, byte))
}

/// Copot ekstensi `<induk>/<id>`. Hanya menghapus bila direktori itu
/// benar ekstensi ber-id sama (manifest/tanda terima cocok), supaya
/// id salah ketik tidak menghapus direktori sembarang.
pub fn copot_ekstensi(induk: &Path, id: &str) -> Hasil<EkstensiDitemukan> {
    if !id_aman(id) {
        return Err(format!("id ekstensi \"{id}\" tidak aman"));
    }
    let dir = induk.join(id);
    if !dir.is_dir() {
        return Err(format!("Ekstensi \"{id}\" tidak terpasang di {}", induk.display()));
    }
    let ekstensi = baca_ekstensi_dir(&dir)?
        .ok_or_else(|| format!("{} bukan direktori ekstensi; tidak dihapus", dir.display()))?;
    if ekstensi.id != id {
        return Err(format!(
            "Direktori {} ber-id \"{}\", bukan \"{id}\"; tidak dihapus",
            dir.display(),
            ekstensi.id
        ));
    }
    fs::remove_dir_all(&dir).map_err(|e| format!("Hapus {}: {e}", dir.display()))?;
    Ok(ekstensi)
}

/// Daftar ekstensi terpasang di satu direktori induk (dengan diagnostik).
pub fn daftar_terpasang(induk: &Path) -> LaporanPenemuan {
    temukan_ekstensi(&[induk.to_path_buf()])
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

    fn buat_ekstensi_ts(dir: &Path, id: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(
            dir.join("monclaw.plugin.json"),
            format!(r#"{{"id":"{id}","name":"{id}","version":"1.0.0","channels":["{id}"]}}"#),
        )
        .unwrap();
        fs::write(
            dir.join("package.json"),
            format!(r#"{{"name":"{id}","type":"module","monclaw":{{"extensions":["./index.js"]}}}}"#),
        )
        .unwrap();
        fs::write(dir.join("index.js"), "export default () => {};").unwrap();
    }

    #[test]
    fn temukan_dengan_diagnostik_dan_tata_letak_bundel() {
        let akar = dir_sementara("pasang-temukan");
        buat_ekstensi_ts(&akar.join("plugins/line"), "line");
        // Manifest rusak: masuk masalah, bukan hilang diam-diam.
        let rusak = akar.join("plugins/rusak");
        fs::create_dir_all(&rusak).unwrap();
        fs::write(rusak.join("monclaw.plugin.json"), "{bukan json").unwrap();
        // Entry dinyatakan tapi tidak ada.
        let tanpa = akar.join("plugins/tanpa-entry");
        fs::create_dir_all(&tanpa).unwrap();
        fs::write(
            tanpa.join("package.json"),
            r#"{"name":"tanpa-entry","monclaw":{"extensions":["./hilang.js"]}}"#,
        )
        .unwrap();
        // Bundel metadata + tata letak <dir>/extensions/*
        let bundel = akar.join("repo/extensions/telegram");
        fs::create_dir_all(&bundel).unwrap();
        fs::write(
            bundel.join("monclaw.plugin.json"),
            r#"{"id":"telegram","name":"Telegram","channels":["telegram"]}"#,
        )
        .unwrap();
        // Id ganda di direktori kedua.
        buat_ekstensi_ts(&akar.join("lain/line"), "line");

        let laporan = temukan_ekstensi(&[
            akar.join("plugins"),
            akar.join("repo"),
            akar.join("lain"),
            akar.join("tidak-ada"),
        ]);
        let ids: Vec<&str> = laporan.ekstensi.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["line", "telegram"]);
        let line = &laporan.ekstensi[0];
        assert_eq!(line.bentuk, BentukEkstensi::PluginTs);
        assert_eq!(line.jenis_katalog, Some(JenisEkstensi::Channel));
        assert_eq!(line.status_native, Some(StatusNative::Native));
        assert_eq!(laporan.ekstensi[1].bentuk, BentukEkstensi::BundelMetadata);
        assert_eq!(laporan.masalah.len(), 3, "{:?}", laporan.masalah);
        assert!(laporan.masalah.iter().any(|m| m.pesan.contains("tidak valid")));
        assert!(laporan.masalah.iter().any(|m| m.pesan.contains("tidak ada")));
        assert!(laporan.masalah.iter().any(|m| m.pesan.contains("ganda")));
        let _ = fs::remove_dir_all(&akar);
    }

    #[test]
    fn pasang_timpa_dan_copot() {
        let akar = dir_sementara("pasang-alur");
        let sumber = akar.join("sumber/cuaca");
        buat_ekstensi_ts(&sumber, "cuaca");
        fs::create_dir_all(sumber.join("node_modules/paket")).unwrap();
        fs::write(sumber.join("node_modules/paket/index.js"), "x").unwrap();
        fs::write(sumber.join(".env"), "RAHASIA=1").unwrap();
        fs::write(sumber.join(".env.local"), "RAHASIA=2").unwrap();
        let induk = akar.join("plugins");

        let hasil = pasang_ekstensi(&sumber, &induk, &OpsiPasang::default()).unwrap();
        assert!(!hasil.menimpa);
        assert!(hasil.ekstensi.terpasang);
        assert!(induk.join("cuaca/index.js").is_file());
        assert!(!induk.join("cuaca/node_modules").exists(), "node_modules dilewati");
        assert!(!induk.join("cuaca/.env").exists(), ".env tidak boleh ikut tersalin");
        assert!(!induk.join("cuaca/.env.local").exists(), ".env.* tidak boleh ikut tersalin");
        assert!(induk.join(format!("cuaca/{NAMA_TANDA_TERIMA}")).is_file());
        // Pasang ulang tanpa timpa ditolak; dengan timpa berhasil.
        assert!(pasang_ekstensi(&sumber, &induk, &OpsiPasang::default()).is_err());
        let timpa = OpsiPasang { timpa: true, ..OpsiPasang::default() };
        assert!(pasang_ekstensi(&sumber, &induk, &timpa).unwrap().menimpa);
        assert_eq!(daftar_terpasang(&induk).ekstensi.len(), 1);

        let dicopot = copot_ekstensi(&induk, "cuaca").unwrap();
        assert_eq!(dicopot.id, "cuaca");
        assert!(!induk.join("cuaca").exists());
        assert!(copot_ekstensi(&induk, "cuaca").is_err());
        assert!(copot_ekstensi(&induk, "../jahat").is_err());
        let _ = fs::remove_dir_all(&akar);
    }

    #[test]
    fn pasang_menolak_symlink_dan_bukan_ekstensi() {
        let akar = dir_sementara("pasang-tolak");
        assert!(pasang_ekstensi(&akar, &akar.join("plugins"), &OpsiPasang::default()).is_err());
        #[cfg(unix)]
        {
            let sumber = akar.join("sumber/berlink");
            buat_ekstensi_ts(&sumber, "berlink");
            std::os::unix::fs::symlink("/etc/passwd", sumber.join("tautan")).unwrap();
            let e = pasang_ekstensi(&sumber, &akar.join("plugins"), &OpsiPasang::default())
                .unwrap_err();
            assert!(e.contains("Symlink"), "{e}");
            assert!(!akar.join("plugins/berlink").exists(), "staging dibersihkan");
        }
        // Copot direktori bukan ekstensi ditolak, direktori tetap ada.
        let bukan = akar.join("plugins/biasa");
        fs::create_dir_all(&bukan).unwrap();
        fs::write(bukan.join("catatan.txt"), "penting").unwrap();
        assert!(copot_ekstensi(&akar.join("plugins"), "biasa").is_err());
        assert!(bukan.join("catatan.txt").is_file());
        let _ = fs::remove_dir_all(&akar);
    }
}

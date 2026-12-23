//! Antrean pekerjaan persisten (JSON di direktori state).
//!
//! Siklus hidup: `enqueue` → `claim` (menunggu → berjalan, percobaan +1)
//! → `complete` (selesai) atau `fail` (kembali menunggu dengan backoff
//! eksponensial selama percobaan masih di bawah maksimum, sesudah itu
//! gagal permanen). Pekerjaan yang tertinggal "berjalan" melewati batas
//! basi (proses mati di tengah jalan) diklaim ulang oleh `claim`.
//!
//! Setiap operasi memuat–mengubah–menyimpan berkas secara atomik
//! (`tulis_aman`) di bawah mutex per-instans. Ini aman untuk satu proses;
//! dua proses yang menulis berkas yang sama bersamaan tidak dikunci
//! (tidak ada file-lock di std) — pakai satu pemilik antrean per berkas.

use monclaw_core::{tulis_aman, Hasil};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// Nama berkas antrean di direktori state.
pub const NAMA_BERKAS_ANTREAN: &str = "antrean.json";
/// Batas basi bawaan klaim: pekerjaan "berjalan" lebih lama dari ini
/// (detik) dianggap ditinggal proses yang mati dan boleh diklaim ulang.
pub const BATAS_BASI_KLAIM_DETIK: u64 = 3_600;
/// Backoff maksimum antarpercobaan (detik).
pub const BACKOFF_MAKS_DETIK: u64 = 3_600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusPekerjaan {
    Menunggu,
    Berjalan,
    Selesai,
    Gagal,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Pekerjaan {
    pub id: String,
    /// Jenis pekerjaan, mis. "cron", "kirim_pesan".
    pub jenis: String,
    #[serde(default)]
    pub muatan: Value,
    pub status: StatusPekerjaan,
    /// Berapa kali sudah diklaim/dicoba.
    #[serde(default)]
    pub percobaan: u32,
    #[serde(default = "maks_percobaan_bawaan")]
    pub maks_percobaan: u32,
    pub dibuat_pada: u64,
    /// Tidak boleh diklaim sebelum waktu ini (backoff retry).
    #[serde(default)]
    pub tersedia_pada: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diklaim_pada: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selesai_pada: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub galat_terakhir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hasil: Option<Value>,
}

fn maks_percobaan_bawaan() -> u32 {
    3
}

pub fn sekarang_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

static PENCOUNTER_ID: AtomicU64 = AtomicU64::new(0);

fn id_baru() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let n = PENCOUNTER_ID.fetch_add(1, Ordering::Relaxed);
    format!("job-{nanos:x}-{}-{n}", std::process::id())
}

/// Antrean pekerjaan yang terikat pada satu berkas JSON.
#[derive(Debug, Clone)]
pub struct AntreanPekerjaan {
    jalur: PathBuf,
    kunci: Arc<Mutex<()>>,
}

impl AntreanPekerjaan {
    /// Antrean di `<state>/antrean.json`.
    pub fn baru(state: &Path) -> Self {
        Self::dari_berkas(state.join(NAMA_BERKAS_ANTREAN))
    }

    pub fn dari_berkas(jalur: PathBuf) -> Self {
        Self {
            jalur,
            kunci: Arc::new(Mutex::new(())),
        }
    }

    pub fn jalur(&self) -> &Path {
        &self.jalur
    }

    fn muat_semua(&self) -> Hasil<Vec<Pekerjaan>> {
        if !self.jalur.exists() {
            return Ok(Vec::new());
        }
        let isi = fs::read_to_string(&self.jalur)
            .map_err(|e| format!("Baca {}: {e}", self.jalur.display()))?;
        if isi.trim().is_empty() {
            return Ok(Vec::new());
        }
        serde_json::from_str(&isi)
            .map_err(|e| format!("Antrean {} tidak valid: {e}", self.jalur.display()))
    }

    fn simpan_semua(&self, semua: &[Pekerjaan]) -> Hasil<()> {
        if let Some(induk) = self.jalur.parent() {
            if !induk.as_os_str().is_empty() {
                fs::create_dir_all(induk).map_err(|e| e.to_string())?;
            }
        }
        let isi = serde_json::to_string_pretty(semua).map_err(|e| e.to_string())?;
        tulis_aman(&self.jalur, &(isi + "\n"))
    }

    /// Jalankan `f` atas daftar pekerjaan lalu simpan hasilnya.
    fn ubah<T>(&self, f: impl FnOnce(&mut Vec<Pekerjaan>) -> Hasil<T>) -> Hasil<T> {
        let _penjaga = self.kunci.lock().unwrap_or_else(|e| e.into_inner());
        let mut semua = self.muat_semua()?;
        let hasil = f(&mut semua)?;
        self.simpan_semua(&semua)?;
        Ok(hasil)
    }

    /// Masukkan pekerjaan baru; mengembalikan id-nya.
    pub fn enqueue(&self, jenis: &str, muatan: Value, maks_percobaan: u32) -> Hasil<String> {
        self.enqueue_pada(&id_baru(), jenis, muatan, maks_percobaan, sekarang_unix())
    }

    /// Seperti [`Self::enqueue`] dengan id dan waktu eksplisit.
    /// Idempoten: id yang sudah ada tidak diduplikat, id itu dikembalikan.
    pub fn enqueue_pada(
        &self,
        id: &str,
        jenis: &str,
        muatan: Value,
        maks_percobaan: u32,
        sekarang: u64,
    ) -> Hasil<String> {
        if jenis.trim().is_empty() {
            return Err("Jenis pekerjaan kosong".to_string());
        }
        let id = id.to_string();
        self.ubah(|semua| {
            if semua.iter().any(|p| p.id == id) {
                return Ok(id.clone());
            }
            semua.push(Pekerjaan {
                id: id.clone(),
                jenis: jenis.to_string(),
                muatan,
                status: StatusPekerjaan::Menunggu,
                percobaan: 0,
                maks_percobaan: maks_percobaan.max(1),
                dibuat_pada: sekarang,
                tersedia_pada: sekarang,
                diklaim_pada: None,
                selesai_pada: None,
                galat_terakhir: None,
                hasil: None,
            });
            Ok(id.clone())
        })
    }

    /// Klaim pekerjaan menunggu tertua yang sudah tersedia pada
    /// `sekarang` (termasuk klaim basi yang ditinggal proses mati).
    /// Menandai berjalan dan menaikkan `percobaan`.
    pub fn claim(&self, sekarang: u64) -> Hasil<Option<Pekerjaan>> {
        self.claim_dengan_batas_basi(sekarang, BATAS_BASI_KLAIM_DETIK)
    }

    pub fn claim_dengan_batas_basi(
        &self,
        sekarang: u64,
        batas_basi_detik: u64,
    ) -> Hasil<Option<Pekerjaan>> {
        self.ubah(|semua| {
            // Pulihkan klaim basi: berjalan terlalu lama → menunggu lagi,
            // kecuali percobaannya sudah habis (→ gagal permanen).
            for p in semua.iter_mut() {
                if p.status == StatusPekerjaan::Berjalan
                    && p.diklaim_pada
                        .map(|t| sekarang.saturating_sub(t) >= batas_basi_detik)
                        .unwrap_or(true)
                {
                    if p.percobaan >= p.maks_percobaan {
                        p.status = StatusPekerjaan::Gagal;
                        p.selesai_pada = Some(sekarang);
                        p.galat_terakhir =
                            Some("klaim basi: proses pemilik diduga mati".to_string());
                    } else {
                        p.status = StatusPekerjaan::Menunggu;
                        p.tersedia_pada = sekarang;
                        p.diklaim_pada = None;
                    }
                }
            }
            let idx = semua
                .iter()
                .enumerate()
                .filter(|(_, p)| {
                    p.status == StatusPekerjaan::Menunggu && p.tersedia_pada <= sekarang
                })
                .min_by_key(|(_, p)| (p.dibuat_pada, p.tersedia_pada))
                .map(|(i, _)| i);
            Ok(match idx {
                None => None,
                Some(i) => {
                    let p = &mut semua[i];
                    p.status = StatusPekerjaan::Berjalan;
                    p.percobaan += 1;
                    p.diklaim_pada = Some(sekarang);
                    Some(p.clone())
                }
            })
        })
    }

    /// Tandai pekerjaan selesai dengan hasil (boleh `Value::Null`).
    pub fn complete(&self, id: &str, hasil: Value, sekarang: u64) -> Hasil<Pekerjaan> {
        self.ubah(|semua| {
            let p = cari_mut(semua, id)?;
            p.status = StatusPekerjaan::Selesai;
            p.selesai_pada = Some(sekarang);
            p.hasil = Some(hasil);
            p.galat_terakhir = None;
            Ok(p.clone())
        })
    }

    /// Tandai percobaan gagal. Bila percobaan masih di bawah maksimum,
    /// pekerjaan kembali menunggu dengan backoff
    /// `backoff_dasar_detik * 2^(percobaan-1)` (dibatasi
    /// [`BACKOFF_MAKS_DETIK`]); selain itu gagal permanen.
    /// Mengembalikan status sesudahnya.
    pub fn fail(
        &self,
        id: &str,
        galat: &str,
        sekarang: u64,
        backoff_dasar_detik: u64,
    ) -> Hasil<StatusPekerjaan> {
        self.ubah(|semua| {
            let p = cari_mut(semua, id)?;
            p.galat_terakhir = Some(galat.to_string());
            p.diklaim_pada = None;
            if p.percobaan >= p.maks_percobaan {
                p.status = StatusPekerjaan::Gagal;
                p.selesai_pada = Some(sekarang);
            } else {
                let geser = p.percobaan.saturating_sub(1).min(16);
                let backoff = backoff_dasar_detik
                    .saturating_mul(1u64 << geser)
                    .min(BACKOFF_MAKS_DETIK);
                p.status = StatusPekerjaan::Menunggu;
                p.tersedia_pada = sekarang.saturating_add(backoff);
            }
            Ok(p.status)
        })
    }

    pub fn daftar(&self) -> Hasil<Vec<Pekerjaan>> {
        let _penjaga = self.kunci.lock().unwrap_or_else(|e| e.into_inner());
        self.muat_semua()
    }

    pub fn ambil(&self, id: &str) -> Hasil<Option<Pekerjaan>> {
        Ok(self.daftar()?.into_iter().find(|p| p.id == id))
    }

    /// Hapus pekerjaan selesai/gagal yang berakhir sebelum `sebelum`;
    /// mengembalikan jumlah yang dihapus.
    pub fn bersihkan_selesai(&self, sebelum: u64) -> Hasil<usize> {
        self.ubah(|semua| {
            let awal = semua.len();
            semua.retain(|p| {
                !matches!(p.status, StatusPekerjaan::Selesai | StatusPekerjaan::Gagal)
                    || p.selesai_pada.map(|t| t >= sebelum).unwrap_or(true)
            });
            Ok(awal - semua.len())
        })
    }
}

fn cari_mut<'a>(semua: &'a mut [Pekerjaan], id: &str) -> Hasil<&'a mut Pekerjaan> {
    semua
        .iter_mut()
        .find(|p| p.id == id)
        .ok_or_else(|| format!("Pekerjaan \"{id}\" tidak ada di antrean"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn antrean_sementara(nama: &str) -> (PathBuf, AntreanPekerjaan) {
        let d = std::env::temp_dir().join(format!(
            "monclaw-extensions-test-{nama}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let a = AntreanPekerjaan::baru(&d);
        (d, a)
    }

    #[test]
    fn enqueue_claim_complete_persisten() {
        let (dir, a) = antrean_sementara("antrean-dasar");
        let id = a.enqueue_pada("j1", "cron", json!({"prompt": "halo"}), 3, 100).unwrap();
        assert_eq!(id, "j1");
        // Idempoten: enqueue ulang id sama tidak menduplikat.
        a.enqueue_pada("j1", "cron", json!({}), 3, 101).unwrap();
        assert_eq!(a.daftar().unwrap().len(), 1);

        let diklaim = a.claim(100).unwrap().unwrap();
        assert_eq!(diklaim.id, "j1");
        assert_eq!(diklaim.status, StatusPekerjaan::Berjalan);
        assert_eq!(diklaim.percobaan, 1);
        // Sedang berjalan: tidak bisa diklaim lagi.
        assert!(a.claim(100).unwrap().is_none());

        a.complete("j1", json!({"ok": true}), 110).unwrap();
        // Instans baru membaca berkas yang sama: persisten.
        let b = AntreanPekerjaan::baru(&dir);
        let p = b.ambil("j1").unwrap().unwrap();
        assert_eq!(p.status, StatusPekerjaan::Selesai);
        assert_eq!(p.hasil, Some(json!({"ok": true})));
        assert_eq!(p.selesai_pada, Some(110));
        assert!(b.claim(200).unwrap().is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fail_retry_dengan_backoff_lalu_gagal_permanen() {
        let (dir, a) = antrean_sementara("antrean-retry");
        a.enqueue_pada("j1", "kirim", json!(null), 2, 0).unwrap();

        assert_eq!(a.claim(0).unwrap().unwrap().percobaan, 1);
        // Gagal pertama: kembali menunggu, tersedia 0 + 10*2^0 = 10.
        assert_eq!(a.fail("j1", "jaringan", 0, 10).unwrap(), StatusPekerjaan::Menunggu);
        assert!(a.claim(9).unwrap().is_none(), "backoff belum lewat");
        assert_eq!(a.claim(10).unwrap().unwrap().percobaan, 2);
        // Gagal kedua = maks percobaan: permanen.
        assert_eq!(a.fail("j1", "jaringan lagi", 10, 10).unwrap(), StatusPekerjaan::Gagal);
        assert!(a.claim(10_000).unwrap().is_none());
        let p = a.ambil("j1").unwrap().unwrap();
        assert_eq!(p.galat_terakhir.as_deref(), Some("jaringan lagi"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn klaim_basi_diklaim_ulang() {
        let (dir, a) = antrean_sementara("antrean-basi");
        a.enqueue_pada("j1", "cron", json!(null), 3, 0).unwrap();
        a.claim(0).unwrap().unwrap();
        // Belum basi pada 50 (batas 60), basi pada 60.
        assert!(a.claim_dengan_batas_basi(50, 60).unwrap().is_none());
        let lagi = a.claim_dengan_batas_basi(60, 60).unwrap().unwrap();
        assert_eq!(lagi.percobaan, 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn claim_tertua_dulu_dan_bersihkan() {
        let (dir, a) = antrean_sementara("antrean-urut");
        a.enqueue_pada("baru", "x", json!(null), 1, 200).unwrap();
        a.enqueue_pada("lama", "x", json!(null), 1, 100).unwrap();
        assert_eq!(a.claim(300).unwrap().unwrap().id, "lama");
        a.complete("lama", json!(null), 300).unwrap();
        assert_eq!(a.bersihkan_selesai(301).unwrap(), 1);
        assert_eq!(a.daftar().unwrap().len(), 1);
        assert!(a.complete("tidak-ada", json!(null), 0).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}

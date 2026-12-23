//! Daemon cron + heartbeat: loop penjadwal di thread terpisah.
//!
//! [`DaemonCron::tick`] adalah inti deterministiknya (waktu diberikan
//! pemanggil): memuat tugas dari [`PenyimpanCron`], menjalankan callback
//! untuk tiap tugas yang jatuh tempo, memperbarui `last_run` hanya untuk
//! yang callback-nya sukses, lalu — bila interval heartbeat tercapai —
//! memeriksa berkas `HEARTBEAT.md` dan memanggil callback heartbeat.
//! [`DaemonCron::mulai`] menjalankan `tick` berulang di thread latar
//! dengan jam dinding; [`DaemonCron::berhenti`] menghentikannya dan
//! menunggu thread selesai.
//!
//! Isi `HEARTBEAT.md` yang hanya kosong/komentar (`#...`) dianggap tidak
//! ada tugas heartbeat (`ada_isi == false`), mengikuti konvensi OpenClaw;
//! callback tetap dipanggil supaya pemanggil yang memutuskan.

use crate::antrean::sekarang_unix;
use crate::cron::{jatuh_tempo, PenyimpanCron, TugasCron};
use monclaw_core::Hasil;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

/// Nama berkas heartbeat bawaan di workspace.
pub const NAMA_BERKAS_HEARTBEAT: &str = "HEARTBEAT.md";

/// Callback tugas cron jatuh tempo. `Err` berarti tugas tidak ditandai
/// sudah jalan, jadi akan dicoba lagi pada tick berikutnya.
pub type CallbackTugas = Arc<dyn Fn(&TugasCron) -> Hasil<()> + Send + Sync>;
/// Callback heartbeat berkala.
pub type CallbackHeartbeat = Arc<dyn Fn(&InfoHeartbeat) + Send + Sync>;

#[derive(Debug, Clone)]
pub struct KonfigurasiDaemon {
    /// Jeda antar-tick loop latar.
    pub interval_tick: Duration,
    /// Interval heartbeat; `None` mematikan heartbeat.
    pub interval_heartbeat: Option<Duration>,
    /// Berkas `HEARTBEAT.md` yang diperiksa tiap heartbeat.
    pub berkas_heartbeat: Option<PathBuf>,
}

impl Default for KonfigurasiDaemon {
    fn default() -> Self {
        Self {
            interval_tick: Duration::from_secs(30),
            interval_heartbeat: None,
            berkas_heartbeat: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoHeartbeat {
    pub sekarang: u64,
    pub jalur: Option<PathBuf>,
    /// Isi berkas; `None` bila berkas tidak ada/tidak dikonfigurasi.
    pub isi: Option<String>,
    /// Ada baris isi selain kosong dan komentar `#`.
    pub ada_isi: bool,
}

/// Periksa berkas heartbeat pada waktu `sekarang`.
pub fn periksa_heartbeat(jalur: Option<&std::path::Path>, sekarang: u64) -> InfoHeartbeat {
    let isi = jalur.and_then(|j| fs::read_to_string(j).ok());
    let ada_isi = isi.as_deref().map(heartbeat_ada_isi).unwrap_or(false);
    InfoHeartbeat {
        sekarang,
        jalur: jalur.map(|j| j.to_path_buf()),
        isi,
        ada_isi,
    }
}

/// Apakah isi HEARTBEAT.md punya tugas nyata (bukan hanya kosong/komentar)?
pub fn heartbeat_ada_isi(isi: &str) -> bool {
    isi.lines().any(|baris| {
        let b = baris.trim();
        !b.is_empty() && !b.starts_with('#')
    })
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaporanTick {
    /// Id tugas yang dijalankan dan sukses pada tick ini.
    pub dijalankan: Vec<String>,
    /// (id, galat) tugas yang callback-nya gagal.
    pub gagal: Vec<(String, String)>,
    /// Info heartbeat bila heartbeat jatuh tempo pada tick ini.
    pub heartbeat: Option<InfoHeartbeat>,
}

#[derive(Default)]
struct KeadaanDaemon {
    heartbeat_terakhir: Option<u64>,
    galat_terakhir: Option<String>,
    /// Tugas yang callback-nya gagal: dicoba lagi tiap tick sampai
    /// sukses, walau menit jadwalnya sudah lewat.
    gagal_menunggu: std::collections::HashSet<String>,
}

/// Penjadwal cron + heartbeat. Aman dipakai bersama (`Clone` berbagi
/// keadaan yang sama).
#[derive(Clone)]
pub struct DaemonCron {
    penyimpan: PenyimpanCron,
    konfigurasi: KonfigurasiDaemon,
    on_tugas: CallbackTugas,
    on_heartbeat: Option<CallbackHeartbeat>,
    keadaan: Arc<Mutex<KeadaanDaemon>>,
    berjalan: Arc<AtomicBool>,
    thread: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl DaemonCron {
    pub fn baru(
        penyimpan: PenyimpanCron,
        konfigurasi: KonfigurasiDaemon,
        on_tugas: CallbackTugas,
        on_heartbeat: Option<CallbackHeartbeat>,
    ) -> Self {
        Self {
            penyimpan,
            konfigurasi,
            on_tugas,
            on_heartbeat,
            keadaan: Arc::new(Mutex::new(KeadaanDaemon::default())),
            berjalan: Arc::new(AtomicBool::new(false)),
            thread: Arc::new(Mutex::new(None)),
        }
    }

    /// Satu putaran penjadwalan pada waktu `sekarang` (unix, UTC).
    ///
    /// Tugas jatuh tempo dijalankan berurutan; `last_run` diperbarui dan
    /// disimpan hanya untuk yang sukses. Heartbeat jatuh tempo pada tick
    /// pertama, lalu tiap `interval_heartbeat` sesudahnya.
    pub fn tick(&self, sekarang: u64) -> Hasil<LaporanTick> {
        let mut laporan = LaporanTick::default();
        let mut tugas = self.penyimpan.muat()?;
        let mut tempo = jatuh_tempo(&tugas, sekarang);
        {
            let menunggu = self
                .keadaan
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .gagal_menunggu
                .clone();
            for t in &tugas {
                if t.enabled
                    && menunggu.contains(&t.id)
                    && !tempo.iter().any(|x| x.id == t.id)
                {
                    tempo.push(t.clone());
                }
            }
        }
        if !tempo.is_empty() {
            let mut berubah = false;
            for t in &tempo {
                match (self.on_tugas)(t) {
                    Ok(()) => {
                        self.keadaan
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .gagal_menunggu
                            .remove(&t.id);
                        if let Some(asli) = tugas.iter_mut().find(|x| x.id == t.id) {
                            asli.last_run = Some(sekarang);
                            berubah = true;
                        }
                        laporan.dijalankan.push(t.id.clone());
                    }
                    Err(galat) => {
                        self.keadaan
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .gagal_menunggu
                            .insert(t.id.clone());
                        laporan.gagal.push((t.id.clone(), galat));
                    }
                }
            }
            if berubah {
                self.penyimpan.simpan(&tugas)?;
            }
        }

        if let Some(interval) = self.konfigurasi.interval_heartbeat {
            let jatuh = {
                let mut keadaan = self.keadaan.lock().unwrap_or_else(|e| e.into_inner());
                let jatuh = keadaan
                    .heartbeat_terakhir
                    .map(|t| sekarang.saturating_sub(t) >= interval.as_secs())
                    .unwrap_or(true);
                if jatuh {
                    keadaan.heartbeat_terakhir = Some(sekarang);
                }
                jatuh
            };
            if jatuh {
                let info = periksa_heartbeat(
                    self.konfigurasi.berkas_heartbeat.as_deref(),
                    sekarang,
                );
                if let Some(callback) = &self.on_heartbeat {
                    callback(&info);
                }
                laporan.heartbeat = Some(info);
            }
        }
        Ok(laporan)
    }

    /// Mulai loop latar: tick segera, lalu tiap `interval_tick`.
    /// Galat tick dicatat di [`Self::galat_terakhir`], loop tetap jalan.
    pub fn mulai(&self) -> Hasil<()> {
        let mut thread = self.thread.lock().unwrap_or_else(|e| e.into_inner());
        if thread.is_some() {
            return Err("Daemon cron sudah berjalan".to_string());
        }
        self.berjalan.store(true, Ordering::SeqCst);
        let daemon = self.clone();
        *thread = Some(std::thread::spawn(move || {
            while daemon.berjalan.load(Ordering::SeqCst) {
                if let Err(galat) = daemon.tick(sekarang_unix()) {
                    daemon
                        .keadaan
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .galat_terakhir = Some(galat);
                }
                // Tidur sepotong-sepotong supaya berhenti() responsif.
                let mut sisa = daemon.konfigurasi.interval_tick;
                while daemon.berjalan.load(Ordering::SeqCst) && !sisa.is_zero() {
                    let potong = sisa.min(Duration::from_millis(25));
                    std::thread::sleep(potong);
                    sisa -= potong;
                }
            }
        }));
        Ok(())
    }

    /// Hentikan loop latar dan tunggu thread-nya selesai.
    /// Aman dipanggil saat tidak berjalan.
    pub fn berhenti(&self) {
        self.berjalan.store(false, Ordering::SeqCst);
        let thread = self
            .thread
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }

    pub fn sedang_berjalan(&self) -> bool {
        self.berjalan.load(Ordering::SeqCst)
            && self
                .thread
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_some()
    }

    pub fn galat_terakhir(&self) -> Option<String> {
        self.keadaan
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .galat_terakhir
            .clone()
    }
}

impl Drop for DaemonCron {
    fn drop(&mut self) {
        // Hanya pemilik terakhir yang menghentikan thread; klon yang
        // dipakai thread latar sendiri tidak boleh menghentikan dirinya.
        if Arc::strong_count(&self.thread) <= 2 {
            self.berjalan.store(false, Ordering::SeqCst);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    // 2026-12-25 09:00 UTC Jumat.
    const JUMAT_09_00: u64 = 1_798_189_200;

    fn dir_sementara(nama: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "monclaw-extensions-test-{nama}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn tick_menjalankan_yang_jatuh_tempo_sekali() {
        let state = dir_sementara("daemon-tick");
        let penyimpan = PenyimpanCron::baru(&state);
        penyimpan
            .simpan(&[
                TugasCron::baru("pagi", "0 9 * * *", "ringkas"),
                TugasCron::baru("siang", "0 12 * * *", "nanti"),
            ])
            .unwrap();
        let dijalankan: Arc<Mutex<Vec<String>>> = Arc::default();
        let salinan = dijalankan.clone();
        let daemon = DaemonCron::baru(
            penyimpan.clone(),
            KonfigurasiDaemon::default(),
            Arc::new(move |t: &TugasCron| {
                salinan.lock().unwrap().push(t.id.clone());
                Ok(())
            }),
            None,
        );

        let laporan = daemon.tick(JUMAT_09_00).unwrap();
        assert_eq!(laporan.dijalankan, vec!["pagi"]);
        assert!(laporan.heartbeat.is_none());
        // Tick lagi di menit yang sama: tidak jalan dua kali.
        assert!(daemon.tick(JUMAT_09_00 + 30).unwrap().dijalankan.is_empty());
        // Besoknya jalan lagi; last_run persisten di berkas.
        assert_eq!(
            daemon.tick(JUMAT_09_00 + 86_400).unwrap().dijalankan,
            vec!["pagi"]
        );
        assert_eq!(
            penyimpan.muat().unwrap()[0].last_run,
            Some(JUMAT_09_00 + 86_400)
        );
        assert_eq!(dijalankan.lock().unwrap().len(), 2);
        let _ = fs::remove_dir_all(&state);
    }

    #[test]
    fn tick_callback_gagal_dicoba_lagi() {
        let state = dir_sementara("daemon-gagal");
        let penyimpan = PenyimpanCron::baru(&state);
        penyimpan
            .simpan(&[TugasCron::baru("pagi", "0 9 * * *", "ringkas")])
            .unwrap();
        let percobaan = Arc::new(AtomicUsize::new(0));
        let salinan = percobaan.clone();
        let daemon = DaemonCron::baru(
            penyimpan.clone(),
            KonfigurasiDaemon::default(),
            Arc::new(move |_: &TugasCron| {
                if salinan.fetch_add(1, Ordering::SeqCst) == 0 {
                    Err("model sibuk".to_string())
                } else {
                    Ok(())
                }
            }),
            None,
        );
        let laporan = daemon.tick(JUMAT_09_00).unwrap();
        assert_eq!(laporan.gagal.len(), 1);
        assert_eq!(penyimpan.muat().unwrap()[0].last_run, None);
        assert_eq!(daemon.tick(JUMAT_09_00 + 60).unwrap().dijalankan, vec!["pagi"]);
        let _ = fs::remove_dir_all(&state);
    }

    #[test]
    fn heartbeat_interval_dan_isi_berkas() {
        let state = dir_sementara("daemon-heartbeat");
        let berkas = state.join(NAMA_BERKAS_HEARTBEAT);
        fs::write(&berkas, "# Heartbeat\n\n- periksa email\n").unwrap();
        let terlihat: Arc<Mutex<Vec<InfoHeartbeat>>> = Arc::default();
        let salinan = terlihat.clone();
        let daemon = DaemonCron::baru(
            PenyimpanCron::baru(&state),
            KonfigurasiDaemon {
                interval_tick: Duration::from_secs(1),
                interval_heartbeat: Some(Duration::from_secs(1_800)),
                berkas_heartbeat: Some(berkas.clone()),
            },
            Arc::new(|_| Ok(())),
            Some(Arc::new(move |info: &InfoHeartbeat| {
                salinan.lock().unwrap().push(info.clone());
            })),
        );
        // Tick pertama: heartbeat jatuh tempo, isi terbaca.
        let laporan = daemon.tick(1_000).unwrap();
        let info = laporan.heartbeat.unwrap();
        assert!(info.ada_isi);
        assert!(info.isi.unwrap().contains("periksa email"));
        // Belum 30 menit: tidak ada heartbeat.
        assert!(daemon.tick(1_000 + 1_799).unwrap().heartbeat.is_none());
        // Berkas hanya komentar: ada_isi false.
        fs::write(&berkas, "# kosong\n\n").unwrap();
        let info = daemon.tick(1_000 + 1_800).unwrap().heartbeat.unwrap();
        assert!(!info.ada_isi);
        assert_eq!(terlihat.lock().unwrap().len(), 2);
        assert!(!heartbeat_ada_isi(""));
        assert!(heartbeat_ada_isi("cek kalender"));
        let _ = fs::remove_dir_all(&state);
    }

    #[test]
    fn mulai_dan_berhenti_thread() {
        let state = dir_sementara("daemon-thread");
        let penyimpan = PenyimpanCron::baru(&state);
        // Tugas tiap menit yang belum pernah jalan: jatuh tempo sekarang.
        penyimpan
            .simpan(&[TugasCron::baru("tiap-menit", "* * * * *", "halo")])
            .unwrap();
        let hitung = Arc::new(AtomicUsize::new(0));
        let salinan = hitung.clone();
        let daemon = DaemonCron::baru(
            penyimpan,
            KonfigurasiDaemon {
                interval_tick: Duration::from_millis(20),
                ..Default::default()
            },
            Arc::new(move |_: &TugasCron| {
                salinan.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }),
            None,
        );
        daemon.mulai().unwrap();
        assert!(daemon.mulai().is_err(), "mulai dua kali ditolak");
        assert!(daemon.sedang_berjalan());
        let tenggat = std::time::Instant::now() + Duration::from_secs(5);
        while hitung.load(Ordering::SeqCst) == 0 && std::time::Instant::now() < tenggat {
            std::thread::sleep(Duration::from_millis(10));
        }
        daemon.berhenti();
        assert!(!daemon.sedang_berjalan());
        // Tepat sekali walau tick berkali-kali dalam menit yang sama.
        assert_eq!(hitung.load(Ordering::SeqCst), 1);
        let _ = fs::remove_dir_all(&state);
    }
}

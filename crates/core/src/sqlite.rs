//! State SQLite (rusqlite bundled): skema sesi/pesan/memori/cron + migrasi
//! dari format JSON/JSONL tahap 1. Impor penuh skema TypeScript
//! (SQLite + Postgres) ada di ts_import.rs.

use crate::{sekarang_unix, CatatanMemori, Hasil, Memori, Sesi};
use rusqlite::{params, Connection};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub struct BasisData {
    pub(crate) conn: Connection,
    pub jalur: PathBuf,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct LaporanMigrasi {
    pub sesi: usize,
    pub pesan: usize,
    pub memori: usize,
    pub tabel_sumber: Vec<String>,
}

impl BasisData {
    pub fn buka(state: &Path) -> Hasil<Self> {
        std::fs::create_dir_all(state).map_err(|e| e.to_string())?;
        Self::buka_jalur(&state.join("monclaw.db"))
    }

    pub fn buka_jalur(jalur: &Path) -> Hasil<Self> {
        if let Some(induk) = jalur.parent() {
            std::fs::create_dir_all(induk).map_err(|e| e.to_string())?;
        }
        let conn = Connection::open(jalur)
            .map_err(|e| format!("Buka SQLite {}: {e}", jalur.display()))?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS meta(kunci TEXT PRIMARY KEY, nilai TEXT);
             CREATE TABLE IF NOT EXISTS sessions(id TEXT PRIMARY KEY, created_at INTEGER, updated_at INTEGER);
             CREATE TABLE IF NOT EXISTS messages(id INTEGER PRIMARY KEY AUTOINCREMENT,
               session_id TEXT, role TEXT, content TEXT, tool_calls TEXT, tool_call_id TEXT, name TEXT, created_at INTEGER);
             CREATE TABLE IF NOT EXISTS memory_items(id INTEGER PRIMARY KEY, text TEXT, tags TEXT, created_at INTEGER);
             CREATE TABLE IF NOT EXISTS cron_jobs(id TEXT PRIMARY KEY, expr TEXT, prompt TEXT, enabled INTEGER, last_run INTEGER);
             CREATE TABLE IF NOT EXISTS ts_import_archive(id INTEGER PRIMARY KEY AUTOINCREMENT,
               source_table TEXT NOT NULL, source_db TEXT NOT NULL, row_json TEXT NOT NULL, imported_at INTEGER NOT NULL);
             CREATE INDEX IF NOT EXISTS idx_ts_import_archive_table ON ts_import_archive(source_table);
             INSERT OR IGNORE INTO meta(kunci,nilai) VALUES('schema_version','1');",
        )
        .map_err(|e| e.to_string())?;
        crate::semantic::pastikan_skema_semantik(&conn)?;
        Ok(Self { conn, jalur: jalur.to_path_buf() })
    }

    pub fn simpan_sesi(&self, sesi: &Sesi) -> Hasil<()> {
        let kini = sekarang_unix() as i64;
        self.conn
            .execute(
                "INSERT INTO sessions(id,created_at,updated_at) VALUES(?1,?2,?3)
                 ON CONFLICT(id) DO UPDATE SET updated_at=?3",
                params![sesi.id, sesi.created_at as i64, kini],
            )
            .map_err(|e| e.to_string())?;
        self.conn
            .execute("DELETE FROM messages WHERE session_id=?1", params![sesi.id])
            .map_err(|e| e.to_string())?;
        for p in &sesi.messages {
            let peran = serde_json::to_value(&p.role).unwrap_or(Value::Null);
            self.conn
                .execute(
                    "INSERT INTO messages(session_id,role,content,tool_calls,tool_call_id,name,created_at)
                     VALUES(?1,?2,?3,?4,?5,?6,?7)",
                    params![
                        sesi.id,
                        peran.as_str().unwrap_or("user"),
                        p.content,
                        serde_json::to_string(&p.tool_calls).unwrap_or_else(|_| "[]".into()),
                        p.tool_call_id,
                        p.name,
                        kini
                    ],
                )
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn muat_sesi(&self, id: &str) -> Hasil<Option<Sesi>> {
        let ada: bool = self
            .conn
            .query_row("SELECT COUNT(*) FROM sessions WHERE id=?1", params![id], |r| {
                r.get::<_, i64>(0)
            })
            .map_err(|e| e.to_string())?
            > 0;
        if !ada {
            return Ok(None);
        }
        let mut stmt = self
            .conn
            .prepare(
                "SELECT role,content,tool_calls,tool_call_id,name FROM messages
                 WHERE session_id=?1 ORDER BY id",
            )
            .map_err(|e| e.to_string())?;
        let baris = stmt
            .query_map(params![id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, Option<String>>(4)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut messages = vec![];
        for b in baris {
            let (role, content, tool_calls, tool_call_id, name) = b.map_err(|e| e.to_string())?;
            messages.push(crate::Pesan {
                role: serde_json::from_value(Value::String(role))
                    .unwrap_or(crate::Peran::User),
                content,
                tool_calls: serde_json::from_str(&tool_calls).unwrap_or_default(),
                tool_call_id,
                name,
            });
        }
        Ok(Some(Sesi { id: id.into(), created_at: sekarang_unix(), messages }))
    }

    pub fn tambah_memori(&self, c: &CatatanMemori) -> Hasil<()> {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO memory_items(id,text,tags,created_at) VALUES(?1,?2,?3,?4)",
                params![c.id as i64, c.text, serde_json::to_string(&c.tags).unwrap_or_default(), c.created_at as i64],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn hitung(&self) -> Hasil<(usize, usize, usize)> {
        let n = |t: &str| -> Hasil<usize> {
            self.conn
                .query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get::<_, i64>(0))
                .map(|v| v as usize)
                .map_err(|e| e.to_string())
        };
        Ok((n("sessions")?, n("messages")?, n("memory_items")?))
    }

    /// Migrasi sesi JSON (state/sessions/*.json) + memory.jsonl ke SQLite.
    pub fn migrasi_dari_json(&self, state: &Path) -> Hasil<LaporanMigrasi> {
        let mut lap = LaporanMigrasi::default();
        let dir_sesi = state.join("sessions");
        if let Ok(entri) = std::fs::read_dir(&dir_sesi) {
            for e in entri.flatten() {
                let p = e.path();
                if p.extension().map(|x| x == "json").unwrap_or(false) {
                    if let Ok(isi) = std::fs::read_to_string(&p) {
                        if let Ok(sesi) = serde_json::from_str::<Sesi>(&isi) {
                            lap.pesan += sesi.messages.len();
                            self.simpan_sesi(&sesi)?;
                            lap.sesi += 1;
                        }
                    }
                }
            }
        }
        for c in Memori::baru(state).semua() {
            self.tambah_memori(&c)?;
            lap.memori += 1;
        }
        Ok(lap)
    }

    /// Impor dari DB SQLite versi TS. Kini delegasi ke impor penuh
    /// `impor_ts_sqlite` (ts_import.rs): semua tabel diarsipkan sebagai JSON
    /// ke ts_import_archive, yang dikenali dipetakan. Tipe laporan lama
    /// dipertahankan untuk pemanggil yang sudah ada.
    pub fn impor_dari_sqlite_lama(&self, sumber: &Path) -> Hasil<LaporanMigrasi> {
        let lap = self.impor_ts_sqlite(sumber)?;
        Ok(LaporanMigrasi {
            sesi: lap.sesi,
            pesan: lap.pesan,
            memori: lap.memori,
            tabel_sumber: lap.tabel_sumber,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Pesan;

    #[test]
    fn sqlite_simpan_muat_migrasi_impor() {
        let d = std::env::temp_dir().join(format!("monclaw-sqlite-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        // Sumber JSON tahap 1
        let mut sesi = Sesi::baru("utama");
        sesi.messages.push(Pesan::pengguna("halo sqlite"));
        sesi.simpan(&d).unwrap();
        Memori::baru(&d).tambah("kopi tanpa gula", vec![]).unwrap();
        let db = BasisData::buka(&d).unwrap();
        let lap = db.migrasi_dari_json(&d).unwrap();
        assert_eq!((lap.sesi, lap.pesan, lap.memori), (1, 1, 1));
        let dimuat = db.muat_sesi("utama").unwrap().unwrap();
        assert_eq!(dimuat.messages[0].content, "halo sqlite");
        assert_eq!(db.hitung().unwrap(), (1, 1, 1));
        // DB lama gaya TS
        let lama_jalur = d.join("lama.db");
        {
            let lama = Connection::open(&lama_jalur).unwrap();
            lama.execute_batch(
                "CREATE TABLE memory_notes(id INTEGER, text TEXT);
                 INSERT INTO memory_notes VALUES(1,'catatan lama');
                 CREATE TABLE sessions(id TEXT); INSERT INTO sessions VALUES('s1');",
            )
            .unwrap();
        }
        let lap2 = db.impor_dari_sqlite_lama(&lama_jalur).unwrap();
        assert!(lap2.tabel_sumber.contains(&"memory_notes".to_string()));
        assert_eq!(lap2.memori, 1);
        assert_eq!(lap2.sesi, 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}

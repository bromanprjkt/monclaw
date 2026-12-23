//! Pemetaan skema TypeScript (MonClaw/OpenClaw lama) ke skema Rust.
//!
//! Hasil inspeksi sumber TS (`~/workspace/monclaw/src/state`):
//! - `monclaw-state-schema.sql` + `monclaw-agent-schema.sql` (SQLite):
//!   190 tabel unik.
//! - `postgres-schema.generated/*.sql` (Postgres): 191 tabel unik.
//! - Gabungan keduanya: 193 nama, dibekukan di [`TABEL_TS_DIKENAL`]
//!   (selisihnya: Postgres-saja `user_profiles`, `user_profile_emails`,
//!   `worker_environment_session_attachments`; SQLite-saja
//!   `session_transcript_cold_cleanup_marks`, `standing_intents_fts`).
//!
//! Strategi impor — tidak ada yang hilang:
//! 1. SEMUA tabel sumber dienumerasi dari DB-nya sendiri (SQLite:
//!    `sqlite_master`; Postgres: `information_schema`), bukan dari katalog,
//!    jadi tabel tak dikenal/FTS-shadow tetap ikut.
//! 2. Setiap baris dari setiap tabel disimpan apa adanya sebagai JSON ke
//!    `ts_import_archive` (BLOB sebagai `{"$blob_base64": "..."}`), termasuk
//!    tabel yang juga dipetakan — kolom yang tidak terpetakan tidak hilang.
//! 3. Tabel yang dikenali additionally dipetakan ke tabel Rust bertipe
//!    (registri lengkap di `semantic::PEMETAAN_SEMANTIK`): 191 dari 193
//!    tabel katalog ke 45 tabel bertipe (26 domain) — sesi/pesan/transkrip,
//!    memori (+embedding/metadata), cron (+state/scratch/otoritas),
//!    pekerjaan, node/worker, perangkat & pairing & push (APNs/web-push),
//!    kanal (+delivery/outbound), agen, konfigurasi, persetujuan, pengguna
//!    & identitas, penggunaan, plugin, skill, audit/eksekusi, gateway &
//!    lease, workspace/template/sandbox, rapat, papan, cache/capture,
//!    operasi (backup/migrasi/update/intent), publikasi GitHub, dan
//!    kredensial (`secret_store_entries`, auth/OAuth store, token
//!    bootstrap, kunci HMAC/audit, token push/relay) yang disalin opaque
//!    ke `credentials`, diredaksi dari arsip, dan tidak pernah masuk
//!    laporan. Dua tabel arsip-saja adalah indeks FTS virtual
//!    (`session_transcript_fts`, `standing_intents_fts`) yang bisa
//!    dibangun ulang dari data sumbernya.
//! 4. Laporan menyebut tabel terpetakan vs terarsipkan vs di luar katalog.
//!
//! Postgres: skema hasil generate bisa diurai ([`urai_skema_postgres`]) dan
//! DDL setaranya dibuat untuk SQLite/Postgres; impor data berjalan lewat
//! subprocess `psql` bila `DATABASE_URL` diatur (tanpa crate klien pg).
//! Di VM ini tidak ada `psql` maupun server Postgres, jadi jalur itu diuji
//! dengan skrip `psql` tiruan; terhadap Postgres sungguhan belum terverifikasi.
//!
//! Impor ulang: sesi/cron/memori terpetakan diganti (id deterministik),
//! pesan per sesi ditulis ulang, tetapi arsip bersifat append (duplikat
//! arsip pada impor ulang disengaja agar riwayat impor tidak tertimpa).

use crate::sqlite::BasisData;
use crate::{sekarang_unix, Hasil};
use rusqlite::{params, Connection};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::path::Path;

/// 193 nama tabel TS hasil inspeksi (gabungan SQLite + Postgres, terurut).
pub const TABEL_TS_DIKENAL: &[&str] = &[
    "acp_parent_stream_events", "acp_replay_events", "acp_replay_sessions", "acp_sessions",
    "agent_database_leases", "agent_databases", "agent_deletion_journal", "agent_provenance",
    "agent_tool_usage", "apns_registration_tombstones", "apns_registrations", "audit_events",
    "audit_identity_keys", "auth_profile_state", "auth_profile_store", "backup_runs",
    "board_tabs", "board_widgets", "cache_entries", "capture_blobs",
    "capture_events", "capture_sessions", "channel_ingress_events", "channel_pairing_allow_entries",
    "channel_pairing_requests", "clawhub_promotion_claims", "config_health_entries", "config_machine_state",
    "config_revision_keys", "context_engine_turn_outbox", "conversation_deliveries", "conversations",
    "cron_job_runtime_authorities", "cron_job_scratch", "cron_jobs", "cron_run_receipts",
    "cron_run_trigger_state_retirements", "current_conversation_bindings", "delivery_queue_entries", "device_bootstrap_tokens",
    "device_pair_setup_completions", "device_pairing_browser_requests", "device_pairing_join_codes", "device_pairing_paired",
    "device_pairing_pending", "diagnostic_events", "durable_background_processes", "exec_approvals_config",
    "execution_decision_facts", "execution_identity_contexts", "execution_owner_lifecycle_bindings", "flow_runs",
    "gateway_boot_lifecycle", "gateway_restart_handoff", "gateway_restart_intent", "gateway_restart_sentinel",
    "github_personal_publication_requests", "github_publication_requests", "github_publication_session_lifecycles", "github_repository_publication_requests",
    "heartbeat_outcomes", "local_workspace_manifest_nodes", "local_workspace_projections", "local_workspace_source_path_sets",
    "local_workspace_tree_packs", "macos_port_guardian_records", "managed_outgoing_image_records", "mcp_oauth_pending_authorizations",
    "mcp_oauth_stores", "meeting_transcript_sessions", "meeting_transcript_summaries", "meeting_transcript_utterances",
    "memory_embedding_cache", "memory_entry_origins", "memory_index_chunk_provenance", "memory_index_chunk_recall_metadata",
    "memory_index_chunks", "memory_index_meta", "memory_index_sources", "memory_index_state",
    "memory_session_tombstones", "message_tool_run_outcomes", "migration_runs", "migration_sources",
    "native_hook_relay_bridges", "node_worker_launch_boots", "node_worker_launch_cleanup", "node_worker_launch_containers",
    "node_worker_launch_process_scopes", "node_worker_launches", "node_worker_prepared_workspaces", "node_worker_turns",
    "official_external_plugin_catalog_snapshots", "operator_approval_execution_identities", "operator_approval_standing_grant_generations", "operator_approval_standing_grants",
    "operator_approvals", "outbound_media_provenance", "outbound_message_execution_bindings", "outbound_message_progress",
    "plugin_binding_approvals", "plugin_blob_entries", "plugin_state_entries", "projects",
    "sandbox_persistent_execs", "sandbox_registry_entries", "schema_meta", "secret_store_entries",
    "session_canonical_validation_pending", "session_conversations", "session_creation_operations", "session_entry_snapshots",
    "session_goal_operations", "session_groups", "session_inbox", "session_input_completions",
    "session_key_contract", "session_members", "session_nodes", "session_participants",
    "session_pending_inputs", "session_progress_cards", "session_reactions", "session_repository_workspaces",
    "session_state_events", "session_state_heads", "session_suggestions", "session_transcript_active_event_facts",
    "session_transcript_active_events", "session_transcript_archives", "session_transcript_cold_archive_chunks", "session_transcript_cold_archives",
    "session_transcript_cold_cleanup_marks", "session_transcript_fts", "session_transcript_fts_rows", "session_transcript_index_state",
    "session_upstream_links", "session_watch_cursors", "session_windows", "skill_library_entries",
    "skill_library_events", "skill_library_revisions", "skill_library_uploads", "skill_upload_chunks",
    "skill_uploads", "skill_usage", "skill_workshop_activity", "skill_workshop_changes",
    "standing_intents", "standing_intents_fts", "state_leases", "subagent_runs",
    "task_delivery_state", "task_runs", "template_cron_refs", "template_installs",
    "template_mcp_server_refs", "template_package_refs", "template_workspace_files", "trajectory_archive_runs",
    "trajectory_archive_state", "trajectory_runtime_events", "transcript_event_identities", "transcript_events",
    "transcript_rewrite_watermarks", "update_runs", "user_background_images", "user_preferences",
    "user_profile_emails", "user_profile_identities", "user_profiles", "web_push_approval_deliveries",
    "web_push_subscription_monclaw_id_grants", "web_push_subscriptions", "worker_environment_credentials", "worker_environment_session_attachments",
    "worker_environment_ssh_fallback_ports", "worker_environments", "worker_inference_turns", "worker_session_placement_moves",
    "worker_session_placements", "worker_session_tool_operations", "worker_transcript_commit_heads", "worker_transcript_commits",
    "worker_turn_tool_authorities", "worker_workspace_pending_results", "worker_workspace_reconciliations", "workspace_generated_bootstrap_hashes",
    "workspace_path_aliases", "workspace_setup_state", "worktree_provisioned_file_chunks", "worktree_templates",
    "worktrees",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KategoriTabel {
    Sesi,
    Pesan,
    Memori,
    Cron,
    Pekerjaan,
    Node,
    Perangkat,
    Pairing,
    Kanal,
    Agen,
    Konfigurasi,
    Persetujuan,
    Kredensial,
    Pengguna,
    Penggunaan,
    Plugin,
    Skill,
    Audit,
    Gateway,
    Workspace,
    Worker,
    Rapat,
    Papan,
    Cache,
    Operasi,
    Publikasi,
    /// Hanya diarsipkan sebagai JSON (tetap utuh, tidak dipetakan).
    ArsipSaja,
}

/// Klasifikasi berdasarkan nama. Tabel memori generik di luar daftar eksplisit
/// (mis. `memory_notes` lama) dikenali importer dari kolomnya, bukan di sini,
/// agar `memory_index_meta` dsb. tidak salah petakan.
pub fn klasifikasi_tabel(nama: &str) -> KategoriTabel {
    match nama {
        "session_nodes" | "session_windows" | "acp_sessions" | "sessions"
        | "session_conversations" => KategoriTabel::Sesi,
        "transcript_events" | "messages" => KategoriTabel::Pesan,
        "memory_index_chunks" | "memory_notes" | "memory_items" | "notes" => KategoriTabel::Memori,
        "cron_jobs" | "cron_run_receipts" => KategoriTabel::Cron,
        _ => match crate::semantic::target_semantik(nama) {
            Some(("sessions", _)) => KategoriTabel::Sesi,
            Some(("messages", _)) => KategoriTabel::Pesan,
            Some(("memory", _)) => KategoriTabel::Memori,
            Some(("cron", _)) => KategoriTabel::Cron,
            Some(("jobs", _)) => KategoriTabel::Pekerjaan,
            Some(("nodes", _)) => KategoriTabel::Node,
            Some(("devices", _)) => KategoriTabel::Perangkat,
            Some(("pairing", _)) => KategoriTabel::Pairing,
            Some(("channels", _)) => KategoriTabel::Kanal,
            Some(("agents", _)) => KategoriTabel::Agen,
            Some(("config", _)) => KategoriTabel::Konfigurasi,
            Some(("approvals", _)) => KategoriTabel::Persetujuan,
            Some(("credentials", _)) => KategoriTabel::Kredensial,
            Some(("users", _)) => KategoriTabel::Pengguna,
            Some(("usage", _)) => KategoriTabel::Penggunaan,
            Some(("plugins", _)) => KategoriTabel::Plugin,
            Some(("skills", _)) => KategoriTabel::Skill,
            Some(("audit", _)) => KategoriTabel::Audit,
            Some(("gateway", _)) => KategoriTabel::Gateway,
            Some(("workspace", _)) => KategoriTabel::Workspace,
            Some(("workers", _)) => KategoriTabel::Worker,
            Some(("meetings", _)) => KategoriTabel::Rapat,
            Some(("board", _)) => KategoriTabel::Papan,
            Some(("cache", _)) => KategoriTabel::Cache,
            Some(("operations", _)) => KategoriTabel::Operasi,
            Some(("publications", _)) => KategoriTabel::Publikasi,
            _ => KategoriTabel::ArsipSaja,
        },
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct LaporanImporTs {
    pub tabel_sumber: Vec<String>,
    /// Tabel yang barisnya dipetakan ke tabel Rust (juga ikut diarsipkan).
    pub tabel_dipetakan: Vec<String>,
    /// Tabel yang barisnya tersimpan di `ts_import_archive`.
    pub tabel_diarsipkan: Vec<String>,
    /// Tabel sumber yang tidak ada di katalog TS hasil inspeksi
    /// (mis. tabel shadow FTS, tabel plugin) — tetap diarsipkan.
    pub tabel_di_luar_katalog: Vec<String>,
    pub baris_diarsipkan: usize,
    pub sesi: usize,
    pub pesan: usize,
    pub pesan_dilewati: usize,
    pub memori: usize,
    pub cron: usize,
    pub pekerjaan: usize,
    pub node: usize,
    pub perangkat: usize,
    pub pairing: usize,
    pub kanal: usize,
    pub agen: usize,
    pub konfigurasi: usize,
    pub persetujuan: usize,
    /// Jumlah baris kredensial tersalin opaque (nilainya tidak pernah dilaporkan).
    pub kredensial: usize,
    pub pengguna: usize,
    pub penggunaan: usize,
    pub plugin: usize,
    pub skill: usize,
    pub audit: usize,
    pub gateway: usize,
    pub workspace: usize,
    pub worker: usize,
    pub rapat: usize,
    pub papan: usize,
    pub cache: usize,
    pub operasi: usize,
    pub publikasi: usize,
    pub galat: Vec<String>,
}

impl LaporanImporTs {
    pub fn ringkasan(&self) -> String {
        format!(
            "Impor TS: {} tabel sumber, {} dipetakan ({}), {} diarsipkan ({} baris), \
             {} di luar katalog; hasil petakan: {} sesi, {} pesan ({} dilewati), \
             {} memori, {} cron, {} pekerjaan, {} node, {} perangkat, {} pairing, \
             {} kanal, {} agen, {} konfigurasi, {} persetujuan, {} kredensial, \
             {} pengguna, {} penggunaan, {} plugin, {} skill, {} audit, {} gateway, \
             {} workspace, {} worker, {} rapat, {} papan, {} cache, {} operasi, \
             {} publikasi; {} galat",
            self.tabel_sumber.len(),
            self.tabel_dipetakan.len(),
            self.tabel_dipetakan.join(", "),
            self.tabel_diarsipkan.len(),
            self.baris_diarsipkan,
            self.tabel_di_luar_katalog.len(),
            self.sesi, self.pesan, self.pesan_dilewati, self.memori, self.cron,
            self.pekerjaan, self.node, self.perangkat, self.pairing, self.kanal,
            self.agen, self.konfigurasi, self.persetujuan, self.kredensial,
            self.pengguna, self.penggunaan, self.plugin, self.skill, self.audit,
            self.gateway, self.workspace, self.worker, self.rapat, self.papan,
            self.cache, self.operasi, self.publikasi,
            self.galat.len(),
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PekerjaanCron {
    pub id: String,
    pub expr: String,
    pub prompt: String,
    pub enabled: bool,
    pub last_run: Option<i64>,
}

fn kutip_ident(nama: &str) -> String {
    format!("\"{}\"", nama.replace('"', "\"\""))
}

const ABJAD_B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
fn enkode_base64(data: &[u8]) -> String {
    let mut keluar = String::with_capacity(data.len().div_ceil(3) * 4);
    for potong in data.chunks(3) {
        let b = [potong[0], *potong.get(1).unwrap_or(&0), *potong.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        keluar.push(ABJAD_B64[(n >> 18) as usize & 63] as char);
        keluar.push(ABJAD_B64[(n >> 12) as usize & 63] as char);
        keluar.push(if potong.len() > 1 { ABJAD_B64[(n >> 6) as usize & 63] as char } else { '=' });
        keluar.push(if potong.len() > 2 { ABJAD_B64[n as usize & 63] as char } else { '=' });
    }
    keluar
}

fn nilai_sqlite_ke_json(v: rusqlite::types::Value) -> Value {
    use rusqlite::types::Value as V;
    match v {
        V::Null => Value::Null,
        V::Integer(i) => json!(i),
        V::Real(r) => json!(r),
        V::Text(t) => Value::String(t),
        V::Blob(b) => json!({"$blob_base64": enkode_base64(&b)}),
    }
}

fn ambil_str<'a>(baris: &'a Value, kunci: &[&str]) -> Option<&'a str> {
    kunci.iter().find_map(|k| baris.get(k).and_then(Value::as_str))
        .filter(|s| !s.trim().is_empty())
}

/// Angka dari JSON (number atau string numerik); milidetik dinormalkan ke detik.
fn ambil_waktu(baris: &Value, kunci: &[&str]) -> Option<i64> {
    let mentah = kunci.iter().find_map(|k| {
        baris.get(k).and_then(|v| {
            v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))
                .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
        })
    })?;
    Some(if mentah > 100_000_000_000 { mentah / 1000 } else { mentah })
}

fn ambil_bool(baris: &Value, kunci: &[&str]) -> Option<bool> {
    kunci.iter().find_map(|k| {
        baris.get(k).and_then(|v| {
            v.as_bool().or_else(|| v.as_i64().map(|i| i != 0))
        })
    })
}

impl BasisData {
    pub fn pastikan_tabel_arsip(&self) -> Hasil<()> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS ts_import_archive(
               id INTEGER PRIMARY KEY AUTOINCREMENT,
               source_table TEXT NOT NULL,
               source_db TEXT NOT NULL,
               row_json TEXT NOT NULL,
               imported_at INTEGER NOT NULL);
             CREATE INDEX IF NOT EXISTS idx_ts_import_archive_table
               ON ts_import_archive(source_table);",
        ).map_err(|e| e.to_string())
    }

    pub fn hitung_arsip(&self, tabel: Option<&str>) -> Hasil<usize> {
        self.pastikan_tabel_arsip()?;
        let n: i64 = match tabel {
            Some(t) => self.conn.query_row(
                "SELECT COUNT(*) FROM ts_import_archive WHERE source_table=?1",
                params![t], |r| r.get(0)).map_err(|e| e.to_string())?,
            None => self.conn.query_row(
                "SELECT COUNT(*) FROM ts_import_archive", [], |r| r.get(0))
                .map_err(|e| e.to_string())?,
        };
        Ok(n.max(0) as usize)
    }

    pub fn daftar_cron(&self) -> Hasil<Vec<PekerjaanCron>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, expr, prompt, enabled, last_run FROM cron_jobs ORDER BY id",
        ).map_err(|e| e.to_string())?;
        let baris = stmt.query_map([], |r| {
            Ok(PekerjaanCron {
                id: r.get(0)?, expr: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                prompt: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                enabled: r.get::<_, Option<i64>>(3)?.unwrap_or(1) != 0,
                last_run: r.get(4)?,
            })
        }).map_err(|e| e.to_string())?;
        baris.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }

    /// Impor penuh dari berkas SQLite TS: arsipkan semua, petakan yang dikenal.
    pub fn impor_ts_sqlite(&self, sumber: &Path) -> Hasil<LaporanImporTs> {
        if !sumber.exists() {
            return Err(format!("Berkas SQLite sumber tidak ada: {}", sumber.display()));
        }
        let lama = Connection::open_with_flags(
            sumber, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        ).map_err(|e| format!("Buka SQLite lama {}: {e}", sumber.display()))?;
        let mut nama_tabel: Vec<String> = Vec::new();
        {
            let mut stmt = lama.prepare(
                "SELECT name FROM sqlite_master WHERE type='table' ORDER BY name",
            ).map_err(|e| e.to_string())?;
            let baris = stmt.query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            for n in baris { nama_tabel.push(n.map_err(|e| e.to_string())?); }
        }
        let mut semua: Vec<(String, Vec<Value>)> = Vec::new();
        let mut galat_awal: Vec<String> = Vec::new();
        for tabel in nama_tabel {
            if tabel == "sqlite_sequence" || tabel.starts_with("sqlite_stat") {
                continue; // internal SQLite, bukan data aplikasi
            }
            match baca_semua_baris(&lama, &tabel) {
                Ok(baris) => semua.push((tabel, baris)),
                Err(e) => galat_awal.push(format!("{tabel}: {e}")),
            }
        }
        let mut laporan = self.impor_ts_baris(&sumber.display().to_string(), semua)?;
        laporan.galat.splice(0..0, galat_awal);
        Ok(laporan)
    }

    /// Inti impor dari baris JSON per tabel (dipakai SQLite & Postgres).
    pub fn impor_ts_baris(
        &self,
        label_sumber: &str,
        tabel_baris: Vec<(String, Vec<Value>)>,
    ) -> Hasil<LaporanImporTs> {
        self.pastikan_tabel_arsip()?;
        let mut lap = LaporanImporTs::default();
        let kini = sekarang_unix() as i64;
        for (tabel, baris) in &tabel_baris {
            lap.tabel_sumber.push(tabel.clone());
            if !TABEL_TS_DIKENAL.contains(&tabel.as_str()) {
                lap.tabel_di_luar_katalog.push(tabel.clone());
            }
            // 1) Arsipkan utuh apa pun kategorinya.
            {
                let mut stmt = self.conn.prepare(
                    "INSERT INTO ts_import_archive(source_table, source_db, row_json, imported_at)
                     VALUES(?1, ?2, ?3, ?4)",
                ).map_err(|e| e.to_string())?;
                for b in baris {
                    stmt.execute(params![
                        tabel, label_sumber,
                        serde_json::to_string(&crate::semantic::salinan_arsip_aman(tabel, b))
                            .map_err(|e| e.to_string())?, kini
                    ]).map_err(|e| e.to_string())?;
                    lap.baris_diarsipkan += 1;
                }
            }
            lap.tabel_diarsipkan.push(tabel.clone());
            // 2) Petakan yang dikenali (termasuk memori generik berkolom teks).
            let kategori = kategori_efektif(tabel, baris);
            if kategori != KategoriTabel::ArsipSaja {
                lap.tabel_dipetakan.push(tabel.clone());
                self.petakan(tabel, kategori, baris, &mut lap)?;
            }
        }
        Ok(lap)
    }

    fn petakan(
        &self,
        tabel: &str,
        kategori: KategoriTabel,
        baris: &[Value],
        lap: &mut LaporanImporTs,
    ) -> Hasil<()> {
        // Domain semantik baru + session_conversations/cron_run_receipts.
        if let Some(n) = self.petakan_semantik(tabel, baris)? {
            match kategori {
                KategoriTabel::Sesi => lap.sesi += n,
                KategoriTabel::Memori => lap.memori += n,
                KategoriTabel::Cron => lap.cron += n,
                KategoriTabel::Pekerjaan => lap.pekerjaan += n,
                KategoriTabel::Node => lap.node += n,
                KategoriTabel::Perangkat => lap.perangkat += n,
                KategoriTabel::Pairing => lap.pairing += n,
                KategoriTabel::Kanal => lap.kanal += n,
                KategoriTabel::Agen => lap.agen += n,
                KategoriTabel::Konfigurasi => lap.konfigurasi += n,
                KategoriTabel::Persetujuan => lap.persetujuan += n,
                KategoriTabel::Kredensial => lap.kredensial += n,
                KategoriTabel::Pengguna => lap.pengguna += n,
                KategoriTabel::Penggunaan => lap.penggunaan += n,
                KategoriTabel::Plugin => lap.plugin += n,
                KategoriTabel::Skill => lap.skill += n,
                KategoriTabel::Audit => lap.audit += n,
                KategoriTabel::Gateway => lap.gateway += n,
                KategoriTabel::Workspace => lap.workspace += n,
                KategoriTabel::Worker => lap.worker += n,
                KategoriTabel::Rapat => lap.rapat += n,
                KategoriTabel::Papan => lap.papan += n,
                KategoriTabel::Cache => lap.cache += n,
                KategoriTabel::Operasi => lap.operasi += n,
                KategoriTabel::Publikasi => lap.publikasi += n,
                _ => {}
            }
            return Ok(());
        }
        match kategori {
            KategoriTabel::Sesi => {
                for b in baris {
                    let Some(id) = ambil_str(b, &[
                        "current_session_id", "session_id", "id", "session_key",
                    ]) else { continue };
                    let dibuat = ambil_waktu(b, &["created_at", "session_started_at", "updated_at"])
                        .unwrap_or_else(|| sekarang_unix() as i64);
                    let diperbarui = ambil_waktu(b, &["updated_at", "last_activity_at", "created_at"])
                        .unwrap_or(dibuat);
                    self.pastikan_skema_semantik()?;
                    self.conn.execute(
                        "INSERT INTO sessions(id, created_at, updated_at, session_key, agent_id,\
                         channel, account_id, model, model_provider, status, label,\
                         parent_session_key, entry_json) \
                         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13) \
                         ON CONFLICT(id) DO UPDATE SET updated_at=excluded.updated_at,\
                         session_key=COALESCE(excluded.session_key,sessions.session_key),\
                         channel=COALESCE(excluded.channel,sessions.channel),\
                         account_id=COALESCE(excluded.account_id,sessions.account_id),\
                         model=COALESCE(excluded.model,sessions.model),\
                         status=COALESCE(excluded.status,sessions.status),\
                         label=COALESCE(excluded.label,sessions.label),\
                         parent_session_key=COALESCE(excluded.parent_session_key,sessions.parent_session_key),\
                         entry_json=COALESCE(excluded.entry_json,sessions.entry_json)",
                        params![id, dibuat, diperbarui,
                                ambil_str(b, &["session_key"]),
                                ambil_str(b, &["agent", "agent_id"]),
                                ambil_str(b, &["channel"]),
                                ambil_str(b, &["account_id"]),
                                ambil_str(b, &["model"]),
                                ambil_str(b, &["model_provider"]),
                                ambil_str(b, &["status", "state"]),
                                ambil_str(b, &["label", "display_name"]),
                                ambil_str(b, &["parent_session_key", "spawned_by"]),
                                ambil_str(b, &["entry_json"])],
                    ).map_err(|e| e.to_string())?;
                    lap.sesi += 1;
                }
            }
            KategoriTabel::Pesan => self.petakan_pesan(tabel, baris, lap)?,
            KategoriTabel::Memori => {
                for (i, b) in baris.iter().enumerate() {
                    let Some(teks) = ambil_str(b, &["text", "content"]) else { continue };
                    let id_asli = ["chunk_rowid", "id", "rowid"].iter().find_map(|k| {
                        b.get(k).and_then(Value::as_i64)
                    }).unwrap_or(i as i64 + 1);
                    // Offset agar tidak menabrak memori native Rust.
                    let id = if id_asli >= 2_000_000 { id_asli } else { 2_000_000 + id_asli.max(0) };
                    let mut tags = vec!["impor-ts".to_string(), tabel.to_string()];
                    if let Some(path) = ambil_str(b, &["path", "source"]) {
                        tags.push(path.to_string());
                    }
                    self.pastikan_skema_semantik()?;
                    self.conn.execute(
                        "INSERT OR REPLACE INTO memory_items(id, text, tags, created_at,\
                         path, source, hash, model, start_line, end_line, chunk_id) \
                         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                        params![
                            id, teks,
                            serde_json::to_string(&tags).unwrap_or_else(|_| "[]".into()),
                            ambil_waktu(b, &["updated_at", "created_at"])
                                .unwrap_or_else(|| sekarang_unix() as i64),
                            ambil_str(b, &["path"]), ambil_str(b, &["source"]),
                            ambil_str(b, &["hash"]), ambil_str(b, &["model"]),
                            b.get("start_line").and_then(Value::as_i64),
                            b.get("end_line").and_then(Value::as_i64),
                            ambil_str(b, &["id"]),
                        ],
                    ).map_err(|e| e.to_string())?;
                    lap.memori += 1;
                }
            }
            KategoriTabel::Cron => {
                for b in baris {
                    let job: Value = ambil_str(b, &["job_json"])
                        .and_then(|s| serde_json::from_str(s).ok())
                        .unwrap_or(Value::Null);
                    let Some(id) = ambil_str(b, &["job_id", "id"])
                        .or_else(|| ambil_str(&job, &["id", "name"]))
                        .or_else(|| ambil_str(b, &["name"])) else { continue };
                    let expr = cari_str_bersarang(&job, &[
                        &["schedule", "expr"], &["schedule", "cron"], &["schedule"],
                        &["cron"], &["expr"],
                    ]).or_else(|| ambil_str(b, &["schedule_identity", "expr", "cron"]).map(String::from))
                        .unwrap_or_default();
                    let prompt = cari_str_bersarang(&job, &[
                        &["payload", "message"], &["payload", "text"], &["payload", "prompt"],
                        &["prompt"], &["message"], &["text"],
                    ]).or_else(|| ambil_str(b, &["prompt", "description"]).map(String::from))
                        .unwrap_or_default();
                    let enabled = ambil_bool(b, &["enabled"])
                        .or_else(|| ambil_bool(&job, &["enabled"])).unwrap_or(true);
                    let state: Value = ambil_str(b, &["state_json"])
                        .and_then(|s| serde_json::from_str(s).ok())
                        .unwrap_or(Value::Null);
                    let last_run = ambil_waktu(&state, &["lastRunAtMs", "last_run_at", "lastRunAt"])
                        .or_else(|| ambil_waktu(b, &["last_run"]));
                    self.pastikan_skema_semantik()?;
                    self.conn.execute(
                        "INSERT OR REPLACE INTO cron_jobs(id, expr, prompt, enabled, last_run,\
                         store_key, name, agent_id, schedule_identity, description,\
                         job_json, state_json) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
                        params![id, expr, prompt, enabled as i64, last_run,
                                ambil_str(b, &["store_key"]),
                                ambil_str(b, &["name"]).or_else(|| ambil_str(&job, &["name"])),
                                ambil_str(b, &["agent_id", "owner_agent_id"]),
                                ambil_str(b, &["schedule_identity"]),
                                ambil_str(b, &["description"]),
                                ambil_str(b, &["job_json"]),
                                ambil_str(b, &["state_json"])],
                    ).map_err(|e| e.to_string())?;
                    lap.cron += 1;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn petakan_pesan(&self, tabel: &str, baris: &[Value], lap: &mut LaporanImporTs) -> Hasil<()> {
        // Urutkan per sesi menurut seq agar transkrip tidak acak.
        let mut terurut: Vec<&Value> = baris.iter().collect();
        terurut.sort_by_key(|b| b.get("seq").and_then(Value::as_i64).unwrap_or(0));
        let mut sesi_terlihat: BTreeSet<String> = BTreeSet::new();
        let mut siap: Vec<(String, String, String, i64, Option<i64>)> = Vec::new();
        for b in terurut {
            let Some(session_id) = ambil_str(b, &["session_id", "session_key"]) else {
                lap.pesan_dilewati += 1;
                continue;
            };
            let (role, content) = if tabel == "transcript_events" {
                let Some(event) = ambil_str(b, &["event_json"])
                    .and_then(|s| serde_json::from_str::<Value>(s).ok())
                else {
                    // event_zstd terkompresi / event_json kosong: baris tetap
                    // utuh di arsip, hanya tidak bisa dipetakan jadi pesan.
                    lap.pesan_dilewati += 1;
                    continue;
                };
                let pesan = event.get("message").unwrap_or(&event);
                let role = ambil_str(pesan, &["role"])
                    .or_else(|| ambil_str(b, &["message_role"]))
                    .unwrap_or("user").to_string();
                let content = teks_konten(pesan.get("content"));
                (role, content)
            } else {
                (ambil_str(b, &["role"]).unwrap_or("user").to_string(),
                 teks_konten(b.get("content")))
            };
            if content.trim().is_empty() {
                lap.pesan_dilewati += 1;
                continue;
            }
            sesi_terlihat.insert(session_id.to_string());
            siap.push((
                session_id.to_string(), role, content,
                ambil_waktu(b, &["created_at"]).unwrap_or_else(|| sekarang_unix() as i64),
                b.get("seq").and_then(Value::as_i64),
            ));
        }
        // Tulis ulang pesan sesi yang diimpor (impor ulang tidak menggandakan).
        for sesi in &sesi_terlihat {
            self.conn.execute(
                "INSERT OR IGNORE INTO sessions(id, created_at, updated_at) VALUES(?1, ?2, ?2)",
                params![sesi, sekarang_unix() as i64],
            ).map_err(|e| e.to_string())?;
            self.conn.execute("DELETE FROM messages WHERE session_id=?1", params![sesi])
                .map_err(|e| e.to_string())?;
        }
        self.pastikan_skema_semantik()?;
        for (session_id, role, content, dibuat, seq) in siap {
            let role = match role.as_str() {
                "system" | "user" | "assistant" | "tool" => role,
                _ => "user".to_string(),
            };
            self.conn.execute(
                "INSERT INTO messages(session_id, role, content, tool_calls, tool_call_id, name, created_at, seq, source_table)
                 VALUES(?1, ?2, ?3, '[]', NULL, NULL, ?4, ?5, ?6)",
                params![session_id, role, content, dibuat, seq, tabel],
            ).map_err(|e| e.to_string())?;
            lap.pesan += 1;
        }
        Ok(())
    }

    /// Impor dari Postgres lewat `psql` bila `DATABASE_URL` diatur.
    pub fn impor_postgres_dari_env(&self) -> Hasil<LaporanImporTs> {
        let url = std::env::var("DATABASE_URL").ok()
            .filter(|v| !v.trim().is_empty())
            .ok_or("DATABASE_URL belum diatur; impor Postgres dilewati. \
                    Set DATABASE_URL=postgres://... untuk mengimpor lewat psql.")?;
        self.impor_dari_postgres(&url)
    }

    pub fn impor_dari_postgres(&self, database_url: &str) -> Hasil<LaporanImporTs> {
        self.impor_dari_postgres_dengan(database_url, Path::new("psql"))
    }

    /// Sama seperti `impor_dari_postgres` dengan jalur psql eksplisit (uji).
    /// URL tidak pernah ditulis ke pesan galat (bisa memuat kata sandi);
    /// catatan: URL diteruskan sebagai argumen psql, jadi terlihat di
    /// daftar proses mesin lokal selama impor berjalan.
    pub fn impor_dari_postgres_dengan(
        &self,
        database_url: &str,
        psql: &Path,
    ) -> Hasil<LaporanImporTs> {
        let daftar = jalankan_psql(psql, database_url,
            "SELECT table_name FROM information_schema.tables \
             WHERE table_schema='public' AND table_type='BASE TABLE' ORDER BY table_name")?;
        let mut semua: Vec<(String, Vec<Value>)> = Vec::new();
        let mut galat: Vec<String> = Vec::new();
        for tabel in daftar.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if !tabel.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                galat.push(format!("Nama tabel Postgres tidak aman, dilewati: {tabel:?}"));
                continue;
            }
            let sql = format!("SELECT row_to_json(t)::text FROM {} t", kutip_ident(tabel));
            match jalankan_psql(psql, database_url, &sql) {
                Ok(keluaran) => {
                    let mut baris = Vec::new();
                    for baris_teks in keluaran.lines().filter(|l| !l.trim().is_empty()) {
                        match serde_json::from_str::<Value>(baris_teks) {
                            Ok(v) => baris.push(v),
                            Err(e) => galat.push(format!("{tabel}: baris JSON psql tidak valid: {e}")),
                        }
                    }
                    semua.push((tabel.to_string(), baris));
                }
                Err(e) => galat.push(format!("{tabel}: {e}")),
            }
        }
        let mut lap = self.impor_ts_baris("postgres", semua)?;
        lap.galat.splice(0..0, galat);
        Ok(lap)
    }
}

fn jalankan_psql(psql: &Path, database_url: &str, sql: &str) -> Hasil<String> {
    let keluaran = std::process::Command::new(psql)
        .args(["-X", "-v", "ON_ERROR_STOP=1", "-A", "-t", "-c", sql, database_url])
        .output()
        .map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                "Perintah psql tidak ditemukan. Pasang klien PostgreSQL (psql) \
                 untuk mengimpor dari Postgres.".to_string()
            } else {
                format!("Jalankan psql: {e}")
            }
        })?;
    if !keluaran.status.success() {
        let stderr = String::from_utf8_lossy(&keluaran.stderr);
        let potong: String = stderr.chars().take(500).collect();
        return Err(format!("psql gagal ({}): {}", keluaran.status, potong.trim()));
    }
    Ok(String::from_utf8_lossy(&keluaran.stdout).to_string())
}

/// Kategori efektif: daftar eksplisit + memori generik lama berkolom teks.
fn kategori_efektif(tabel: &str, baris: &[Value]) -> KategoriTabel {
    let dasar = klasifikasi_tabel(tabel);
    if dasar != KategoriTabel::ArsipSaja { return dasar; }
    let rendah = tabel.to_ascii_lowercase();
    let punya_teks = baris.iter().any(|b| {
        b.as_object().map(|o| o.contains_key("text") || o.contains_key("content"))
            .unwrap_or(false)
    });
    if (rendah.contains("memor") || rendah.contains("note")) && punya_teks
        && !TABEL_TS_DIKENAL.contains(&tabel)
    {
        return KategoriTabel::Memori;
    }
    KategoriTabel::ArsipSaja
}

fn cari_str_bersarang(nilai: &Value, jalur: &[&[&str]]) -> Option<String> {
    for j in jalur {
        let mut kini = nilai;
        let mut ketemu = true;
        for kunci in *j {
            match kini.get(kunci) {
                Some(v) => kini = v,
                None => { ketemu = false; break; }
            }
        }
        if ketemu {
            if let Some(s) = kini.as_str().filter(|s| !s.trim().is_empty()) {
                return Some(s.to_string());
            }
        }
    }
    None
}

/// Konten pesan TS: string, atau array bagian `{type:"text", text:...}`.
fn teks_konten(konten: Option<&Value>) -> String {
    match konten {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(bagian)) => bagian.iter()
            .filter_map(|b| {
                b.as_str().map(String::from)
                    .or_else(|| b.get("text").and_then(Value::as_str).map(String::from))
            })
            .collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

fn baca_semua_baris(conn: &Connection, tabel: &str) -> Hasil<Vec<Value>> {
    let mut stmt = conn.prepare(&format!("SELECT * FROM {}", kutip_ident(tabel)))
        .map_err(|e| e.to_string())?;
    let kolom: Vec<String> = stmt.column_names().iter().map(|s| s.to_string()).collect();
    let mut baris_query = stmt.query([]).map_err(|e| e.to_string())?;
    let mut keluar = Vec::new();
    while let Some(baris) = baris_query.next().map_err(|e| e.to_string())? {
        let mut objek = Map::new();
        for (i, nama) in kolom.iter().enumerate() {
            let nilai: rusqlite::types::Value = baris.get(i).map_err(|e| e.to_string())?;
            objek.insert(nama.clone(), nilai_sqlite_ke_json(nilai));
        }
        keluar.push(Value::Object(objek));
    }
    Ok(keluar)
}

// ---------------------------------------------------------------------------
// Urai skema Postgres hasil generate + DDL setara.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub struct KolomPg {
    pub nama: String,
    pub tipe: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TabelPg {
    pub nama: String,
    pub kolom: Vec<KolomPg>,
    pub kunci_primer: Option<String>,
}

/// Urai pernyataan `CREATE TABLE` dari DDL Postgres (format hasil generate
/// TS: nama terkuotip, tipe seperti `text COLLATE "C"`, `bigint`, `bytea`,
/// `double precision`, constraint CHECK/FK terpisah diabaikan kecuali
/// PRIMARY KEY). Pernyataan lain (CREATE FUNCTION/INDEX, ALTER) dilewati.
pub fn urai_skema_postgres(sql: &str) -> Vec<TabelPg> {
    let rendah = sql.to_ascii_lowercase();
    let mut hasil = Vec::new();
    let mut cari_dari = 0usize;
    while let Some(pos) = rendah[cari_dari..].find("create table") {
        let mulai = cari_dari + pos + "create table".len();
        let sisa = &sql[mulai..];
        let sisa_trim = sisa.trim_start();
        let sisa_trim = sisa_trim.strip_prefix("IF NOT EXISTS")
            .or_else(|| sisa_trim.strip_prefix("if not exists"))
            .map(str::trim_start).unwrap_or(sisa_trim);
        // Nama tabel: terkuotip atau telanjang, boleh berawalan skema.
        let (nama, setelah_nama) = match baca_ident(sisa_trim) {
            Some(x) => x,
            None => { cari_dari = mulai; continue; }
        };
        let nama = nama.rsplit('.').next().unwrap_or(&nama).to_string();
        let setelah_nama = setelah_nama.trim_start();
        let Some(badan) = setelah_nama.strip_prefix('(') else {
            cari_dari = mulai;
            continue;
        };
        let Some((isi, terpakai)) = ambil_seimbang(badan) else { break };
        let mut tabel = TabelPg { nama, kolom: Vec::new(), kunci_primer: None };
        for bagian in pisah_koma_atas(&isi) {
            let bagian = bagian.trim();
            if bagian.is_empty() { continue; }
            let atas = bagian.to_ascii_uppercase();
            if atas.starts_with("PRIMARY KEY") {
                tabel.kunci_primer = Some(bagian.to_string());
                continue;
            }
            if ["FOREIGN KEY", "CHECK", "UNIQUE", "CONSTRAINT", "EXCLUDE", "LIKE"]
                .iter().any(|a| atas.starts_with(a))
            {
                continue;
            }
            if let Some((nama_kolom, sisa_kolom)) = baca_ident(bagian) {
                let tipe = ekstrak_tipe(sisa_kolom.trim());
                if !tipe.is_empty() {
                    tabel.kolom.push(KolomPg { nama: nama_kolom, tipe });
                }
            }
        }
        if !tabel.kolom.is_empty() {
            hasil.push(tabel);
        }
        cari_dari = sql.len() - badan.len() + terpakai;
    }
    hasil
}

fn baca_ident(s: &str) -> Option<(String, &str)> {
    let s = s.trim_start();
    if let Some(sisa) = s.strip_prefix('"') {
        let akhir = sisa.find('"')?;
        let nama = &sisa[..akhir];
        let setelah = &sisa[akhir + 1..];
        // Skema.tabel terkuotip sebagian: "public"."tabel" / public."tabel".
        if let Some(lanjut) = setelah.strip_prefix('.') {
            if let Some((nama2, setelah2)) = baca_ident(lanjut) {
                return Some((format!("{nama}.{nama2}"), setelah2));
            }
        }
        Some((nama.to_string(), setelah))
    } else {
        let panjang = s.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '.')
            .map(char::len_utf8).sum::<usize>();
        if panjang == 0 { return None; }
        let (nama, setelah) = (&s[..panjang], &s[panjang..]);
        // public."tabel": bagian telanjang berakhir titik, lanjutkan terkuotip.
        if let Some(awalan) = nama.strip_suffix('.') {
            if let Some((nama2, setelah2)) = baca_ident(setelah) {
                return Some((format!("{awalan}.{nama2}"), setelah2));
            }
        }
        Some((nama.to_string(), setelah))
    }
}

/// Isi di dalam kurung seimbang pertama; mengembalikan (isi, byte terpakai
/// termasuk kurung tutup). Menghormati string '...' dan ident "...".
fn ambil_seimbang(s: &str) -> Option<(String, usize)> {
    let byte = s.as_bytes();
    let (mut dalam, mut i) = (1i32, 0usize);
    let (mut kutip_tunggal, mut kutip_ganda) = (false, false);
    while i < byte.len() {
        match byte[i] {
            b'\'' if !kutip_ganda => {
                if kutip_tunggal && byte.get(i + 1) == Some(&b'\'') { i += 1; }
                else { kutip_tunggal = !kutip_tunggal; }
            }
            b'"' if !kutip_tunggal => kutip_ganda = !kutip_ganda,
            b'(' if !kutip_tunggal && !kutip_ganda => dalam += 1,
            b')' if !kutip_tunggal && !kutip_ganda => {
                dalam -= 1;
                if dalam == 0 {
                    return Some((s[..i].to_string(), i + 1));
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn pisah_koma_atas(s: &str) -> Vec<String> {
    let byte = s.as_bytes();
    let (mut dalam, mut mulai, mut hasil) = (0i32, 0usize, Vec::new());
    let (mut kutip_tunggal, mut kutip_ganda) = (false, false);
    for i in 0..byte.len() {
        match byte[i] {
            b'\'' if !kutip_ganda => kutip_tunggal = !kutip_tunggal,
            b'"' if !kutip_tunggal => kutip_ganda = !kutip_ganda,
            b'(' if !kutip_tunggal && !kutip_ganda => dalam += 1,
            b')' if !kutip_tunggal && !kutip_ganda => dalam -= 1,
            b',' if dalam == 0 && !kutip_tunggal && !kutip_ganda => {
                hasil.push(s[mulai..i].to_string());
                mulai = i + 1;
            }
            _ => {}
        }
    }
    hasil.push(s[mulai..].to_string());
    hasil
}

/// Tipe kolom dari sisa definisi: token sampai kata kunci constraint.
fn ekstrak_tipe(sisa: &str) -> String {
    const BERHENTI: &[&str] = &[
        "NOT", "NULL", "DEFAULT", "PRIMARY", "REFERENCES", "CHECK", "COLLATE",
        "GENERATED", "UNIQUE", "CONSTRAINT",
    ];
    let mut token: Vec<&str> = Vec::new();
    for t in sisa.split_whitespace() {
        let bersih = t.trim_end_matches(',');
        if BERHENTI.contains(&bersih.to_ascii_uppercase().as_str()) { break; }
        token.push(bersih);
        // Tipe majemuk yang dikenal selesai dalam 2-4 token; sisanya constraint.
        let gabung = token.join(" ").to_ascii_lowercase();
        if ["double precision", "timestamp with time zone", "timestamp without time zone",
            "time with time zone", "bit varying", "character varying"]
            .contains(&gabung.as_str())
        {
            break;
        }
        if token.len() >= 4 { break; }
    }
    token.join(" ")
}

fn tipe_sqlite(tipe_pg: &str) -> &'static str {
    let t = tipe_pg.to_ascii_lowercase();
    if t.contains("bytea") || t.contains("blob") { "BLOB" }
    else if t.contains("double") || t.contains("real") || t.contains("numeric")
        || t.contains("decimal") || t == "float" { "REAL" }
    else if t.contains("int") || t.contains("bool") || t.contains("serial") { "INTEGER" }
    else { "TEXT" } // text/json/jsonb/uuid/timestamp/dll.
}

/// DDL SQLite setara (tipe dipetakan, PRIMARY KEY dipertahankan;
/// CHECK/FK/default Postgres tidak dibawa — data tetap utuh lewat arsip).
pub fn buat_ddl_sqlite(tabel: &[TabelPg]) -> String {
    let mut keluar = String::new();
    for t in tabel {
        let mut definisi: Vec<String> = t.kolom.iter()
            .map(|k| format!("{} {}", kutip_ident(&k.nama), tipe_sqlite(&k.tipe)))
            .collect();
        if let Some(pk) = &t.kunci_primer {
            definisi.push(pk.clone());
        }
        keluar.push_str(&format!(
            "CREATE TABLE IF NOT EXISTS {} ({});\n",
            kutip_ident(&t.nama), definisi.join(", ")
        ));
    }
    keluar
}

/// DDL Postgres ternormalisasi dari hasil uraian (tipe + PRIMARY KEY).
pub fn buat_ddl_postgres(tabel: &[TabelPg]) -> String {
    let mut keluar = String::new();
    for t in tabel {
        let mut definisi: Vec<String> = t.kolom.iter()
            .map(|k| format!("{} {}", kutip_ident(&k.nama), k.tipe))
            .collect();
        if let Some(pk) = &t.kunci_primer {
            definisi.push(pk.clone());
        }
        keluar.push_str(&format!(
            "CREATE TABLE IF NOT EXISTS {} ({});\n",
            kutip_ident(&t.nama), definisi.join(", ")
        ));
    }
    keluar
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn dir_uji(nama: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("monclaw-ts-impor-{nama}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn katalog_dan_klasifikasi() {
        assert_eq!(TABEL_TS_DIKENAL.len(), 193);
        let mut terurut = TABEL_TS_DIKENAL.to_vec();
        terurut.sort_unstable();
        terurut.dedup();
        assert_eq!(terurut.len(), 193, "katalog harus unik");
        assert_eq!(TABEL_TS_DIKENAL, terurut.as_slice(), "katalog harus terurut");
        for wajib in ["cron_jobs", "session_nodes", "transcript_events",
                      "memory_index_chunks", "user_profiles", "standing_intents_fts"] {
            assert!(TABEL_TS_DIKENAL.contains(&wajib), "{wajib}");
        }
        assert_eq!(klasifikasi_tabel("cron_jobs"), KategoriTabel::Cron);
        assert_eq!(klasifikasi_tabel("memory_index_meta"), KategoriTabel::Memori);
        assert_eq!(klasifikasi_tabel("board_widgets"), KategoriTabel::Papan);
        assert_eq!(klasifikasi_tabel("user_profiles"), KategoriTabel::Pengguna);
        assert_eq!(klasifikasi_tabel("worker_environments"), KategoriTabel::Worker);
        // Hanya dua indeks FTS virtual yang arsip-saja.
        assert_eq!(klasifikasi_tabel("session_transcript_fts"), KategoriTabel::ArsipSaja);
        assert_eq!(klasifikasi_tabel("standing_intents_fts"), KategoriTabel::ArsipSaja);
    }

    #[test]
    fn impor_fixture_ts_penuh() {
        let d = dir_uji("fixture");
        let lama_jalur = d.join("ts.db");
        {
            let lama = Connection::open(&lama_jalur).unwrap();
            lama.execute_batch(
                "CREATE TABLE session_nodes(session_key TEXT PRIMARY KEY,
                   current_session_id TEXT, entry_json TEXT, created_at INTEGER, updated_at INTEGER);
                 INSERT INTO session_nodes VALUES('k1','s1','{\"x\":1}',1700000000000,1700000001000);
                 CREATE TABLE transcript_events(session_id TEXT, seq INTEGER,
                   event_json TEXT, created_at INTEGER, event_zstd BLOB, message_role TEXT);
                 INSERT INTO transcript_events VALUES('s1',2,
                   '{\"message\":{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"halo juga\"}]}}',
                   1700000002,NULL,'assistant');
                 INSERT INTO transcript_events VALUES('s1',1,
                   '{\"message\":{\"role\":\"user\",\"content\":\"halo\"}}',1700000001,NULL,'user');
                 INSERT INTO transcript_events VALUES('s1',3,NULL,1700000003,X'28B52FFD','user');
                 CREATE TABLE memory_index_chunks(chunk_rowid INTEGER PRIMARY KEY, id TEXT,
                   path TEXT, text TEXT, embedding BLOB, updated_at INTEGER);
                 INSERT INTO memory_index_chunks VALUES(7,'c7','MEMORY.md','Emman suka kopi',X'0102',1700000000);
                 CREATE TABLE cron_jobs(store_key TEXT, job_id TEXT, name TEXT, enabled INTEGER,
                   job_json TEXT, state_json TEXT, updated_at INTEGER);
                 INSERT INTO cron_jobs VALUES('main','job-1','pagi',1,
                   '{\"schedule\":{\"expr\":\"0 7 * * *\"},\"payload\":{\"message\":\"sapa pagi\"}}',
                   '{\"lastRunAtMs\":1700000000000}',1700000000);
                 CREATE TABLE board_widgets(session_key TEXT, name TEXT, html BLOB);
                 INSERT INTO board_widgets VALUES('k1','w1',X'3C703E');
                 CREATE TABLE tabel_plugin_asing(id INTEGER PRIMARY KEY AUTOINCREMENT, data TEXT);
                 INSERT INTO tabel_plugin_asing(data) VALUES('rahasia plugin');",
            ).unwrap();
        }
        let db = BasisData::buka(&d.join("baru")).unwrap();
        let lap = db.impor_ts_sqlite(&lama_jalur).unwrap();
        assert_eq!(lap.tabel_sumber.len(), 6, "{lap:?}");
        assert_eq!(lap.tabel_diarsipkan.len(), 6);
        assert_eq!(lap.baris_diarsipkan, 1 + 3 + 1 + 1 + 1 + 1);
        assert_eq!(lap.tabel_di_luar_katalog, vec!["tabel_plugin_asing".to_string()]);
        for t in ["session_nodes", "transcript_events", "memory_index_chunks", "cron_jobs"] {
            assert!(lap.tabel_dipetakan.contains(&t.to_string()), "{t} harus terpetakan: {lap:?}");
        }
        assert!(lap.tabel_dipetakan.contains(&"board_widgets".to_string()));
        assert_eq!(lap.papan, 1);
        assert_eq!(db.hitung_semantik("board_records").unwrap(), 1);
        assert_eq!((lap.sesi, lap.pesan, lap.pesan_dilewati, lap.memori, lap.cron),
                   (1, 2, 1, 1, 1), "{lap:?}");
        // Hasil petakan bisa dibaca lewat API Rust biasa, urutan seq benar.
        let sesi = db.muat_sesi("s1").unwrap().unwrap();
        assert_eq!(sesi.messages.len(), 2);
        assert_eq!(sesi.messages[0].content, "halo");
        assert_eq!(sesi.messages[1].content, "halo juga");
        assert_eq!(db.hitung().unwrap(), (1, 2, 1));
        let cron = db.daftar_cron().unwrap();
        assert_eq!(cron.len(), 1);
        assert_eq!(cron[0].expr, "0 7 * * *");
        assert_eq!(cron[0].prompt, "sapa pagi");
        assert!(cron[0].enabled);
        assert_eq!(cron[0].last_run, Some(1_700_000_000));
        // Arsip: tabel tak terpetakan + BLOB tetap utuh sebagai JSON.
        assert_eq!(db.hitung_arsip(Some("board_widgets")).unwrap(), 1);
        assert_eq!(db.hitung_arsip(None).unwrap(), 8);
        let arsip_widget: String = db.conn.query_row(
            "SELECT row_json FROM ts_import_archive WHERE source_table='board_widgets'",
            [], |r| r.get(0)).unwrap();
        assert!(arsip_widget.contains("$blob_base64"), "{arsip_widget}");
        assert!(lap.ringkasan().contains("5 dipetakan"), "{}", lap.ringkasan());

        // Impor ulang: petakan tidak menggandakan, arsip append.
        let lap2 = db.impor_ts_sqlite(&lama_jalur).unwrap();
        assert_eq!(lap2.pesan, 2);
        assert_eq!(db.hitung().unwrap(), (1, 2, 1));
        assert_eq!(db.daftar_cron().unwrap().len(), 1);
        assert_eq!(db.hitung_arsip(None).unwrap(), 16);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn impor_domain_mayor_dan_kredensial_opaque() {
        let d = dir_uji("domain");
        let lama_jalur = d.join("ts.db");
        {
            let lama = Connection::open(&lama_jalur).unwrap();
            lama.execute_batch(
                "CREATE TABLE task_runs(task_id TEXT, runtime TEXT, task_kind TEXT, status TEXT,
                   agent_id TEXT, child_session_key TEXT, run_id TEXT, label TEXT, task TEXT,
                   error TEXT, created_at INTEGER, started_at INTEGER, ended_at INTEGER, detail_json TEXT);
                 INSERT INTO task_runs VALUES('t1','acp','chat','done','main','k1','r1','lbl','kerja',NULL,1,2,3,'{}');
                 CREATE TABLE subagent_runs(run_id TEXT, child_session_key TEXT, created_at INTEGER, payload_json TEXT);
                 INSERT INTO subagent_runs VALUES('r2','k2',4,'{}');
                 CREATE TABLE flow_runs(flow_id TEXT, shape TEXT, status TEXT, goal TEXT, created_at INTEGER, updated_at INTEGER, state_json TEXT);
                 INSERT INTO flow_runs VALUES('f1','linear','running','tujuan',5,6,'{}');
                 CREATE TABLE node_worker_launches(launch_id TEXT, environment_id TEXT, session_id TEXT,
                   run_id TEXT, state TEXT, error_text TEXT, created_at_ms INTEGER, updated_at_ms INTEGER, result_json TEXT);
                 INSERT INTO node_worker_launches VALUES('l1','env1','s1','r1','running',NULL,10,11,NULL);
                 CREATE TABLE node_worker_turns(turn_id TEXT, owner_launch_id TEXT, run_id TEXT, state TEXT,
                   error_text TEXT, created_at_ms INTEGER, updated_at_ms INTEGER, result_json TEXT);
                 INSERT INTO node_worker_turns VALUES('turn1','l1','r1','done',NULL,12,13,'{}');
                 CREATE TABLE device_pairing_paired(device_id TEXT, display_name TEXT, platform TEXT,
                   role TEXT, scopes_json TEXT, public_key TEXT, tokens_json TEXT,
                   created_at_ms INTEGER, approved_at_ms INTEGER, last_seen_at_ms INTEGER);
                 INSERT INTO device_pairing_paired VALUES('dev1','HP','ios','operator','[\"chat\"]','pk1','TOKEN-RAHASIA',1,2,3);
                 CREATE TABLE device_pairing_pending(request_id TEXT, device_id TEXT, display_name TEXT,
                   platform TEXT, role TEXT, scopes_json TEXT, ts INTEGER);
                 INSERT INTO device_pairing_pending VALUES('req1','dev2','Tablet','android','node','[]',100);
                 CREATE TABLE channel_pairing_requests(channel_key TEXT, account_id TEXT, request_id TEXT,
                   code TEXT, created_at TEXT, meta_json TEXT);
                 INSERT INTO channel_pairing_requests VALUES('wa','acc1','req2','KODE-RAHASIA','2026','{}');
                 CREATE TABLE conversations(conversation_id TEXT, channel TEXT, account_id TEXT, kind TEXT,
                   peer_id TEXT, thread_id TEXT, label TEXT, metadata_json TEXT, created_at INTEGER, updated_at INTEGER);
                 INSERT INTO conversations VALUES('c1','whatsapp','acc1','dm','peer1',NULL,'Emman','{}',1,2);
                 CREATE TABLE channel_pairing_allow_entries(channel_key TEXT, account_id TEXT, entry TEXT,
                   sort_order INTEGER, updated_at INTEGER);
                 INSERT INTO channel_pairing_allow_entries VALUES('wa','acc1','+628',0,3);
                 CREATE TABLE channel_ingress_events(event_id TEXT, channel_id TEXT, account_id TEXT, status TEXT,
                   lane_key TEXT, payload_json TEXT, received_at INTEGER, updated_at INTEGER,
                   claim_token TEXT, attempts INTEGER, last_error TEXT);
                 INSERT INTO channel_ingress_events VALUES('e1','wa','acc1','done','lane','{}',1,2,'CLAIM-RAHASIA',1,NULL);
                 CREATE TABLE agent_databases(agent_id TEXT, path TEXT, schema_version INTEGER, last_seen_at INTEGER, size_bytes INTEGER);
                 INSERT INTO agent_databases VALUES('main','/a.db',7,100,2048);
                 CREATE TABLE agent_provenance(agent_id TEXT, created_via TEXT, creator_agent_id TEXT, created_at_ms INTEGER);
                 INSERT INTO agent_provenance VALUES('main','cli',NULL,50);
                 CREATE TABLE config_machine_state(state_key TEXT, value_json TEXT, updated_at_ms INTEGER);
                 INSERT INTO config_machine_state VALUES('gateway','{\"port\":18789}',9);
                 CREATE TABLE operator_approvals(approval_id TEXT, kind TEXT, status TEXT, decision TEXT,
                   source_agent_id TEXT, source_session_key TEXT, source_tool_name TEXT,
                   presentation_json TEXT, created_at_ms INTEGER, expires_at_ms INTEGER, resolved_at_ms INTEGER);
                 INSERT INTO operator_approvals VALUES('ap1','exec','approved','allow','main','k1','exec','{}',1,99,2);
                 CREATE TABLE operator_approval_standing_grants(grant_id TEXT, minted_by_approval_id TEXT,
                   agent_id TEXT, cron_job_id TEXT, operation_binding TEXT, created_at_ms INTEGER,
                   expires_at_ms INTEGER, revoked_at_ms INTEGER, use_count INTEGER);
                 INSERT INTO operator_approval_standing_grants VALUES('g1','ap1','main','job-1','exec',1,999,NULL,2);
                 CREATE TABLE secret_store_entries(scope_kind TEXT, scope_id TEXT, name TEXT, value TEXT,
                   kind TEXT, created_at_ms INTEGER, updated_at_ms INTEGER, deleted_at_ms INTEGER);
                 INSERT INTO secret_store_entries VALUES('agent','main','openai','enc:v1:RAHASIA-SECRET','api_key',1,2,NULL);
                 CREATE TABLE auth_profile_store(store_key TEXT, store_json TEXT, updated_at INTEGER);
                 INSERT INTO auth_profile_store VALUES('main','{\"token\":\"RAHASIA-AUTH\"}',3);
                 CREATE TABLE config_revision_keys(id INTEGER, hmac_key BLOB);
                 INSERT INTO config_revision_keys VALUES(1,X'00FF10');
                 CREATE TABLE cron_run_receipts(receipt_id TEXT, store_key TEXT, job_id TEXT, agent_id TEXT,
                   status TEXT, started_at_ms INTEGER, finished_at_ms INTEGER, error_text TEXT);
                 INSERT INTO cron_run_receipts VALUES('rc1','main','job-1','main','ok',1000,2000,NULL);",
            ).unwrap();
        }
        let db = BasisData::buka(&d.join("baru")).unwrap();
        let lap = db.impor_ts_sqlite(&lama_jalur).unwrap();
        assert_eq!((lap.pekerjaan, lap.node, lap.perangkat, lap.pairing, lap.kanal,
                    lap.agen, lap.konfigurasi, lap.persetujuan, lap.kredensial, lap.cron),
                   (3, 2, 1, 2, 3, 2, 1, 2, 3, 1), "{lap:?}");
        for (target, n) in [("jobs", 3), ("nodes", 1), ("node_turns", 1), ("devices", 1),
                            ("pairing_requests", 2), ("channels", 1), ("channel_allowlist", 1),
                            ("channel_activity", 1), ("agents", 1), ("config_entries", 1),
                            ("approvals", 1), ("approval_grants", 1), ("cron_runs", 1)] {
            assert_eq!(db.hitung_semantik(target).unwrap(), n, "{target}");
        }
        // Agen hasil gabungan dua tabel sumber.
        let (path, via): (String, String) = db.conn.query_row(
            "SELECT path, created_via FROM agents WHERE agent_id='main'", [],
            |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((path.as_str(), via.as_str()), ("/a.db", "cli"));
        assert_eq!(db.daftar_kunci_konfigurasi().unwrap(),
                   vec![("config_machine_state".into(), "gateway".into())]);
        // Kredensial: 3 tabel kredensial + token perangkat + kode pairing
        // + claim token kanal = 6 baris opaque, byte persis.
        assert_eq!(db.hitung_kredensial().unwrap(), 6);
        assert_eq!(db.ambil_kredensial_opaque("secret_store_entries", "agent", "main", "openai")
                       .unwrap().unwrap(), b"enc:v1:RAHASIA-SECRET".to_vec());
        assert_eq!(db.ambil_kredensial_opaque("config_revision_keys", "config", "1", "hmac_key")
                       .unwrap().unwrap(), vec![0x00, 0xFF, 0x10]);
        assert_eq!(db.ambil_kredensial_opaque("device_pairing_paired", "device", "dev1", "tokens_json")
                       .unwrap().unwrap(), b"TOKEN-RAHASIA".to_vec());
        // Tidak ada rahasia di laporan, arsip, maupun tabel bertipe non-kredensial.
        let ringkasan = format!("{} {lap:?}", lap.ringkasan());
        for rahasia in ["RAHASIA-SECRET", "RAHASIA-AUTH", "TOKEN-RAHASIA",
                        "KODE-RAHASIA", "CLAIM-RAHASIA"] {
            assert!(!ringkasan.contains(rahasia), "laporan bocor {rahasia}");
            let arsip: i64 = db.conn.query_row(
                "SELECT COUNT(*) FROM ts_import_archive WHERE row_json LIKE ?1",
                params![format!("%{rahasia}%")], |r| r.get(0)).unwrap();
            assert_eq!(arsip, 0, "arsip bocor {rahasia}");
        }
        // Impor ulang idempoten untuk tabel bertipe + kredensial.
        let lap2 = db.impor_ts_sqlite(&lama_jalur).unwrap();
        assert_eq!(lap2.kredensial, 3);
        assert_eq!(db.hitung_kredensial().unwrap(), 6);
        assert_eq!(db.hitung_semantik("jobs").unwrap(), 3);
        assert_eq!(db.hitung_semantik("devices").unwrap(), 1);
        let _ = fs::remove_dir_all(&d);
    }

    /// Domain baru: pengguna/penggunaan/plugin/skill/memori-lanjutan/
    /// sesi-lanjutan/cron-lanjutan/kanal-delivery/push/audit/gateway/
    /// workspace/worker/rapat/papan/cache/operasi/publikasi dari DB
    /// SQLite TS sintetis; rahasia opaque + arsip teredaksi, arsip utuh
    /// untuk kolom non-rahasia, impor ulang idempoten.
    #[test]
    fn impor_domain_baru_dan_rahasia_opaque() {
        let d = dir_uji("domain-baru");
        let lama_jalur = d.join("ts.db");
        {
            let lama = Connection::open(&lama_jalur).unwrap();
            lama.execute_batch(
                "CREATE TABLE user_profiles(id TEXT, display_name TEXT, role TEXT,
                   primary_github_account_id INTEGER, avatar BLOB, avatar_mime TEXT,
                   created_at INTEGER, updated_at INTEGER);
                 INSERT INTO user_profiles VALUES('p1','Emman','operator',42,X'89504E','image/png',1,2);
                 CREATE TABLE user_profile_emails(email TEXT, profile_id TEXT, created_at INTEGER);
                 INSERT INTO user_profile_emails VALUES('emman@example.id','p1',1);
                 CREATE TABLE agent_tool_usage(tool_id TEXT, score REAL, updated_at INTEGER);
                 INSERT INTO agent_tool_usage VALUES('exec',0.75,10);
                 CREATE TABLE skill_usage(skill_file TEXT, skill_name TEXT, use_count INTEGER,
                   first_used_at_ms INTEGER, last_used_at_ms INTEGER, last_agent_id TEXT);
                 INSERT INTO skill_usage VALUES('a/SKILL.md','a',3,1,9,'main');
                 CREATE TABLE plugin_state_entries(plugin_id TEXT, namespace TEXT, entry_key TEXT,
                   value_json TEXT, created_at INTEGER, expires_at INTEGER);
                 INSERT INTO plugin_state_entries VALUES('pl1','ns','k','{\"v\":1}',1,99);
                 CREATE TABLE plugin_blob_entries(plugin_id TEXT, namespace TEXT, entry_key TEXT,
                   metadata_json TEXT, blob BLOB, created_at INTEGER);
                 INSERT INTO plugin_blob_entries VALUES('pl1','ns','b','{}',X'0102',1);
                 CREATE TABLE skill_library_entries(skill_id TEXT, owner_profile_id TEXT, slug TEXT,
                   current_revision TEXT, enabled INTEGER, created_at INTEGER, updated_at INTEGER);
                 INSERT INTO skill_library_entries VALUES('sk1','p1','kopi','r1',1,1,2);
                 CREATE TABLE memory_embedding_cache(provider TEXT, model TEXT, provider_key TEXT,
                   hash TEXT, embedding BLOB, dims INTEGER, updated_at INTEGER);
                 INSERT INTO memory_embedding_cache VALUES('openai','m','pk','h1',X'00010203',2,5);
                 CREATE TABLE memory_index_sources(id INTEGER, path TEXT, source TEXT, hash TEXT, size INTEGER);
                 INSERT INTO memory_index_sources VALUES(1,'MEMORY.md','memory','h2',123);
                 CREATE TABLE session_groups(name TEXT, position INTEGER, created_at INTEGER, cwd TEXT);
                 INSERT INTO session_groups VALUES('kerja',0,1,'/ws');
                 CREATE TABLE session_members(session_key TEXT, identity_id TEXT, added_by TEXT, added_at INTEGER, access TEXT);
                 INSERT INTO session_members VALUES('k1','p1','main',1,'write');
                 CREATE TABLE session_inbox(id INTEGER, target_agent_id TEXT, target_session_key TEXT,
                   kind TEXT, payload_json TEXT, state TEXT, attempts INTEGER, created_at INTEGER, updated_at INTEGER);
                 INSERT INTO session_inbox VALUES(1,'main','k1','steer','{}','pending',0,1,1);
                 CREATE TABLE session_transcript_archives(session_id TEXT, generation TEXT, session_key TEXT,
                   reason TEXT, encoding TEXT, archive_blob BLOB, archive_sha256 TEXT, created_at INTEGER);
                 INSERT INTO session_transcript_archives VALUES('s1','g1','k1','rotate','zstd',X'28B5','sha1',1);
                 CREATE TABLE cron_job_scratch(store_key TEXT, job_id TEXT, content TEXT, revision INTEGER, updated_at_ms INTEGER);
                 INSERT INTO cron_job_scratch VALUES('main','job-1','catatan',2,7);
                 CREATE TABLE cron_job_runtime_authorities(store_key TEXT, job_id TEXT, authority_json TEXT,
                   authority_input_fingerprint TEXT, recovery_required INTEGER);
                 INSERT INTO cron_job_runtime_authorities VALUES('main','job-1','RAHASIA-OTORITAS','fp',0);
                 CREATE TABLE conversation_deliveries(operation_id TEXT, operation_kind TEXT, conversation_id TEXT,
                   source_session_key TEXT, status TEXT, platform_message_id TEXT, created_at INTEGER, updated_at INTEGER);
                 INSERT INTO conversation_deliveries VALUES('op1','send','c1','k1','delivered','pm1',1,2);
                 CREATE TABLE apns_registrations(node_id TEXT, transport TEXT, token TEXT, send_grant TEXT,
                   topic TEXT, environment TEXT, updated_at_ms INTEGER);
                 INSERT INTO apns_registrations VALUES('node1','apns','RAHASIA-APNS','RAHASIA-GRANT','id.monclaw','prod',3);
                 CREATE TABLE web_push_subscriptions(endpoint_hash TEXT, subscription_id TEXT, endpoint TEXT,
                   p256dh TEXT, auth TEXT, device_id TEXT, user_profile_id TEXT, created_at_ms INTEGER, updated_at_ms INTEGER);
                 INSERT INTO web_push_subscriptions VALUES('eh1','sub1','https://push/RAHASIA-ENDPOINT',
                   'RAHASIA-P256','RAHASIA-AUTH','dev1','p1',1,2);
                 CREATE TABLE audit_events(sequence INTEGER, event_id TEXT, occurred_at INTEGER, kind TEXT,
                   action TEXT, status TEXT, actor_type TEXT, actor_id TEXT, agent_id TEXT, session_key TEXT, tool_name TEXT);
                 INSERT INTO audit_events VALUES(1,'ev1',100,'tool','exec','ok','agent','main','main','k1','exec');
                 CREATE TABLE audit_identity_keys(id INTEGER, key_id TEXT, key BLOB, created_at INTEGER);
                 INSERT INTO audit_identity_keys VALUES(1,'ak1',X'DEADBEEF',1);
                 CREATE TABLE gateway_restart_intent(intent_key TEXT, kind TEXT, pid INTEGER, created_at INTEGER, reason TEXT, updated_at_ms INTEGER);
                 INSERT INTO gateway_restart_intent VALUES('main','restart',123,1,'update',2);
                 CREATE TABLE state_leases(scope TEXT, lease_key TEXT, owner TEXT, expires_at INTEGER, heartbeat_at INTEGER, created_at INTEGER, updated_at INTEGER);
                 INSERT INTO state_leases VALUES('gateway','main','pid-1',999,10,1,10);
                 CREATE TABLE projects(id TEXT, display_name TEXT, repo_root TEXT, origin_url TEXT, source TEXT, created_at_ms INTEGER, updated_at_ms INTEGER);
                 INSERT INTO projects VALUES('pr1','MonClaw','/repo','https://example.id/r','git',1,2);
                 CREATE TABLE worktrees(id TEXT, repo_root TEXT, path TEXT, branch TEXT, owner_kind TEXT, owner_id TEXT, created_at INTEGER, last_active_at INTEGER);
                 INSERT INTO worktrees VALUES('wt1','/repo','/wt','main','agent','main',1,2);
                 CREATE TABLE template_installs(agent_id TEXT, template_name TEXT, template_version TEXT, status TEXT, added_at_ms INTEGER, updated_at_ms INTEGER);
                 INSERT INTO template_installs VALUES('main','dasar','1.0','installed',1,2);
                 CREATE TABLE sandbox_registry_entries(registry_kind TEXT, container_name TEXT, session_key TEXT, backend_id TEXT, image TEXT, created_at_ms INTEGER, last_used_at_ms INTEGER);
                 INSERT INTO sandbox_registry_entries VALUES('exec','box1','k1','docker','node:22',1,2);
                 CREATE TABLE worker_environments(environment_id TEXT, provider_id TEXT, profile_id TEXT,
                   profile_snapshot_json TEXT, state TEXT, ssh_host TEXT, created_at_ms INTEGER, updated_at_ms INTEGER);
                 INSERT INTO worker_environments VALUES('env1','ssh','p1','RAHASIA-PROFIL','ready','host1',1,2);
                 CREATE TABLE worker_session_placements(session_id TEXT, agent_id TEXT, session_key TEXT,
                   execution_mode TEXT, state TEXT, environment_id TEXT, created_at_ms INTEGER, updated_at_ms INTEGER);
                 INSERT INTO worker_session_placements VALUES('s1','main','k1','remote','active','env1',1,2);
                 CREATE TABLE node_worker_launch_boots(launch_id TEXT, boot_id TEXT);
                 INSERT INTO node_worker_launch_boots VALUES('l1','b1');
                 CREATE TABLE meeting_transcript_utterances(session_id TEXT, session_started_at TEXT, sequence INTEGER,
                   utterance_id TEXT, speaker_label TEXT, text TEXT, final INTEGER);
                 INSERT INTO meeting_transcript_utterances VALUES('mt1','2026-12-23',1,'u1','Emman','halo rapat',1);
                 CREATE TABLE board_widgets(session_key TEXT, name TEXT, title TEXT, content_kind TEXT, html BLOB, revision INTEGER, created_at INTEGER, updated_at INTEGER);
                 INSERT INTO board_widgets VALUES('k1','w1','Status','html',X'3C703E',1,1,2);
                 CREATE TABLE cache_entries(scope TEXT, key TEXT, value_json TEXT, blob BLOB, expires_at INTEGER, updated_at INTEGER);
                 INSERT INTO cache_entries VALUES('models','daftar','[\"m1\"]',NULL,999,5);
                 CREATE TABLE capture_events(id INTEGER, session_id TEXT, ts INTEGER, protocol TEXT, direction TEXT, kind TEXT, method TEXT, host TEXT, path TEXT, status INTEGER);
                 INSERT INTO capture_events VALUES(1,'s1',100,'http','out','request','GET','example.id','/',200);
                 CREATE TABLE backup_runs(id TEXT, created_at INTEGER, archive_path TEXT, status TEXT, manifest_json TEXT);
                 INSERT INTO backup_runs VALUES('bk1',1,'/backup.tgz','done','{}');
                 CREATE TABLE standing_intents(intent_key INTEGER, id TEXT, description TEXT, trigger_keywords TEXT, status TEXT, fire_count INTEGER, created_at INTEGER);
                 INSERT INTO standing_intents VALUES(1,'si1','ingatkan kopi','kopi','active',0,1);
                 CREATE TABLE github_publication_requests(request_id TEXT, session_id TEXT, session_key TEXT, agent_id TEXT,
                   identity_login TEXT, title TEXT, status TEXT, repository TEXT, branch TEXT, created_at_ms INTEGER, updated_at_ms INTEGER);
                 INSERT INTO github_publication_requests VALUES('rq1','s1','k1','main','emman','Fitur','open','emman/monclaw','feat',1,2);
                 CREATE TABLE context_engine_turn_outbox(enqueue_sequence INTEGER, advancement_key TEXT, engine_id TEXT,
                   owner_plugin_id TEXT, session_id TEXT, payload_json TEXT, payload_state TEXT, attempt_count INTEGER, created_at INTEGER);
                 INSERT INTO context_engine_turn_outbox VALUES(1,'ak','eng1','pl1','s1','{}','pending',0,1);
                 CREATE TABLE native_hook_relay_bridges(relay_id TEXT, pid INTEGER, hostname TEXT, port INTEGER, token TEXT, expires_at_ms INTEGER, updated_at_ms INTEGER);
                 INSERT INTO native_hook_relay_bridges VALUES('rel1',55,'host',1234,'RAHASIA-RELAY',999,2);
                 CREATE TABLE session_suggestions(id TEXT, session_key TEXT, author_id TEXT, text TEXT, created_at INTEGER, state TEXT, dispatch_token TEXT);
                 INSERT INTO session_suggestions VALUES('sg1','k1','p1','coba ini',1,'open','RAHASIA-DISPATCH');",
            ).unwrap();
        }
        let db = BasisData::buka(&d.join("baru")).unwrap();
        let lap = db.impor_ts_sqlite(&lama_jalur).unwrap();
        assert_eq!(lap.galat.len(), 0, "{lap:?}");
        assert_eq!(lap.tabel_dipetakan.len(), lap.tabel_sumber.len(), "{}", lap.ringkasan());
        assert_eq!([lap.pengguna, lap.penggunaan, lap.plugin, lap.skill, lap.memori,
                    lap.sesi, lap.cron, lap.kanal, lap.perangkat, lap.audit,
                    lap.kredensial, lap.gateway, lap.workspace, lap.worker, lap.node,
                    lap.rapat, lap.papan, lap.cache, lap.operasi, lap.publikasi],
                   [2, 2, 3, 1, 2, 5, 2, 1, 2, 1, 1, 3, 4, 2, 1, 1, 1, 2, 2, 1],
                   "{}", lap.ringkasan());
        for (target, n) in [("user_profiles", 1), ("user_identities", 1),
                            ("usage_records", 2), ("plugin_state", 3),
                            ("skill_library", 1), ("memory_embeddings", 1),
                            ("memory_metadata", 1), ("session_state", 4),
                            ("transcript_state", 1), ("cron_state", 2),
                            ("channel_deliveries", 1), ("push_registrations", 2),
                            ("audit_records", 1), ("gateway_state", 2),
                            ("leases", 1), ("workspace_records", 2),
                            ("template_records", 1), ("sandbox_records", 1),
                            ("worker_records", 3), ("meeting_records", 1),
                            ("board_records", 1), ("cache_records", 1),
                            ("capture_records", 1), ("operation_records", 2),
                            ("publication_requests", 1)] {
            assert_eq!(db.hitung_semantik(target).unwrap(), n, "{target}");
        }
        // Kolom domain benar-benar terisi bertipe, bukan hanya detail_json.
        let (nama, peran): (String, String) = db.conn.query_row(
            "SELECT display_name, role FROM user_profiles WHERE profile_id='p1'", [],
            |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((nama.as_str(), peran.as_str()), ("Emman", "operator"));
        let skor: f64 = db.conn.query_row(
            "SELECT score FROM usage_records WHERE entity_id='exec'", [], |r| r.get(0)).unwrap();
        assert!((skor - 0.75).abs() < 1e-9);
        let status: String = db.conn.query_row(
            "SELECT status FROM publication_requests WHERE entity_id='rq1'", [], |r| r.get(0)).unwrap();
        assert_eq!(status, "open");
        // Blob utuh di kolom bertipe.
        let avatar: Vec<u8> = db.conn.query_row(
            "SELECT avatar_blob FROM user_profiles WHERE profile_id='p1'", [], |r| r.get(0)).unwrap();
        assert_eq!(avatar, vec![0x89, 0x50, 0x4E]);
        let embedding: Vec<u8> = db.conn.query_row(
            "SELECT embedding FROM memory_embeddings WHERE hash='h1'", [], |r| r.get(0)).unwrap();
        assert_eq!(embedding, vec![0, 1, 2, 3]);
        // Rahasia: opaque di credentials, tidak di laporan/arsip/detail.
        assert_eq!(db.ambil_kredensial_opaque("audit_identity_keys", "audit", "ak1", "key")
                       .unwrap().unwrap(), vec![0xDE, 0xAD, 0xBE, 0xEF]);
        assert_eq!(db.ambil_kredensial_opaque("web_push_subscriptions", "push_registrations",
                       "sub1", "auth").unwrap().unwrap(), b"RAHASIA-AUTH".to_vec());
        let ringkasan = format!("{} {lap:?}", lap.ringkasan());
        for rahasia in ["RAHASIA-OTORITAS", "RAHASIA-APNS", "RAHASIA-GRANT",
                        "RAHASIA-ENDPOINT", "RAHASIA-P256", "RAHASIA-AUTH",
                        "RAHASIA-PROFIL", "RAHASIA-RELAY", "RAHASIA-DISPATCH"] {
            assert!(!ringkasan.contains(rahasia), "laporan bocor {rahasia}");
            let arsip: i64 = db.conn.query_row(
                "SELECT COUNT(*) FROM ts_import_archive WHERE row_json LIKE ?1",
                params![format!("%{rahasia}%")], |r| r.get(0)).unwrap();
            assert_eq!(arsip, 0, "arsip bocor {rahasia}");
        }
        // Arsip tetap utuh untuk kolom non-rahasia semua tabel.
        assert_eq!(db.hitung_arsip(None).unwrap(), lap.tabel_sumber.len());
        assert_eq!(db.hitung_arsip(Some("user_profiles")).unwrap(), 1);
        // Impor ulang idempoten untuk tabel bertipe domain baru.
        let lap2 = db.impor_ts_sqlite(&lama_jalur).unwrap();
        assert_eq!(lap2.tabel_dipetakan.len(), lap.tabel_sumber.len());
        assert_eq!(db.hitung_semantik("user_profiles").unwrap(), 1);
        assert_eq!(db.hitung_semantik("session_state").unwrap(), 4);
        assert_eq!(db.hitung_semantik("worker_records").unwrap(), 3);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn urai_pg_dan_ddl_setara() {
        // Potongan meniru format postgres-schema.generated TS.
        let sql = r#"
CREATE FUNCTION "abaikan"() RETURNS boolean LANGUAGE sql AS $f$ SELECT true $f$;
CREATE TABLE "cron_jobs" (
  "store_key" text COLLATE "C" NOT NULL,
  "job_id" text COLLATE "C" NOT NULL,
  "enabled" bigint NOT NULL,
  "score" double precision NOT NULL DEFAULT 0,
  "html" bytea,
  "created_at" timestamp with time zone NOT NULL,
  PRIMARY KEY ("store_key", "job_id"),
  CHECK (("enabled" IN (0, 1)))
);
CREATE TABLE public."board_widgets" (
  "session_key" text NOT NULL,
  "name" text NOT NULL,
  PRIMARY KEY ("session_key", "name")
);
ALTER TABLE "cron_jobs" ADD FOREIGN KEY ("store_key") REFERENCES "x" ("y");
"#;
        let tabel = urai_skema_postgres(sql);
        assert_eq!(tabel.len(), 2, "{tabel:?}");
        assert_eq!(tabel[0].nama, "cron_jobs");
        assert_eq!(tabel[0].kolom.len(), 6);
        assert_eq!(tabel[0].kolom[3].tipe, "double precision");
        assert_eq!(tabel[0].kolom[5].tipe, "timestamp with time zone");
        assert!(tabel[0].kunci_primer.as_deref().unwrap().contains("job_id"));
        assert_eq!(tabel[1].nama, "board_widgets");

        let ddl_sqlite = buat_ddl_sqlite(&tabel);
        assert!(ddl_sqlite.contains("\"enabled\" INTEGER"), "{ddl_sqlite}");
        assert!(ddl_sqlite.contains("\"html\" BLOB"), "{ddl_sqlite}");
        assert!(ddl_sqlite.contains("\"score\" REAL"), "{ddl_sqlite}");
        // DDL SQLite hasil generate benar-benar bisa dieksekusi.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(&ddl_sqlite).unwrap();
        conn.execute(
            "INSERT INTO cron_jobs(store_key, job_id, enabled) VALUES('a','b',1)", [],
        ).unwrap();
        let ddl_pg = buat_ddl_postgres(&tabel);
        assert!(ddl_pg.contains("\"html\" bytea"), "{ddl_pg}");
        assert!(ddl_pg.contains("PRIMARY KEY"), "{ddl_pg}");
    }

    #[test]
    fn postgres_psql_tiruan_dan_tanpa_psql() {
        let d = dir_uji("pg");
        let db = BasisData::buka(&d.join("baru")).unwrap();
        // psql tidak ada: galat Indonesia jelas, URL/kata sandi tidak bocor.
        let galat = db.impor_dari_postgres_dengan(
            "postgres://pengguna:sandi-rahasia@127.0.0.1:5432/db",
            Path::new("/tidak/ada/psql"),
        ).unwrap_err();
        assert!(galat.contains("psql tidak ditemukan"), "{galat}");
        assert!(!galat.contains("sandi-rahasia"), "{galat}");

        // psql tiruan: daftar tabel + row_to_json per tabel.
        let skrip = d.join("psql-palsu");
        fs::write(&skrip, "#!/bin/sh\n\
            case \"$*\" in\n\
              *information_schema*) printf 'session_nodes\\nboard_widgets\\n' ;;\n\
              *session_nodes*) printf '{\"session_key\":\"k9\",\"current_session_id\":\"s-pg\",\"created_at\":1700000000}\\n' ;;\n\
              *board_widgets*) printf '{\"name\":\"w-pg\",\"html\":\"3c70\"}\\n' ;;\n\
            esac\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&skrip, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let lap = db.impor_dari_postgres_dengan("postgres://x/y", &skrip).unwrap();
        assert_eq!(lap.tabel_sumber.len(), 2, "{lap:?}");
        assert_eq!(lap.sesi, 1);
        assert_eq!(lap.baris_diarsipkan, 2);
        assert!(db.muat_sesi("s-pg").unwrap().is_some());
        assert_eq!(db.hitung_arsip(Some("board_widgets")).unwrap(), 1);
        let _ = fs::remove_dir_all(&d);
    }

    /// Regresi terhadap skema TS asli bila pohon sumbernya ada di sebelah
    /// repo Rust ini (~/workspace/monclaw). Di mesin lain uji ini dilewati.
    #[test]
    fn skema_ts_asli_bila_tersedia() {
        let state = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../monclaw/src/state");
        if !state.is_dir() { return; }
        // Postgres: seluruh fragment hasil generate -> 191 tabel katalog.
        let mut sql_pg = String::new();
        let mut berkas: Vec<PathBuf> = fs::read_dir(state.join("postgres-schema.generated"))
            .unwrap().flatten().map(|e| e.path())
            .filter(|p| p.extension().map(|x| x == "sql").unwrap_or(false)).collect();
        berkas.sort();
        for b in &berkas { sql_pg.push_str(&fs::read_to_string(b).unwrap()); }
        let tabel_pg = urai_skema_postgres(&sql_pg);
        let nama_pg: BTreeSet<&str> = tabel_pg.iter().map(|t| t.nama.as_str()).collect();
        assert_eq!(nama_pg.len(), 191, "tabel PG unik dari DDL asli");
        // Kelengkapan katalog: PG = katalog minus 2 tabel SQLite-saja.
        let katalog: BTreeSet<&str> = TABEL_TS_DIKENAL.iter().copied().collect();
        let pg_saja: BTreeSet<&str> = ["user_profiles", "user_profile_emails",
            "worker_environment_session_attachments"].into_iter().collect();
        let sqlite_saja: BTreeSet<&str> = ["session_transcript_cold_cleanup_marks",
            "standing_intents_fts"].into_iter().collect();
        assert_eq!(nama_pg, &katalog - &sqlite_saja,
                   "katalog tidak lengkap/berlebih terhadap DDL Postgres asli");
        // DDL SQLite setara dari 191 tabel itu bisa dieksekusi.
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(&buat_ddl_sqlite(&tabel_pg)).unwrap();

        // SQLite: bangun DB dari dua berkas skema asli, impor (tabel kosong).
        let d = dir_uji("asli");
        let lama_jalur = d.join("ts-asli.db");
        {
            let lama = Connection::open(&lama_jalur).unwrap();
            for berkas in ["monclaw-state-schema.sql", "monclaw-agent-schema.sql"] {
                let sql = fs::read_to_string(state.join(berkas)).unwrap();
                lama.execute_batch(&sql)
                    .unwrap_or_else(|e| panic!("skema asli {berkas} gagal dieksekusi: {e}"));
            }
        }
        let db = BasisData::buka(&d.join("baru")).unwrap();
        let lap = db.impor_ts_sqlite(&lama_jalur).unwrap();
        // Kelengkapan katalog: SQLite = katalog minus 3 tabel PG-saja,
        // plus hanya shadow FTS yang dikenal eksplisit di bawah.
        let shadow_fts: BTreeSet<&str> = [
            "session_transcript_fts_config", "session_transcript_fts_content",
            "session_transcript_fts_data", "session_transcript_fts_docsize",
            "session_transcript_fts_idx", "standing_intents_fts_config",
            "standing_intents_fts_content", "standing_intents_fts_data",
            "standing_intents_fts_docsize", "standing_intents_fts_idx",
        ].into_iter().collect();
        let sumber: BTreeSet<&str> = lap.tabel_sumber.iter().map(String::as_str).collect();
        assert_eq!(&sumber - &shadow_fts, &katalog - &pg_saja,
                   "katalog tidak lengkap/berlebih terhadap skema SQLite asli");
        assert_eq!(lap.tabel_diarsipkan.len(), lap.tabel_sumber.len(), "{lap:?}");
        // Setiap tabel registri semantik yang ada di skema SQLite terpetakan.
        for (sumber_tabel, _, _) in crate::semantic::PEMETAAN_SEMANTIK {
            if sumber.contains(sumber_tabel) {
                assert!(lap.tabel_dipetakan.contains(&sumber_tabel.to_string()),
                        "{sumber_tabel} harus terpetakan: {}", lap.ringkasan());
            }
        }
        // Gabungan kedua dialek persis katalog 193.
        let gabungan: BTreeSet<&str> = nama_pg.union(&(&sumber - &shadow_fts)).copied().collect();
        assert_eq!(gabungan, katalog);
        let _ = fs::remove_dir_all(&d);
    }
}

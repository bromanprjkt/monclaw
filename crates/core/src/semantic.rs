//! Pemetaan semantik tabel mayor TypeScript ke tabel SQLite Rust bertipe.
//!
//! Di luar sesi/pesan/memori/cron (ts_import.rs), domain berikut kini punya
//! tabel bertipe sendiri, bukan hanya arsip JSON: pekerjaan (jobs), node,
//! perangkat, pairing, kanal, agen, konfigurasi, persetujuan, kredensial,
//! pengguna, penggunaan, plugin, skill, audit, gateway, workspace, worker,
//! rapat, papan, cache/capture, operasi, dan publikasi. Total 191 dari 193
//! tabel katalog TS terpetakan semantik ke 45 tabel bertipe (26 domain);
//! dua sisanya (`session_transcript_fts`, `standing_intents_fts`) adalah
//! indeks FTS virtual yang bisa dibangun ulang dari data sumbernya, jadi
//! sengaja arsip-saja. Tabel bertipe terkonsolidasi per domain: kolom kunci
//! domain (sesi/agen/status/aktor/waktu/dll.) bertipe dan terindeks,
//! kolom non-kunci dipertahankan di `detail_json` (tanpa rahasia/blob),
//! dan arsip JSON utuh tetap ditulis untuk setiap baris.
//! Registri [`PEMETAAN_SEMANTIK`] adalah inventarisnya: setiap entri
//! (tabel sumber TS, domain, tabel target Rust). Tabel TS di luar registri
//! tetap diarsipkan utuh ke `ts_import_archive` (lihat ts_import.rs).
//!
//! Kredensial (secret store, auth profile, OAuth MCP, token bootstrap,
//! kunci HMAC revisi config, token perangkat, dll.) disalin apa adanya
//! sebagai byte opaque/terenkripsi ke tabel `credentials`: tidak pernah
//! diurai, tidak pernah masuk laporan/`Debug`/pesan galat, dan salinan
//! arsipnya diredaksi (lihat `salinan_arsip_aman`). Nilai hanya bisa
//! dibaca kembali lewat [`BasisData::ambil_kredensial_opaque`] secara
//! eksplisit oleh pemanggil yang memang membutuhkannya untuk migrasi.

use crate::sqlite::BasisData;
use crate::{sekarang_unix, Hasil};
use rusqlite::{params, Connection};
use serde_json::Value;

/// (tabel sumber TS, domain, tabel target Rust)
pub const PEMETAAN_SEMANTIK: &[(&str, &str, &str)] = &[
    // sesi / pesan / memori / cron (dipetakan di ts_import.rs)
    ("session_nodes", "sessions", "sessions"),
    ("session_windows", "sessions", "sessions"),
    ("acp_sessions", "sessions", "sessions"),
    ("sessions", "sessions", "sessions"),
    ("session_conversations", "sessions", "session_conversations"),
    ("transcript_events", "messages", "messages"),
    ("messages", "messages", "messages"),
    ("memory_index_chunks", "memory", "memory_items"),
    ("cron_jobs", "cron", "cron_jobs"),
    ("cron_run_receipts", "cron", "cron_runs"),
    // pekerjaan
    ("task_runs", "jobs", "jobs"),
    ("subagent_runs", "jobs", "jobs"),
    ("flow_runs", "jobs", "jobs"),
    // node
    ("node_worker_launches", "nodes", "nodes"),
    ("node_worker_prepared_workspaces", "nodes", "nodes"),
    ("node_worker_turns", "nodes", "node_turns"),
    // perangkat & pairing
    ("device_pairing_paired", "devices", "devices"),
    ("device_pairing_pending", "pairing", "pairing_requests"),
    ("channel_pairing_requests", "pairing", "pairing_requests"),
    ("device_pairing_browser_requests", "pairing", "pairing_requests"),
    ("device_pairing_join_codes", "pairing", "pairing_requests"),
    ("device_pair_setup_completions", "pairing", "pairing_requests"),
    // kanal
    ("conversations", "channels", "channels"),
    ("current_conversation_bindings", "channels", "channels"),
    ("channel_pairing_allow_entries", "channels", "channel_allowlist"),
    ("channel_ingress_events", "channels", "channel_activity"),
    ("delivery_queue_entries", "channels", "channel_activity"),
    // agen
    ("agent_databases", "agents", "agents"),
    ("agent_provenance", "agents", "agents"),
    ("agent_deletion_journal", "agents", "agent_deletions"),
    // konfigurasi
    ("config_machine_state", "config", "config_entries"),
    ("config_health_entries", "config", "config_entries"),
    ("exec_approvals_config", "config", "config_entries"),
    ("user_preferences", "config", "config_entries"),
    ("schema_meta", "config", "config_entries"),
    // persetujuan
    ("operator_approvals", "approvals", "approvals"),
    ("operator_approval_standing_grants", "approvals", "approval_grants"),
    ("plugin_binding_approvals", "approvals", "approvals"),
    // kredensial (opaque, diredaksi dari arsip & laporan)
    ("secret_store_entries", "credentials", "credentials"),
    ("auth_profile_store", "credentials", "credentials"),
    ("auth_profile_state", "credentials", "credentials"),
    ("mcp_oauth_stores", "credentials", "credentials"),
    ("mcp_oauth_pending_authorizations", "credentials", "credentials"),
    ("device_bootstrap_tokens", "credentials", "credentials"),
    ("config_revision_keys", "credentials", "credentials"),
    ("worker_environment_credentials", "credentials", "credentials"),
    // sessions -> session_state
    ("acp_parent_stream_events", "sessions", "session_state"),
    ("acp_replay_events", "sessions", "session_state"),
    ("acp_replay_sessions", "sessions", "session_state"),
    ("session_canonical_validation_pending", "sessions", "session_state"),
    ("session_creation_operations", "sessions", "session_state"),
    ("session_entry_snapshots", "sessions", "session_state"),
    ("session_goal_operations", "sessions", "session_state"),
    ("session_groups", "sessions", "session_state"),
    ("session_inbox", "sessions", "session_state"),
    ("session_input_completions", "sessions", "session_state"),
    ("session_key_contract", "sessions", "session_state"),
    ("session_members", "sessions", "session_state"),
    ("session_participants", "sessions", "session_state"),
    ("session_pending_inputs", "sessions", "session_state"),
    ("session_progress_cards", "sessions", "session_state"),
    ("session_reactions", "sessions", "session_state"),
    ("session_state_events", "sessions", "session_state"),
    ("session_state_heads", "sessions", "session_state"),
    ("session_suggestions", "sessions", "session_state"),
    ("session_upstream_links", "sessions", "session_state"),
    ("session_watch_cursors", "sessions", "session_state"),
    // sessions -> transcript_state
    ("session_transcript_active_event_facts", "sessions", "transcript_state"),
    ("session_transcript_active_events", "sessions", "transcript_state"),
    ("session_transcript_archives", "sessions", "transcript_state"),
    ("session_transcript_cold_archive_chunks", "sessions", "transcript_state"),
    ("session_transcript_cold_archives", "sessions", "transcript_state"),
    ("session_transcript_cold_cleanup_marks", "sessions", "transcript_state"),
    ("session_transcript_fts_rows", "sessions", "transcript_state"),
    ("session_transcript_index_state", "sessions", "transcript_state"),
    ("transcript_event_identities", "sessions", "transcript_state"),
    ("transcript_rewrite_watermarks", "sessions", "transcript_state"),
    ("trajectory_archive_runs", "sessions", "transcript_state"),
    ("trajectory_archive_state", "sessions", "transcript_state"),
    ("trajectory_runtime_events", "sessions", "transcript_state"),
    // memory -> memory_embeddings
    ("memory_embedding_cache", "memory", "memory_embeddings"),
    // memory -> memory_metadata
    ("memory_entry_origins", "memory", "memory_metadata"),
    ("memory_index_chunk_provenance", "memory", "memory_metadata"),
    ("memory_index_chunk_recall_metadata", "memory", "memory_metadata"),
    ("memory_index_meta", "memory", "memory_metadata"),
    ("memory_index_sources", "memory", "memory_metadata"),
    ("memory_index_state", "memory", "memory_metadata"),
    ("memory_session_tombstones", "memory", "memory_metadata"),
    // cron -> cron_state
    ("cron_job_runtime_authorities", "cron", "cron_state"),
    ("cron_job_scratch", "cron", "cron_state"),
    ("cron_run_trigger_state_retirements", "cron", "cron_state"),
    ("template_cron_refs", "cron", "cron_state"),
    // channels -> channel_deliveries
    ("conversation_deliveries", "channels", "channel_deliveries"),
    ("managed_outgoing_image_records", "channels", "channel_deliveries"),
    ("outbound_media_provenance", "channels", "channel_deliveries"),
    ("outbound_message_execution_bindings", "channels", "channel_deliveries"),
    ("outbound_message_progress", "channels", "channel_deliveries"),
    // devices -> push_registrations
    ("apns_registration_tombstones", "devices", "push_registrations"),
    ("apns_registrations", "devices", "push_registrations"),
    ("web_push_approval_deliveries", "devices", "push_registrations"),
    ("web_push_subscription_monclaw_id_grants", "devices", "push_registrations"),
    ("web_push_subscriptions", "devices", "push_registrations"),
    // credentials -> credentials
    ("audit_identity_keys", "credentials", "credentials"),
    // users -> user_profiles
    ("user_profiles", "users", "user_profiles"),
    // users -> user_identities
    ("user_background_images", "users", "user_identities"),
    ("user_profile_emails", "users", "user_identities"),
    ("user_profile_identities", "users", "user_identities"),
    // usage -> usage_records
    ("agent_tool_usage", "usage", "usage_records"),
    ("clawhub_promotion_claims", "usage", "usage_records"),
    ("message_tool_run_outcomes", "usage", "usage_records"),
    ("skill_usage", "usage", "usage_records"),
    // plugins -> plugin_state
    ("context_engine_turn_outbox", "plugins", "plugin_state"),
    ("official_external_plugin_catalog_snapshots", "plugins", "plugin_state"),
    ("plugin_blob_entries", "plugins", "plugin_state"),
    ("plugin_state_entries", "plugins", "plugin_state"),
    // skills -> skill_library
    ("skill_library_entries", "skills", "skill_library"),
    ("skill_library_events", "skills", "skill_library"),
    ("skill_library_revisions", "skills", "skill_library"),
    ("skill_library_uploads", "skills", "skill_library"),
    ("skill_upload_chunks", "skills", "skill_library"),
    ("skill_uploads", "skills", "skill_library"),
    ("skill_workshop_activity", "skills", "skill_library"),
    ("skill_workshop_changes", "skills", "skill_library"),
    // audit -> audit_records
    ("audit_events", "audit", "audit_records"),
    ("diagnostic_events", "audit", "audit_records"),
    ("execution_decision_facts", "audit", "audit_records"),
    ("execution_identity_contexts", "audit", "audit_records"),
    ("execution_owner_lifecycle_bindings", "audit", "audit_records"),
    // approvals -> audit_records
    ("operator_approval_execution_identities", "approvals", "audit_records"),
    ("operator_approval_standing_grant_generations", "approvals", "audit_records"),
    // gateway -> gateway_state
    ("gateway_boot_lifecycle", "gateway", "gateway_state"),
    ("gateway_restart_handoff", "gateway", "gateway_state"),
    ("gateway_restart_intent", "gateway", "gateway_state"),
    ("gateway_restart_sentinel", "gateway", "gateway_state"),
    ("heartbeat_outcomes", "gateway", "gateway_state"),
    ("macos_port_guardian_records", "gateway", "gateway_state"),
    ("native_hook_relay_bridges", "gateway", "gateway_state"),
    // gateway -> leases
    ("state_leases", "gateway", "leases"),
    // agents -> leases
    ("agent_database_leases", "agents", "leases"),
    // workspace -> workspace_records
    ("local_workspace_manifest_nodes", "workspace", "workspace_records"),
    ("local_workspace_projections", "workspace", "workspace_records"),
    ("local_workspace_source_path_sets", "workspace", "workspace_records"),
    ("local_workspace_tree_packs", "workspace", "workspace_records"),
    ("projects", "workspace", "workspace_records"),
    ("session_repository_workspaces", "workspace", "workspace_records"),
    ("workspace_generated_bootstrap_hashes", "workspace", "workspace_records"),
    ("workspace_path_aliases", "workspace", "workspace_records"),
    ("workspace_setup_state", "workspace", "workspace_records"),
    ("worktree_provisioned_file_chunks", "workspace", "workspace_records"),
    ("worktree_templates", "workspace", "workspace_records"),
    ("worktrees", "workspace", "workspace_records"),
    // workspace -> template_records
    ("template_installs", "workspace", "template_records"),
    ("template_mcp_server_refs", "workspace", "template_records"),
    ("template_package_refs", "workspace", "template_records"),
    ("template_workspace_files", "workspace", "template_records"),
    // workspace -> sandbox_records
    ("sandbox_persistent_execs", "workspace", "sandbox_records"),
    ("sandbox_registry_entries", "workspace", "sandbox_records"),
    // workers -> worker_records
    ("worker_environment_session_attachments", "workers", "worker_records"),
    ("worker_environment_ssh_fallback_ports", "workers", "worker_records"),
    ("worker_environments", "workers", "worker_records"),
    ("worker_inference_turns", "workers", "worker_records"),
    ("worker_session_placement_moves", "workers", "worker_records"),
    ("worker_session_placements", "workers", "worker_records"),
    ("worker_session_tool_operations", "workers", "worker_records"),
    ("worker_transcript_commit_heads", "workers", "worker_records"),
    ("worker_transcript_commits", "workers", "worker_records"),
    ("worker_turn_tool_authorities", "workers", "worker_records"),
    ("worker_workspace_pending_results", "workers", "worker_records"),
    ("worker_workspace_reconciliations", "workers", "worker_records"),
    // nodes -> worker_records
    ("node_worker_launch_boots", "nodes", "worker_records"),
    ("node_worker_launch_cleanup", "nodes", "worker_records"),
    ("node_worker_launch_containers", "nodes", "worker_records"),
    ("node_worker_launch_process_scopes", "nodes", "worker_records"),
    // meetings -> meeting_records
    ("meeting_transcript_sessions", "meetings", "meeting_records"),
    ("meeting_transcript_summaries", "meetings", "meeting_records"),
    ("meeting_transcript_utterances", "meetings", "meeting_records"),
    // board -> board_records
    ("board_tabs", "board", "board_records"),
    ("board_widgets", "board", "board_records"),
    // cache -> cache_records
    ("cache_entries", "cache", "cache_records"),
    // cache -> capture_records
    ("capture_blobs", "cache", "capture_records"),
    ("capture_events", "cache", "capture_records"),
    ("capture_sessions", "cache", "capture_records"),
    // operations -> operation_records
    ("backup_runs", "operations", "operation_records"),
    ("durable_background_processes", "operations", "operation_records"),
    ("migration_runs", "operations", "operation_records"),
    ("migration_sources", "operations", "operation_records"),
    ("standing_intents", "operations", "operation_records"),
    ("task_delivery_state", "operations", "operation_records"),
    ("update_runs", "operations", "operation_records"),
    // publications -> publication_requests
    ("github_personal_publication_requests", "publications", "publication_requests"),
    ("github_publication_requests", "publications", "publication_requests"),
    ("github_publication_session_lifecycles", "publications", "publication_requests"),
    ("github_repository_publication_requests", "publications", "publication_requests"),
];

pub fn target_semantik(tabel_sumber: &str) -> Option<(&'static str, &'static str)> {
    PEMETAAN_SEMANTIK.iter()
        .find(|(s, _, _)| *s == tabel_sumber)
        .map(|(_, d, t)| (*d, *t))
}

/// Tabel katalog TS yang sengaja arsip-saja (indeks FTS virtual).
pub fn tabel_arsip_saja() -> Vec<&'static str> {
    crate::ts_import::TABEL_TS_DIKENAL.iter().copied()
        .filter(|t| target_semantik(t).is_none()).collect()
}

/// (terpetakan, total katalog, tabel target bertipe, domain)
pub fn ringkasan_pemetaan() -> (usize, usize, usize, usize) {
    let katalog = crate::ts_import::TABEL_TS_DIKENAL;
    let terpetakan = katalog.iter().filter(|t| target_semantik(t).is_some()).count();
    let target: std::collections::BTreeSet<&str> =
        PEMETAAN_SEMANTIK.iter().map(|(_, _, t)| *t).collect();
    let domain: std::collections::BTreeSet<&str> =
        PEMETAAN_SEMANTIK.iter().map(|(_, d, _)| *d).collect();
    (terpetakan, katalog.len(), target.len(), domain.len())
}

/// Tabel sumber yang isinya kredensial: arsip JSON-nya wajib diredaksi.
pub fn tabel_kredensial(tabel: &str) -> bool {
    matches!(target_semantik(tabel), Some(("credentials", _)))
}

const KUNCI_SENSITIF: &[&str] = &[
    "token", "secret", "password", "passwd", "credential", "hmac",
    "api_key", "api-key", "apikey", "private_key", "authorization",
];

/// Kolom rahasia yang namanya tidak tertangkap pola di atas, per tabel:
/// kunci audit, kunci web-push (auth/p256dh/endpoint kapabilitas), grant
/// kirim APNs, JSON otoritas cron/GitHub, snapshot profil worker, dan
/// referensi kunci SSH. Nilainya hanya hidup di tabel `credentials`.
fn kolom_rahasia_tabel(tabel: &str, kolom_rendah: &str) -> bool {
    matches!((tabel, kolom_rendah),
        ("audit_identity_keys", "key")
        | ("web_push_subscriptions", "auth" | "p256dh" | "endpoint")
        | ("apns_registrations", "send_grant")
        | ("cron_job_runtime_authorities", "authority_json")
        | ("github_publication_session_lifecycles", "requester_authority_json")
        | ("github_repository_publication_requests", "requester_authority_json")
        | ("worker_environments", "profile_snapshot_json" | "ssh_key_ref_json"))
}

/// Apakah satu kolom baris sumber adalah rahasia (untuk arsip & detail).
pub fn kolom_rahasia(tabel: &str, kolom: &str) -> bool {
    let rendah = kolom.to_ascii_lowercase();
    KUNCI_SENSITIF.iter().any(|p| rendah.contains(p))
        || kolom_rahasia_tabel(tabel, &rendah)
}

/// Salinan baris untuk arsip: nilai sensitif diganti penanda redaksi.
/// Untuk tabel kredensial/konfigurasi, kolom nilai JSON juga diredaksi
/// (salinan utuhnya hanya ada di tabel bertipe `credentials`/`config_entries`).
pub fn salinan_arsip_aman(tabel: &str, baris: &Value) -> Value {
    let Some(objek) = baris.as_object() else { return baris.clone() };
    let nilai_diredaksi = tabel_kredensial(tabel)
        || matches!(tabel, "config_machine_state" | "user_preferences"
            | "config_health_entries" | "exec_approvals_config"
            | "device_pairing_paired" | "device_pairing_join_codes"
            | "channel_pairing_requests" | "device_pairing_browser_requests"
            // Nilai JSON bebas plugin/cache/sesi bisa memuat rahasia;
            // salinan utuhnya tetap ada di tabel bertipenya.
            | "plugin_state_entries" | "cache_entries"
            | "session_entry_snapshots" | "durable_background_processes");
    let mut keluar = serde_json::Map::new();
    for (k, v) in objek {
        let rendah = k.to_ascii_lowercase();
        let sensitif = kolom_rahasia(tabel, k)
            || (nilai_diredaksi && rendah == "record_json")
            || (nilai_diredaksi && matches!(rendah.as_str(),
                "value" | "value_json" | "store_json" | "state_json" | "raw_json"
                | "last_known_good_json" | "last_promoted_good_json"
                | "payload_json" | "code" | "tokens_json" | "profile_json"
                | "redeemed_profile_json" | "pending_profile_json"));
        if sensitif && !v.is_null() {
            keluar.insert(k.clone(), Value::String("[diredaksi: lihat tabel credentials]".into()));
        } else {
            keluar.insert(k.clone(), v.clone());
        }
    }
    Value::Object(keluar)
}

const DDL: &str = "
CREATE TABLE IF NOT EXISTS session_conversations(
  session_id TEXT NOT NULL, conversation_id TEXT NOT NULL, role TEXT,
  route_context_json TEXT, first_seen_at INTEGER, last_seen_at INTEGER,
  PRIMARY KEY(session_id, conversation_id));
CREATE TABLE IF NOT EXISTS cron_runs(
  receipt_id TEXT PRIMARY KEY, store_key TEXT, job_id TEXT, agent_id TEXT,
  status TEXT, delivery_attempt_state TEXT, started_at_ms INTEGER,
  finished_at_ms INTEGER, error_text TEXT, config_revision TEXT);
CREATE TABLE IF NOT EXISTS jobs(
  id TEXT PRIMARY KEY, source_table TEXT NOT NULL, source_id TEXT NOT NULL,
  runtime TEXT, kind TEXT, status TEXT, agent_id TEXT, session_key TEXT,
  run_id TEXT, label TEXT, task TEXT, error TEXT,
  created_at INTEGER, started_at INTEGER, ended_at INTEGER, detail_json TEXT);
CREATE INDEX IF NOT EXISTS idx_jobs_status ON jobs(status);
CREATE TABLE IF NOT EXISTS nodes(
  id TEXT PRIMARY KEY, source_table TEXT NOT NULL, source_id TEXT NOT NULL,
  environment_id TEXT, session_id TEXT, session_key TEXT, run_id TEXT,
  state TEXT, workspace_dir TEXT, error_text TEXT,
  created_at_ms INTEGER, updated_at_ms INTEGER, detail_json TEXT);
CREATE TABLE IF NOT EXISTS node_turns(
  turn_id TEXT PRIMARY KEY, owner_launch_id TEXT, run_id TEXT, state TEXT,
  error_text TEXT, created_at_ms INTEGER, updated_at_ms INTEGER, result_json TEXT);
CREATE TABLE IF NOT EXISTS devices(
  device_id TEXT PRIMARY KEY, display_name TEXT, platform TEXT,
  device_family TEXT, client_id TEXT, role TEXT, roles_json TEXT,
  scopes_json TEXT, approved_scopes_json TEXT, public_key TEXT,
  approved_via TEXT, has_tokens INTEGER NOT NULL DEFAULT 0,
  created_at_ms INTEGER, approved_at_ms INTEGER, last_seen_at_ms INTEGER);
CREATE TABLE IF NOT EXISTS pairing_requests(
  id TEXT PRIMARY KEY, source_table TEXT NOT NULL, request_id TEXT,
  device_id TEXT, channel_key TEXT, account_id TEXT, display_name TEXT,
  platform TEXT, role TEXT, status TEXT, meta_json TEXT,
  created_at INTEGER, expires_at INTEGER);
CREATE TABLE IF NOT EXISTS channels(
  id TEXT PRIMARY KEY, source_table TEXT NOT NULL, conversation_id TEXT,
  channel TEXT, account_id TEXT, kind TEXT, peer_id TEXT, thread_id TEXT,
  session_key TEXT, label TEXT, status TEXT, metadata_json TEXT,
  created_at INTEGER, updated_at INTEGER);
CREATE INDEX IF NOT EXISTS idx_channels_channel ON channels(channel, account_id);
CREATE TABLE IF NOT EXISTS channel_allowlist(
  channel_key TEXT NOT NULL, account_id TEXT NOT NULL, entry TEXT NOT NULL,
  sort_order INTEGER, updated_at INTEGER,
  PRIMARY KEY(channel_key, account_id, entry));
CREATE TABLE IF NOT EXISTS channel_activity(
  id TEXT PRIMARY KEY, source_table TEXT NOT NULL, source_id TEXT,
  channel TEXT, account_id TEXT, status TEXT, session_key TEXT,
  target TEXT, attempts INTEGER, last_error TEXT,
  created_at INTEGER, updated_at INTEGER, payload_json TEXT);
CREATE TABLE IF NOT EXISTS agents(
  agent_id TEXT PRIMARY KEY, path TEXT, schema_version INTEGER,
  size_bytes INTEGER, last_seen_at INTEGER, created_via TEXT,
  creator_agent_id TEXT, created_at_ms INTEGER);
CREATE TABLE IF NOT EXISTS agent_deletions(
  agent_id TEXT NOT NULL, operation_id TEXT NOT NULL, phase TEXT,
  agent_dir TEXT, workspace_dir TEXT, created_at INTEGER,
  PRIMARY KEY(agent_id, operation_id));
CREATE TABLE IF NOT EXISTS config_entries(
  source_table TEXT NOT NULL, entry_key TEXT NOT NULL, value_json TEXT,
  updated_at INTEGER, PRIMARY KEY(source_table, entry_key));
CREATE TABLE IF NOT EXISTS approvals(
  id TEXT PRIMARY KEY, source_table TEXT NOT NULL, approval_id TEXT,
  kind TEXT, status TEXT, decision TEXT, source_agent_id TEXT,
  source_session_key TEXT, source_session_id TEXT, source_tool_name TEXT,
  requested_by_device_id TEXT, presentation_json TEXT,
  created_at_ms INTEGER, expires_at_ms INTEGER, resolved_at_ms INTEGER);
CREATE INDEX IF NOT EXISTS idx_approvals_status ON approvals(status);
CREATE TABLE IF NOT EXISTS approval_grants(
  grant_id TEXT PRIMARY KEY, minted_by_approval_id TEXT, agent_id TEXT,
  cron_job_id TEXT, operation_binding TEXT, created_at_ms INTEGER,
  expires_at_ms INTEGER, revoked_at_ms INTEGER, use_count INTEGER);
CREATE TABLE IF NOT EXISTS credentials(
  source_table TEXT NOT NULL, scope_kind TEXT NOT NULL,
  scope_id TEXT NOT NULL, name TEXT NOT NULL,
  value_blob BLOB NOT NULL, kind TEXT, updated_at INTEGER,
  deleted_at INTEGER, imported_at INTEGER NOT NULL,
  PRIMARY KEY(source_table, scope_kind, scope_id, name));
";

/// Tabel bertipe terkonsolidasi per domain (di luar DDL eksplisit di atas):
/// (tabel target, kolom domain bertipe di luar id/source_table/detail_json).
/// DDL-nya dibangkitkan dari spesifikasi ini agar skema dan pengisi baris
/// tidak pernah berbeda. `detail_json` ditambahkan ke semuanya.
const TARGET_BARU: &[(&str, &[(&str, &str)])] = &[
    ("session_state", &[("entity_id","TEXT"),("session_key","TEXT"),("session_id","TEXT"),
        ("agent_id","TEXT"),("kind","TEXT"),("status","TEXT"),("actor_id","TEXT"),
        ("label","TEXT"),("seq","INTEGER"),("created_at","INTEGER"),
        ("updated_at","INTEGER"),("expires_at","INTEGER")]),
    ("transcript_state", &[("entity_id","TEXT"),("session_key","TEXT"),("session_id","TEXT"),
        ("generation","TEXT"),("seq","INTEGER"),("event_count","INTEGER"),
        ("raw_bytes","INTEGER"),("archive_bytes","INTEGER"),("archive_sha256","TEXT"),
        ("encoding","TEXT"),("storage","TEXT"),("blob","BLOB"),
        ("created_at","INTEGER"),("updated_at","INTEGER")]),
    ("memory_metadata", &[("entity_id","TEXT"),("agent_id","TEXT"),("session_id","TEXT"),
        ("session_key","TEXT"),("chunk_id","TEXT"),("path","TEXT"),("source","TEXT"),
        ("hash","TEXT"),("model","TEXT"),("origin_class","TEXT"),("importance","INTEGER"),
        ("label","TEXT"),("created_at","INTEGER"),("updated_at","INTEGER")]),
    ("memory_embeddings", &[("entity_id","TEXT"),("provider","TEXT"),("model","TEXT"),
        ("provider_key","TEXT"),("hash","TEXT"),("embedding","BLOB"),("dims","INTEGER"),
        ("created_at","INTEGER"),("updated_at","INTEGER")]),
    ("cron_state", &[("entity_id","TEXT"),("store_key","TEXT"),("job_id","TEXT"),
        ("receipt_id","TEXT"),("agent_id","TEXT"),("manifest_id","TEXT"),("status","TEXT"),
        ("label","TEXT"),("content","TEXT"),("revision","INTEGER"),
        ("created_at","INTEGER"),("updated_at","INTEGER")]),
    ("channel_deliveries", &[("entity_id","TEXT"),("conversation_id","TEXT"),
        ("session_key","TEXT"),("channel","TEXT"),("account_id","TEXT"),("kind","TEXT"),
        ("status","TEXT"),("message_id","TEXT"),("platform_message_id","TEXT"),
        ("reply_to_id","TEXT"),("label","TEXT"),("created_at","INTEGER"),
        ("updated_at","INTEGER")]),
    ("push_registrations", &[("entity_id","TEXT"),("node_id","TEXT"),("device_id","TEXT"),
        ("user_profile_id","TEXT"),("subscription_id","TEXT"),("approval_id","TEXT"),
        ("transport","TEXT"),("topic","TEXT"),("environment","TEXT"),
        ("has_credential","INTEGER"),("created_at","INTEGER"),("updated_at","INTEGER"),
        ("expires_at","INTEGER"),("deleted_at","INTEGER")]),
    ("user_profiles", &[("profile_id","TEXT"),("display_name","TEXT"),("role","TEXT"),
        ("primary_github_account_id","INTEGER"),("avatar_mime","TEXT"),
        ("avatar_sha256","TEXT"),("avatar_blob","BLOB"),("merged_into","TEXT"),
        ("created_at","INTEGER"),("updated_at","INTEGER")]),
    ("user_identities", &[("entity_id","TEXT"),("profile_id","TEXT"),("provider","TEXT"),
        ("subject","TEXT"),("email","TEXT"),("canonical_login","TEXT"),("asset_id","TEXT"),
        ("blob","BLOB"),("created_at","INTEGER"),("updated_at","INTEGER")]),
    ("usage_records", &[("entity_id","TEXT"),("agent_id","TEXT"),("session_key","TEXT"),
        ("provider","TEXT"),("model","TEXT"),("kind","TEXT"),("status","TEXT"),
        ("score","REAL"),("use_count","INTEGER"),("label","TEXT"),
        ("created_at","INTEGER"),("updated_at","INTEGER")]),
    ("plugin_state", &[("entity_id","TEXT"),("plugin_id","TEXT"),("namespace","TEXT"),
        ("entry_key","TEXT"),("engine_id","TEXT"),("owner_plugin_id","TEXT"),
        ("session_id","TEXT"),("status","TEXT"),("label","TEXT"),("value_json","TEXT"),
        ("blob","BLOB"),("created_at","INTEGER"),("updated_at","INTEGER"),
        ("expires_at","INTEGER")]),
    ("skill_library", &[("entity_id","TEXT"),("skill_id","TEXT"),("slug","TEXT"),
        ("owner_profile_id","TEXT"),("author_profile_id","TEXT"),("revision","TEXT"),
        ("action","TEXT"),("status","TEXT"),("size_bytes","INTEGER"),("sha256","TEXT"),
        ("blob","BLOB"),("created_at","INTEGER"),("updated_at","INTEGER"),
        ("expires_at","INTEGER")]),
    ("audit_records", &[("entity_id","TEXT"),("kind","TEXT"),("action","TEXT"),
        ("status","TEXT"),("actor_type","TEXT"),("actor_id","TEXT"),("agent_id","TEXT"),
        ("session_key","TEXT"),("session_id","TEXT"),("run_id","TEXT"),("tool_name","TEXT"),
        ("channel","TEXT"),("duration_ms","INTEGER"),("created_at","INTEGER"),
        ("updated_at","INTEGER")]),
    ("gateway_state", &[("entity_id","TEXT"),("kind","TEXT"),("status","TEXT"),
        ("session_key","TEXT"),("pid","INTEGER"),("label","TEXT"),
        ("created_at","INTEGER"),("updated_at","INTEGER"),("expires_at","INTEGER")]),
    ("leases", &[("entity_id","TEXT"),("scope","TEXT"),("lease_key","TEXT"),
        ("agent_id","TEXT"),("owner","TEXT"),("path","TEXT"),("created_at","INTEGER"),
        ("updated_at","INTEGER"),("expires_at","INTEGER")]),
    ("workspace_records", &[("entity_id","TEXT"),("agent_id","TEXT"),("session_key","TEXT"),
        ("session_id","TEXT"),("workspace_id","TEXT"),("worktree_id","TEXT"),
        ("label","TEXT"),("path","TEXT"),("repo_root","TEXT"),("branch","TEXT"),
        ("status","TEXT"),("blob","BLOB"),("created_at","INTEGER"),("updated_at","INTEGER")]),
    ("template_records", &[("entity_id","TEXT"),("agent_id","TEXT"),("template_name","TEXT"),
        ("template_version","TEXT"),("name","TEXT"),("status","TEXT"),("label","TEXT"),
        ("created_at","INTEGER"),("updated_at","INTEGER")]),
    ("sandbox_records", &[("entity_id","TEXT"),("owner_key","TEXT"),("session_key","TEXT"),
        ("container_name","TEXT"),("backend_id","TEXT"),("image","TEXT"),("phase","TEXT"),
        ("status","TEXT"),("created_at","INTEGER"),("updated_at","INTEGER")]),
    ("worker_records", &[("entity_id","TEXT"),("environment_id","TEXT"),("session_id","TEXT"),
        ("session_key","TEXT"),("agent_id","TEXT"),("run_id","TEXT"),("turn_id","TEXT"),
        ("launch_id","TEXT"),("state","TEXT"),("status","TEXT"),("generation","INTEGER"),
        ("owner_epoch","INTEGER"),("created_at","INTEGER"),("updated_at","INTEGER")]),
    ("meeting_records", &[("entity_id","TEXT"),("session_id","TEXT"),("provider_id","TEXT"),
        ("title","TEXT"),("seq","INTEGER"),("speaker_id","TEXT"),("speaker_label","TEXT"),
        ("text","TEXT"),("created_at","INTEGER"),("updated_at","INTEGER")]),
    ("board_records", &[("entity_id","TEXT"),("session_key","TEXT"),("tab_id","TEXT"),
        ("name","TEXT"),("title","TEXT"),("content_kind","TEXT"),("revision","INTEGER"),
        ("position","INTEGER"),("blob","BLOB"),("created_at","INTEGER"),
        ("updated_at","INTEGER")]),
    ("cache_records", &[("entity_id","TEXT"),("scope","TEXT"),("entry_key","TEXT"),
        ("value_json","TEXT"),("blob","BLOB"),("created_at","INTEGER"),
        ("updated_at","INTEGER"),("expires_at","INTEGER")]),
    ("capture_records", &[("entity_id","TEXT"),("session_id","TEXT"),("kind","TEXT"),
        ("protocol","TEXT"),("method","TEXT"),("host","TEXT"),("path","TEXT"),
        ("status","INTEGER"),("blob","BLOB"),("created_at","INTEGER"),
        ("updated_at","INTEGER")]),
    ("operation_records", &[("entity_id","TEXT"),("kind","TEXT"),("status","TEXT"),
        ("phase","TEXT"),("session_key","TEXT"),("agent_id","TEXT"),("label","TEXT"),
        ("created_at","INTEGER"),("updated_at","INTEGER"),("expires_at","INTEGER")]),
    ("publication_requests", &[("entity_id","TEXT"),("owner_profile_id","TEXT"),
        ("identity_profile_id","TEXT"),("identity_login","TEXT"),("session_id","TEXT"),
        ("session_key","TEXT"),("agent_id","TEXT"),("worktree_id","TEXT"),
        ("repository","TEXT"),("branch","TEXT"),("title","TEXT"),("status","TEXT"),
        ("created_at","INTEGER"),("updated_at","INTEGER")]),
];

fn kolom_target_baru(target: &str) -> Option<&'static [(&'static str, &'static str)]> {
    TARGET_BARU.iter().find(|(t, _)| *t == target).map(|(_, k)| *k)
}

/// Kolom tambahan pada tabel tahap-1 agar impor TS tidak kehilangan
/// identitas semantik (kunci sesi, kanal, model, asal chunk memori, ...).
const KOLOM_TAMBAHAN: &[(&str, &str, &str)] = &[
    ("sessions", "session_key", "TEXT"), ("sessions", "agent_id", "TEXT"),
    ("sessions", "channel", "TEXT"), ("sessions", "account_id", "TEXT"),
    ("sessions", "model", "TEXT"), ("sessions", "model_provider", "TEXT"),
    ("sessions", "status", "TEXT"), ("sessions", "label", "TEXT"),
    ("sessions", "parent_session_key", "TEXT"), ("sessions", "entry_json", "TEXT"),
    ("messages", "seq", "INTEGER"), ("messages", "source_table", "TEXT"),
    ("memory_items", "path", "TEXT"), ("memory_items", "source", "TEXT"),
    ("memory_items", "hash", "TEXT"), ("memory_items", "model", "TEXT"),
    ("memory_items", "start_line", "INTEGER"), ("memory_items", "end_line", "INTEGER"),
    ("memory_items", "chunk_id", "TEXT"),
    ("cron_jobs", "store_key", "TEXT"), ("cron_jobs", "name", "TEXT"),
    ("cron_jobs", "agent_id", "TEXT"), ("cron_jobs", "schedule_identity", "TEXT"),
    ("cron_jobs", "description", "TEXT"), ("cron_jobs", "job_json", "TEXT"),
    ("cron_jobs", "state_json", "TEXT"),
];

pub fn pastikan_skema_semantik(conn: &Connection) -> Hasil<()> {
    conn.execute_batch(DDL).map_err(|e| e.to_string())?;
    for (target, kolom) in TARGET_BARU {
        let definisi: Vec<String> = kolom.iter()
            .map(|(nama, tipe)| format!("{nama} {tipe}")).collect();
        conn.execute_batch(&format!(
            "CREATE TABLE IF NOT EXISTS {target}(id TEXT PRIMARY KEY, \
             source_table TEXT NOT NULL, {}, detail_json TEXT); \
             CREATE INDEX IF NOT EXISTS idx_{target}_source ON {target}(source_table);",
            definisi.join(", "))).map_err(|e| e.to_string())?;
        for kunci in ["session_key", "session_id", "agent_id", "status", "state"] {
            if kolom.iter().any(|(nama, _)| *nama == kunci) {
                conn.execute_batch(&format!(
                    "CREATE INDEX IF NOT EXISTS idx_{target}_{kunci} ON {target}({kunci})"))
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    for (tabel, kolom, tipe) in KOLOM_TAMBAHAN {
        let ada: i64 = conn.query_row(
            &format!("SELECT COUNT(*) FROM pragma_table_info('{tabel}') WHERE name=?1"),
            params![kolom], |r| r.get(0)).map_err(|e| e.to_string())?;
        if ada == 0 {
            conn.execute_batch(&format!("ALTER TABLE {tabel} ADD COLUMN {kolom} {tipe}"))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

// ---------- helper ekstraksi (tidak pernah mencetak nilai) ----------

fn s<'a>(b: &'a Value, kunci: &[&str]) -> Option<&'a str> {
    kunci.iter().find_map(|k| b.get(k).and_then(Value::as_str))
        .filter(|x| !x.trim().is_empty())
}
fn i(b: &Value, kunci: &[&str]) -> Option<i64> {
    kunci.iter().find_map(|k| b.get(k).and_then(|v| {
        v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))
            .or_else(|| v.as_str().and_then(|x| x.trim().parse().ok()))
    }))
}
/// Kolom JSON: string dipertahankan, nilai lain diserialkan.
fn j(b: &Value, kunci: &str) -> Option<String> {
    match b.get(kunci) {
        None | Some(Value::Null) => None,
        Some(Value::String(x)) => Some(x.clone()),
        Some(v) => serde_json::to_string(v).ok(),
    }
}

fn dekode_base64(teks: &str) -> Option<Vec<u8>> {
    let mut nilai = [255u8; 256];
    for (idx, c) in b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
        .iter().enumerate() { nilai[*c as usize] = idx as u8; }
    let bersih: Vec<u8> = teks.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    let mut keluar = Vec::new();
    for potong in bersih.chunks(4) {
        if potong.len() < 2 { return None; }
        let mut buf = [0u8; 4];
        let mut pad = 0;
        for (n, c) in potong.iter().enumerate() {
            if *c == b'=' { pad += 1; }
            else if nilai[*c as usize] == 255 { return None; }
            else { buf[n] = nilai[*c as usize]; }
        }
        let gabung = ((buf[0] as u32) << 18) | ((buf[1] as u32) << 12)
            | ((buf[2] as u32) << 6) | buf[3] as u32;
        keluar.push((gabung >> 16) as u8);
        if pad < 2 && potong.len() > 2 { keluar.push((gabung >> 8) as u8); }
        if pad < 1 && potong.len() > 3 { keluar.push(gabung as u8); }
    }
    Some(keluar)
}

/// Byte opaque persis seperti sumber: BLOB (marker $blob_base64 dari
/// importer SQLite) didekode kembali, string apa adanya, JSON lain
/// diserialkan. Tidak ada penafsiran/dekripsi.
fn byte_opaque(v: &Value) -> Vec<u8> {
    match v {
        Value::String(x) => x.clone().into_bytes(),
        Value::Object(o) if o.len() == 1 => o.get("$blob_base64")
            .and_then(Value::as_str).and_then(dekode_base64)
            .unwrap_or_else(|| serde_json::to_vec(v).unwrap_or_default()),
        Value::Null => Vec::new(),
        lain => serde_json::to_vec(lain).unwrap_or_default(),
    }
}

// ---------- pengisi tabel terkonsolidasi per domain ----------

/// Kandidat kolom identitas (kunci primer/unik) lintas tabel TS, urut
/// prioritas. Id baris bertipe adalah gabungan nilai identitas yang ada,
/// jadi impor ulang mengganti baris yang sama, bukan menggandakan.
const KOLOM_IDENTITAS: &[&str] = &[
    "session_key", "session_id", "store_key", "job_id", "receipt_id",
    "operation_id", "request_id", "approval_id", "grant_id", "event_id",
    "progress_id", "intent_key", "id", "entity_id", "profile_id", "skill_id",
    "upload_id", "plugin_id", "namespace", "entry_key", "scope", "key",
    "feed_url", "slug", "revision", "tab_id", "name", "field", "identity_id",
    "actor_id", "message_id", "emoji", "provider", "subject", "email",
    "asset_id", "chunk_id", "entry_key", "path", "worktree_id", "workspace_id",
    "workspace_key", "alias_key", "filename", "cache_key", "registry_kind",
    "container_name", "owner_key", "owner_kind", "owner_id", "environment_id",
    "launch_id", "run_id", "turn_id", "boot_id", "handoff_key", "sentinel_key",
    "lease_key", "lease_id", "source_key", "relay_id", "subscription_id",
    "endpoint_hash", "node_id", "device_id", "publication_kind", "context_id",
    "execution_id", "tool_id", "skill_file", "agent_id", "manifest_id",
    "generation", "seq", "sequence", "chunk_index", "byte_offset",
    "active_position", "position", "started_at", "session_started_at",
    "path_digest", "tree_digest",
];

fn teks_identitas(v: &Value) -> Option<String> {
    match v {
        Value::String(x) if !x.trim().is_empty() => Some(x.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Id deterministik baris bertipe; tanpa kolom identitas apa pun, hash
/// FNV-1a isi baris (impor ulang baris sama tetap idempoten).
fn id_baris(tabel: &str, b: &Value) -> (String, Option<String>) {
    let mut bagian: Vec<String> = Vec::new();
    let mut entitas: Option<String> = None;
    for kunci in KOLOM_IDENTITAS {
        if let Some(teks) = b.get(kunci).and_then(teks_identitas) {
            if entitas.is_none() && !matches!(*kunci, "session_key" | "session_id") {
                entitas = Some(teks.clone());
            }
            let potong = format!("{kunci}={teks}");
            if !bagian.contains(&potong) { bagian.push(potong); }
        }
    }
    if bagian.is_empty() {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in serde_json::to_vec(b).unwrap_or_default() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        bagian.push(format!("hash={hash:016x}"));
    }
    (format!("{tabel}:{}", bagian.join("|")), entitas)
}

/// Alias kolom target -> kolom sumber TS lain yang setara maknanya.
fn alias_kolom(kolom: &str) -> &'static [&'static str] {
    match kolom {
        "status" => &["status", "state", "outcome", "phase", "grant_state",
                      "effect_state", "payload_state", "delivery_state"],
        "state" => &["state", "status", "teardown_terminal_state"],
        "kind" => &["kind", "content_kind", "operation_kind", "publication_kind",
                    "registry_kind", "migration_kind", "trigger", "action"],
        "label" => &["label", "title", "name", "display_name", "slug",
                     "description", "summary", "repository", "path", "skill_name",
                     "tool_id", "source_path", "archive_path"],
        "actor_id" => &["actor_id", "author_id", "creator_sender",
                        "owner_profile_id", "requested_by_device_id"],
        "seq" => &["seq", "sequence", "event_seq", "position", "chunk_index",
                   "byte_offset", "active_position", "last_sequence", "next_seq"],
        "session_key" => &["session_key", "target_session_key", "watcher_session_key",
                           "source_session_key", "child_session_key",
                           "requester_session_key", "run_session_key"],
        "session_id" => &["session_id", "current_session_id", "source_session_id"],
        "agent_id" => &["agent_id", "agent", "target_agent_id",
                        "metadata_agent_id", "last_agent_id"],
        "channel" => &["channel", "channel_id", "channel_key", "channel_scope",
                       "delivery_channel", "source_channel_id"],
        "account_id" => &["account_id", "delivery_account_id", "source_account_id"],
        "entry_key" => &["entry_key", "key"],
        "profile_id" => &["profile_id", "id"],
        "generation" => &["generation", "transition_generation", "placement_generation"],
        "owner_epoch" => &["owner_epoch", "active_owner_epoch"],
        "use_count" => &["use_count", "fire_count", "attempt_count", "attempts",
                         "event_count", "utterance_count", "contribution_count"],
        "text" => &["text", "overview", "markdown", "summary"],
        "title" => &["title", "display_name", "name"],
        "created_at" => &["created_at", "created_at_ms", "occurred_at", "ts",
                          "started_at", "started_at_ms", "received_at", "enqueued_at",
                          "observed_at", "first_seen_at", "claimed_at_ms", "added_at_ms",
                          "installed_at_ms", "changed_at_ms", "prepared_at_ms",
                          "first_used_at_ms", "first_prompted_at", "bound_at"],
        "updated_at" => &["updated_at", "updated_at_ms", "last_seen_at", "last_used_at",
                          "last_used_at_ms", "last_activity_at", "last_attempt_at",
                          "finished_at", "completed_at", "ended_at", "last_fired_at",
                          "last_prompted_at", "last_scanned_at", "state_changed_at_ms",
                          "last_activated_at_ms", "reported_at_ms"],
        "expires_at" => &["expires_at", "expires_at_ms", "ends_at_ms",
                          "preparation_expires_at_ms"],
        "deleted_at" => &["deleted_at", "deleted_at_ms", "removed_at"],
        _ => &[],
    }
}

fn adalah_blob(v: &Value) -> bool {
    matches!(v, Value::Object(o) if o.len() == 1 && o.contains_key("$blob_base64"))
}

/// Blob utama baris (kolom blob/avatar/embedding/html/data/... pertama).
fn blob_utama(b: &Value) -> Option<Vec<u8>> {
    let objek = b.as_object()?;
    for kunci in ["blob", "archive_blob", "html", "data", "embedding", "avatar",
                  "image", "chunk_blob", "journal_pack", "paths_zstd",
                  "event_payload", "archive"] {
        if let Some(v) = objek.get(kunci).filter(|v| adalah_blob(v)) {
            return Some(byte_opaque(v));
        }
    }
    objek.values().find(|v| adalah_blob(v)).map(byte_opaque)
}

/// detail_json: seluruh kolom non-kunci, tanpa nilai rahasia dan tanpa
/// isi blob (blob hidup di kolom blob/arsip, bukan digandakan base64).
fn detail_aman(tabel: &str, b: &Value) -> String {
    let Some(objek) = b.as_object() else {
        return serde_json::to_string(b).unwrap_or_else(|_| "{}".into());
    };
    let mut keluar = serde_json::Map::new();
    for (k, v) in objek {
        if v.is_null() { continue; }
        if kolom_rahasia(tabel, k) {
            keluar.insert(k.clone(), Value::String("[diredaksi: lihat tabel credentials]".into()));
        } else if adalah_blob(v) {
            keluar.insert(k.clone(), Value::String("[blob: lihat kolom blob/arsip]".into()));
        } else {
            keluar.insert(k.clone(), v.clone());
        }
    }
    serde_json::to_string(&Value::Object(keluar)).unwrap_or_else(|_| "{}".into())
}

/// Nilai satu kolom target dari baris sumber sebagai nilai SQLite bertipe.
fn nilai_kolom(tabel: &str, kolom: &str, tipe: &str, b: &Value,
               entitas: &Option<String>, ada_rahasia: bool)
    -> rusqlite::types::Value
{
    use rusqlite::types::Value as V;
    if kolom == "entity_id" {
        return entitas.clone().map(V::Text).unwrap_or(V::Null);
    }
    if kolom == "has_credential" {
        return V::Integer(i64::from(ada_rahasia));
    }
    if tipe == "BLOB" {
        // Kolom blob bernama sama dulu (embedding/avatar), lalu blob utama.
        if let Some(v) = b.get(kolom).filter(|v| adalah_blob(v)) {
            return V::Blob(byte_opaque(v));
        }
        return blob_utama(b).map(V::Blob).unwrap_or(V::Null);
    }
    let mut kandidat: Vec<&str> = vec![kolom];
    kandidat.extend_from_slice(alias_kolom(kolom));
    for kunci in kandidat {
        if kolom_rahasia(tabel, kunci) { continue; }
        let Some(v) = b.get(kunci).filter(|v| !v.is_null() && !adalah_blob(v)) else {
            continue;
        };
        return match (tipe, v) {
            ("INTEGER", Value::Bool(x)) => V::Integer(i64::from(*x)),
            ("INTEGER", Value::Number(n)) => n.as_i64()
                .map(V::Integer).unwrap_or_else(|| V::Real(n.as_f64().unwrap_or(0.0))),
            ("INTEGER", Value::String(x)) => x.trim().parse::<i64>()
                .map(V::Integer).unwrap_or(V::Null),
            ("REAL", Value::Number(n)) => V::Real(n.as_f64().unwrap_or(0.0)),
            ("REAL", Value::String(x)) => x.trim().parse::<f64>()
                .map(V::Real).unwrap_or(V::Null),
            (_, Value::String(x)) => V::Text(x.clone()),
            (_, Value::Bool(x)) => V::Integer(i64::from(*x)),
            (_, Value::Number(n)) => V::Text(n.to_string()),
            (_, lain) => V::Text(serde_json::to_string(lain).unwrap_or_default()),
        };
    }
    V::Null
}

impl BasisData {
    pub fn pastikan_skema_semantik(&self) -> Hasil<()> {
        pastikan_skema_semantik(&self.conn)
    }

    fn simpan_kredensial(&self, sumber: &str, scope_kind: &str, scope_id: &str,
                         nama: &str, nilai: &Value, kind: Option<&str>,
                         updated: Option<i64>, deleted: Option<i64>) -> Hasil<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO credentials(source_table,scope_kind,scope_id,name,\
             value_blob,kind,updated_at,deleted_at,imported_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![sumber, scope_kind, scope_id, nama, byte_opaque(nilai),
                    kind, updated, deleted, sekarang_unix() as i64],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Jumlah kredensial termigrasi (tanpa nilai apa pun).
    pub fn hitung_kredensial(&self) -> Hasil<usize> {
        self.pastikan_skema_semantik()?;
        let n: i64 = self.conn.query_row("SELECT COUNT(*) FROM credentials", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        Ok(n.max(0) as usize)
    }

    /// Baca kembali byte opaque satu kredensial untuk migrasi lanjutan.
    /// Pemanggil bertanggung jawab tidak mencatat/menampilkan hasilnya.
    pub fn ambil_kredensial_opaque(&self, sumber: &str, scope_kind: &str,
                                   scope_id: &str, nama: &str) -> Hasil<Option<Vec<u8>>> {
        self.pastikan_skema_semantik()?;
        let hasil = self.conn.query_row(
            "SELECT value_blob FROM credentials WHERE source_table=?1 AND scope_kind=?2 \
             AND scope_id=?3 AND name=?4",
            params![sumber, scope_kind, scope_id, nama],
            |r| r.get::<_, Vec<u8>>(0));
        match hasil {
            Ok(v) => Ok(Some(v)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    /// Petakan satu tabel sumber domain mayor. Mengembalikan jumlah baris
    /// terpetakan; `None` bila tabel bukan domain semantik baru (diurus
    /// ts_import.rs / arsip saja).
    pub fn petakan_semantik(&self, tabel: &str, baris: &[Value]) -> Hasil<Option<usize>> {
        let Some(_) = target_semantik(tabel) else { return Ok(None) };
        // Tabel inti tahap-1 diurus ts_import.rs (sesi/pesan/chunk/cron).
        if matches!(tabel, "session_nodes" | "session_windows" | "acp_sessions"
            | "sessions" | "transcript_events" | "messages"
            | "memory_index_chunks" | "cron_jobs") { return Ok(None) }
        self.pastikan_skema_semantik()?;
        let mut n = 0usize;
        for b in baris {
            if self.petakan_baris_semantik(tabel, b)? { n += 1; }
        }
        Ok(Some(n))
    }

    /// Isi tabel terkonsolidasi per domain (TARGET_BARU): kolom domain
    /// bertipe dari baris sumber, rahasia disalin opaque ke `credentials`
    /// (tidak masuk detail/arsip), blob ke kolom blob, sisanya detail_json.
    fn petakan_baris_baru(&self, tabel: &str, target: &str, b: &Value) -> Hasil<bool> {
        let Some(kolom) = kolom_target_baru(target) else { return Ok(false) };
        let (id, entitas) = id_baris(tabel, b);
        let cakupan = entitas.clone().unwrap_or_else(|| id.clone());
        let mut ada_rahasia = false;
        if let Some(objek) = b.as_object() {
            for (k, v) in objek {
                if !v.is_null() && kolom_rahasia(tabel, k) {
                    self.simpan_kredensial(tabel, target, &cakupan, k, v,
                        Some("opaque"), i(b, &["updated_at", "updated_at_ms"]), None)?;
                    ada_rahasia = true;
                }
            }
        }
        let mut nama_kolom: Vec<&str> = vec!["id", "source_table"];
        nama_kolom.extend(kolom.iter().map(|(nama, _)| *nama));
        nama_kolom.push("detail_json");
        let penanda: Vec<String> = (1..=nama_kolom.len()).map(|n| format!("?{n}")).collect();
        let mut nilai: Vec<rusqlite::types::Value> = vec![
            rusqlite::types::Value::Text(id),
            rusqlite::types::Value::Text(tabel.to_string()),
        ];
        nilai.extend(kolom.iter().map(|(nama, tipe)|
            nilai_kolom(tabel, nama, tipe, b, &entitas, ada_rahasia)));
        nilai.push(rusqlite::types::Value::Text(detail_aman(tabel, b)));
        self.conn.execute(
            &format!("INSERT OR REPLACE INTO {target}({}) VALUES({})",
                     nama_kolom.join(","), penanda.join(",")),
            rusqlite::params_from_iter(nilai.iter()),
        ).map_err(|e| e.to_string())?;
        Ok(true)
    }

    fn petakan_baris_semantik(&self, tabel: &str, b: &Value) -> Hasil<bool> {
        if let Some((_, target)) = target_semantik(tabel) {
            if kolom_target_baru(target).is_some() {
                return self.petakan_baris_baru(tabel, target, b);
            }
        }
        let c = &self.conn;
        let ok = |r: rusqlite::Result<usize>| r.map(|_| true).map_err(|e| e.to_string());
        match tabel {
            "session_conversations" => {
                let (Some(sid), Some(cid)) = (s(b, &["session_id"]), s(b, &["conversation_id"]))
                    else { return Ok(false) };
                ok(c.execute("INSERT OR REPLACE INTO session_conversations VALUES(?1,?2,?3,?4,?5,?6)",
                    params![sid, cid, s(b, &["role"]), j(b, "route_context_json"),
                            i(b, &["first_seen_at"]), i(b, &["last_seen_at"])]))
            }
            "cron_run_receipts" => {
                let Some(id) = s(b, &["receipt_id"]) else { return Ok(false) };
                ok(c.execute("INSERT OR REPLACE INTO cron_runs VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                    params![id, s(b, &["store_key"]), s(b, &["job_id"]), s(b, &["agent_id"]),
                            s(b, &["status"]), s(b, &["delivery_attempt_state"]),
                            i(b, &["started_at_ms"]), i(b, &["finished_at_ms"]),
                            s(b, &["error_text"]), s(b, &["config_revision"])]))
            }
            "task_runs" | "subagent_runs" | "flow_runs" => {
                let Some(sid) = s(b, &["task_id", "run_id", "flow_id"]) else { return Ok(false) };
                ok(c.execute("INSERT OR REPLACE INTO jobs VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
                    params![format!("{tabel}:{sid}"), tabel, sid,
                            s(b, &["runtime", "shape"]), s(b, &["task_kind", "sync_mode"]),
                            s(b, &["status"]), s(b, &["agent_id"]),
                            s(b, &["child_session_key", "requester_session_key", "owner_key"]),
                            s(b, &["run_id"]), s(b, &["label", "goal"]),
                            s(b, &["task", "current_step"]), s(b, &["error", "blocked_summary"]),
                            i(b, &["created_at"]), i(b, &["started_at"]),
                            i(b, &["ended_at"]), j(b, "detail_json").or_else(|| j(b, "payload_json")).or_else(|| j(b, "state_json"))]))
            }
            "node_worker_launches" | "node_worker_prepared_workspaces" => {
                let Some(sid) = s(b, &["launch_id", "preparation_key"]) else { return Ok(false) };
                ok(c.execute("INSERT OR REPLACE INTO nodes VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
                    params![format!("{tabel}:{sid}"), tabel, sid, s(b, &["environment_id"]),
                            s(b, &["session_id"]), s(b, &["session_key"]), s(b, &["run_id"]),
                            s(b, &["state"]), s(b, &["workspace_dir"]), s(b, &["error_text"]),
                            i(b, &["created_at_ms"]), i(b, &["updated_at_ms"]),
                            j(b, "result_json")]))
            }
            "node_worker_turns" => {
                let Some(id) = s(b, &["turn_id"]) else { return Ok(false) };
                ok(c.execute("INSERT OR REPLACE INTO node_turns VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
                    params![id, s(b, &["owner_launch_id"]), s(b, &["run_id"]), s(b, &["state"]),
                            s(b, &["error_text"]), i(b, &["created_at_ms"]),
                            i(b, &["updated_at_ms"]), j(b, "result_json")]))
            }
            "device_pairing_paired" => {
                let Some(id) = s(b, &["device_id"]) else { return Ok(false) };
                // Token perangkat: hanya ke credentials, tidak ke devices/arsip.
                let mut ada_token = 0i64;
                if let Some(v) = b.get("tokens_json").filter(|v| !v.is_null()) {
                    self.simpan_kredensial(tabel, "device", id, "tokens_json", v,
                        Some("device_tokens"), i(b, &["last_seen_at_ms"]), None)?;
                    ada_token = 1;
                }
                ok(c.execute("INSERT OR REPLACE INTO devices VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
                    params![id, s(b, &["display_name"]), s(b, &["platform"]),
                            s(b, &["device_family"]), s(b, &["client_id"]), s(b, &["role"]),
                            j(b, "roles_json"), j(b, "scopes_json"), j(b, "approved_scopes_json"),
                            s(b, &["public_key"]), s(b, &["approved_via"]), ada_token,
                            i(b, &["created_at_ms"]), i(b, &["approved_at_ms"]),
                            i(b, &["last_seen_at_ms"])]))
            }
            "device_pairing_pending" | "channel_pairing_requests"
            | "device_pairing_browser_requests" | "device_pairing_join_codes"
            | "device_pair_setup_completions" => {
                let Some(rid) = s(b, &["request_id", "shortcode", "setup_id"])
                    else { return Ok(false) };
                // Kode pairing adalah kredensial sekali pakai: opaque saja.
                for kunci in ["code", "payload_json"] {
                    if let Some(v) = b.get(kunci).filter(|v| !v.is_null()) {
                        self.simpan_kredensial(tabel, "pairing", rid, kunci, v,
                            Some("pairing_code"), i(b, &["created_at_ms", "ts"]), None)?;
                    }
                }
                ok(c.execute("INSERT OR REPLACE INTO pairing_requests VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
                    params![format!("{tabel}:{rid}"), tabel, rid, s(b, &["device_id"]),
                            s(b, &["channel_key"]), s(b, &["account_id"]),
                            s(b, &["display_name", "device_name"]), s(b, &["platform"]),
                            s(b, &["role", "access"]),
                            s(b, &["status", "delivery_state"]).or(Some("pending")),
                            j(b, "meta_json").or_else(|| j(b, "scopes_json")),
                            i(b, &["created_at_ms", "ts", "completed_at_ms"]),
                            i(b, &["expires_at_ms"])]))
            }
            "conversations" | "current_conversation_bindings" => {
                let Some(cid) = s(b, &["conversation_id", "binding_id"]) else { return Ok(false) };
                ok(c.execute("INSERT OR REPLACE INTO channels VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
                    params![format!("{tabel}:{cid}"), tabel, s(b, &["conversation_id"]),
                            s(b, &["channel"]), s(b, &["account_id"]),
                            s(b, &["kind", "conversation_kind"]), s(b, &["peer_id"]),
                            s(b, &["thread_id"]), s(b, &["target_session_key"]),
                            s(b, &["label"]), s(b, &["status"]),
                            j(b, "metadata_json"), i(b, &["created_at", "bound_at"]),
                            i(b, &["updated_at"])]))
            }
            "channel_pairing_allow_entries" => {
                let (Some(k), Some(a), Some(e)) =
                    (s(b, &["channel_key"]), s(b, &["account_id"]), s(b, &["entry"]))
                    else { return Ok(false) };
                ok(c.execute("INSERT OR REPLACE INTO channel_allowlist VALUES(?1,?2,?3,?4,?5)",
                    params![k, a, e, i(b, &["sort_order"]), i(b, &["updated_at"])]))
            }
            "channel_ingress_events" | "delivery_queue_entries" => {
                let Some(sid) = s(b, &["event_id", "id"]) else { return Ok(false) };
                if let Some(v) = b.get("claim_token").filter(|v| !v.is_null()) {
                    self.simpan_kredensial(tabel, "channel", sid, "claim_token", v,
                        Some("claim_token"), i(b, &["updated_at"]), None)?;
                }
                ok(c.execute("INSERT OR REPLACE INTO channel_activity VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
                    params![format!("{tabel}:{sid}"), tabel, sid,
                            s(b, &["channel_id", "channel"]), s(b, &["account_id"]),
                            s(b, &["status"]), s(b, &["session_key", "lane_key"]),
                            s(b, &["target"]), i(b, &["attempts", "retry_count"]),
                            s(b, &["last_error"]), i(b, &["received_at", "enqueued_at"]),
                            i(b, &["updated_at"]),
                            j(b, "payload_json").or_else(|| j(b, "entry_json"))]))
            }
            "agent_databases" | "agent_provenance" => {
                let Some(id) = s(b, &["agent_id"]) else { return Ok(false) };
                ok(c.execute(
                    "INSERT INTO agents(agent_id,path,schema_version,size_bytes,last_seen_at,\
                     created_via,creator_agent_id,created_at_ms) VALUES(?1,?2,?3,?4,?5,?6,?7,?8) \
                     ON CONFLICT(agent_id) DO UPDATE SET \
                     path=COALESCE(excluded.path,agents.path),\
                     schema_version=COALESCE(excluded.schema_version,agents.schema_version),\
                     size_bytes=COALESCE(excluded.size_bytes,agents.size_bytes),\
                     last_seen_at=COALESCE(excluded.last_seen_at,agents.last_seen_at),\
                     created_via=COALESCE(excluded.created_via,agents.created_via),\
                     creator_agent_id=COALESCE(excluded.creator_agent_id,agents.creator_agent_id),\
                     created_at_ms=COALESCE(excluded.created_at_ms,agents.created_at_ms)",
                    params![id, s(b, &["path"]), i(b, &["schema_version"]),
                            i(b, &["size_bytes"]), i(b, &["last_seen_at"]),
                            s(b, &["created_via"]), s(b, &["creator_agent_id"]),
                            i(b, &["created_at_ms"])]))
            }
            "agent_deletion_journal" => {
                let (Some(a), Some(o)) = (s(b, &["agent_id"]), s(b, &["operation_id"]))
                    else { return Ok(false) };
                ok(c.execute("INSERT OR REPLACE INTO agent_deletions VALUES(?1,?2,?3,?4,?5,?6)",
                    params![a, o, s(b, &["phase"]), s(b, &["agent_dir"]),
                            s(b, &["workspace_dir"]), i(b, &["created_at"])]))
            }
            "config_machine_state" | "config_health_entries" | "exec_approvals_config"
            | "user_preferences" | "schema_meta" => {
                let Some(kunci) = s(b, &["state_key", "config_path", "config_key",
                                          "pref_key", "meta_key"]) else { return Ok(false) };
                let kunci = if tabel == "user_preferences" {
                    format!("{}:{kunci}", s(b, &["profile_id"]).unwrap_or(""))
                } else { kunci.to_string() };
                let nilai = j(b, "value_json").or_else(|| j(b, "raw_json"))
                    .or_else(|| j(b, "last_known_good_json"))
                    .or_else(|| serde_json::to_string(b).ok());
                ok(c.execute("INSERT OR REPLACE INTO config_entries VALUES(?1,?2,?3,?4)",
                    params![tabel, kunci, nilai,
                            i(b, &["updated_at_ms", "updated_at"])]))
            }
            "operator_approvals" | "plugin_binding_approvals" => {
                let id = s(b, &["approval_id"]).map(String::from).or_else(|| {
                    Some(format!("{}:{}:{}", s(b, &["plugin_id"])?,
                                 s(b, &["channel"])?, s(b, &["account_id"]).unwrap_or("")))
                });
                let Some(id) = id else { return Ok(false) };
                ok(c.execute("INSERT OR REPLACE INTO approvals VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
                    params![format!("{tabel}:{id}"), tabel, id,
                            s(b, &["kind", "plugin_name"]),
                            s(b, &["status"]).or(Some("approved")),
                            s(b, &["decision"]), s(b, &["source_agent_id"]),
                            s(b, &["source_session_key"]), s(b, &["source_session_id"]),
                            s(b, &["source_tool_name"]), s(b, &["requested_by_device_id"]),
                            j(b, "presentation_json"), i(b, &["created_at_ms", "approved_at"]),
                            i(b, &["expires_at_ms"]), i(b, &["resolved_at_ms"])]))
            }
            "operator_approval_standing_grants" => {
                let Some(id) = s(b, &["grant_id"]) else { return Ok(false) };
                ok(c.execute("INSERT OR REPLACE INTO approval_grants VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                    params![id, s(b, &["minted_by_approval_id"]), s(b, &["agent_id"]),
                            s(b, &["cron_job_id"]), s(b, &["operation_binding"]),
                            i(b, &["created_at_ms"]), i(b, &["expires_at_ms"]),
                            i(b, &["revoked_at_ms"]), i(b, &["use_count"])]))
            }
            // --- kredensial: salin opaque, jangan pernah diurai/dicatat ---
            "secret_store_entries" => {
                let (Some(sk), Some(si), Some(nama), Some(nilai)) = (
                    s(b, &["scope_kind"]), s(b, &["scope_id"]), s(b, &["name"]), b.get("value"))
                    else { return Ok(false) };
                self.simpan_kredensial(tabel, sk, si, nama, nilai, s(b, &["kind"]),
                    i(b, &["updated_at_ms"]), i(b, &["deleted_at_ms"]))?;
                Ok(true)
            }
            "auth_profile_store" | "auth_profile_state" | "mcp_oauth_stores" => {
                let Some(kunci) = s(b, &["store_key", "state_key"]) else { return Ok(false) };
                let Some(nilai) = b.get("store_json").or_else(|| b.get("state_json"))
                    else { return Ok(false) };
                self.simpan_kredensial(tabel, "store", kunci, "store_json", nilai,
                    Some("auth_store"), i(b, &["updated_at"]), None)?;
                Ok(true)
            }
            "mcp_oauth_pending_authorizations" => {
                let Some(kunci) = s(b, &["store_key", "state"]) else { return Ok(false) };
                let nilai = b.get("state").cloned().unwrap_or(Value::Null);
                self.simpan_kredensial(tabel, "oauth_pending", kunci, "state", &nilai,
                    Some("oauth_state"), i(b, &["create_time"]), None)?;
                Ok(true)
            }
            "device_bootstrap_tokens" => {
                let Some(kunci) = s(b, &["token_key", "setup_id", "device_id"])
                    else { return Ok(false) };
                let mut ada = false;
                for nama in ["token", "profile_json", "redeemed_profile_json", "pending_profile_json"] {
                    if let Some(v) = b.get(nama).filter(|v| !v.is_null()) {
                        self.simpan_kredensial(tabel, "device_bootstrap", kunci, nama, v,
                            Some("bootstrap"), i(b, &["issued_at_ms", "ts"]), None)?;
                        ada = true;
                    }
                }
                Ok(ada)
            }
            "config_revision_keys" => {
                let Some(nilai) = b.get("hmac_key") else { return Ok(false) };
                let id = i(b, &["id"]).map(|v| v.to_string()).unwrap_or_else(|| "1".into());
                self.simpan_kredensial(tabel, "config", &id, "hmac_key", nilai,
                    Some("hmac_key"), None, None)?;
                Ok(true)
            }
            "worker_environment_credentials" => {
                let Some(env) = s(b, &["environment_id"]) else { return Ok(false) };
                let mut ada = false;
                for nama in ["credential_hash", "bundle_hash"] {
                    if let Some(v) = b.get(nama).filter(|v| !v.is_null()) {
                        self.simpan_kredensial(tabel, "worker_environment", env, nama, v,
                            Some("credential_hash"), i(b, &["delivered_at_ms"]), None)?;
                        ada = true;
                    }
                }
                Ok(ada)
            }
            "audit_identity_keys" => {
                let Some(nilai) = b.get("key").filter(|v| !v.is_null())
                    else { return Ok(false) };
                let kunci = s(b, &["key_id"]).map(String::from)
                    .or_else(|| i(b, &["id"]).map(|v| v.to_string()))
                    .unwrap_or_else(|| "1".into());
                self.simpan_kredensial(tabel, "audit", &kunci, "key", nilai,
                    Some("audit_identity_key"), i(b, &["created_at"]), None)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// Hitungan baris per tabel target semantik (untuk laporan/uji).
    pub fn hitung_semantik(&self, tabel_target: &str) -> Hasil<usize> {
        self.pastikan_skema_semantik()?;
        if !PEMETAAN_SEMANTIK.iter().any(|(_, _, t)| *t == tabel_target)
            && !matches!(tabel_target, "sessions" | "messages" | "memory_items" | "cron_jobs") {
            return Err(format!("Tabel target tidak dikenal: {tabel_target}"));
        }
        let n: i64 = self.conn
            .query_row(&format!("SELECT COUNT(*) FROM \"{tabel_target}\""), [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        Ok(n.max(0) as usize)
    }

    /// Kunci konfigurasi termigrasi saja — nilai tidak ikut (bisa sensitif).
    pub fn daftar_kunci_konfigurasi(&self) -> Hasil<Vec<(String, String)>> {
        self.pastikan_skema_semantik()?;
        let mut stmt = self.conn.prepare(
            "SELECT source_table, entry_key FROM config_entries ORDER BY 1,2")
            .map_err(|e| e.to_string())?;
        let baris = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        baris.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ts_import::TABEL_TS_DIKENAL;
    use serde_json::json;
    use std::collections::BTreeSet;

    #[test]
    fn registri_semantik_konsisten_dengan_katalog() {
        let mut sumber = BTreeSet::new();
        let mut domain: BTreeSet<&str> = BTreeSet::new();
        for (s, d, _t) in PEMETAAN_SEMANTIK {
            assert!(sumber.insert(*s), "sumber ganda: {s}");
            assert!(TABEL_TS_DIKENAL.contains(s)
                || matches!(*s, "sessions" | "messages"), // nama lama pra-skema TS
                "{s} di luar katalog TS");
            domain.insert(d);
        }
        for wajib in ["sessions", "messages", "memory", "cron", "jobs", "nodes",
                      "devices", "pairing", "channels", "agents", "config",
                      "approvals", "credentials", "users", "usage", "plugins",
                      "skills", "audit", "gateway", "workspace", "workers",
                      "meetings", "board", "cache", "operations", "publications"] {
            assert!(domain.contains(wajib), "domain {wajib} belum terpetakan");
        }
        // Angka jujur pemetaan: 191/193 katalog, 45 target, 26 domain;
        // sisanya hanya dua indeks FTS virtual.
        assert_eq!(ringkasan_pemetaan(), (191, 193, 45, 26));
        assert_eq!(tabel_arsip_saja(),
                   vec!["session_transcript_fts", "standing_intents_fts"]);
        // Semua tabel target benar-benar dibuat oleh DDL semantik/tahap-1.
        let d = std::env::temp_dir().join(format!("monclaw-semantik-reg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let db = BasisData::buka(&d).unwrap();
        db.pastikan_skema_semantik().unwrap();
        for (_, _, target) in PEMETAAN_SEMANTIK {
            db.hitung_semantik(target).unwrap_or_else(|e| panic!("target {target}: {e}"));
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn redaksi_arsip_dan_byte_opaque() {
        let baris = json!({"scope_kind":"agent","scope_id":"a1","name":"k",
                           "value":"RAHASIA-1","kind":"api_key"});
        let aman = salinan_arsip_aman("secret_store_entries", &baris);
        assert!(!aman.to_string().contains("RAHASIA-1"), "{aman}");
        assert_eq!(aman["name"], "k");
        let baris2 = json!({"device_id":"d1","tokens_json":"RAHASIA-2","platform":"ios"});
        assert!(!salinan_arsip_aman("device_pairing_paired", &baris2)
            .to_string().contains("RAHASIA-2"));
        // BLOB marker didekode persis; string apa adanya.
        assert_eq!(byte_opaque(&json!({"$blob_base64":"AAEC"})), vec![0, 1, 2]);
        assert_eq!(byte_opaque(&json!("enc:v1:abc")), b"enc:v1:abc".to_vec());
        // Rahasia tabel domain baru juga diredaksi dari arsip.
        for (tabel, baris) in [
            ("web_push_subscriptions",
             json!({"endpoint":"https://push/RAHASIA-3","auth":"RAHASIA-4","p256dh":"RAHASIA-5"})),
            ("apns_registrations", json!({"token":"RAHASIA-6","send_grant":"RAHASIA-7"})),
            ("audit_identity_keys", json!({"key_id":"k1","key":{"$blob_base64":"UkFIQVNJQS04"}})),
            ("worker_environments", json!({"profile_snapshot_json":"RAHASIA-9"})),
            ("cron_job_runtime_authorities", json!({"authority_json":"RAHASIA-10"})),
            ("plugin_state_entries", json!({"value_json":"RAHASIA-11"})),
        ] {
            let aman = salinan_arsip_aman(tabel, &baris).to_string();
            assert!(!aman.contains("RAHASIA"), "{tabel}: {aman}");
        }
    }

    /// Setiap tabel sumber domain baru benar-benar memetakan satu baris
    /// generik (identitas+status+sesi+blob+rahasia) ke target bertipenya,
    /// dan rahasianya hanya ada di credentials.
    #[test]
    fn semua_tabel_baru_memetakan_baris() {
        let d = std::env::temp_dir().join(format!("monclaw-semantik-baru-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let db = BasisData::buka(&d).unwrap();
        let baris: Value = serde_json::from_str(r#"{
            "id":"x1","session_key":"k1","session_id":"s1","agent_id":"main",
            "store_key":"main","job_id":"j1","name":"nama","slug":"slug-1",
            "scope":"global","key":"kunci","provider":"openai","model":"m1",
            "provider_key":"pk","hash":"h1","status":"done","state":"ready",
            "kind":"jenis","title":"Judul","display_name":"Emman","role":"operator",
            "profile_id":"p1","skill_id":"sk1","plugin_id":"pl1","namespace":"ns",
            "entry_key":"e1","environment_id":"env1","worktree_id":"wt1",
            "workspace_id":"ws1","node_id":"n1","device_id":"dev1",
            "subscription_id":"sub1","request_id":"rq1","event_id":"ev1",
            "seq":3,"sequence":4,"score":1.5,"use_count":2,"created_at":100,
            "updated_at":200,"expires_at":300,"token":"RAHASIA-GENERIK",
            "blob":{"$blob_base64":"AAEC"},"embedding":{"$blob_base64":"AAEC"},
            "avatar":{"$blob_base64":"AAEC"},"value_json":"{\"a\":1}"
        }"#).unwrap();
        let mut diuji = 0usize;
        for (sumber, _, target) in PEMETAAN_SEMANTIK {
            if kolom_target_baru(target).is_none() { continue; }
            let n = db.petakan_semantik(sumber, std::slice::from_ref(&baris))
                .unwrap().unwrap_or_else(|| panic!("{sumber} tidak terpetakan"));
            assert_eq!(n, 1, "{sumber} -> {target}");
            diuji += 1;
        }
        // 146 ke tabel terkonsolidasi baru + audit_identity_keys ke
        // credentials = 147 tabel arsip lama (sisa 2 FTS virtual).
        assert_eq!(diuji, 146);
        assert_eq!(db.petakan_semantik("audit_identity_keys",
            &[json!({"id":1,"key_id":"ak1","key":{"$blob_base64":"AAEC"}})])
            .unwrap(), Some(1));
        // Idempoten: petakan ulang tidak menggandakan baris bertipe.
        let sebelum: usize = TARGET_BARU.iter()
            .map(|(t, _)| db.hitung_semantik(t).unwrap()).sum();
        for (sumber, _, target) in PEMETAAN_SEMANTIK {
            if kolom_target_baru(target).is_some() {
                db.petakan_semantik(sumber, std::slice::from_ref(&baris)).unwrap();
            }
        }
        let sesudah: usize = TARGET_BARU.iter()
            .map(|(t, _)| db.hitung_semantik(t).unwrap()).sum();
        assert_eq!(sebelum, sesudah);
        // Rahasia generik tidak ada di detail_json tabel bertipe mana pun.
        for (target, _) in TARGET_BARU {
            let bocor: i64 = db.conn.query_row(
                &format!("SELECT COUNT(*) FROM {target} WHERE detail_json LIKE '%RAHASIA-GENERIK%'"),
                [], |r| r.get(0)).unwrap();
            assert_eq!(bocor, 0, "{target} detail bocor");
        }
        assert!(db.hitung_kredensial().unwrap() >= 146);
        let _ = std::fs::remove_dir_all(&d);
    }
}

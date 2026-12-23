//! MonClaw extensions: plugin eksternal, skill, dan penjadwalan cron.
//!
//! - [`plugin`]: penemuan plugin dari `*/monclaw.plugin.json` dan
//!   menjalankan tool-nya sebagai proses anak (JSON lewat stdin/stdout).
//! - [`plugin_ts`]: kompatibilitas SDK plugin TS/JS gaya OpenClaw
//!   (`openclaw.plugin.json` / field `openclaw` di `package.json`),
//!   dijalankan lewat node + shim RPC JSON.
//! - [`skill`]: pemuat skill dari `*/SKILL.md` (frontmatter `name` /
//!   `description`, sisanya isi instruksi).
//! - [`cron`]: ekspresi cron 5 bidang (UTC) dan penyimpan tugas terjadwal
//!   di direktori state.
//! - [`daemon`]: loop penjadwal cron + heartbeat (`HEARTBEAT.md`) di
//!   thread latar, dengan `tick` deterministik untuk pengujian.
//! - [`antrean`]: antrean pekerjaan persisten (enqueue/claim/complete/
//!   fail dengan retry backoff) di direktori state.
//! - [`katalog`]: katalog tertanam 198 entri `extensions/` MonClaw TS
//!   (nama/jenis/entry + kategori), dihasilkan
//!   `tools/generate_catalog.py`; metadata saja, bukan implementasi.
//! - [`registri_kanal`]: registri channel plugin + siklus hidup pemuat:
//!   metadata `registerChannel` sesi TS masuk registri saat dimuat dan
//!   dicabut saat sesi ditutup.
//! - [`bundel`]: peta cakupan native atas katalog 198 (native/sebagian/
//!   preset/jembatan/katalog-saja), manifest bundel dari katalog, dan
//!   validasi manifest.
//! - [`pasang`]: pasang/copot ekstensi direktori lokal (staging, anti
//!   symlink/traversal, tanda terima) + penemuan dengan diagnostik,
//!   termasuk tata letak bundel `<dir>/extensions/*`.
//! - [`pencarian_web`]: pencarian web native provider katalog
//!   (DuckDuckGo/Brave/Exa/Tavily/Firecrawl/SearXNG).
//! - [`github`]: tool `github_search`/`github_read` native (baca publik).
//!
//! Semua nama publik modul di-re-export di akar crate, jadi pemanggil bisa
//! memakai `monclaw_extensions::muat_plugin` maupun
//! `monclaw_extensions::plugin::muat_plugin`.

pub mod antrean;
pub mod bundel;
pub mod github;
pub mod katalog;
pub mod pasang;
pub mod pencarian_web;
pub mod registri_kanal;
pub mod cron;
pub mod daemon;
pub mod plugin;
pub mod plugin_ts;
pub mod skill;

pub use antrean::*;
pub use bundel::*;
pub use github::*;
pub use katalog::*;
pub use pasang::*;
pub use pencarian_web::*;
pub use registri_kanal::*;
pub use cron::*;
pub use daemon::*;
pub use plugin::*;
pub use plugin_ts::*;
pub use skill::*;

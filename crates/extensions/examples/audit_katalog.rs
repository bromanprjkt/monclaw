//! Audit katalog 198 + penemuan direktori ekstensi nyata.
//!
//! ```text
//! cargo run -p monclaw-extensions --example audit_katalog -- [dir]
//! ```
//!
//! Tanpa argumen hanya mencetak ringkasan cakupan native katalog.
//! Dengan `dir` (mis. akar repo MonClaw TS atau direktori plugins),
//! ikut menjalankan `temukan_ekstensi` dan mencetak hasilnya +
//! diagnostik.

use monclaw_extensions::{hitung_katalog, ringkasan_cakupan, temukan_ekstensi};
use std::path::PathBuf;

fn main() {
    let (provider, channel, tool, other) = hitung_katalog();
    println!(
        "katalog: {} entri (provider {provider}, channel {channel}, tool {tool}, other {other})",
        provider + channel + tool + other
    );
    for (status, jumlah) in ringkasan_cakupan() {
        println!("  {:<18} {jumlah}", status.nama());
    }
    if let Some(dir) = std::env::args().nth(1) {
        let laporan = temukan_ekstensi(&[PathBuf::from(&dir)]);
        println!(
            "penemuan di {dir}: {} ekstensi, {} masalah",
            laporan.ekstensi.len(),
            laporan.masalah.len()
        );
        for masalah in &laporan.masalah {
            println!("  MASALAH {}: {}", masalah.dir.display(), masalah.pesan);
        }
    }
}

//! Tema & komponen terminal MonClaw, meniru palet TUI OpenClaw
//! (aksen kuning #F6C453, aksen lembut #F2A65A, teks krem, border abu).
//! Tanpa dependensi baru: ANSI truecolor + mode raw lewat `stty` (Unix).
//! Warna mati otomatis bila bukan TTY, `NO_COLOR` terisi, atau TERM=dumb.

use monclaw_core::Hasil;
use std::io::{IsTerminal, Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub fn warna_aktif() -> bool {
    std::io::stdout().is_terminal()
        && std::env::var_os("NO_COLOR").is_none()
        && std::env::var("TERM").map(|t| t != "dumb").unwrap_or(true)
}

fn rgb(hex: &str) -> (u8, u8, u8) {
    let h = hex.trim_start_matches('#');
    let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(255);
    (p(0), p(2), p(4))
}
fn fg(hex: &str, teks: &str) -> String {
    if !warna_aktif() { return teks.to_string(); }
    let (r, g, b) = rgb(hex);
    format!("\x1b[38;2;{r};{g};{b}m{teks}\x1b[0m")
}
fn bg(hex: &str, teks: &str) -> String {
    if !warna_aktif() { return teks.to_string(); }
    let (r, g, b) = rgb(hex);
    format!("\x1b[48;2;{r};{g};{b}m{teks}\x1b[0m")
}

pub fn aksen(t: &str) -> String { fg("#F6C453", t) }
pub fn aksen_lembut(t: &str) -> String { fg("#F2A65A", t) }
pub fn redup(t: &str) -> String { fg("#7B7F87", t) }
#[allow(dead_code)]
pub fn sistem(t: &str) -> String { fg("#9BA3B2", t) }
pub fn sukses(t: &str) -> String { fg("#7DD3A5", t) }
pub fn galat(t: &str) -> String { fg("#F97066", t) }
#[allow(dead_code)]
pub fn tautan(t: &str) -> String { fg("#7DD3A5", t) }
pub fn kode(t: &str) -> String { fg("#F0C987", t) }
pub fn tebal(t: &str) -> String {
    if warna_aktif() { format!("\x1b[1m{t}\x1b[0m") } else { t.to_string() }
}
pub fn judul(t: &str) -> String { tebal(&aksen(t)) }

/// Lebar tampil kasar: emoji/simbol lebar dihitung 2 kolom.
pub fn lebar_tampil(teks: &str) -> usize {
    teks.chars().map(|c| if (c as u32) >= 0x1F300 || "✔●○◆❯🦀🔑".contains(c) { 2 } else { 1 }).sum()
}

pub fn lebar() -> usize {
    std::env::var("COLUMNS").ok().and_then(|v| v.parse().ok())
        .unwrap_or(84).clamp(56, 100)
}

/// Bungkus teks ke lebar kolom (per kata, hormati baris yang sudah ada).
pub fn bungkus(teks: &str, lebar: usize) -> Vec<String> {
    let mut hasil = Vec::new();
    for baris in teks.lines() {
        if baris.chars().count() <= lebar { hasil.push(baris.to_string()); continue; }
        let mut kini = String::new();
        for kata in baris.split_whitespace() {
            if !kini.is_empty() && kini.chars().count() + 1 + kata.chars().count() > lebar {
                hasil.push(std::mem::take(&mut kini));
            }
            if !kini.is_empty() { kini.push(' '); }
            // Kata lebih panjang dari lebar: potong keras.
            let mut sisa = kata;
            while sisa.chars().count() > lebar {
                let potong: String = sisa.chars().take(lebar).collect();
                hasil.push(potong);
                sisa = &sisa[sisa.char_indices().nth(lebar).map(|(i, _)| i).unwrap_or(sisa.len())..];
            }
            kini.push_str(sisa);
        }
        hasil.push(kini);
    }
    if hasil.is_empty() { hasil.push(String::new()); }
    hasil
}

/// Panel berbingkai membulat ala note OpenClaw.
pub fn panel(judul_panel: &str, isi: &[String]) {
    let w = lebar();
    let dalam = w - 4;
    let atas = if judul_panel.is_empty() {
        format!("╭{}╮", "─".repeat(w - 2))
    } else {
        let t = format!(" {judul_panel} ");
        format!("╭─{}{}╮", t, "─".repeat(w.saturating_sub(3 + lebar_tampil(&t))))
    };
    println!("{}", fg("#3C414B", &atas));
    for baris in isi {
        for potong in bungkus(baris, dalam) {
            let pad = dalam.saturating_sub(lebar_tampil(&potong));
            println!("{} {}{} {}", fg("#3C414B", "│"), potong, " ".repeat(pad), fg("#3C414B", "│"));
        }
    }
    println!("{}", fg("#3C414B", &format!("╰{}╯", "─".repeat(w - 2))));
}

pub fn banner(subjudul: &str) {
    println!();
    println!("  {}  {}", aksen("🦀"), judul("MonClaw"));
    println!("  {}", redup(subjudul));
    println!("  {}", fg("#3C414B", &"─".repeat(lebar().saturating_sub(4))));
}

pub fn langkah(n: usize, total: usize, nama: &str) {
    let titik: String = (1..=total).map(|i| if i <= n { "●" } else { "○" }).collect::<Vec<_>>().join(" ");
    println!("\n{}  {}", aksen(&titik), judul(&format!("Langkah {n}/{total} — {nama}")));
}

pub fn petunjuk(teks: &str) { println!("  {}", redup(teks)); }
pub fn ok(teks: &str) { println!("  {} {}", sukses("✔"), teks); }
pub fn info(teks: &str) { println!("  {} {}", aksen_lembut("›"), teks); }

/// Samarkan rahasia: tampilkan hanya 4 karakter terakhir.
pub fn samarkan(rahasia: &str) -> String {
    let n = rahasia.chars().count();
    if n <= 4 { return "••••".into(); }
    let ekor: String = rahasia.chars().skip(n - 4).collect();
    format!("••••••••{ekor}")
}

// ---------- Input ----------

fn baca_baris(prompt: &str) -> Hasil<String> {
    print!("{prompt}");
    std::io::stdout().flush().ok();
    let mut s = String::new();
    std::io::stdin().read_line(&mut s).map_err(|e| e.to_string())?;
    Ok(s.trim().to_string())
}

pub fn tanya(pertanyaan: &str, bawaan: Option<&str>) -> Hasil<String> {
    let prompt = match bawaan {
        Some(b) if !b.is_empty() => format!("  {} {} {} ", aksen("◆"), pertanyaan, redup(&format!("[{b}]"))),
        _ => format!("  {} {} ", aksen("◆"), pertanyaan),
    };
    let v = baca_baris(&prompt)?;
    Ok(if v.is_empty() { bawaan.unwrap_or("").to_string() } else { v })
}

pub fn ya_tidak(pertanyaan: &str, bawaan: bool) -> Hasil<bool> {
    let v = tanya(&format!("{pertanyaan} {}", redup("(y/n)")), Some(if bawaan { "y" } else { "n" }))?;
    Ok(matches!(v.to_ascii_lowercase().as_str(), "y" | "yes" | "ya" | "1" | "true"))
}

/// Mode raw Unix via stty; mengembalikan pengaturan lama untuk dipulihkan.
#[cfg(unix)]
struct RawGuard(Option<String>);
#[cfg(unix)]
impl RawGuard {
    fn mulai() -> Self {
        let lama = std::process::Command::new("stty").arg("-g")
            .stdin(std::process::Stdio::inherit()).output().ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty());
        let _ = std::process::Command::new("stty").args(["raw", "-echo"])
            .stdin(std::process::Stdio::inherit()).status();
        RawGuard(lama)
    }
}
#[cfg(unix)]
impl Drop for RawGuard {
    fn drop(&mut self) {
        if let Some(lama) = &self.0 {
            let _ = std::process::Command::new("stty").arg(lama)
                .stdin(std::process::Stdio::inherit()).status();
        } else {
            let _ = std::process::Command::new("stty").arg("sane")
                .stdin(std::process::Stdio::inherit()).status();
        }
    }
}

/// Prompt rahasia: ketikan tampil sebagai • per karakter (jelas sedang
/// mengisi), Enter selesai, Backspace menghapus, Ctrl-C membatalkan.
pub fn tanya_rahasia(pertanyaan: &str) -> Hasil<String> {
    print!("  {} {} ", aksen("🔑"), pertanyaan);
    std::io::stdout().flush().ok();
    #[cfg(unix)]
    if std::io::stdin().is_terminal() {
        let _guard = RawGuard::mulai();
        let mut nilai = String::new();
        let mut buf = [0u8; 1];
        let stdin = std::io::stdin();
        let mut kunci = stdin.lock();
        loop {
            if kunci.read(&mut buf).map_err(|e| e.to_string())? == 0 { break; }
            match buf[0] {
                b'\r' | b'\n' => break,
                3 => { println!(); return Err("Dibatalkan (Ctrl-C).".into()); }
                4 => break,
                127 | 8 => {
                    if nilai.pop().is_some() { print!("\x08 \x08"); std::io::stdout().flush().ok(); }
                }
                b if b >= 0x20 => {
                    // Kumpulkan UTF-8 utuh untuk karakter non-ASCII.
                    let mut bytes = vec![b];
                    let perlu = if b >= 0xF0 { 3 } else if b >= 0xE0 { 2 } else if b >= 0xC0 { 1 } else { 0 };
                    for _ in 0..perlu {
                        let mut l = [0u8; 1];
                        if kunci.read(&mut l).unwrap_or(0) == 1 { bytes.push(l[0]); }
                    }
                    if let Ok(s) = std::str::from_utf8(&bytes) {
                        nilai.push_str(s);
                        print!("•");
                        std::io::stdout().flush().ok();
                    }
                }
                _ => {}
            }
        }
        drop(_guard);
        println!();
        return Ok(nilai.trim().to_string());
    }
    // Non-Unix / bukan TTY: baris biasa (terminal yang menyembunyikan bila bisa).
    let mut s = String::new();
    std::io::stdin().read_line(&mut s).map_err(|e| e.to_string())?;
    Ok(s.trim().to_string())
}

/// Daftar pilihan ala select-list OpenClaw: panah ↑/↓ + Enter di TTY Unix,
/// nomor sebagai cadangan. Mengembalikan indeks terpilih.
pub fn pilih(pertanyaan: &str, opsi: &[(&str, &str)], bawaan: usize) -> Hasil<usize> {
    println!("  {} {}", aksen("◆"), tebal(pertanyaan));
    #[cfg(unix)]
    if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() && warna_aktif() {
        return pilih_panah(opsi, bawaan);
    }
    for (i, (label, hint)) in opsi.iter().enumerate() {
        let tanda = if i == bawaan { aksen("→") } else { " ".into() };
        println!("    {tanda} {}. {}  {}", i + 1, label, redup(hint));
    }
    loop {
        let v = baca_baris(&format!("  {} Pilih nomor [{}]: ", aksen("›"), bawaan + 1))?;
        if v.is_empty() { return Ok(bawaan); }
        if let Ok(n) = v.parse::<usize>() {
            if (1..=opsi.len()).contains(&n) { return Ok(n - 1); }
        }
        if let Some(i) = opsi.iter().position(|(l, _)| l.eq_ignore_ascii_case(&v)) { return Ok(i); }
        println!("  {}", galat("Pilihan tidak dikenal, coba lagi."));
    }
}

#[cfg(unix)]
fn pilih_panah(opsi: &[(&str, &str)], bawaan: usize) -> Hasil<usize> {
    let mut idx = bawaan.min(opsi.len() - 1);
    let gambar = |idx: usize, pertama: bool| {
        if !pertama { print!("\x1b[{}A", opsi.len() + 1); }
        for (i, (label, hint)) in opsi.iter().enumerate() {
            let baris = if i == idx {
                format!("    {} {}  {}", aksen("→"), judul(label), aksen_lembut(hint))
            } else {
                format!("      {}  {}", label, redup(hint))
            };
            print!("\r\x1b[2K{baris}\n");
        }
        print!("\r\x1b[2K  {}\n", redup("↑/↓ untuk memilih, Enter untuk konfirmasi"));
        std::io::stdout().flush().ok();
    };
    gambar(idx, true);
    let _guard = RawGuard::mulai();
    let stdin = std::io::stdin();
    let mut kunci = stdin.lock();
    let mut buf = [0u8; 1];
    let hasil = loop {
        if kunci.read(&mut buf).map_err(|e| e.to_string())? == 0 { break idx; }
        match buf[0] {
            b'\r' | b'\n' => break idx,
            3 => { drop(_guard); println!(); return Err("Dibatalkan (Ctrl-C).".into()); }
            b'k' => idx = idx.checked_sub(1).unwrap_or(opsi.len() - 1),
            b'j' => idx = (idx + 1) % opsi.len(),
            27 => {
                let mut seq = [0u8; 2];
                if kunci.read(&mut seq).unwrap_or(0) == 2 && seq[0] == b'[' {
                    match seq[1] {
                        b'A' => idx = idx.checked_sub(1).unwrap_or(opsi.len() - 1),
                        b'B' => idx = (idx + 1) % opsi.len(),
                        _ => {}
                    }
                }
            }
            b'1'..=b'9' => {
                let n = (buf[0] - b'1') as usize;
                if n < opsi.len() { idx = n; }
            }
            _ => continue,
        }
        gambar(idx, false);
    };
    drop(_guard);
    println!("  {} {}", sukses("✔"), opsi[hasil].0);
    Ok(hasil)
}

// ---------- Spinner ----------

pub struct Spinner { jalan: Arc<AtomicBool>, utas: Option<std::thread::JoinHandle<()>> }

impl Spinner {
    pub fn mulai(pesan: &str) -> Self {
        let jalan = Arc::new(AtomicBool::new(true));
        if !warna_aktif() {
            println!("  {}", redup(pesan));
            return Spinner { jalan, utas: None };
        }
        let bendera = jalan.clone();
        let pesan = pesan.to_string();
        let utas = std::thread::spawn(move || {
            let rangka = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
            let mut i = 0;
            while bendera.load(Ordering::Relaxed) {
                print!("\r  {} {}", aksen(rangka[i % rangka.len()]), redup(&pesan));
                std::io::stdout().flush().ok();
                i += 1;
                std::thread::sleep(std::time::Duration::from_millis(80));
            }
            print!("\r\x1b[2K");
            std::io::stdout().flush().ok();
        });
        Spinner { jalan, utas: Some(utas) }
    }
    pub fn berhenti(mut self) {
        self.jalan.store(false, Ordering::Relaxed);
        if let Some(u) = self.utas.take() { let _ = u.join(); }
    }
}

// ---------- Render chat ----------

pub fn gelembung_pengguna(teks: &str) {
    println!();
    for baris in bungkus(teks, lebar() - 8) {
        println!("  {}", bg("#2B2F36", &fg("#F3EEE0", &format!(" ❯ {baris} "))));
    }
}

pub fn kepala_asisten() {
    println!("\n  {} {}", aksen("🦀"), judul("MonClaw"));
}

/// Render markdown ringan: heading, **tebal**, `kode`, daftar, kutipan,
/// blok kode berpagar. Cukup untuk jawaban agen di terminal.
pub fn render_markdown(teks: &str) {
    let mut di_kode = false;
    for baris in teks.lines() {
        let b = baris.trim_end();
        if b.trim_start().starts_with("```") {
            di_kode = !di_kode;
            println!("  {}", fg("#343A45", &"─".repeat(lebar() - 6)));
            continue;
        }
        if di_kode { println!("    {}", kode(b)); continue; }
        if let Some(h) = b.strip_prefix("# ") { println!("  {}", judul(h)); continue; }
        if let Some(h) = b.strip_prefix("## ") { println!("  {}", judul(h)); continue; }
        if let Some(h) = b.strip_prefix("### ") { println!("  {}", tebal(&aksen_lembut(h))); continue; }
        if let Some(q) = b.strip_prefix("> ") {
            for p in bungkus(q, lebar() - 8) { println!("  {} {}", fg("#3B4D6B", "▎"), fg("#8CC8FF", &p)); }
            continue;
        }
        let (awalan, isi) = if let Some(s) = b.strip_prefix("- ").or_else(|| b.strip_prefix("* ")) {
            (format!("  {} ", aksen_lembut("•")), s.to_string())
        } else if b.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
            && b.contains(". ") && b.split(". ").next().map(|n| n.chars().all(|c| c.is_ascii_digit())).unwrap_or(false) {
            let (n, s) = b.split_once(". ").unwrap();
            (format!("  {} ", aksen_lembut(&format!("{n}."))), s.to_string())
        } else { ("  ".to_string(), b.to_string()) };
        for (i, potong) in bungkus(&isi, lebar() - 6).iter().enumerate() {
            if i == 0 { println!("{awalan}{}", sebaris(potong)); }
            else { println!("    {}", sebaris(potong)); }
        }
    }
}

/// **tebal** dan `kode` sebaris.
fn sebaris(teks: &str) -> String {
    let mut hasil = String::new();
    let mut sisa = teks;
    loop {
        let pos_tebal = sisa.find("**");
        let pos_kode = sisa.find('`');
        let (pos, penanda) = match (pos_tebal, pos_kode) {
            (Some(a), Some(b)) if a < b => (a, "**"),
            (Some(a), None) => (a, "**"),
            (Some(_), Some(b)) => (b, "`"),
            (None, Some(b)) => (b, "`"),
            (None, None) => { hasil.push_str(sisa); break; }
        };
        hasil.push_str(&sisa[..pos]);
        let setelah = &sisa[pos + penanda.len()..];
        match setelah.find(penanda) {
            Some(akhir) => {
                let isi = &setelah[..akhir];
                hasil.push_str(&if penanda == "**" { tebal(isi) } else { kode(isi) });
                sisa = &setelah[akhir + penanda.len()..];
            }
            None => { hasil.push_str(&sisa[pos..]); break; }
        }
    }
    hasil
}

pub fn bilah_status(model: &str, sesi: &str) {
    println!("  {}", fg("#3C414B", &"─".repeat(lebar() - 4)));
    println!("  {} {}  {} {}  {}",
        redup("model"), aksen_lembut(model), redup("sesi"), sesi,
        redup("/help bantuan · /keluar berhenti"));
}

#[cfg(test)]
mod tes {
    use super::*;

    #[test]
    fn bungkus_dan_samarkan() {
        assert_eq!(bungkus("satu dua tiga empat", 9), vec!["satu dua", "tiga", "empat"]);
        assert_eq!(samarkan("sk-1234567890abcd"), "••••••••abcd");
        assert_eq!(samarkan("abc"), "••••");
    }

    #[test]
    fn sebaris_tanpa_warna_tetap_terbaca() {
        std::env::set_var("NO_COLOR", "1");
        assert_eq!(sebaris("halo **dunia** dan `kode`"), "halo dunia dan kode");
        assert_eq!(sebaris("tanpa penanda"), "tanpa penanda");
        std::env::remove_var("NO_COLOR");
    }
}

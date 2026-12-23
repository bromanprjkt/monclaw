//! Format markdown jawaban agen per kanal.
//!
//! Agen menulis markdown (`**tebal**`, `*miring*`, `` `kode` ``,
//! tautan, judul, daftar, blok kode). Tiap kanal menampilkannya
//! berbeda:
//! - **Telegram**: tidak paham markdown agen apa adanya (`**` tampil
//!   mentah). Diubah ke HTML Bot API (`parse_mode: "HTML"`) dengan
//!   `&`/`<`/`>` di-escape; hanya tag yang dihasilkan konverter ini
//!   yang hidup, HTML mentah dari model tidak pernah lolos.
//! - **Discord**: markdown-nya sendiri, jadi diteruskan apa adanya
//!   (passthrough). Yang perlu hanya pemotongan ≤2000 karakter yang
//!   tidak memutus `**`/pagar kode di tengah.
//! - Terminal/TUI: ANSI, lihat `ui::sebaris` di crate CLI.

/// Escape teks untuk HTML Telegram (`&`, `<`, `>`).
pub fn escape_html_telegram(teks: &str) -> String {
    let mut hasil = String::with_capacity(teks.len());
    for c in teks.chars() {
        match c {
            '&' => hasil.push_str("&amp;"),
            '<' => hasil.push_str("&lt;"),
            '>' => hasil.push_str("&gt;"),
            _ => hasil.push(c),
        }
    }
    hasil
}

fn escape_atribut(teks: &str) -> String {
    escape_html_telegram(teks).replace('"', "&quot;")
}

/// Ubah markdown ringan jawaban agen ke HTML Telegram.
///
/// Didukung: `**tebal**`/`__tebal__`, `*miring*`/`_miring_`,
/// `~~coret~~`, `` `kode` ``, blok pagar ```, `[teks](url)`,
/// judul `#`–`######` (jadi tebal), kutipan `>`, daftar `-`/`*`.
/// Penanda tak tertutup dan HTML mentah tampil sebagai teks biasa.
pub fn markdown_ke_html_telegram(teks: &str) -> String {
    let mut hasil: Vec<String> = Vec::new();
    let mut baris = teks.lines().peekable();
    while let Some(b) = baris.next() {
        let potong = b.trim_end();
        if let Some(sisa) = potong.trim_start().strip_prefix("```") {
            let bahasa: String = sisa
                .trim()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '#'))
                .collect();
            let mut isi: Vec<&str> = Vec::new();
            for l in baris.by_ref() {
                if l.trim_start().starts_with("```") {
                    break;
                }
                isi.push(l);
            }
            let kode = escape_html_telegram(&isi.join("\n"));
            if bahasa.is_empty() {
                hasil.push(format!("<pre>{kode}</pre>"));
            } else {
                hasil.push(format!(
                    "<pre><code class=\"language-{bahasa}\">{kode}</code></pre>"
                ));
            }
            continue;
        }
        if let Some(judul) = judul_markdown(potong) {
            hasil.push(format!("<b>{}</b>", sebaris_html(judul)));
            continue;
        }
        if let Some(kutipan) = potong.trim_start().strip_prefix("> ") {
            hasil.push(format!(
                "<blockquote>{}</blockquote>",
                sebaris_html(kutipan)
            ));
            continue;
        }
        if let Some(item) = potong
            .trim_start()
            .strip_prefix("- ")
            .or_else(|| potong.trim_start().strip_prefix("* "))
        {
            hasil.push(format!("• {}", sebaris_html(item)));
            continue;
        }
        hasil.push(sebaris_html(potong));
    }
    hasil.join("\n")
}

fn judul_markdown(baris: &str) -> Option<&str> {
    let b = baris.trim_start();
    let pagar = b.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&pagar) {
        if let Some(sisa) = b[pagar..].strip_prefix(' ') {
            if !sisa.trim().is_empty() {
                return Some(sisa.trim());
            }
        }
    }
    None
}

/// Inline: kode, tebal, miring, coret, tautan; sisanya di-escape.
fn sebaris_html(teks: &str) -> String {
    let mut hasil = String::new();
    let mut sisa = teks;
    while !sisa.is_empty() {
        // Kode sebaris: isi tidak diurai lagi.
        if let Some(setelah) = sisa.strip_prefix('`') {
            if let Some(akhir) = setelah.find('`') {
                hasil.push_str(&format!(
                    "<code>{}</code>",
                    escape_html_telegram(&setelah[..akhir])
                ));
                sisa = &setelah[akhir + 1..];
                continue;
            }
        }
        let mut cocok = false;
        for (penanda, tag) in [
            ("**", "b"),
            ("__", "b"),
            ("~~", "s"),
            ("*", "i"),
            ("_", "i"),
        ] {
            let Some(setelah) = sisa.strip_prefix(penanda) else {
                continue;
            };
            // `_miring_` hanya di batas kata supaya snake_case aman;
            // awal baris/potongan ini dihitung batas.
            if penanda == "_" && !hasil.is_empty() && !hasil.ends_with([' ', '(', '>']) {
                continue;
            }
            let Some(akhir) = setelah.find(penanda) else {
                continue;
            };
            let isi = &setelah[..akhir];
            if isi.is_empty() || isi.starts_with(' ') || isi.ends_with(' ') {
                continue;
            }
            if penanda == "_" {
                let sesudah = &setelah[akhir + 1..];
                if sesudah.chars().next().map(|c| c.is_alphanumeric() || c == '_')
                    == Some(true)
                {
                    continue;
                }
            }
            hasil.push_str(&format!("<{tag}>{}</{tag}>", sebaris_html(isi)));
            sisa = &setelah[akhir + penanda.len()..];
            cocok = true;
            break;
        }
        if cocok {
            continue;
        }
        // Tautan [teks](url), skema aman saja.
        if sisa.starts_with('[') {
            if let Some(tutup) = sisa.find("](") {
                if let Some(akhir) = sisa[tutup + 2..].find(')') {
                    let label = &sisa[1..tutup];
                    let url = sisa[tutup + 2..tutup + 2 + akhir].trim();
                    if !label.is_empty()
                        && ["https://", "http://", "tg://", "mailto:"]
                            .iter()
                            .any(|s| url.starts_with(s))
                        && !url.contains([' ', '"', '<', '>'])
                    {
                        hasil.push_str(&format!(
                            "<a href=\"{}\">{}</a>",
                            escape_atribut(url),
                            sebaris_html(label)
                        ));
                        sisa = &sisa[tutup + 2 + akhir + 1..];
                        continue;
                    }
                }
            }
        }
        let mut chars = sisa.chars();
        let c = chars.next().unwrap();
        hasil.push_str(&escape_html_telegram(&c.to_string()));
        sisa = chars.as_str();
    }
    hasil
}

/// Potong markdown jadi potongan HTML Telegram ≤ `batas` karakter.
///
/// Pemotongan di batas baris/kata pada teks markdown, lalu tiap
/// potongan dikonversi utuh — jadi tag tidak pernah terpotong di
/// tengah. Kata tunggal yang lebih panjang dari batas dipotong keras.
pub fn potong_markdown_telegram(teks: &str, batas: usize) -> Vec<String> {
    let batas = batas.max(16);
    let mut hasil: Vec<String> = Vec::new();
    let mut kini = String::new();
    let muat = |calon: &str| markdown_ke_html_telegram(calon).chars().count() <= batas;
    let dorong = |hasil: &mut Vec<String>, kini: &mut String| {
        if !kini.trim().is_empty() {
            hasil.push(markdown_ke_html_telegram(kini.trim_end()));
        }
        kini.clear();
    };
    for baris in teks.lines() {
        let calon = if kini.is_empty() {
            baris.to_string()
        } else {
            format!("{kini}\n{baris}")
        };
        if muat(&calon) {
            kini = calon;
            continue;
        }
        dorong(&mut hasil, &mut kini);
        if muat(baris) {
            kini = baris.to_string();
            continue;
        }
        // Baris tunggal terlalu panjang: akumulasi per kata.
        for kata in baris.split_inclusive(' ') {
            let calon = format!("{kini}{kata}");
            if muat(&calon) {
                kini = calon;
                continue;
            }
            dorong(&mut hasil, &mut kini);
            if muat(kata) {
                kini = kata.to_string();
                continue;
            }
            // Kata raksasa: potong keras per karakter markdown.
            let mut sisa = kata;
            while !sisa.is_empty() {
                let mut ambil = sisa.len();
                while ambil > 0 && !muat(&sisa[..ambil]) {
                    ambil = sisa[..ambil].char_indices().last().map(|(i, _)| i).unwrap_or(0);
                }
                if ambil == 0 {
                    break;
                }
                hasil.push(markdown_ke_html_telegram(&sisa[..ambil]));
                sisa = &sisa[ambil..];
            }
        }
    }
    dorong(&mut hasil, &mut kini);
    if hasil.is_empty() {
        hasil.push(String::new());
    }
    hasil
}

/// Markdown untuk Discord: diteruskan apa adanya. Discord merender
/// `**tebal**` dan kawan-kawannya sendiri; meng-escape atau
/// mengonversinya justru merusak tampilan.
pub fn markdown_discord(teks: &str) -> String {
    teks.to_string()
}

/// Potong markdown Discord jadi potongan ≤ `batas` karakter tanpa
/// memutus `**` atau pagar kode: penanda yang terbuka di akhir
/// potongan ditutup, lalu dibuka lagi di potongan berikutnya.
pub fn potong_markdown_discord(teks: &str, batas: usize) -> Vec<String> {
    let batas = batas.max(16);
    let mut hasil: Vec<String> = Vec::new();
    let mut kini = String::new();
    // Penanda pembuka yang harus diawali potongan berikutnya.
    let mut awalan = String::new();

    let penutup_dibutuhkan = |s: &str| -> String {
        let mut tutup = String::new();
        let pagar = s.matches("```").count();
        if pagar % 2 == 1 {
            tutup.push_str("\n```");
        } else if s.matches("**").count() % 2 == 1 {
            tutup.push_str("**");
        }
        tutup
    };
    let pembuka_berikutnya = |s: &str| -> String {
        if s.matches("```").count() % 2 == 1 {
            "```\n".to_string()
        } else if s.matches("**").count() % 2 == 1 {
            "**".to_string()
        } else {
            String::new()
        }
    };

    let selesaikan = |hasil: &mut Vec<String>, kini: &mut String, awalan: &mut String| {
        if kini.trim().is_empty() {
            kini.clear();
            return;
        }
        let isi = kini.trim_end().to_string();
        let tutup = penutup_dibutuhkan(&isi);
        *awalan = pembuka_berikutnya(&isi);
        hasil.push(format!("{isi}{tutup}"));
        kini.clear();
    };

    for baris in teks.lines() {
        let calon = if kini.is_empty() {
            format!("{awalan}{baris}")
        } else {
            format!("{kini}\n{baris}")
        };
        // Sisakan ruang untuk penutup penanda bila perlu.
        if calon.chars().count() + penutup_dibutuhkan(&calon).chars().count() <= batas {
            kini = calon;
            continue;
        }
        selesaikan(&mut hasil, &mut kini, &mut awalan);
        let calon = format!("{awalan}{baris}");
        if calon.chars().count() + penutup_dibutuhkan(&calon).chars().count() <= batas {
            kini = calon;
            continue;
        }
        // Baris tunggal terlalu panjang: per kata, lalu keras.
        for kata in baris.split_inclusive(' ') {
            let calon = if kini.is_empty() {
                format!("{awalan}{kata}")
            } else {
                format!("{kini}{kata}")
            };
            if calon.chars().count() + penutup_dibutuhkan(&calon).chars().count() <= batas {
                kini = calon;
                continue;
            }
            selesaikan(&mut hasil, &mut kini, &mut awalan);
            let mut sisa = kata;
            loop {
                let ruang = batas
                    .saturating_sub(awalan.chars().count())
                    .saturating_sub(4);
                if sisa.chars().count() <= ruang {
                    kini = format!("{awalan}{sisa}");
                    break;
                }
                let potong: String = sisa.chars().take(ruang.max(1)).collect();
                let isi = format!("{awalan}{potong}");
                let tutup = penutup_dibutuhkan(&isi);
                awalan = pembuka_berikutnya(&isi);
                hasil.push(format!("{isi}{tutup}"));
                sisa = &sisa[potong.len()..];
            }
        }
    }
    // Potongan terakhir tidak perlu penutup buatan bila penanda memang
    // tak tertutup di teks asli; tapi menutupnya tetap lebih rapi dan
    // tidak mengubah isi. Pakai jalur yang sama.
    selesaikan(&mut hasil, &mut kini, &mut awalan);
    if hasil.is_empty() {
        hasil.push(String::new());
    }
    hasil
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telegram_tebal_miring_kode_dan_escape() {
        assert_eq!(
            markdown_ke_html_telegram("Halo **dunia** dan *miring* serta `kode`"),
            "Halo <b>dunia</b> dan <i>miring</i> serta <code>kode</code>"
        );
        assert_eq!(
            markdown_ke_html_telegram("__tebal__ ~~coret~~ _miring_"),
            "<b>tebal</b> <s>coret</s> <i>miring</i>"
        );
        // HTML mentah & karakter khusus tidak lolos.
        assert_eq!(
            markdown_ke_html_telegram("<b>bukan</b> & \"kutip\" 1 < 2"),
            "&lt;b&gt;bukan&lt;/b&gt; &amp; \"kutip\" 1 &lt; 2"
        );
        // snake_case bukan miring; penanda tak tertutup tampil apa adanya.
        assert_eq!(
            markdown_ke_html_telegram("nama_variabel_panjang dan **tak tertutup"),
            "nama_variabel_panjang dan **tak tertutup"
        );
        // Kode sebaris tidak diurai.
        assert_eq!(
            markdown_ke_html_telegram("`**bukan tebal** <x>`"),
            "<code>**bukan tebal** &lt;x&gt;</code>"
        );
    }

    #[test]
    fn telegram_judul_daftar_kutipan_tautan_blok_kode() {
        assert_eq!(
            markdown_ke_html_telegram("# Judul **penting**\n- satu\n- dua **tebal**\n> kutipan"),
            "<b>Judul <b>penting</b></b>\n• satu\n• dua <b>tebal</b>\n<blockquote>kutipan</blockquote>"
        );
        assert_eq!(
            markdown_ke_html_telegram("[situs](https://contoh.id/a?x=1&y=2) dan [jahat](javascript:alert)"),
            "<a href=\"https://contoh.id/a?x=1&amp;y=2\">situs</a> dan [jahat](javascript:alert)"
        );
        assert_eq!(
            markdown_ke_html_telegram("```rust\nlet x = \"<b>\";\n```"),
            "<pre><code class=\"language-rust\">let x = \"&lt;b&gt;\";</code></pre>"
        );
        assert_eq!(
            markdown_ke_html_telegram("```\npolos & mentah\n```"),
            "<pre>polos &amp; mentah</pre>"
        );
    }

    #[test]
    fn telegram_potong_tidak_memutus_tag() {
        let teks = (0..50)
            .map(|i| format!("Baris {i} dengan **tebal {i}** dan <tag>"))
            .collect::<Vec<_>>()
            .join("\n");
        let potongan = potong_markdown_telegram(&teks, 200);
        assert!(potongan.len() > 1);
        for p in &potongan {
            assert!(p.chars().count() <= 200, "{} karakter: {p}", p.chars().count());
            assert_eq!(p.matches("<b>").count(), p.matches("</b>").count(), "{p}");
            assert!(!p.contains("<tag>"), "HTML mentah lolos: {p}");
        }
        assert!(potongan.join("\n").contains("<b>tebal 49</b>"));
    }

    #[test]
    fn discord_passthrough_dan_potong_seimbang() {
        let teks = "Halo **dunia** <b>mentah</b> & `kode`";
        assert_eq!(markdown_discord(teks), teks);
        let panjang = format!("**{}**", "kata ".repeat(100));
        let potongan = potong_markdown_discord(&panjang, 120);
        assert!(potongan.len() > 1);
        for p in &potongan {
            assert!(p.chars().count() <= 120, "{}: {p}", p.chars().count());
            assert_eq!(p.matches("**").count() % 2, 0, "tebal tak seimbang: {p}");
        }
        let kode = format!("```rust\n{}\n```", "let x = 1;\n".repeat(50));
        let potongan = potong_markdown_discord(&kode, 120);
        for p in &potongan {
            assert!(p.chars().count() <= 120);
            assert_eq!(p.matches("```").count() % 2, 0, "pagar tak seimbang: {p}");
        }
    }
}

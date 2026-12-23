//! Pencarian web native untuk provider `webSearchProviders` katalog:
//! DuckDuckGo (tanpa kunci), Brave, Exa, Tavily, Firecrawl, SearXNG
//! (instance sendiri). Ini padanan Rust permukaan pencarian ekstensi
//! TS `duckduckgo`/`brave`/`exa`/`tavily`/`firecrawl`/`searxng`;
//! permukaan lain mereka (extract/scrape/webFetch) belum di sini.
//!
//! Kunci hanya dari env (`BRAVE_API_KEY`, `EXA_API_KEY`,
//! `TAVILY_API_KEY`, `FIRECRAWL_API_KEY`) atau opsi eksplisit pemanggil,
//! tidak pernah masuk pesan galat. Base URL bisa ditimpa opsi/env
//! (`SEARXNG_BASE_URL` wajib untuk SearXNG) — juga dipakai tes server
//! tiruan lokal. Pengurai respons dipisah sebagai fungsi murni
//! (`urai_*`) supaya teruji tanpa jaringan.

use monclaw_core::Hasil;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

/// Provider pencarian web yang didukung native.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PenyediaPencarian {
    DuckDuckGo,
    Brave,
    Exa,
    Tavily,
    Firecrawl,
    Searxng,
}

impl PenyediaPencarian {
    pub fn dari_nama(nama: &str) -> Option<Self> {
        match nama.trim().to_ascii_lowercase().as_str() {
            "duckduckgo" | "ddg" => Some(Self::DuckDuckGo),
            "brave" => Some(Self::Brave),
            "exa" => Some(Self::Exa),
            "tavily" => Some(Self::Tavily),
            "firecrawl" => Some(Self::Firecrawl),
            "searxng" => Some(Self::Searxng),
            _ => None,
        }
    }

    pub fn nama(&self) -> &'static str {
        match self {
            Self::DuckDuckGo => "duckduckgo",
            Self::Brave => "brave",
            Self::Exa => "exa",
            Self::Tavily => "tavily",
            Self::Firecrawl => "firecrawl",
            Self::Searxng => "searxng",
        }
    }

    /// Variabel env kunci API; `None` = tidak butuh kunci.
    pub fn env_kunci(&self) -> Option<&'static str> {
        match self {
            Self::DuckDuckGo | Self::Searxng => None,
            Self::Brave => Some("BRAVE_API_KEY"),
            Self::Exa => Some("EXA_API_KEY"),
            Self::Tavily => Some("TAVILY_API_KEY"),
            Self::Firecrawl => Some("FIRECRAWL_API_KEY"),
        }
    }

    fn base_bawaan(&self) -> Option<&'static str> {
        match self {
            Self::DuckDuckGo => Some("https://html.duckduckgo.com"),
            Self::Brave => Some("https://api.search.brave.com"),
            Self::Exa => Some("https://api.exa.ai"),
            Self::Tavily => Some("https://api.tavily.com"),
            Self::Firecrawl => Some("https://api.firecrawl.dev"),
            Self::Searxng => None, // instance sendiri: SEARXNG_BASE_URL
        }
    }

    /// Semua provider native, urutan katalog.
    pub fn semua() -> &'static [Self] {
        &[
            Self::Brave,
            Self::DuckDuckGo,
            Self::Exa,
            Self::Firecrawl,
            Self::Searxng,
            Self::Tavily,
        ]
    }
}

/// Satu hasil pencarian web.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HasilPencarianWeb {
    pub title: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub snippet: String,
    pub provider: String,
}

/// Opsi panggilan pencarian; semua opsional (env/bawaan dipakai bila kosong).
#[derive(Debug, Clone, Default)]
pub struct OpsiPencarian {
    /// Timpa base URL provider (mis. instance SearXNG / server tiruan).
    pub base_url: Option<String>,
    /// Kunci API eksplisit; kosong = baca env provider.
    pub kunci: Option<String>,
    pub batas_waktu: Option<Duration>,
}

/// Cari di web lewat satu provider. `maks` dijepit 1..=20.
pub fn cari_web(
    penyedia: PenyediaPencarian,
    kueri: &str,
    maks: usize,
    opsi: &OpsiPencarian,
) -> Hasil<Vec<HasilPencarianWeb>> {
    let kueri = kueri.trim();
    if kueri.is_empty() {
        return Err("Kueri pencarian kosong".into());
    }
    let maks = maks.clamp(1, 20);
    let base = match &opsi.base_url {
        Some(b) if !b.trim().is_empty() => b.trim().trim_end_matches('/').to_string(),
        _ if penyedia == PenyediaPencarian::Searxng => std::env::var("SEARXNG_BASE_URL")
            .ok()
            .map(|b| b.trim().trim_end_matches('/').to_string())
            .filter(|b| !b.is_empty())
            .ok_or("SearXNG butuh SEARXNG_BASE_URL (instance sendiri, mis. http://127.0.0.1:8888)")?,
        _ => penyedia.base_bawaan().unwrap_or_default().to_string(),
    };
    let kunci = match (&opsi.kunci, penyedia.env_kunci()) {
        (Some(k), _) if !k.trim().is_empty() => Some(k.trim().to_string()),
        (_, Some(env)) => Some(
            std::env::var(env)
                .ok()
                .map(|k| k.trim().to_string())
                .filter(|k| !k.is_empty())
                .ok_or_else(|| format!("Pencarian {} butuh variabel {env}", penyedia.nama()))?,
        ),
        _ => None,
    };
    let batas = opsi.batas_waktu.unwrap_or(Duration::from_secs(30));
    let agen = |url: &str| monclaw_core::agen_http(url, Some(batas));

    let hasil = match penyedia {
        PenyediaPencarian::DuckDuckGo => {
            let url = format!("{base}/html/?q={}", persen_encode(kueri));
            let teks = ambil_teks(agen(&url).get(&url), penyedia)?;
            urai_duckduckgo_html(&teks)
        }
        PenyediaPencarian::Brave => {
            let url = format!(
                "{base}/res/v1/web/search?q={}&count={maks}",
                persen_encode(kueri)
            );
            let v = ambil_json(
                agen(&url)
                    .get(&url)
                    .set("Accept", "application/json")
                    .set("X-Subscription-Token", kunci.as_deref().unwrap_or_default())
                    .call(),
                penyedia,
            )?;
            urai_brave(&v)
        }
        PenyediaPencarian::Exa => {
            let url = format!("{base}/search");
            let v = ambil_json(
                agen(&url)
                    .post(&url)
                    .set("x-api-key", kunci.as_deref().unwrap_or_default())
                    .send_json(json!({ "query": kueri, "numResults": maks })),
                penyedia,
            )?;
            urai_exa(&v)
        }
        PenyediaPencarian::Tavily => {
            let url = format!("{base}/search");
            let v = ambil_json(
                agen(&url).post(&url).send_json(json!({
                    "api_key": kunci.as_deref().unwrap_or_default(),
                    "query": kueri,
                    "max_results": maks,
                })),
                penyedia,
            )?;
            urai_tavily(&v)
        }
        PenyediaPencarian::Firecrawl => {
            let url = format!("{base}/v2/search");
            let v = ambil_json(
                agen(&url)
                    .post(&url)
                    .set(
                        "Authorization",
                        &format!("Bearer {}", kunci.as_deref().unwrap_or_default()),
                    )
                    .send_json(json!({ "query": kueri, "limit": maks })),
                penyedia,
            )?;
            urai_firecrawl(&v)
        }
        PenyediaPencarian::Searxng => {
            let url = format!(
                "{base}/search?q={}&format=json&categories=general",
                persen_encode(kueri)
            );
            let v = ambil_json(agen(&url).get(&url).call(), penyedia)?;
            urai_searxng(&v)
        }
    };
    Ok(hasil.into_iter().take(maks).collect())
}

fn ambil_json(
    hasil: Result<ureq::Response, ureq::Error>,
    penyedia: PenyediaPencarian,
) -> Hasil<Value> {
    let respons = periksa(hasil, penyedia)?;
    respons
        .into_json::<Value>()
        .map_err(|e| format!("Respons pencarian {} bukan JSON: {e}", penyedia.nama()))
}

fn ambil_teks(
    permintaan: ureq::Request,
    penyedia: PenyediaPencarian,
) -> Hasil<String> {
    let respons = periksa(permintaan.call(), penyedia)?;
    respons
        .into_string()
        .map_err(|e| format!("Baca respons pencarian {}: {e}", penyedia.nama()))
}

fn periksa(
    hasil: Result<ureq::Response, ureq::Error>,
    penyedia: PenyediaPencarian,
) -> Hasil<ureq::Response> {
    match hasil {
        Ok(r) => Ok(r),
        // Badan galat provider bisa memuat gema kunci; hanya status yang
        // diteruskan, tidak pernah badan/URL berisi kunci.
        Err(ureq::Error::Status(kode, _)) => Err(format!(
            "Pencarian {} gagal: HTTP {kode}",
            penyedia.nama()
        )),
        Err(ureq::Error::Transport(t)) => Err(format!(
            "Pencarian {} gagal dihubungi: {}",
            penyedia.nama(),
            t.message().unwrap_or("galat transport")
        )),
    }
}

fn hasil_dari(
    penyedia: &str,
    larik: Option<&Vec<Value>>,
    kunci_judul: &str,
    kunci_url: &str,
    kunci_snippet: &[&str],
) -> Vec<HasilPencarianWeb> {
    let mut keluar = Vec::new();
    for item in larik.into_iter().flatten() {
        let url = item.get(kunci_url).and_then(Value::as_str).unwrap_or("").trim();
        if url.is_empty() {
            continue;
        }
        let snippet = kunci_snippet
            .iter()
            .find_map(|k| item.get(*k).and_then(Value::as_str))
            .unwrap_or("")
            .trim()
            .to_string();
        keluar.push(HasilPencarianWeb {
            title: item
                .get(kunci_judul)
                .and_then(Value::as_str)
                .unwrap_or(url)
                .trim()
                .to_string(),
            url: url.to_string(),
            snippet,
            provider: penyedia.to_string(),
        });
    }
    keluar
}

/// Urai respons Brave (`web.results[]`).
pub fn urai_brave(v: &Value) -> Vec<HasilPencarianWeb> {
    hasil_dari(
        "brave",
        v.pointer("/web/results").and_then(Value::as_array),
        "title",
        "url",
        &["description"],
    )
}

/// Urai respons Exa (`results[]`, snippet dari `text`/`highlights[0]`).
pub fn urai_exa(v: &Value) -> Vec<HasilPencarianWeb> {
    let mut hasil = hasil_dari(
        "exa",
        v.get("results").and_then(Value::as_array),
        "title",
        "url",
        &["text", "summary"],
    );
    if let Some(larik) = v.get("results").and_then(Value::as_array) {
        for (h, item) in hasil.iter_mut().zip(larik.iter()) {
            if h.snippet.is_empty() {
                if let Some(s) = item
                    .pointer("/highlights/0")
                    .and_then(Value::as_str)
                {
                    h.snippet = s.trim().to_string();
                }
            }
            h.snippet = potong(&h.snippet, 500);
        }
    }
    hasil
}

/// Urai respons Tavily (`results[]`).
pub fn urai_tavily(v: &Value) -> Vec<HasilPencarianWeb> {
    hasil_dari(
        "tavily",
        v.get("results").and_then(Value::as_array),
        "title",
        "url",
        &["content"],
    )
}

/// Urai respons Firecrawl (`data.web[]`, cadangan `data[]`).
pub fn urai_firecrawl(v: &Value) -> Vec<HasilPencarianWeb> {
    let larik = v
        .pointer("/data/web")
        .and_then(Value::as_array)
        .or_else(|| v.get("data").and_then(Value::as_array));
    hasil_dari("firecrawl", larik, "title", "url", &["description", "markdown"])
}

/// Urai respons SearXNG (`results[]` format=json).
pub fn urai_searxng(v: &Value) -> Vec<HasilPencarianWeb> {
    hasil_dari(
        "searxng",
        v.get("results").and_then(Value::as_array),
        "title",
        "url",
        &["content"],
    )
}

/// Urai HTML hasil DuckDuckGo (`a.result__a` + `a.result__snippet`),
/// membuka bungkus redirect `//duckduckgo.com/l/?uddg=<url>`.
pub fn urai_duckduckgo_html(html: &str) -> Vec<HasilPencarianWeb> {
    let mut hasil = Vec::new();
    let mut sisa = html;
    while let Some(pos) = sisa.find("result__a") {
        sisa = &sisa[pos..];
        let Some(href_awal) = sisa.find("href=\"") else { break };
        let setelah = &sisa[href_awal + 6..];
        let Some(href_akhir) = setelah.find('"') else { break };
        let href = &setelah[..href_akhir];
        let Some(tag_akhir) = setelah.find('>') else { break };
        let isi = &setelah[tag_akhir + 1..];
        let judul_akhir = isi.find("</a>").unwrap_or(isi.len().min(300));
        let judul = bersihkan_html(&isi[..judul_akhir]);
        // Snippet berikutnya sebelum hasil selanjutnya.
        let ekor = &isi[judul_akhir..];
        let snippet = match ekor.find("result__snippet") {
            Some(sp) if ekor[..sp].find("result__a").is_none() => {
                let s = &ekor[sp..];
                match (s.find('>'), s.find("</a>")) {
                    (Some(a), Some(b)) if b > a => bersihkan_html(&s[a + 1..b]),
                    _ => String::new(),
                }
            }
            _ => String::new(),
        };
        let url = buka_redirect_ddg(href);
        if !url.is_empty() && !judul.is_empty() {
            hasil.push(HasilPencarianWeb {
                title: judul,
                url,
                snippet,
                provider: "duckduckgo".into(),
            });
        }
        sisa = ekor;
    }
    hasil
}

fn buka_redirect_ddg(href: &str) -> String {
    let href = dekode_entitas(href);
    if let Some(pos) = href.find("uddg=") {
        let nilai = &href[pos + 5..];
        let nilai = nilai.split('&').next().unwrap_or(nilai);
        return persen_decode(nilai);
    }
    if let Some(sisa) = href.strip_prefix("//") {
        return format!("https://{sisa}");
    }
    href
}

/// Buang tag HTML + dekode entitas umum + rapikan spasi.
pub fn bersihkan_html(teks: &str) -> String {
    let mut keluar = String::with_capacity(teks.len());
    let mut dalam_tag = false;
    for c in teks.chars() {
        match c {
            '<' => dalam_tag = true,
            '>' => dalam_tag = false,
            _ if !dalam_tag => keluar.push(c),
            _ => {}
        }
    }
    dekode_entitas(&keluar)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn dekode_entitas(teks: &str) -> String {
    teks.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
}

/// Persen-encode komponen kueri (RFC 3986 unreserved dibiarkan).
pub fn persen_encode(teks: &str) -> String {
    let mut keluar = String::new();
    for b in teks.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                keluar.push(b as char)
            }
            _ => keluar.push_str(&format!("%{b:02X}")),
        }
    }
    keluar
}

fn persen_decode(teks: &str) -> String {
    let byte = teks.as_bytes();
    let mut keluar: Vec<u8> = Vec::with_capacity(byte.len());
    let mut i = 0;
    while i < byte.len() {
        if byte[i] == b'%' && i + 2 < byte.len() {
            if let Ok(n) = u8::from_str_radix(&teks[i + 1..i + 3], 16) {
                keluar.push(n);
                i += 3;
                continue;
            }
        }
        keluar.push(if byte[i] == b'+' { b' ' } else { byte[i] });
        i += 1;
    }
    String::from_utf8_lossy(&keluar).to_string()
}

fn potong(teks: &str, maks: usize) -> String {
    if teks.chars().count() <= maks {
        teks.to_string()
    } else {
        teks.chars().take(maks).collect::<String>() + "…"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn urai_semua_provider_json() {
        let brave = urai_brave(&json!({"web": {"results": [
            {"title": "Satu", "url": "https://a.id", "description": "isi a"},
            {"title": "Tanpa URL"}]}}));
        assert_eq!(brave.len(), 1);
        assert_eq!(brave[0].snippet, "isi a");
        let exa = urai_exa(&json!({"results": [
            {"title": "Exa", "url": "https://e.id", "highlights": ["sorotan"]}]}));
        assert_eq!(exa[0].snippet, "sorotan");
        let tavily = urai_tavily(&json!({"results": [
            {"title": "T", "url": "https://t.id", "content": "isi t"}]}));
        assert_eq!(tavily[0].provider, "tavily");
        let fc = urai_firecrawl(&json!({"data": {"web": [
            {"title": "F", "url": "https://f.id", "description": "isi f"}]}}));
        assert_eq!(fc[0].url, "https://f.id");
        let sx = urai_searxng(&json!({"results": [
            {"title": "S", "url": "https://s.id", "content": "isi s"}]}));
        assert_eq!(sx[0].snippet, "isi s");
        assert!(urai_brave(&json!({})).is_empty());
    }

    #[test]
    fn urai_duckduckgo_html_dan_redirect() {
        let html = r#"<div class="result"><a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fcontoh.id%2Fhalaman&amp;rut=x">Judul &amp; <b>Penting</b></a>
        <a class="result__snippet" href="//duckduckgo.com/l/?uddg=x">Cuplikan   hasil</a></div>
        <div class="result"><a class="result__a" href="https://langsung.id">Langsung</a></div>"#;
        let hasil = urai_duckduckgo_html(html);
        assert_eq!(hasil.len(), 2);
        assert_eq!(hasil[0].url, "https://contoh.id/halaman");
        assert_eq!(hasil[0].title, "Judul & Penting");
        assert_eq!(hasil[0].snippet, "Cuplikan hasil");
        assert_eq!(hasil[1].url, "https://langsung.id");
        assert_eq!(persen_encode("a b&c"), "a%20b%26c");
    }

    #[test]
    fn provider_dan_kunci_env() {
        assert_eq!(PenyediaPencarian::dari_nama("DDG"), Some(PenyediaPencarian::DuckDuckGo));
        assert!(PenyediaPencarian::dari_nama("bing").is_none());
        assert_eq!(PenyediaPencarian::Brave.env_kunci(), Some("BRAVE_API_KEY"));
        assert_eq!(PenyediaPencarian::DuckDuckGo.env_kunci(), None);
        // Kueri kosong ditolak sebelum jaringan; SearXNG tanpa base ditolak
        // (env mungkin terisi di mesin uji: hanya uji bila kosong).
        assert!(cari_web(PenyediaPencarian::Brave, "  ", 5, &OpsiPencarian::default()).is_err());
        if std::env::var("SEARXNG_BASE_URL").is_err() {
            let e = cari_web(PenyediaPencarian::Searxng, "monclaw", 5, &OpsiPencarian::default())
                .unwrap_err();
            assert!(e.contains("SEARXNG_BASE_URL"), "{e}");
        }
    }

    /// Server tiruan satu permintaan: balas JSON tetap, catat baris pertama.
    fn server_tiruan(badan: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let pendengar = TcpListener::bind("127.0.0.1:0").unwrap();
        let alamat = pendengar.local_addr().unwrap();
        let pegangan = std::thread::spawn(move || {
            let (mut aliran, _) = pendengar.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = aliran.read(&mut buf).unwrap_or(0);
            let permintaan = String::from_utf8_lossy(&buf[..n]).to_string();
            let respons = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                badan.len(),
                badan
            );
            let _ = aliran.write_all(respons.as_bytes());
            permintaan
        });
        (format!("http://{alamat}"), pegangan)
    }

    #[test]
    fn cari_web_brave_ke_server_tiruan() {
        let (base, pegangan) = server_tiruan(
            r#"{"web":{"results":[{"title":"MonClaw","url":"https://contoh.id","description":"agen"}]}}"#,
        );
        let opsi = OpsiPencarian {
            base_url: Some(base),
            kunci: Some("kunci-uji".into()),
            batas_waktu: Some(Duration::from_secs(5)),
        };
        let hasil = cari_web(PenyediaPencarian::Brave, "monclaw rust", 5, &opsi).unwrap();
        assert_eq!(hasil.len(), 1);
        assert_eq!(hasil[0].title, "MonClaw");
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan.contains("/res/v1/web/search?q=monclaw%20rust&count=5"), "{permintaan}");
        assert!(permintaan.to_ascii_lowercase().contains("x-subscription-token: kunci-uji"));
    }
}

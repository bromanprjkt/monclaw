//! Tool GitHub native: padanan Rust `github_search`/`github_read`
//! ekstensi TS `github` (baca publik saja; permukaan link-reader UI
//! tidak di sini).
//!
//! - [`github_search`]: `GET /search/repositories` (atau
//!   `jenis="code"` -> `/search/code`, butuh token).
//! - [`github_read`]: metadata repo, atau isi berkas repo lewat
//!   Contents API (base64 dibuka, dipotong 50.000 karakter).
//!
//! Token opsional dari env `GITHUB_TOKEN` (menaikkan rate limit,
//! membuka repo privat yang memang bisa diakses token itu); token
//! tidak pernah masuk pesan galat. Owner/repo/path divalidasi ketat
//! dan base URL hanya bisa ditimpa lewat opsi eksplisit (server
//! tiruan tes / GitHub Enterprise), bukan dari argumen tool.

use monclaw_core::Hasil;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

use crate::pencarian_web::persen_encode;

/// Base API GitHub publik.
pub const BASE_GITHUB: &str = "https://api.github.com";

/// Opsi panggilan GitHub; kosong = env/bawaan.
#[derive(Debug, Clone, Default)]
pub struct OpsiGithub {
    pub base_url: Option<String>,
    pub token: Option<String>,
    pub batas_waktu: Option<Duration>,
}

/// Satu hasil `github_search`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HasilGithub {
    pub full_name: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stars: Option<u64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub path: String,
}

fn base(opsi: &OpsiGithub) -> String {
    opsi.base_url
        .as_deref()
        .map(|b| b.trim().trim_end_matches('/').to_string())
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| BASE_GITHUB.to_string())
}

fn ambil_json(url: &str, opsi: &OpsiGithub) -> Hasil<Value> {
    let batas = opsi.batas_waktu.unwrap_or(Duration::from_secs(30));
    let mut permintaan = monclaw_core::agen_http(url, Some(batas))
        .get(url)
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", "monclaw");
    let token = opsi
        .token
        .clone()
        .filter(|t| !t.trim().is_empty())
        .or_else(|| std::env::var("GITHUB_TOKEN").ok())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    if let Some(t) = token {
        permintaan = permintaan.set("Authorization", &format!("Bearer {t}"));
    }
    match permintaan.call() {
        Ok(r) => r
            .into_json::<Value>()
            .map_err(|e| format!("Respons GitHub bukan JSON: {e}")),
        Err(ureq::Error::Status(404, _)) => {
            Err("GitHub: tidak ditemukan (404) — repo/berkas publik?".into())
        }
        Err(ureq::Error::Status(403, _)) => Err(
            "GitHub: ditolak (403) — rate limit anonim atau token kurang izin; isi GITHUB_TOKEN"
                .into(),
        ),
        Err(ureq::Error::Status(kode, _)) => Err(format!("GitHub gagal: HTTP {kode}")),
        Err(ureq::Error::Transport(t)) => Err(format!(
            "GitHub gagal dihubungi: {}",
            t.message().unwrap_or("galat transport")
        )),
    }
}

/// Cari repo (bawaan) atau kode (`jenis = "code"`) di GitHub.
/// `maks` dijepit 1..=30.
pub fn github_search(
    kueri: &str,
    jenis: Option<&str>,
    maks: usize,
    opsi: &OpsiGithub,
) -> Hasil<Vec<HasilGithub>> {
    let kueri = kueri.trim();
    if kueri.is_empty() {
        return Err("Kueri github_search kosong".into());
    }
    let maks = maks.clamp(1, 30);
    let jalur = match jenis.unwrap_or("repositories") {
        "repositories" | "repo" | "repos" => "repositories",
        "code" => "code",
        lain => return Err(format!("github_search jenis \"{lain}\" tidak dikenal (repositories|code)")),
    };
    let url = format!(
        "{}/search/{jalur}?q={}&per_page={maks}",
        base(opsi),
        persen_encode(kueri)
    );
    let v = ambil_json(&url, opsi)?;
    Ok(urai_hasil_pencarian_github(&v, jalur == "code"))
}

/// Urai respons `/search/repositories` atau `/search/code`.
pub fn urai_hasil_pencarian_github(v: &Value, kode: bool) -> Vec<HasilGithub> {
    let mut keluar = Vec::new();
    for item in v.get("items").and_then(Value::as_array).into_iter().flatten() {
        if kode {
            let repo = item
                .pointer("/repository/full_name")
                .and_then(Value::as_str)
                .unwrap_or("");
            let path = item.get("path").and_then(Value::as_str).unwrap_or("");
            let url = item.get("html_url").and_then(Value::as_str).unwrap_or("");
            if repo.is_empty() || url.is_empty() {
                continue;
            }
            keluar.push(HasilGithub {
                full_name: repo.to_string(),
                url: url.to_string(),
                description: item
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                stars: None,
                path: path.to_string(),
            });
        } else {
            let nama = item.get("full_name").and_then(Value::as_str).unwrap_or("");
            let url = item.get("html_url").and_then(Value::as_str).unwrap_or("");
            if nama.is_empty() || url.is_empty() {
                continue;
            }
            keluar.push(HasilGithub {
                full_name: nama.to_string(),
                url: url.to_string(),
                description: item
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                stars: item.get("stargazers_count").and_then(Value::as_u64),
                path: String::new(),
            });
        }
    }
    keluar
}

/// Baca metadata repo (`path` kosong) atau isi berkas repo.
/// Mengembalikan teks ringkas siap tampil ke model/pengguna.
pub fn github_read(
    owner: &str,
    repo: &str,
    path: Option<&str>,
    referensi: Option<&str>,
    opsi: &OpsiGithub,
) -> Hasil<String> {
    validasi_owner_repo(owner, repo)?;
    let path = path.map(str::trim).filter(|p| !p.is_empty());
    if let Some(p) = path {
        validasi_path_repo(p)?;
    }
    let mut url = format!("{}/repos/{owner}/{repo}", base(opsi));
    if let Some(p) = path {
        let terenkode = p
            .split('/')
            .map(persen_encode)
            .collect::<Vec<_>>()
            .join("/");
        url = format!("{url}/contents/{terenkode}");
        if let Some(r) = referensi.map(str::trim).filter(|r| !r.is_empty()) {
            url = format!("{url}?ref={}", persen_encode(r));
        }
    }
    let v = ambil_json(&url, opsi)?;
    if path.is_none() {
        return Ok(ringkas_repo(&v));
    }
    // Direktori: Contents API membalas array.
    if let Some(larik) = v.as_array() {
        let mut baris = vec![format!("{owner}/{repo}/{}:", path.unwrap_or(""))];
        for item in larik {
            let nama = item.get("name").and_then(Value::as_str).unwrap_or("?");
            let jenis = item.get("type").and_then(Value::as_str).unwrap_or("?");
            baris.push(format!("- {nama} ({jenis})"));
        }
        return Ok(baris.join("\n"));
    }
    let isi_b64 = v
        .get("content")
        .and_then(Value::as_str)
        .ok_or("GitHub: respons berkas tanpa content (berkas terlalu besar untuk Contents API?)")?;
    let byte = dekode_base64(isi_b64)?;
    let teks = String::from_utf8_lossy(&byte);
    Ok(teks.chars().take(50_000).collect())
}

/// Ringkasan metadata repo dari respons `GET /repos/{owner}/{repo}`.
pub fn ringkas_repo(v: &Value) -> String {
    let ambil = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("");
    let mut baris = vec![format!(
        "{} — {}",
        ambil("full_name"),
        if ambil("description").is_empty() {
            "(tanpa deskripsi)"
        } else {
            ambil("description")
        }
    )];
    if !ambil("html_url").is_empty() {
        baris.push(ambil("html_url").to_string());
    }
    let mut fakta = Vec::new();
    if let Some(bintang) = v.get("stargazers_count").and_then(Value::as_u64) {
        fakta.push(format!("{bintang} bintang"));
    }
    if !ambil("language").is_empty() {
        fakta.push(ambil("language").to_string());
    }
    if !ambil("default_branch").is_empty() {
        fakta.push(format!("branch bawaan {}", ambil("default_branch")));
    }
    if v.get("archived").and_then(Value::as_bool) == Some(true) {
        fakta.push("diarsipkan".into());
    }
    if !fakta.is_empty() {
        baris.push(fakta.join(", "));
    }
    baris.join("\n")
}

fn validasi_owner_repo(owner: &str, repo: &str) -> Hasil<()> {
    let sah = |s: &str, titik: bool| {
        !s.is_empty()
            && s.len() <= 100
            && !s.starts_with(['.', '-'])
            && !s.contains("..")
            && s.chars().all(|c| {
                c.is_ascii_alphanumeric() || c == '-' || c == '_' || (titik && c == '.')
            })
    };
    if !sah(owner, false) {
        return Err(format!("Owner GitHub \"{owner}\" tidak valid"));
    }
    if !sah(repo, true) {
        return Err(format!("Repo GitHub \"{repo}\" tidak valid"));
    }
    Ok(())
}

fn validasi_path_repo(path: &str) -> Hasil<()> {
    if path.starts_with('/') || path.contains('\\') || path.split('/').any(|s| s == ".." || s.is_empty()) {
        return Err(format!("Path repo \"{path}\" tidak valid"));
    }
    Ok(())
}

/// Dekode base64 standar (dengan/ tanpa newline, padding opsional).
pub fn dekode_base64(teks: &str) -> Hasil<Vec<u8>> {
    let bersih: Vec<u8> = teks.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let nilai = |b: u8| -> Hasil<u32> {
        match b {
            b'A'..=b'Z' => Ok((b - b'A') as u32),
            b'a'..=b'z' => Ok((b - b'a' + 26) as u32),
            b'0'..=b'9' => Ok((b - b'0' + 52) as u32),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err("Base64 tidak valid dari GitHub".into()),
        }
    };
    let mut keluar = Vec::with_capacity(bersih.len() * 3 / 4);
    for potong in bersih.chunks(4) {
        if potong.len() == 1 {
            return Err("Base64 tidak valid dari GitHub".into());
        }
        let padding = potong.iter().filter(|b| **b == b'=').count();
        let mut akumulator: u32 = 0;
        for (i, b) in potong.iter().enumerate() {
            let v = if *b == b'=' { 0 } else { nilai(*b)? };
            akumulator |= v << (18 - 6 * i);
        }
        keluar.push((akumulator >> 16) as u8);
        if potong.len() > 2 && padding < 2 {
            keluar.push((akumulator >> 8) as u8);
        }
        if potong.len() > 3 && padding < 1 {
            keluar.push(akumulator as u8);
        }
    }
    Ok(keluar)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn urai_pencarian_repo_dan_kode() {
        let repo = urai_hasil_pencarian_github(
            &json!({"items": [{"full_name": "a/b", "html_url": "https://github.com/a/b",
                "description": "uji", "stargazers_count": 42}, {"full_name": "tanpa-url"}]}),
            false,
        );
        assert_eq!(repo.len(), 1);
        assert_eq!(repo[0].stars, Some(42));
        let kode = urai_hasil_pencarian_github(
            &json!({"items": [{"name": "main.rs", "path": "src/main.rs",
                "html_url": "https://github.com/a/b/blob/main/src/main.rs",
                "repository": {"full_name": "a/b"}}]}),
            true,
        );
        assert_eq!(kode[0].path, "src/main.rs");
    }

    #[test]
    fn validasi_dan_base64() {
        assert!(validasi_owner_repo("bromanprjkt", "monclaw.rs").is_ok());
        assert!(validasi_owner_repo("../jahat", "x").is_err());
        assert!(validasi_owner_repo("a", "b/c").is_err());
        assert!(validasi_path_repo("src/main.rs").is_ok());
        assert!(validasi_path_repo("../rahasia").is_err());
        assert!(validasi_path_repo("/etc/passwd").is_err());
        assert_eq!(dekode_base64("aGFsbyBkdW5pYQ==\n").unwrap(), b"halo dunia");
        assert_eq!(dekode_base64("aGk=").unwrap(), b"hi");
        assert!(dekode_base64("!!!").is_err());
        let ringkas = ringkas_repo(&json!({"full_name": "a/b", "description": "uji",
            "html_url": "https://github.com/a/b", "stargazers_count": 7,
            "language": "Rust", "default_branch": "main"}));
        assert!(ringkas.contains("a/b — uji"), "{ringkas}");
        assert!(ringkas.contains("7 bintang, Rust"), "{ringkas}");
    }

    #[test]
    fn github_read_berkas_ke_server_tiruan() {
        let pendengar = TcpListener::bind("127.0.0.1:0").unwrap();
        let alamat = pendengar.local_addr().unwrap();
        let pegangan = std::thread::spawn(move || {
            let (mut aliran, _) = pendengar.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = aliran.read(&mut buf).unwrap_or(0);
            let permintaan = String::from_utf8_lossy(&buf[..n]).to_string();
            let badan = r#"{"name":"README.md","content":"IyBNb25DbGF3Cg=="}"#;
            let respons = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                badan.len(),
                badan
            );
            let _ = aliran.write_all(respons.as_bytes());
            permintaan
        });
        let opsi = OpsiGithub {
            base_url: Some(format!("http://{alamat}")),
            token: None,
            batas_waktu: Some(Duration::from_secs(5)),
        };
        let isi = github_read("a", "b", Some("README.md"), None, &opsi).unwrap();
        assert_eq!(isi, "# MonClaw\n");
        let permintaan = pegangan.join().unwrap();
        assert!(permintaan.contains("/repos/a/b/contents/README.md"), "{permintaan}");
    }
}

//! Agen HTTP bersama: menghormati proxy lingkungan (HTTPS_PROXY /
//! HTTP_PROXY / ALL_PROXY, huruf besar/kecil) dan NO_PROXY, seperti
//! curl/Node. Tanpa ini semua HTTPS gagal di belakang egress proxy
//! wajib (TLS langsung ditolak: "received corrupt message").
//! TLS memakai native-tls (OpenSSL/SChannel/SecureTransport) + bundle
//! SSL_CERT_FILE supaya CA proxy perusahaan/lokal ikut dipercaya.
//! CONNECT proxy HTTPS dilakukan sendiri: jalur proxy bawaan ureq
//! ditutup egress proxy MITM sebelum status line untuk banyak host
//! (Discord/GitHub EOF), sedangkan CONNECT manual + TLS native lolos.

use std::time::Duration;

/// Host dari URL `skema://[user@]host[:port]/...` (None bila tak terbaca).
pub fn host_dari_url(url: &str) -> Option<String> {
    let sesudah_skema = url.split_once("://").map(|(_, s)| s).unwrap_or(url);
    let otoritas = sesudah_skema.split(['/', '?', '#']).next()?;
    let host_port = otoritas.rsplit('@').next()?;
    let host = if let Some(sisa) = host_port.strip_prefix('[') {
        sisa.split(']').next()?
    } else {
        host_port.split(':').next()?
    };
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() { None } else { Some(host) }
}

/// Apakah `host` dilewati proxy menurut daftar NO_PROXY
/// (koma, entri boleh `.domain`, `domain:port`, atau `*`).
/// localhost/loopback selalu langsung, seperti curl.
pub fn host_dilewati_proxy(host: &str, daftar_no_proxy: &str) -> bool {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1")
        || host.ends_with(".localhost")
    {
        return true;
    }
    daftar_no_proxy.split(',').any(|entri| {
        let entri = entri.trim().to_ascii_lowercase();
        if entri.is_empty() { return false; }
        if entri == "*" { return true; }
        // Buang port entri (kecuali IPv6 dalam kurung siku).
        let domain = if let Some(sisa) = entri.strip_prefix('[') {
            sisa.split(']').next().unwrap_or("")
        } else {
            entri.split(':').next().unwrap_or("")
        };
        let domain = domain.trim_start_matches('.').trim_end_matches('.');
        !domain.is_empty()
            && (host == domain || host.ends_with(&format!(".{domain}")))
    })
}

fn env_pertama(nama: &[&str]) -> Option<String> {
    nama.iter()
        .filter_map(|n| std::env::var(n).ok())
        .map(|v| v.trim().to_string())
        .find(|v| !v.is_empty())
}

/// URL proxy untuk URL tujuan, atau None bila langsung
/// (tak ada proxy di env, atau host masuk NO_PROXY).
pub fn proxy_untuk_url(url: &str) -> Option<String> {
    let host = host_dari_url(url)?;
    let no_proxy = env_pertama(&["NO_PROXY", "no_proxy"]).unwrap_or_default();
    if host_dilewati_proxy(&host, &no_proxy) {
        return None;
    }
    let skema = url.split_once("://").map(|(s, _)| s.to_ascii_lowercase())
        .unwrap_or_default();
    let kandidat: &[&str] = match skema.as_str() {
        "https" | "wss" => &["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"],
        "http" | "ws" => &["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"],
        _ => &["ALL_PROXY", "all_proxy", "HTTPS_PROXY", "https_proxy",
               "HTTP_PROXY", "http_proxy"],
    };
    env_pertama(kandidat)
}

/// Agen ureq untuk satu URL tujuan: proxy env bila berlaku,
/// timeout total opsional. Buat per permintaan supaya keputusan
/// proxy/NO_PROXY selalu sesuai host tujuan.
pub fn agen_http(url: &str, timeout: Option<Duration>) -> ureq::Agent {
    let skema = url.split_once("://").map(|(s, _)| s.to_ascii_lowercase())
        .unwrap_or_default();
    let mut pembangun = ureq::AgentBuilder::new();
    if let Some(t) = timeout {
        pembangun = pembangun.timeout(t);
    }
    match proxy_untuk_url(url) {
        Some(proxy) if skema == "https" => {
            // Resolver diarahkan ke proxy supaya ureq menyambung TCP ke
            // proxy (bukan origin), lalu konektor TLS kita mengirim
            // CONNECT di soket itu sebelum handshake TLS.
            let (_, proxy_host, proxy_port) = urai_proxy(&proxy);
            let host = host_dari_url(url).unwrap_or_default();
            let port = port_dari_url(url).unwrap_or(443);
            pembangun = pembangun
                .resolver(ResolverProxy { netloc: format!("{proxy_host}:{proxy_port}") })
                .tls_connector(std::sync::Arc::new(KonektorTlsProxy {
                    proxy, host, port,
                }));
        }
        Some(proxy) => {
            pembangun = pembangun
                .tls_connector(std::sync::Arc::new(konfig_tls()));
            if let Ok(p) = ureq::Proxy::new(&proxy) {
                pembangun = pembangun.proxy(p);
            }
        }
        None => {
            pembangun = pembangun
                .tls_connector(std::sync::Arc::new(konfig_tls()));
        }
    }
    pembangun.build()
}

/// Port eksplisit dari otoritas URL.
pub fn port_dari_url(url: &str) -> Option<u16> {
    let otoritas = url.split_once("://").map(|(_, s)| s).unwrap_or(url)
        .split(['/', '?', '#']).next()?;
    let host_port = otoritas.rsplit('@').next()?;
    if let Some(sisa) = host_port.strip_prefix('[') {
        sisa.split("]:").nth(1)?.parse().ok()
    } else {
        host_port.rsplit_once(':')?.1.parse().ok()
    }
}

/// Urai [skema://][user:pass@]host[:port] proxy HTTP ->
/// (kredensial, host, port). Kredensial tidak pernah dilog.
fn urai_proxy(proxy: &str) -> (Option<String>, String, u16) {
    let tanpa_skema = proxy.split_once("://").map(|(_, s)| s).unwrap_or(proxy);
    let (kredensial, host_port) = match tanpa_skema.rsplit_once('@') {
        Some((k, hp)) => (Some(k.to_string()), hp),
        None => (None, tanpa_skema),
    };
    if let Some(sisa) = host_port.strip_prefix('[') {
        let h = sisa.split(']').next().unwrap_or("").to_string();
        let p = sisa.split("]:").nth(1).and_then(|s| s.parse().ok()).unwrap_or(80);
        (kredensial, h, p)
    } else {
        match host_port.rsplit_once(':') {
            Some((h, p)) => (kredensial, h.to_string(), p.parse().unwrap_or(80)),
            None => (kredensial, host_port.to_string(), 80),
        }
    }
}

#[derive(Debug)]
struct ResolverProxy { netloc: String }
impl ureq::Resolver for ResolverProxy {
    fn resolve(&self, _netloc: &str)
        -> std::io::Result<Vec<std::net::SocketAddr>>
    {
        use std::net::ToSocketAddrs;
        self.netloc.to_socket_addrs().map(|i| i.collect())
    }
}

/// Bungkus aliran TLS di atas aliran ureq apa pun.
#[derive(Debug)]
struct AliranTls(native_tls::TlsStream<Box<dyn ureq::ReadWrite>>);
impl std::io::Read for AliranTls {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> { self.0.read(b) }
}
impl std::io::Write for AliranTls {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> { self.0.write(b) }
    fn flush(&mut self) -> std::io::Result<()> { self.0.flush() }
}
impl ureq::ReadWrite for AliranTls {
    fn socket(&self) -> Option<&std::net::TcpStream> { self.0.get_ref().socket() }
}

/// Konektor TLS yang mengirim HTTP CONNECT ke proxy lebih dulu di
/// soket yang sudah tersambung ke proxy (lihat agen_http).
struct KonektorTlsProxy { proxy: String, host: String, port: u16 }
impl ureq::TlsConnector for KonektorTlsProxy {
    fn connect(&self, dns_name: &str, mut io: Box<dyn ureq::ReadWrite>)
        -> Result<Box<dyn ureq::ReadWrite>, ureq::Error>
    {
        use std::io::{Read, Write};
        let galat = |pesan: String| ureq::Error::from(std::io::Error::new(
            std::io::ErrorKind::ConnectionRefused, pesan));
        let (kredensial, _, _) = urai_proxy(&self.proxy);
        let mut permintaan = format!(
            "CONNECT {}:{} HTTP/1.1\r\nHost: {}:{}\r\nProxy-Connection: Keep-Alive\r\n",
            self.host, self.port, self.host, self.port);
        if let Some(k) = &kredensial {
            permintaan.push_str(&format!(
                "Proxy-Authorization: Basic {}\r\n", base64_sederhana(k.as_bytes())));
        }
        permintaan.push_str("\r\n");
        io.write_all(permintaan.as_bytes())
            .map_err(|e| galat(format!("Gagal mengirim CONNECT ke proxy: {e}")))?;
        io.flush().map_err(|e| galat(format!("Gagal mengirim CONNECT ke proxy: {e}")))?;
        // Baca header respons byte demi byte supaya tidak ada byte TLS
        // yang ikut ter-buffer dan hilang.
        let mut kepala = Vec::new();
        let mut satu = [0u8; 1];
        loop {
            let n = io.read(&mut satu)
                .map_err(|e| galat(format!("Gagal membaca respons proxy: {e}")))?;
            if n == 0 {
                return Err(galat("Proxy menutup koneksi saat CONNECT.".into()));
            }
            kepala.push(satu[0]);
            if kepala.ends_with(b"\r\n\r\n") || kepala.len() > 16_384 { break; }
        }
        let status = String::from_utf8_lossy(&kepala);
        if !status.lines().next().unwrap_or("").contains(" 200") {
            return Err(galat(format!(
                "Proxy menolak CONNECT ke {}:{}: {}",
                self.host, self.port,
                status.lines().next().unwrap_or("").chars().take(120).collect::<String>())));
        }
        let aliran = konfig_tls().connect(dns_name, io)
            .map_err(|e| galat(format!("TLS ke {} gagal: {e}", self.host)))?;
        Ok(Box::new(AliranTls(aliran)))
    }
}

/// Sambungan TCP ke host:port tujuan, lewat HTTP CONNECT bila proxy
/// lingkungan berlaku untuk `url` (untuk WebSocket wss:// di belakang
/// egress proxy). Kredensial proxy hanya dikirim ke proxy itu sendiri
/// dan tidak pernah dicantumkan di pesan galat.
pub fn sambung_tcp_untuk_url(url: &str, host: &str, port: u16)
    -> Result<std::net::TcpStream, String>
{
    use std::io::{BufRead, BufReader, Read, Write};
    let proxy = match proxy_untuk_url(url) {
        Some(p) => p,
        None => {
            return std::net::TcpStream::connect((host, port))
                .map_err(|e| format!("Gagal menyambung ke {host}:{port}: {e}"));
        }
    };
    let (kredensial, proxy_host, proxy_port) = urai_proxy(&proxy);
    let mut aliran = std::net::TcpStream::connect((proxy_host.as_str(), proxy_port))
        .map_err(|e| format!("Gagal menyambung ke proxy {proxy_host}:{proxy_port}: {e}"))?;
    let _ = aliran.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = aliran.set_write_timeout(Some(Duration::from_secs(30)));
    let mut permintaan = format!(
        "CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\nProxy-Connection: Keep-Alive\r\n");
    if let Some(k) = &kredensial {
        permintaan.push_str(&format!(
            "Proxy-Authorization: Basic {}\r\n", base64_sederhana(k.as_bytes())));
    }
    permintaan.push_str("\r\n");
    aliran.write_all(permintaan.as_bytes())
        .map_err(|e| format!("Gagal mengirim CONNECT ke proxy: {e}"))?;
    // Baca baris status + header sampai baris kosong.
    let mut pembaca = BufReader::new(aliran.try_clone()
        .map_err(|e| format!("Gagal menggandakan soket proxy: {e}"))?);
    let mut status = String::new();
    pembaca.read_line(&mut status)
        .map_err(|e| format!("Gagal membaca respons proxy: {e}"))?;
    if !status.contains(" 200") {
        return Err(format!(
            "Proxy menolak CONNECT ke {host}:{port}: {}",
            status.trim().chars().take(120).collect::<String>()));
    }
    loop {
        let mut baris = String::new();
        let n = pembaca.read_line(&mut baris)
            .map_err(|e| format!("Gagal membaca header proxy: {e}"))?;
        if n == 0 || baris == "\r\n" || baris == "\n" { break; }
    }
    // Byte yang sudah ter-buffer sesudah header tidak boleh hilang:
    // respons CONNECT normalnya tidak membawa badan, tapi jaga-jaga.
    let sisa = pembaca.buffer().to_vec();
    if !sisa.is_empty() {
        // Tidak ada cara menyuntikkan kembali ke TcpStream; ini berarti
        // proxy mengirim data tak terduga — gagal jujur daripada korup.
        let _ = aliran.read(&mut [0u8; 0]);
        return Err("Proxy mengirim data tak terduga sesudah CONNECT.".into());
    }
    let _ = aliran.set_read_timeout(None);
    let _ = aliran.set_write_timeout(None);
    Ok(aliran)
}

/// Base64 standar (untuk Proxy-Authorization), tanpa dependensi baru.
fn base64_sederhana(data: &[u8]) -> String {
    const ABJAD: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut hasil = String::new();
    for potong in data.chunks(3) {
        let b = [potong[0], *potong.get(1).unwrap_or(&0), *potong.get(2).unwrap_or(&0)];
        hasil.push(ABJAD[(b[0] >> 2) as usize] as char);
        hasil.push(ABJAD[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        hasil.push(if potong.len() > 1 {
            ABJAD[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char
        } else { '=' });
        hasil.push(if potong.len() > 2 {
            ABJAD[(b[2] & 63) as usize] as char
        } else { '=' });
    }
    hasil
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_dan_no_proxy() {
        assert_eq!(host_dari_url("https://api.telegram.org/botX/getMe").as_deref(),
                   Some("api.telegram.org"));
        assert_eq!(host_dari_url("http://127.0.0.1:18099/").as_deref(),
                   Some("127.0.0.1"));
        assert_eq!(host_dari_url("wss://gateway.discord.gg/?v=10").as_deref(),
                   Some("gateway.discord.gg"));
        assert!(host_dilewati_proxy("127.0.0.1", ""));
        assert!(host_dilewati_proxy("localhost", ""));
        assert!(host_dilewati_proxy("api.contoh.com", "contoh.com"));
        assert!(host_dilewati_proxy("api.contoh.com", ".contoh.com:8080, lain.id"));
        assert!(host_dilewati_proxy("apa.saja", "*"));
        assert!(!host_dilewati_proxy("api.telegram.org", "contoh.com"));
        assert!(!host_dilewati_proxy("bukancontoh.com", "contoh.com"));
    }

    #[test]
    fn base64_benar() {
        assert_eq!(base64_sederhana(b"user:pass"), "dXNlcjpwYXNz");
        assert_eq!(base64_sederhana(b"a"), "YQ==");
        assert_eq!(base64_sederhana(b"ab"), "YWI=");
    }
}

/// Konfig TLS native (OpenSSL/SChannel/SecureTransport): akar sistem +
/// bundle SSL_CERT_FILE, ALPN http/1.1. Rustls ditutup sebagian egress
/// proxy MITM sebelum status line untuk banyak host (Discord/GitHub
/// EOF) sedangkan OpenSSL (curl/Node) lolos — jadi native yang dipakai.
fn konfig_tls() -> native_tls::TlsConnector {
    let mut pembangun = native_tls::TlsConnector::builder();
    pembangun.request_alpns(&["http/1.1"]);
    if let Ok(jalur) = std::env::var("SSL_CERT_FILE") {
        if let Ok(pem) = std::fs::read(&jalur) {
            for potong in pem.split(|b| *b == b'\n') {
                let _ = potong;
            }
            // Urai tiap blok PEM CERTIFICATE di bundle.
            let teks = String::from_utf8_lossy(&pem);
            for blok in teks.split("-----BEGIN CERTIFICATE-----").skip(1) {
                if let Some((isi, _)) = blok.split_once("-----END CERTIFICATE-----") {
                    let sertifikat_pem = format!(
                        "-----BEGIN CERTIFICATE-----{isi}-----END CERTIFICATE-----\n");
                    if let Ok(sertifikat) =
                        native_tls::Certificate::from_pem(sertifikat_pem.as_bytes())
                    {
                        pembangun.add_root_certificate(sertifikat);
                    }
                }
            }
        }
    }
    pembangun.build().expect("bangun konektor TLS native")
}

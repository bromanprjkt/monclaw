//! Base64 standar (RFC 4648) secukupnya untuk CDP screenshot, handshake
//! WebSocket, dan respons gambar API. Tanpa dependensi tambahan.

use monclaw_core::Hasil;

const ABJAD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn enkode(data: &[u8]) -> String {
    let mut keluar = String::with_capacity(data.len().div_ceil(3) * 4);
    for potong in data.chunks(3) {
        let b = [potong[0], *potong.get(1).unwrap_or(&0), *potong.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        keluar.push(ABJAD[(n >> 18) as usize & 63] as char);
        keluar.push(ABJAD[(n >> 12) as usize & 63] as char);
        keluar.push(if potong.len() > 1 { ABJAD[(n >> 6) as usize & 63] as char } else { '=' });
        keluar.push(if potong.len() > 2 { ABJAD[n as usize & 63] as char } else { '=' });
    }
    keluar
}

fn nilai(c: u8) -> Option<u32> {
    match c {
        b'A'..=b'Z' => Some((c - b'A') as u32),
        b'a'..=b'z' => Some((c - b'a' + 26) as u32),
        b'0'..=b'9' => Some((c - b'0' + 52) as u32),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Dekode; padding boleh ada/tidak, whitespace diabaikan.
pub fn dekode(teks: &str) -> Hasil<Vec<u8>> {
    let bersih: Vec<u8> = teks.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=').collect();
    if bersih.len() % 4 == 1 {
        return Err("Data base64 tidak valid: panjang sisa 1".into());
    }
    let mut keluar = Vec::with_capacity(bersih.len() * 3 / 4 + 3);
    for potong in bersih.chunks(4) {
        let mut n: u32 = 0;
        for (i, c) in potong.iter().enumerate() {
            let v = nilai(*c).ok_or_else(|| format!("Data base64 tidak valid: karakter {:?}", *c as char))?;
            n |= v << (18 - 6 * i);
        }
        keluar.push((n >> 16) as u8);
        if potong.len() > 2 { keluar.push((n >> 8) as u8); }
        if potong.len() > 3 { keluar.push(n as u8); }
    }
    Ok(keluar)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vektor_base64() {
        assert_eq!(enkode(b""), "");
        assert_eq!(enkode(b"f"), "Zg==");
        assert_eq!(enkode(b"fo"), "Zm8=");
        assert_eq!(enkode(b"foo"), "Zm9v");
        assert_eq!(enkode(b"foobar"), "Zm9vYmFy");
        assert_eq!(dekode("Zm9vYmFy").unwrap(), b"foobar");
        assert_eq!(dekode("Zg").unwrap(), b"f");
        assert_eq!(dekode("Zm9v\n YmFy").unwrap(), b"foobar");
        assert!(dekode("!!!").is_err());
        assert!(dekode("Z").is_err());
        let mentah: Vec<u8> = (0u8..=255).collect();
        assert_eq!(dekode(&enkode(&mentah)).unwrap(), mentah);
    }
}

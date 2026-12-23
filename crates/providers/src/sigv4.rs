//! AWS Signature Version 4 murni (SHA-256 + HMAC-SHA256 ditulis sendiri,
//! tanpa dependensi baru) untuk provider Amazon Bedrock. Diverifikasi
//! terhadap vektor uji resmi AWS di modul tes.

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for blok in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([blok[i * 4], blok[i * 4 + 1], blok[i * 4 + 2], blok[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g; g = f; f = e; e = d.wrapping_add(t1);
            d = c; c = b; b = a; a = t1.wrapping_add(t2);
        }
        for (i, v) in [a, b, c, d, e, f, g, hh].iter().enumerate() {
            h[i] = h[i].wrapping_add(*v);
        }
    }
    let mut out = [0u8; 32];
    for (i, v) in h.iter().enumerate() { out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes()); }
    out
}

pub fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn sha256_hex(data: &[u8]) -> String { hex(&sha256(data)) }

pub fn hmac_sha256(kunci: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if kunci.len() > 64 {
        k[..32].copy_from_slice(&sha256(kunci));
    } else {
        k[..kunci.len()].copy_from_slice(kunci);
    }
    let mut dalam: Vec<u8> = k.iter().map(|b| b ^ 0x36).collect();
    dalam.extend_from_slice(data);
    let hash_dalam = sha256(&dalam);
    let mut luar: Vec<u8> = k.iter().map(|b| b ^ 0x5c).collect();
    luar.extend_from_slice(&hash_dalam);
    sha256(&luar)
}

/// Persen-encode ala AWS: unreserved A-Za-z0-9-_.~ dibiarkan, sisanya %XX.
/// `encode_slash=false` untuk jalur (canonical URI), true untuk segmen/query.
pub fn persen_encode(s: &str, encode_slash: bool) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b'/' if !encode_slash => out.push('/'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Unix detik -> ("20261223", "20261223T142910Z") UTC, tanpa crate tanggal.
pub fn cap_waktu(unix: u64) -> (String, String) {
    let hari = (unix / 86_400) as i64;
    let detik = unix % 86_400;
    // Algoritme civil-from-days (Howard Hinnant), epoch digeser ke 0000-03-01.
    let z = hari + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let tahun = if m <= 2 { y + 1 } else { y };
    let tanggal = format!("{tahun:04}{m:02}{d:02}");
    let cap = format!("{tanggal}T{:02}{:02}{:02}Z", detik / 3600, (detik % 3600) / 60, detik % 60);
    (tanggal, cap)
}

pub struct KredensialAws {
    pub access_key: String,
    pub secret_key: String,
    pub session_token: Option<String>,
}

/// Hasil penandatanganan: header siap pasang (Authorization, X-Amz-Date,
/// dan X-Amz-Security-Token bila ada).
pub struct TandaTangan {
    pub authorization: String,
    pub amz_date: String,
    pub session_token: Option<String>,
}

/// Tandatangani permintaan. `jalur` adalah canonical URI yang SUDAH
/// ter-encode (mis. `/model/anthropic.claude%3Av1/converse`), `query`
/// pasangan mentah (di-encode + diurutkan di sini), `header` pasangan
/// (nama, nilai) di luar host/x-amz-date yang ditambahkan sendiri.
#[allow(clippy::too_many_arguments)]
pub fn tandatangani(
    kred: &KredensialAws,
    region: &str,
    service: &str,
    method: &str,
    host: &str,
    jalur: &str,
    query: &[(String, String)],
    header: &[(String, String)],
    badan: &[u8],
    unix: u64,
) -> TandaTangan {
    let (tanggal, amz_date) = cap_waktu(unix);
    let mut semua: Vec<(String, String)> = header.iter()
        .map(|(k, v)| (k.to_ascii_lowercase(), v.trim().to_string())).collect();
    semua.push(("host".into(), host.into()));
    semua.push(("x-amz-date".into(), amz_date.clone()));
    if let Some(t) = &kred.session_token {
        semua.push(("x-amz-security-token".into(), t.clone()));
    }
    semua.sort();
    let header_kanonis: String = semua.iter().map(|(k, v)| format!("{k}:{v}\n")).collect();
    let daftar_header: String = semua.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(";");

    let mut q: Vec<(String, String)> = query.iter()
        .map(|(k, v)| (persen_encode(k, true), persen_encode(v, true))).collect();
    q.sort();
    let query_kanonis: String = q.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&");

    let permintaan_kanonis = format!(
        "{method}\n{jalur}\n{query_kanonis}\n{header_kanonis}\n{daftar_header}\n{}",
        sha256_hex(badan)
    );
    let cakupan = format!("{tanggal}/{region}/{service}/aws4_request");
    let untuk_ditandatangani = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{cakupan}\n{}",
        sha256_hex(permintaan_kanonis.as_bytes())
    );
    let k_tanggal = hmac_sha256(format!("AWS4{}", kred.secret_key).as_bytes(), tanggal.as_bytes());
    let k_region = hmac_sha256(&k_tanggal, region.as_bytes());
    let k_service = hmac_sha256(&k_region, service.as_bytes());
    let k_tanda = hmac_sha256(&k_service, b"aws4_request");
    let tanda = hex(&hmac_sha256(&k_tanda, untuk_ditandatangani.as_bytes()));
    TandaTangan {
        authorization: format!(
            "AWS4-HMAC-SHA256 Credential={}/{cakupan}, SignedHeaders={daftar_header}, Signature={tanda}",
            kred.access_key
        ),
        amz_date,
        session_token: kred.session_token.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_dan_hmac_vektor_dikenal() {
        assert_eq!(sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        // RFC 4231 kasus 1.
        assert_eq!(hex(&hmac_sha256(&[0x0b; 20], b"Hi There")),
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7");
        assert_eq!(cap_waktu(0), ("19700101".into(), "19700101T000000Z".into()));
        // 2015-08-30T12:36:00Z (vektor AWS di bawah).
        assert_eq!(cap_waktu(1_440_938_160).1, "20150830T123600Z");
        assert_eq!(persen_encode("anthropic.claude-3:0", true), "anthropic.claude-3%3A0");
    }

    #[test]
    fn sigv4_vektor_resmi_aws() {
        // Contoh terdokumentasi AWS: IAM ListUsers, 20150830T123600Z.
        let kred = KredensialAws {
            access_key: "AKIDEXAMPLE".into(),
            secret_key: "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY".into(),
            session_token: None,
        };
        let t = tandatangani(
            &kred, "us-east-1", "iam", "GET", "iam.amazonaws.com", "/",
            &[("Action".into(), "ListUsers".into()), ("Version".into(), "2010-05-08".into())],
            &[("content-type".into(), "application/x-www-form-urlencoded; charset=utf-8".into())],
            b"", 1_440_938_160,
        );
        assert_eq!(t.authorization,
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20150830/us-east-1/iam/aws4_request, \
             SignedHeaders=content-type;host;x-amz-date, \
             Signature=5d672d79c15b13162d9279b0855cfba6789a8edb4c82c400e06b5924a6f2b5d7");
    }
}

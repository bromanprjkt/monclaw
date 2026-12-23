//! Verifikasi tanda tangan perangkat Ed25519 (RFC 8032) murni Rust,
//! tanpa dependensi baru — sejalan pola gateway ini yang sudah
//! mengimplementasikan SHA-256/SHA-1 sendiri (registry.rs/lib.rs).
//!
//! Skema TS yang ditiru persis:
//! - `src/infra/ed25519-signature.ts`: publicKey base64url raw 32 byte
//!   (atau PEM SPKI), signature base64url 64 byte, verify atas payload
//!   UTF-8.
//! - `src/infra/device-identity.ts`: deviceId = hex SHA-256 raw
//!   public key.
//! - `packages/gateway-client/src/device-auth.ts`: payload
//!   "v3|deviceId|clientId|clientMode|role|scopes,signedAtMs|token|
//!   nonce|platform|deviceFamily" (platform/deviceFamily di-trim +
//!   lowercase ASCII), fallback "v2|...|nonce" tanpa dua bidang akhir.
//! - `connect-auth.ts`: signedAt dalam skew 2 menit, nonce wajib sama
//!   dengan nonce connect.challenge server.
//!
//! Verifikasi memakai persamaan cofactorless [S]B = R + [H(R,A,M)]A
//! dengan penolakan S >= L, encoding y non-kanonik (>= p), x=0 dengan
//! bit tanda 1, dan titik orde kecil untuk A maupun R.

use crate::registry::sha256_hex;

// ---------- SHA-512 (FIPS 180-4) ----------

pub fn sha512(data: &[u8]) -> [u8; 64] {
    const K: [u64; 80] = [
        0x428a2f98d728ae22, 0x7137449123ef65cd, 0xb5c0fbcfec4d3b2f, 0xe9b5dba58189dbbc,
        0x3956c25bf348b538, 0x59f111f1b605d019, 0x923f82a4af194f9b, 0xab1c5ed5da6d8118,
        0xd807aa98a3030242, 0x12835b0145706fbe, 0x243185be4ee4b28c, 0x550c7dc3d5ffb4e2,
        0x72be5d74f27b896f, 0x80deb1fe3b1696b1, 0x9bdc06a725c71235, 0xc19bf174cf692694,
        0xe49b69c19ef14ad2, 0xefbe4786384f25e3, 0x0fc19dc68b8cd5b5, 0x240ca1cc77ac9c65,
        0x2de92c6f592b0275, 0x4a7484aa6ea6e483, 0x5cb0a9dcbd41fbd4, 0x76f988da831153b5,
        0x983e5152ee66dfab, 0xa831c66d2db43210, 0xb00327c898fb213f, 0xbf597fc7beef0ee4,
        0xc6e00bf33da88fc2, 0xd5a79147930aa725, 0x06ca6351e003826f, 0x142929670a0e6e70,
        0x27b70a8546d22ffc, 0x2e1b21385c26c926, 0x4d2c6dfc5ac42aed, 0x53380d139d95b3df,
        0x650a73548baf63de, 0x766a0abb3c77b2a8, 0x81c2c92e47edaee6, 0x92722c851482353b,
        0xa2bfe8a14cf10364, 0xa81a664bbc423001, 0xc24b8b70d0f89791, 0xc76c51a30654be30,
        0xd192e819d6ef5218, 0xd69906245565a910, 0xf40e35855771202a, 0x106aa07032bbd1b8,
        0x19a4c116b8d2d0c8, 0x1e376c085141ab53, 0x2748774cdf8eeb99, 0x34b0bcb5e19b48a8,
        0x391c0cb3c5c95a63, 0x4ed8aa4ae3418acb, 0x5b9cca4f7763e373, 0x682e6ff3d6b2b8a3,
        0x748f82ee5defb2fc, 0x78a5636f43172f60, 0x84c87814a1f0ab72, 0x8cc702081a6439ec,
        0x90befffa23631e28, 0xa4506cebde82bde9, 0xbef9a3f7b2c67915, 0xc67178f2e372532b,
        0xca273eceea26619c, 0xd186b8c721c0c207, 0xeada7dd6cde0eb1e, 0xf57d4f7fee6ed178,
        0x06f067aa72176fba, 0x0a637dc5a2c898a6, 0x113f9804bef90dae, 0x1b710b35131c471b,
        0x28db77f523047d84, 0x32caab7b40c72493, 0x3c9ebe0a15c9bebc, 0x431d67c49c100d4c,
        0x4cc5d4becb3e42b6, 0x597f299cfc657e2a, 0x5fcb6fab3ad6faec, 0x6c44198c4a475817,
    ];
    let mut h: [u64; 8] = [
        0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1,
        0x510e527fade682d1, 0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179,
    ];
    let bit_len = (data.len() as u128) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 128 != 112 { msg.push(0); }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for blok in msg.chunks_exact(128) {
        let mut w = [0u64; 80];
        for i in 0..16 {
            w[i] = u64::from_be_bytes(
                blok[i * 8..i * 8 + 8].try_into().expect("8 byte"));
        }
        for i in 16..80 {
            let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8)
                ^ (w[i - 15] >> 7);
            let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61)
                ^ (w[i - 2] >> 6);
            w[i] = w[i - 16].wrapping_add(s0)
                .wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..80 {
            let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch)
                .wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g; g = f; f = e; e = d.wrapping_add(t1);
            d = c; c = b; b = a; a = t1.wrapping_add(t2);
        }
        for (i, v) in [a, b, c, d, e, f, g, hh].iter().enumerate() {
            h[i] = h[i].wrapping_add(*v);
        }
    }
    let mut out = [0u8; 64];
    for (i, v) in h.iter().enumerate() {
        out[i * 8..i * 8 + 8].copy_from_slice(&v.to_be_bytes());
    }
    out
}

// ---------- Medan mod p = 2^255 - 19, limb little-endian ----------

type Fe = [u64; 4];
const P: Fe = [0xffffffffffffffed, 0xffffffffffffffff,
               0xffffffffffffffff, 0x7fffffffffffffff];
const NOL: Fe = [0, 0, 0, 0];
const SATU: Fe = [1, 0, 0, 0];

fn fe_dari_u64(v: u64) -> Fe { [v, 0, 0, 0] }

fn fe_banding(a: &Fe, b: &Fe) -> std::cmp::Ordering {
    for i in (0..4).rev() {
        match a[i].cmp(&b[i]) {
            std::cmp::Ordering::Equal => continue,
            lain => return lain,
        }
    }
    std::cmp::Ordering::Equal
}

/// a - b mentah (tanpa mod), kembalikan (hasil, pinjam).
fn fe_kurang_mentah(a: &Fe, b: &Fe) -> (Fe, bool) {
    let mut hasil = [0u64; 4];
    let mut pinjam = false;
    for i in 0..4 {
        let (r1, p1) = a[i].overflowing_sub(b[i]);
        let (r2, p2) = r1.overflowing_sub(pinjam as u64);
        hasil[i] = r2;
        pinjam = p1 || p2;
    }
    (hasil, pinjam)
}

fn fe_tambah(a: &Fe, b: &Fe) -> Fe {
    let mut hasil = [0u64; 4];
    let mut bawa = 0u128;
    for i in 0..4 {
        let s = a[i] as u128 + b[i] as u128 + bawa;
        hasil[i] = s as u64;
        bawa = s >> 64;
    }
    // a,b < p sehingga hasil < 2p (bawa keluar mustahil di limb atas
    // karena p < 2^255); cukup kurangi p sekali bila >= p.
    if fe_banding(&hasil, &P) != std::cmp::Ordering::Less {
        hasil = fe_kurang_mentah(&hasil, &P).0;
    }
    hasil
}

fn fe_kurang(a: &Fe, b: &Fe) -> Fe {
    let (hasil, pinjam) = fe_kurang_mentah(a, b);
    if pinjam {
        // hasil + p
        let mut out = [0u64; 4];
        let mut bawa = 0u128;
        for i in 0..4 {
            let s = hasil[i] as u128 + P[i] as u128 + bawa;
            out[i] = s as u64;
            bawa = s >> 64;
        }
        out
    } else {
        hasil
    }
}

fn fe_neg(a: &Fe) -> Fe {
    if *a == NOL { NOL } else { fe_kurang_mentah(&P, a).0 }
}

/// Lipat nilai 5 limb: lo (bit <255) + hi * 19, lalu normalisasi < p.
/// Masukan harus < 2^263 agar satu lipatan + pengurangan cukup; pemanggil
/// menjamin itu (lihat fe_kali).
fn fe_lipat(v: [u64; 5]) -> Fe {
    // hi = v >> 255 (maks ~2^8 untuk masukan kita setelah lipatan pertama,
    // tapi rumus umum di bawah benar untuk hi berapa pun < 2^64).
    let hi = (v[3] >> 63) | (v[4] << 1);
    let mut hasil = [v[0], v[1], v[2], v[3] & 0x7fffffffffffffff];
    // hasil += hi * 19
    let mut bawa = (hi as u128) * 19;
    for limb in hasil.iter_mut() {
        let s = *limb as u128 + (bawa as u64) as u128;
        *limb = s as u64;
        bawa = (bawa >> 64) + (s >> 64);
    }
    // Sisa bawa berarti nilai >= 2^256; lipat lagi (2^255 == 19):
    // kelebihan di atas bit 255 paling banyak beberapa satuan.
    let mut sisa = bawa as u64 + (hasil[3] >> 63) * 19;
    hasil[3] &= 0x7fffffffffffffff;
    while sisa > 0 {
        let tambah = fe_dari_u64(sisa);
        // tambah mentah lalu periksa >= p di bawah
        let mut b = 0u128;
        for i in 0..4 {
            let s = hasil[i] as u128 + tambah[i] as u128 + b;
            hasil[i] = s as u64;
            b = s >> 64;
        }
        sisa = (b as u64) * 38 + (hasil[3] >> 63) * 19;
        hasil[3] &= 0x7fffffffffffffff;
    }
    while fe_banding(&hasil, &P) != std::cmp::Ordering::Less {
        hasil = fe_kurang_mentah(&hasil, &P).0;
    }
    hasil
}

fn fe_kali(a: &Fe, b: &Fe) -> Fe {
    let mut prod = [0u64; 8];
    for i in 0..4 {
        let mut bawa = 0u128;
        for j in 0..4 {
            let s = prod[i + j] as u128
                + (a[i] as u128) * (b[j] as u128) + bawa;
            prod[i + j] = s as u64;
            bawa = s >> 64;
        }
        prod[i + 4] = bawa as u64;
    }
    // Lipat pertama: lo = prod mod 2^255, hi = prod >> 255 (< 2^255),
    // hasil = lo + hi*19 (< 2^260). Hitung hi*19 sebagai 5 limb.
    let mut hi = [0u64; 4];
    for i in 0..4 {
        hi[i] = (prod[i + 3] >> 63)
            | if i + 4 < 8 { prod[i + 4] << 1 } else { 0 };
    }
    let mut jumlah = [0u64; 5];
    jumlah[0] = prod[0];
    jumlah[1] = prod[1];
    jumlah[2] = prod[2];
    jumlah[3] = prod[3] & 0x7fffffffffffffff;
    let mut bawa = 0u128;
    for i in 0..4 {
        let s = jumlah[i] as u128 + (hi[i] as u128) * 19 + bawa;
        jumlah[i] = s as u64;
        bawa = s >> 64;
    }
    jumlah[4] = bawa as u64;
    fe_lipat(jumlah)
}

fn fe_pangkat(a: &Fe, eksponen: &Fe) -> Fe {
    let mut hasil = SATU;
    for i in (0..256).rev() {
        hasil = fe_kali(&hasil, &hasil);
        if (eksponen[i / 64] >> (i % 64)) & 1 == 1 {
            hasil = fe_kali(&hasil, a);
        }
    }
    hasil
}

fn fe_invers(a: &Fe) -> Fe {
    // p - 2
    fe_pangkat(a, &[0xffffffffffffffeb, 0xffffffffffffffff,
                    0xffffffffffffffff, 0x7fffffffffffffff])
}

fn fe_d() -> Fe {
    // d = -121665 / 121666 mod p
    fe_neg(&fe_kali(&fe_dari_u64(121665), &fe_invers(&fe_dari_u64(121666))))
}

fn fe_akar_minus_satu() -> Fe {
    // 2^((p-1)/4)
    fe_pangkat(&fe_dari_u64(2),
               &[0xfffffffffffffffb, 0xffffffffffffffff,
                 0xffffffffffffffff, 0x1fffffffffffffff])
}

// ---------- Titik kurva -x^2 + y^2 = 1 + d x^2 y^2 (afin) ----------

/// Titik koordinat extended (X, Y, Z, T) dengan x=X/Z, y=Y/Z, T=XY/Z.
/// Penambahan tanpa inversi medan (jauh lebih cepat dari afin).
#[derive(Clone, Copy, Debug)]
struct Titik { x: Fe, y: Fe, z: Fe, t: Fe }

impl PartialEq for Titik {
    fn eq(&self, lain: &Self) -> bool {
        fe_kali(&self.x, &lain.z) == fe_kali(&lain.x, &self.z)
            && fe_kali(&self.y, &lain.z) == fe_kali(&lain.y, &self.z)
    }
}

impl Titik {
    #[cfg(test)]
    fn afin(&self) -> (Fe, Fe) {
        let z_inv = fe_invers(&self.z);
        (fe_kali(&self.x, &z_inv), fe_kali(&self.y, &z_inv))
    }
}

fn titik_identitas() -> Titik {
    Titik { x: NOL, y: SATU, z: SATU, t: NOL }
}

fn titik_tambah(p: &Titik, q: &Titik, d: &Fe) -> Titik {
    // Rumus extended a=-1 (Hisil dkk.).
    let a = fe_kali(&fe_kurang(&p.y, &p.x), &fe_kurang(&q.y, &q.x));
    let b = fe_kali(&fe_tambah(&p.y, &p.x), &fe_tambah(&q.y, &q.x));
    let c = fe_kali(&fe_tambah(d, d), &fe_kali(&p.t, &q.t));
    let dd = fe_kali(&fe_tambah(&p.z, &p.z), &q.z);
    let e = fe_kurang(&b, &a);
    let f = fe_kurang(&dd, &c);
    let g = fe_tambah(&dd, &c);
    let h = fe_tambah(&b, &a);
    Titik {
        x: fe_kali(&e, &f),
        y: fe_kali(&g, &h),
        t: fe_kali(&e, &h),
        z: fe_kali(&f, &g),
    }
}

/// Perkalian skalar little-endian (byte), double-and-add.
fn titik_kali_skalar(p: &Titik, skalar: &[u8], d: &Fe) -> Titik {
    let mut hasil = titik_identitas();
    let mut basis = *p;
    for byte in skalar {
        for bit in 0..8 {
            if (byte >> bit) & 1 == 1 {
                hasil = titik_tambah(&hasil, &basis, d);
            }
            basis = titik_tambah(&basis, &basis, d);
        }
    }
    hasil
}

fn fe_dari_bytes(bytes: &[u8; 32]) -> Fe {
    let mut fe = [0u64; 4];
    for i in 0..4 {
        fe[i] = u64::from_le_bytes(
            bytes[i * 8..i * 8 + 8].try_into().expect("8 byte"));
    }
    fe
}

fn fe_ke_bytes(fe: &Fe) -> [u8; 32] {
    let mut out = [0u8; 32];
    for i in 0..4 {
        out[i * 8..i * 8 + 8].copy_from_slice(&fe[i].to_le_bytes());
    }
    out
}

/// Dekompresi titik terenkode (y 255 bit + bit tanda x). None bila
/// encoding non-kanonik atau tidak ada x yang memenuhi persamaan kurva.
fn titik_dekompresi(enc: &[u8; 32], d: &Fe) -> Option<Titik> {
    let tanda_x = enc[31] >> 7;
    let mut y_bytes = *enc;
    y_bytes[31] &= 0x7f;
    let y = fe_dari_bytes(&y_bytes);
    if fe_banding(&y, &P) != std::cmp::Ordering::Less {
        return None; // y non-kanonik
    }
    let y2 = fe_kali(&y, &y);
    let u = fe_kurang(&y2, &SATU);                    // y^2 - 1
    let v = fe_tambah(&fe_kali(d, &y2), &SATU);       // d y^2 + 1
    // x = (u v^3) (u v^7)^((p-5)/8)
    let v2 = fe_kali(&v, &v);
    let v3 = fe_kali(&v2, &v);
    let v7 = fe_kali(&fe_kali(&v3, &v3), &v);
    let mut x = fe_kali(&fe_kali(&u, &v3),
        &fe_pangkat(&fe_kali(&u, &v7),
            &[0xfffffffffffffffd, 0xffffffffffffffff,
              0xffffffffffffffff, 0x0fffffffffffffff])); // (p-5)/8
    let vx2 = fe_kali(&v, &fe_kali(&x, &x));
    if vx2 == fe_neg(&u) {
        x = fe_kali(&x, &fe_akar_minus_satu());
    } else if vx2 != u {
        return None;
    }
    if x == NOL && tanda_x == 1 {
        return None;
    }
    if (x[0] & 1) as u8 != tanda_x {
        x = fe_neg(&x);
    }
    Some(Titik { t: fe_kali(&x, &y), x, y, z: SATU })
}

fn titik_basis(d: &Fe) -> Titik {
    // By = 4/5, Bx genap (bit tanda 0).
    let y = fe_kali(&fe_dari_u64(4), &fe_invers(&fe_dari_u64(5)));
    let mut enc = fe_ke_bytes(&y);
    enc[31] &= 0x7f;
    titik_dekompresi(&enc, d).expect("titik basis Ed25519 sah")
}

fn orde_kecil(p: &Titik, d: &Fe) -> bool {
    // [8]P == identitas untuk titik orde membagi 8.
    let mut hasil = *p;
    for _ in 0..3 {
        hasil = titik_tambah(&hasil, &hasil, d);
    }
    hasil == titik_identitas()
}

/// Orde grup L = 2^252 + 27742317777372353535851937790883648493.
const L_BYTES: [u8; 32] = [
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58,
    0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10,
];

/// Verifikasi Ed25519 mentah: public key 32 byte, signature 64 byte.
pub fn verifikasi_ed25519(public_key: &[u8; 32], pesan: &[u8],
                          signature: &[u8; 64]) -> bool {
    let d = fe_d();
    let Some(a) = titik_dekompresi(public_key, &d) else { return false };
    let r_enc: [u8; 32] = signature[..32].try_into().expect("32 byte");
    let Some(r) = titik_dekompresi(&r_enc, &d) else { return false };
    let s = &signature[32..];
    // S < L (banding little-endian dari byte tertinggi).
    let mut s_kurang_l = false;
    for i in (0..32).rev() {
        if s[i] != L_BYTES[i] {
            s_kurang_l = s[i] < L_BYTES[i];
            break;
        }
    }
    if !s_kurang_l { return false; }
    if orde_kecil(&a, &d) || orde_kecil(&r, &d) { return false; }
    let mut bahan = Vec::with_capacity(64 + pesan.len());
    bahan.extend_from_slice(&r_enc);
    bahan.extend_from_slice(public_key);
    bahan.extend_from_slice(pesan);
    let h = sha512(&bahan);
    let kiri = titik_kali_skalar(&titik_basis(&d), s, &d);
    let kanan = titik_tambah(&r, &titik_kali_skalar(&a, &h, &d), &d);
    kiri == kanan
}

// ---------- Encoding kunci/tanda tangan gaya TS ----------

/// Dekode base64/base64url (padding opsional), batas masukan seperti TS.
pub fn dekode_base64url(teks: &str) -> Option<Vec<u8>> {
    if teks.is_empty() || teks.len() > 4096 { return None; }
    let bersih = teks.trim_end_matches('=');
    let mut hasil = Vec::with_capacity(bersih.len() * 3 / 4 + 3);
    let mut akumulator: u32 = 0;
    let mut bit = 0u32;
    for c in bersih.bytes() {
        let nilai = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        } as u32;
        akumulator = (akumulator << 6) | nilai;
        bit += 6;
        if bit >= 8 {
            bit -= 8;
            hasil.push((akumulator >> bit) as u8);
        }
    }
    Some(hasil)
}

/// Normalisasi publicKey perangkat ke raw 32 byte: base64url raw atau
/// PEM SPKI (prefix DER 302a300506032b6570032100).
pub fn kunci_publik_raw(public_key: &str) -> Option<[u8; 32]> {
    let bytes = if public_key.contains("BEGIN") {
        let badan: String = public_key.lines()
            .filter(|b| !b.contains("-----"))
            .collect::<Vec<_>>().join("");
        let der = dekode_base64url(&badan)?;
        const PREFIX: [u8; 12] =
            [0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00];
        if der.len() != 44 || der[..12] != PREFIX { return None; }
        der[12..].to_vec()
    } else {
        dekode_base64url(public_key.trim())?
    };
    bytes.try_into().ok()
}

/// deviceId TS: hex SHA-256 raw public key.
pub fn device_id_dari_kunci(public_key: &str) -> Option<String> {
    let raw = kunci_publik_raw(public_key)?;
    Some(sha256_hex(&raw))
}

fn normalisasi_meta(nilai: Option<&str>) -> String {
    nilai.unwrap_or_default().trim()
        .chars().map(|c| c.to_ascii_lowercase()).collect()
}

pub struct BahanTandaTangan<'a> {
    pub device_id: &'a str,
    pub client_id: &'a str,
    pub client_mode: &'a str,
    pub role: &'a str,
    pub scopes: &'a [String],
    pub signed_at_ms: u64,
    pub token: Option<&'a str>,
    pub nonce: &'a str,
    pub platform: Option<&'a str>,
    pub device_family: Option<&'a str>,
}

pub fn payload_v3(b: &BahanTandaTangan) -> String {
    format!("v3|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        b.device_id, b.client_id, b.client_mode, b.role,
        b.scopes.join(","), b.signed_at_ms, b.token.unwrap_or_default(),
        b.nonce, normalisasi_meta(b.platform),
        normalisasi_meta(b.device_family))
}

pub fn payload_v2(b: &BahanTandaTangan) -> String {
    format!("v2|{}|{}|{}|{}|{}|{}|{}|{}",
        b.device_id, b.client_id, b.client_mode, b.role,
        b.scopes.join(","), b.signed_at_ms, b.token.unwrap_or_default(),
        b.nonce)
}

/// Verifikasi tanda tangan connect perangkat; kembalikan versi payload
/// yang cocok ("v3" didahulukan seperti TS) atau None.
pub fn verifikasi_tanda_tangan_perangkat(
    public_key: &str, signature_base64url: &str, bahan: &BahanTandaTangan,
) -> Option<&'static str> {
    let raw = kunci_publik_raw(public_key)?;
    let sig_bytes = dekode_base64url(signature_base64url.trim())?;
    let signature: [u8; 64] = sig_bytes.try_into().ok()?;
    if verifikasi_ed25519(&raw, payload_v3(bahan).as_bytes(), &signature) {
        return Some("v3");
    }
    if verifikasi_ed25519(&raw, payload_v2(bahan).as_bytes(), &signature) {
        return Some("v2");
    }
    None
}

#[cfg(test)]
pub(crate) mod uji {
    //! Penandatangan Ed25519 hanya untuk tes (seed RFC 8032), supaya tes
    //! connect bisa membuat tanda tangan sah tanpa kunci rahasia nyata.
    use super::*;

    fn skalar_mod_l(nilai: &[u8; 64]) -> [u8; 32] {
        // Reduksi mod L lewat pengurangan berulang bit demi bit.
        let mut sisa = [0u8; 32];
        for i in (0..512).rev() {
            // sisa <<= 1; sisa |= bit i
            let mut bawa = (nilai[i / 8] >> (i % 8)) & 1;
            for byte in sisa.iter_mut() {
                let baru = (*byte << 1) | bawa;
                bawa = *byte >> 7;
                *byte = baru;
            }
            // bila sisa >= L: sisa -= L
            let mut kurang = false;
            for j in (0..32).rev() {
                if sisa[j] != L_BYTES[j] {
                    kurang = sisa[j] < L_BYTES[j];
                    break;
                }
            }
            if !kurang {
                let mut pinjam = 0i16;
                for j in 0..32 {
                    let v = sisa[j] as i16 - L_BYTES[j] as i16 - pinjam;
                    if v < 0 { sisa[j] = (v + 256) as u8; pinjam = 1; }
                    else { sisa[j] = v as u8; pinjam = 0; }
                }
            }
        }
        sisa
    }

    fn tambah_skalar(a: &[u8; 32], b: &[u8; 32]) -> [u8; 32] {
        let mut bahan = [0u8; 64];
        let mut bawa = 0u16;
        for i in 0..32 {
            let s = a[i] as u16 + b[i] as u16 + bawa;
            bahan[i] = s as u8;
            bawa = s >> 8;
        }
        bahan[32] = bawa as u8;
        skalar_mod_l(&bahan)
    }

    fn kali_skalar_mod_l(a: &[u8; 32], b: &[u8; 64]) -> [u8; 32] {
        // a * (b mod L) lewat double-and-add mod L.
        let b = skalar_mod_l(b);
        let mut hasil = [0u8; 32];
        let mut basis = *a;
        for i in 0..256 {
            if (b[i / 8] >> (i % 8)) & 1 == 1 {
                hasil = tambah_skalar(&hasil, &basis);
            }
            basis = tambah_skalar(&basis, &basis);
        }
        hasil
    }

    fn enkode_titik(p: &Titik) -> [u8; 32] {
        let (x, y) = p.afin();
        let mut enc = fe_ke_bytes(&y);
        if x[0] & 1 == 1 { enc[31] |= 0x80; }
        enc
    }

    /// (publicKey raw, signature) untuk seed 32 byte + pesan.
    pub fn tandatangani(seed: &[u8; 32], pesan: &[u8]) -> ([u8; 32], [u8; 64]) {
        let d = fe_d();
        let h = sha512(seed);
        let mut a_bytes = [0u8; 32];
        a_bytes.copy_from_slice(&h[..32]);
        a_bytes[0] &= 248;
        a_bytes[31] &= 63;
        a_bytes[31] |= 64;
        let publik = enkode_titik(
            &titik_kali_skalar(&titik_basis(&d), &a_bytes, &d));
        let mut bahan_r = h[32..].to_vec();
        bahan_r.extend_from_slice(pesan);
        let r = skalar_mod_l(&sha512(&bahan_r));
        let r_enc = enkode_titik(&titik_kali_skalar(&titik_basis(&d), &r, &d));
        let mut bahan_k = r_enc.to_vec();
        bahan_k.extend_from_slice(&publik);
        bahan_k.extend_from_slice(pesan);
        let k = sha512(&bahan_k);
        // S = r + k*a (mod L); a direduksi mod L dulu.
        let mut a64 = [0u8; 64];
        a64[..32].copy_from_slice(&a_bytes);
        let a_mod = skalar_mod_l(&a64);
        let s = tambah_skalar(&r, &kali_skalar_mod_l(&a_mod, &k));
        let mut signature = [0u8; 64];
        signature[..32].copy_from_slice(&r_enc);
        signature[32..].copy_from_slice(&s);
        (publik, signature)
    }

    /// Objek params.device bertanda tangan sah untuk tes connect.
    /// Mengembalikan (deviceId, device JSON).
    pub fn perangkat(seed: &[u8; 32], client_id: &str, client_mode: &str,
                     role: &str, scopes: &[String], token: Option<&str>,
                     nonce: &str, platform: Option<&str>,
                     device_family: Option<&str>)
        -> (String, serde_json::Value) {
        let signed_at = crate::registry::sekarang_ms();
        let (publik, _) = tandatangani(seed, b"");
        let device_id = sha256_hex(&publik);
        let bahan = BahanTandaTangan {
            device_id: &device_id, client_id, client_mode, role,
            scopes, signed_at_ms: signed_at, token, nonce,
            platform, device_family,
        };
        let (_, signature) =
            tandatangani(seed, payload_v3(&bahan).as_bytes());
        (device_id.clone(), serde_json::json!({
            "id": device_id,
            "publicKey": crate::registry::base64url(&publik),
            "signature": crate::registry::base64url(&signature),
            "signedAt": signed_at,
            "nonce": nonce,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex_bytes(teks: &str) -> Vec<u8> {
        (0..teks.len()).step_by(2)
            .map(|i| u8::from_str_radix(&teks[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn sha512_vektor_dikenal() {
        // FIPS 180-4: SHA-512("abc").
        let hasil = sha512(b"abc");
        let hex: String = hasil.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f");
        assert_eq!(sha512(b"")[0], 0xcf);
    }

    #[test]
    fn ed25519_vektor_rfc8032() {
        // RFC 8032 TEST 1 (pesan kosong).
        let kasus: [(&str, &[u8], &str); 1] = [
            ("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
             b"",
             "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"),
        ];
        let (pub_hex, pesan, sig_hex) = &kasus[0];
        let publik: [u8; 32] = hex_bytes(pub_hex).try_into().unwrap();
        let signature: [u8; 64] = hex_bytes(sig_hex).try_into().unwrap();
        assert!(verifikasi_ed25519(&publik, pesan, &signature));
        // Pesan diubah / tanda tangan diubah / kunci lain: ditolak.
        assert!(!verifikasi_ed25519(&publik, b"x", &signature));
        let mut rusak = signature;
        rusak[10] ^= 1;
        assert!(!verifikasi_ed25519(&publik, pesan, &rusak));
        let mut s_besar = signature;
        s_besar[63] = 0xff; // S >= L
        assert!(!verifikasi_ed25519(&publik, pesan, &s_besar));
        assert!(!verifikasi_ed25519(&[0u8; 32], pesan, &signature));
    }

    #[test]
    fn tandatangan_tes_bolak_balik_dan_payload_perangkat() {
        // Seed RFC 8032 TEST 1 menghasilkan public key yang sama.
        let seed: [u8; 32] = hex_bytes(
            "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")
            .try_into().unwrap();
        let (publik, signature) = uji::tandatangani(&seed, b"");
        assert_eq!(publik, hex_bytes(
            "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")
            .as_slice());
        assert!(verifikasi_ed25519(&publik, b"", &signature));

        // Payload v3/v2 persis format TS.
        let scopes = vec!["operator.read".to_string(), "operator.write".into()];
        let bahan = BahanTandaTangan {
            device_id: "dev1", client_id: "ui", client_mode: "ui",
            role: "operator", scopes: &scopes, signed_at_ms: 123,
            token: Some("tok"), nonce: "nonce-1",
            platform: Some(" Web "), device_family: Some("Browser"),
        };
        assert_eq!(payload_v3(&bahan),
            "v3|dev1|ui|ui|operator|operator.read,operator.write|123|tok|nonce-1|web|browser");
        assert_eq!(payload_v2(&bahan),
            "v2|dev1|ui|ui|operator|operator.read,operator.write|123|tok|nonce-1");

        let pub_b64 = crate::registry::base64url(&publik);
        let (_, sig3) = uji::tandatangani(&seed, payload_v3(&bahan).as_bytes());
        assert_eq!(verifikasi_tanda_tangan_perangkat(
            &pub_b64, &crate::registry::base64url(&sig3), &bahan), Some("v3"));
        let (_, sig2) = uji::tandatangani(&seed, payload_v2(&bahan).as_bytes());
        assert_eq!(verifikasi_tanda_tangan_perangkat(
            &pub_b64, &crate::registry::base64url(&sig2), &bahan), Some("v2"));
        // Nonce lain -> tanda tangan tidak berlaku.
        let bahan_lain = BahanTandaTangan { nonce: "nonce-2", ..bahan };
        assert_eq!(verifikasi_tanda_tangan_perangkat(
            &pub_b64, &crate::registry::base64url(&sig3), &bahan_lain), None);
        // deviceId = sha256 raw.
        assert_eq!(device_id_dari_kunci(&pub_b64).unwrap(),
                   sha256_hex(&publik));
        assert!(kunci_publik_raw("bukan-base64!!").is_none());
    }
}

fn main() {
    // Versi biner mengikuti tag rilis, bukan hanya Cargo.toml yang bisa
    // tertinggal saat tag dibuat. Prioritas: MONCLAW_VERSION (diset workflow
    // dari inputs.tag), lalu GITHUB_REF_NAME bila berbentuk vX.Y.Z (tag push),
    // terakhir CARGO_PKG_VERSION untuk build lokal.
    println!("cargo:rerun-if-env-changed=MONCLAW_VERSION");
    println!("cargo:rerun-if-env-changed=GITHUB_REF_NAME");
    let dari_env = std::env::var("MONCLAW_VERSION").ok()
        .or_else(|| std::env::var("GITHUB_REF_NAME").ok());
    let versi = dari_env
        .map(|v| v.trim().trim_start_matches('v').to_string())
        .filter(|v| {
            let bagian: Vec<&str> = v.split('.').collect();
            bagian.len() == 3 && bagian.iter().all(|b| !b.is_empty() && b.chars().all(|c| c.is_ascii_digit()))
        })
        .unwrap_or_else(|| std::env::var("CARGO_PKG_VERSION").unwrap());
    println!("cargo:rustc-env=MONCLAW_VERSION={versi}");
}

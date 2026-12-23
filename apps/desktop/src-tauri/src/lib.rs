//! Sisi Rust MonClaw Desktop (scaffolding Tauri v2, belum dibangun).
//!
//! UI membuka WebSocket ke gateway sendiri; command di sini hanya
//! memberi URL bawaan dan pratinjau frame connect dari crate bersama
//! `monclaw-client`, supaya bentuk protokol punya satu sumber.
//! Token tidak diterima/dikembalikan command mana pun.

use monclaw_client::{ClientInfo, ConnectParams, GatewayUrl, DEFAULT_GATEWAY_URL};

#[tauri::command]
fn gateway_default_url() -> String {
    DEFAULT_GATEWAY_URL.to_string()
}

/// Validasi + normalisasi URL dari UI; galat dikembalikan apa adanya.
#[tauri::command]
fn gateway_normalize_url(raw: String) -> Result<String, String> {
    GatewayUrl::parse(&raw).map(|u| u.ws_url())
}

/// Frame connect tanpa auth, untuk diagnosis bentuk protokol saja.
#[tauri::command]
fn connect_frame_preview(platform: String) -> String {
    // Hanya platform yang dikenal gateway; nilai lain dinormalisasi.
    let platform = match platform.as_str() {
        "linux" | "macos" | "windows" => platform,
        _ => "linux".to_string(),
    };
    let params = ConnectParams::operator(ClientInfo {
        id: "monclaw-desktop".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        platform,
        mode: "ui".into(),
        display_name: Some("MonClaw Desktop".into()),
    });
    params.to_frame("connect-preview").to_json_string()
}

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            gateway_default_url,
            gateway_normalize_url,
            connect_frame_preview
        ])
        .run(tauri::generate_context!())
        .expect("gagal menjalankan MonClaw Desktop");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_bawaan_dan_normalisasi() {
        assert_eq!(gateway_default_url(), "ws://127.0.0.1:18789/");
        assert_eq!(
            gateway_normalize_url("localhost".into()).unwrap(),
            "ws://localhost:18789/"
        );
        assert!(gateway_normalize_url("ws://host/?token=x".into()).is_err());
    }

    #[test]
    fn pratinjau_connect_tanpa_token() {
        let frame = connect_frame_preview("linux".into());
        assert!(frame.contains("\"method\":\"connect\""), "{frame}");
        assert!(!frame.contains("auth"), "pratinjau tidak boleh memuat auth: {frame}");
    }
}

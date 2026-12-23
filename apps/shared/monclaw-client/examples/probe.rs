//! Probe gateway lokal: handshake + health (+ chat.send opsional).
//!
//!   cargo run --offline --features ws --example probe -- [url]
//!   MONCLAW_GATEWAY_TOKEN=... cargo run --offline --features ws \
//!       --example probe -- ws://127.0.0.1:18789/ --chat "halo"
//!
//! Token hanya dari env, tidak pernah dicetak. ws:// saja (tanpa TLS).
use monclaw_client::{
    idempotency_key, ChatState, ClientInfo, ConnectParams, GatewayClient, GatewayUrl,
    WsTransport, MAIN_SESSION_KEY,
};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut url_raw = monclaw_client::DEFAULT_GATEWAY_URL.to_string();
    let mut chat: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--chat" => {
                i += 1;
                chat = args.get(i).cloned();
                if chat.is_none() {
                    eprintln!("--chat butuh pesan");
                    std::process::exit(2);
                }
            }
            "--help" | "-h" => {
                println!("penggunaan: probe [url] [--chat <pesan>]  (token via MONCLAW_GATEWAY_TOKEN)");
                return;
            }
            lain => url_raw = lain.to_string(),
        }
        i += 1;
    }
    let url = match GatewayUrl::parse(&url_raw) {
        Ok(u) => u,
        Err(e) => {
            eprintln!("URL tidak valid: {e}");
            std::process::exit(2);
        }
    };
    if url.needs_plaintext_warning() {
        eprintln!("PERINGATAN: ws:// non-loopback, token/pesan jalan plaintext");
    }
    let mut transport = match WsTransport::connect(&url) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e} (gateway jalan? coba: monclaw gateway)");
            std::process::exit(1);
        }
    };
    let _ = transport.set_read_timeout(Some(Duration::from_secs(30)));
    let mut client = GatewayClient::new(transport);
    let mut params = ConnectParams::operator(ClientInfo {
        id: "monclaw-probe".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        platform: std::env::consts::OS.into(),
        mode: "ui".into(),
        display_name: Some("MonClaw Probe".into()),
    });
    if let Ok(token) = std::env::var("MONCLAW_GATEWAY_TOKEN") {
        if !token.is_empty() {
            params.auth_token = Some(token);
        }
    }
    if let Err(e) = client.handshake(&params) {
        eprintln!("handshake gagal: {e}");
        std::process::exit(1);
    }
    let hello = client.hello.as_ref().expect("hello sesudah handshake");
    println!(
        "hello-ok protocol={} server={} metode={} event={} tick={:?}ms",
        hello.protocol,
        hello.server_version.as_deref().unwrap_or("?"),
        hello.methods.len(),
        hello.events.len(),
        hello.tick_interval_ms
    );
    match client.health() {
        Ok(h) => println!("health: {h}"),
        Err(e) => {
            eprintln!("health gagal: {e}");
            std::process::exit(1);
        }
    }
    if let Some(pesan) = chat {
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let key = idempotency_key("probe", 1, now_ms);
        match client.chat_send(MAIN_SESSION_KEY, &pesan, &key) {
            Ok(r) => println!("chat.send diterima: {r}"),
            Err(e) => {
                eprintln!("chat.send gagal: {e}");
                std::process::exit(1);
            }
        }
        loop {
            match client.next_chat_event() {
                Ok(ev) => match ev.state {
                    ChatState::Delta => print!("{}", ev.delta_text.as_deref().unwrap_or("")),
                    ChatState::Final => {
                        println!("\nfinal: {}", ev.final_text.as_deref().unwrap_or(""));
                        break;
                    }
                    ChatState::Error => {
                        eprintln!("\nchat error: {}", ev.error_message.as_deref().unwrap_or("?"));
                        std::process::exit(1);
                    }
                    ChatState::Lain => {}
                },
                Err(e) => {
                    eprintln!("\nmenunggu event chat gagal: {e}");
                    std::process::exit(1);
                }
            }
        }
    }
}

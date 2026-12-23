//! TUI chat MonClaw: panel kepala, gelembung pengguna, jawaban asisten
//! ter-render markdown, spinner saat model berpikir, bilah status, dan
//! perintah slash — meniru susunan TUI OpenClaw (chat-log + composer +
//! status summary), bukan sekadar prompt `> ` polos.

use crate::ui;
use monclaw_agent::{dengan_memori, Agen};
use monclaw_core::*;
use std::io::{BufRead, IsTerminal, Write};
use std::path::Path;

pub fn jalankan(
    config: &Config,
    state: &Path,
    id_sesi: &str,
    agen: &Agen,
    memori: &Memori,
    sesi: &mut Sesi,
) -> Hasil<()> {
    let tty = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    if tty {
        ui::banner("agen AI pribadi — ketik pesan, /help untuk bantuan");
        let workspace = config.agents.workspace.clone()
            .unwrap_or_else(|| state.join("workspace").display().to_string());
        ui::panel("Sesi", &[
            format!("Model     {}", config.agents.model),
            format!("Sesi      {id_sesi}"),
            format!("Workspace {workspace}"),
        ]);
        if config.agents.model.starts_with("mock/") {
            ui::petunjuk("Model mock (tes tanpa API key). Jalankan `monclaw setup` untuk provider asli.");
        }
    }
    let stdin = std::io::stdin();
    loop {
        if tty { ui::bilah_status(&config.agents.model, id_sesi); }
        print!("{} ", ui::aksen("❯"));
        std::io::stdout().flush().ok();
        let mut baris = String::new();
        if stdin.lock().read_line(&mut baris).map_err(|e| e.to_string())? == 0 {
            if tty { println!("\n  {}", ui::redup("Sampai jumpa 🦀")); }
            break;
        }
        let baris = baris.trim();
        if baris.is_empty() { continue; }
        match baris {
            "/keluar" | "/exit" | "/quit" => {
                if tty { println!("  {}", ui::redup("Sampai jumpa 🦀")); }
                break;
            }
            "/help" | "/bantuan" => {
                ui::panel("Perintah", &[
                    "/help     bantuan ini".into(),
                    "/status   model, sesi, workspace".into(),
                    "/model    model aktif (ganti: monclaw models set <provider/model>)".into(),
                    "/bersih   bersihkan layar".into(),
                    "/setup    cara menjalankan wizard penyiapan".into(),
                    "/keluar   berhenti".into(),
                ]);
                continue;
            }
            "/status" => {
                ui::panel("Status", &[
                    format!("Model   {}", config.agents.model),
                    format!("Sesi    {id_sesi}"),
                    format!("Pesan   {} di sesi ini", sesi.messages.len()),
                    format!("Gateway http://{}:{}", config.gateway.host, config.gateway.port),
                ]);
                continue;
            }
            "/model" => { ui::info(&format!("Model aktif: {}", config.agents.model)); continue; }
            "/bersih" | "/clear" => { print!("\x1b[2J\x1b[H"); std::io::stdout().flush().ok(); continue; }
            "/setup" => {
                ui::info("Jalankan di terminal lain: monclaw setup  (wizard provider + API key)");
                continue;
            }
            lain if lain.starts_with('/') => {
                println!("  {}", ui::galat(&format!("Perintah tidak dikenal: {lain} — coba /help")));
                continue;
            }
            _ => {}
        }
        if tty { ui::gelembung_pengguna(baris); }
        let masukan = dengan_memori(memori, baris);
        // Spinner selama model berpikir; jawaban di-stream lalu di-render
        // utuh sebagai markdown agar tidak monoton teks mentah.
        let spinner = if tty { Some(ui::Spinner::mulai("MonClaw berpikir…")) } else { None };
        let hasil = agen.putaran(sesi, &masukan);
        if let Some(s) = spinner { s.berhenti(); }
        match hasil {
            Ok(h) => {
                sesi.simpan(state)?;
                if tty {
                    ui::kepala_asisten();
                    ui::render_markdown(&h.jawaban);
                } else {
                    println!("{}", h.jawaban);
                }
            }
            Err(e) => {
                if tty { ui::panel("Galat", &[e.clone(), "Cek: monclaw doctor".into()]); }
                else { eprintln!("Error: {e}"); }
            }
        }
    }
    Ok(())
}

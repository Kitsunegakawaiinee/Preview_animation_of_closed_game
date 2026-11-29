mod app;
mod assets;
mod audio;
mod data;
mod indexcheck;
mod server;
mod spine;

use app::MoeGalleryApp;
use server::{launch_app_window, start_loopback_server};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;

/// Prints without panicking when the output pipe is closed (e.g. `... | head`).
fn say(text: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{}", text);
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();

    // -----------------------------------------------------------------------
    // Index check:  --check-index  (see indexcheck.rs)
    // -----------------------------------------------------------------------
    if args.iter().any(|a| a == "--check-index") {
        let (base, root_log) = assets::resolve_base_dir();
        for l in &root_log {
            say(l);
        }
        let (report, code) = indexcheck::check_index(&base);
        say(&report);
        if code != 0 {
            std::process::exit(code);
        }
        return Ok(());
    }

    // -----------------------------------------------------------------------
    // Mode B: Embedded server + Chromium app window (only with --server / --web)
    // -----------------------------------------------------------------------
    if args.iter().any(|a| a == "--server" || a == "--web" || a == "--server-only") {
        println!("============================================================");
        println!("  Attack on Moe H — Gallery (Web Server Mode)              ");
        println!("============================================================");

        let cur_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let is_running = Arc::new(AtomicBool::new(true));

        let port = start_loopback_server(cur_dir, is_running.clone());
        let app_url = format!("http://127.0.0.1:{}/gallery2.html", port);

        println!("[INFO] Internal server running on port {}", port);
        println!("[INFO] Launching: {}", app_url);

        if args.iter().any(|a| a == "--server-only") {
            println!("[INFO] Server-only mode. Press Ctrl+C to quit.");
            while is_running.load(Ordering::Relaxed) {
                thread::sleep(std::time::Duration::from_millis(500));
            }
            return Ok(());
        }

        if let Some(mut child) = launch_app_window(&app_url) {
            println!("[INFO] Window opened. Close it to exit.");
            let _ = child.wait();
            println!("[INFO] Window closed. Shutting down.");
        } else {
            println!("[WARN] No browser launcher found.");
            println!("[INFO] Open manually: {}", app_url);
            println!("[INFO] Press Ctrl+C to exit.");
            while is_running.load(Ordering::Relaxed) {
                thread::sleep(std::time::Duration::from_millis(500));
            }
        }

        is_running.store(false, Ordering::Relaxed);
        return Ok(());
    }

    // -----------------------------------------------------------------------
    // Mode A: Native Rust desktop app (Default — no server needed!)
    // -----------------------------------------------------------------------
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Attack on Moe H — Gallery")
            .with_inner_size([1280.0, 760.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Moe Gallery Rust",
        options,
        Box::new(|cc| Ok(Box::new(MoeGalleryApp::new(cc)))),
    )
    .map_err(|e| format!("{:?}", e))?;

    Ok(())
}

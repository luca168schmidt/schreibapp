//! Einstiegspunkt der Schreibapp.

// Unter Windows im Release-Build kein Konsolenfenster öffnen.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod assoc;
mod buttons;
mod canvas;
mod color_ui;
mod docfile;
mod filelock;
mod gpl;
mod images;
mod instance;
mod latency;
mod library;
mod library_pins;
mod menu_ui;
mod pages_ui;
mod pdf_view;
mod pen_lines;
mod press;
mod settings;
mod shortcuts;
mod storage;
mod theme;
mod toolbar;
mod toolbar_fold;
mod toolbar_profiles;
mod touch_actions;

use egui_wgpu::wgpu;

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                tracing_subscriber::EnvFilter::new("info,wgpu_core=warn,wgpu_hal=warn")
            }),
        )
        .init();

    let open_paths = instance::paths_from_args(std::env::args_os());
    // Nur eine Instanz: läuft die App schon, bekommt sie die Dateien und wir enden.
    let instance = match library::recovery_dir()
        .as_deref()
        .and_then(std::path::Path::parent)
    {
        Some(dir) if std::env::var_os("SCHREIBAPP_MEHRFACH").is_none() => {
            match instance::start(dir, &open_paths) {
                instance::Start::Forwarded => {
                    tracing::info!("An die laufende Schreibapp übergeben");
                    return Ok(());
                }
                instance::Start::Primary(i) => Some(i),
                instance::Start::Standalone => None,
            }
        }
        _ => None,
    };

    let mut wgpu_options = egui_wgpu::WgpuConfiguration::default();
    // Geringe Latenz: kein Warten auf VSync, höchstens ein Frame in der Warteschlange.
    // Für Latenz-Messungen per Umgebungsvariable umschaltbar.
    wgpu_options.surface.present_mode = match std::env::var("SCHREIBAPP_PRESENT").as_deref() {
        Ok("fifo") => wgpu::PresentMode::Fifo,
        Ok("mailbox") => wgpu::PresentMode::Mailbox,
        Ok("immediate") => wgpu::PresentMode::Immediate,
        Ok("autovsync") => wgpu::PresentMode::AutoVsync,
        _ => wgpu::PresentMode::AutoNoVsync,
    };
    wgpu_options.surface.desired_maximum_frame_latency = Some(1);
    tracing::info!(present_mode = ?wgpu_options.surface.present_mode, "Darstellung");

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Schreibapp")
            .with_inner_size([1200.0, 850.0])
            .with_min_inner_size([480.0, 360.0]),
        multisampling: u16::try_from(ink_render::MSAA_SAMPLES).unwrap_or(4),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options,
        ..Default::default()
    };

    eframe::run_native(
        "Schreibapp",
        options,
        Box::new(move |cc| Ok(Box::new(app::SchreibApp::new(cc, open_paths, instance)))),
    )
    .map_err(|e| anyhow::anyhow!("Fenster konnte nicht gestartet werden: {e}"))
}

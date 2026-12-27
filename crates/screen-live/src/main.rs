//! Screen Live : regarde en direct un écran ou une zone de l'écran, et reconnaît les cartes à jouer visibles.

// Pas de console derrière la fenêtre, sauf en mode développement.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod advice;
mod analyze;
mod app;
mod blackjack;
mod capture;
mod detection;
mod lang;
mod launch;
mod platform;
mod settings;
mod sound;
mod strategy;
mod ui;

use eframe::egui;
use settings::WindowPlacement;

fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let mut settings = settings::Settings::load();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--bench-capture") {
        let report = analyze::bench_capture(30)?;
        #[expect(clippy::print_stdout, reason = "sortie voulue du mode --bench-capture")]
        {
            println!("{report}");
        }
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--analyze") {
        let path = args
            .get(i + 1)
            .ok_or_else(|| anyhow::anyhow!("--analyze attend un fichier image"))?;
        let precise = args.iter().any(|a| a == "--precise");
        let pips = !args.iter().any(|a| a == "--no-pips");
        let gpu = args.iter().any(|a| a == "--gpu");
        let report = analyze::analyze(path.as_ref(), precise, pips, gpu, settings.onnxruntime.as_deref())?;
        // Sortie du mode ligne de commande : le rapport JSON, rien d'autre.
        #[expect(clippy::print_stdout, reason = "sortie voulue du mode --analyze")]
        {
            println!("{report}");
        }
        return Ok(());
    }
    let launch = launch::Launch::from_args(&args)?;
    launch
        .lang
        .or(settings.language)
        .unwrap_or_else(lang::Lang::of_system)
        .select();
    let monitors =
        screen_capture::ScreenSource::monitors(&mut screen_capture::SystemScreen::new()).unwrap_or_default();
    settings.window = settings.window.filter(|w| w.is_visible_on(&monitors));
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Screen Live")
        .with_min_inner_size(WindowPlacement::MIN_SIZE)
        .with_inner_size(WindowPlacement::DEFAULT_SIZE);
    if let Some(w) = settings.window {
        viewport = viewport
            .with_position([w.x, w.y])
            .with_inner_size([w.width, w.height]);
    }
    if let Some(size) = launch.size {
        viewport = viewport.with_inner_size(size);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Screen Live",
        options,
        Box::new(move |cc| Ok(Box::new(app::ScreenLiveApp::new(cc, settings, launch)))),
    )
    .map_err(|e| anyhow::anyhow!("l'interface ne démarre pas : {e}"))
}

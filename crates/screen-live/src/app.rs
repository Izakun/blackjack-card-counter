//! L'application : état, synchronisation des threads avec les réglages, et assemblage de l'interface.

use std::time::{Duration, Instant};

use eframe::egui;
use screen_capture::{Monitor, Region, ScreenSource};

use crate::advice::MAX_SLOTS;
use crate::blackjack::{SharedCounter, ShoeCounter};
use crate::capture::{CaptureConfig, CaptureWorker, Frame};
use crate::detection::{Detection, DetectionConfig, DetectionState, DetectionWorker};
use crate::lang::{self, capture_error, fill, tr};
use crate::launch::Launch;
use crate::platform::{self, NativeWindow, ZoneFrame};
use crate::settings::{Settings, Source, WindowPlacement};
use crate::sound;
use crate::strategy::Trainer;

/// Délai avant d'enregistrer des réglages modifiés (un curseur qu'on fait glisser change à chaque image).
const SAVE_DELAY: Duration = Duration::from_millis(800);
/// Durée d'affichage d'un message dans la barre d'état.
const TOAST: Duration = Duration::from_secs(4);

/// Images par seconde de la zone du croupier : elle n'est montrée qu'en vignette.
const DEALER_FPS: u32 = 8;

/// Tracé d'une zone sur l'aperçu, en cours.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Tracing {
    /// Point de départ du glisser, sur le bureau.
    pub(crate) start: Option<(i32, i32)>,
    /// La zone tracée est celle du croupier, pas la source.
    pub(crate) dealer: bool,
}

/// L'application Screen Live.
pub(crate) struct ScreenLiveApp {
    pub(crate) settings: Settings,
    saved: Settings,
    changed_at: Option<Instant>,
    pub(crate) monitors: Vec<Monitor>,
    pub(crate) capture: CaptureWorker,
    pub(crate) detection: DetectionWorker,
    /// Capture et reconnaissance de la zone du croupier.
    pub(crate) dealer_capture: CaptureWorker,
    pub(crate) dealer_detection: DetectionWorker,
    /// Comptage des cartes du sabot.
    pub(crate) counter: SharedCounter,
    /// Entraînement à la stratégie de base.
    pub(crate) trainer: Trainer,
    pub(crate) paused: bool,
    pub(crate) fullscreen: bool,
    /// Tracé de zone en cours.
    pub(crate) tracing: Option<Tracing>,
    /// Places de la table déjà indiquées, pendant qu'on les place.
    pub(crate) placing: Option<Vec<(i32, i32)>>,
    /// Texture de l'aperçu et numéro de l'image qu'elle montre.
    pub(crate) texture: Option<(egui::TextureHandle, u64)>,
    /// Même chose pour la zone du croupier.
    pub(crate) dealer_texture: Option<(egui::TextureHandle, u64)>,
    /// Nom saisi dans le menu des tables.
    pub(crate) table_name: String,
    toast: Option<(String, Instant)>,
    window: Option<NativeWindow>,
    zone_frame: Option<ZoneFrame>,
    dealer_frame: Option<ZoneFrame>,
    applied_on_top: Option<bool>,
    applied_hidden: Option<bool>,
    launch: Launch,
    /// Capture de la fenêtre demandée (`--screenshot`).
    screenshot_requested: bool,
    started: Instant,
}

impl std::fmt::Debug for ScreenLiveApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScreenLiveApp")
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

impl ScreenLiveApp {
    /// Crée l'appli et démarre les threads de capture et de reconnaissance.
    pub(crate) fn new(cc: &eframe::CreationContext<'_>, settings: Settings, launch: Launch) -> Self {
        crate::ui::theme::apply(&cc.egui_ctx);
        let (monitors, problem) = match launch.open_source().monitors() {
            Ok(monitors) => (monitors, None),
            Err(e) => {
                log::error!("écrans introuvables : {e}");
                (
                    Vec::new(),
                    Some(fill(tr().screens_missing, &[&capture_error(&e)])),
                )
            }
        };
        // Une capture et une reconnaissance pour la source, les mêmes pour la zone du croupier.
        let counter = SharedCounter::default();
        let watch = |count: fn(&mut ShoeCounter, &Detection)| {
            let (ctx, launch) = (cc.egui_ctx.clone(), launch.clone());
            let capture = CaptureWorker::start(
                CaptureConfig {
                    region: None,
                    fps: settings.fps,
                    paused: false,
                },
                move || launch.open_source(),
                move || ctx.request_repaint(),
            );
            let (ctx, counter) = (cc.egui_ctx.clone(), counter.clone());
            let detection = DetectionWorker::start(capture.frames(), move |seen| {
                if let Some(seen) = seen {
                    let hot = {
                        let mut counter = counter.lock();
                        count(&mut counter, seen);
                        counter.turns_hot(Instant::now())
                    };
                    if hot {
                        sound::play_hot();
                        // La fenêtre peut être derrière les autres : elle clignote dans la barre des tâches.
                        ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                            egui::UserAttentionType::Informational,
                        ));
                    }
                }
                ctx.request_repaint();
            });
            (capture, detection)
        };
        let (capture, detection) = watch(ShoeCounter::table);
        let (dealer_capture, dealer_detection) = watch(ShoeCounter::dealer);
        let mut app = Self {
            saved: settings.clone(),
            settings,
            changed_at: None,
            monitors,
            capture,
            detection,
            dealer_capture,
            dealer_detection,
            counter,
            trainer: Trainer::default(),
            paused: false,
            fullscreen: false,
            tracing: None,
            placing: None,
            texture: None,
            dealer_texture: None,
            table_name: String::new(),
            toast: problem.map(|message| (message, Instant::now())),
            window: NativeWindow::of(cc),
            zone_frame: None,
            dealer_frame: None,
            applied_on_top: None,
            applied_hidden: None,
            launch,
            screenshot_requested: false,
            started: Instant::now(),
        };
        if app.launch.image.is_some() {
            // Démonstration : on regarde l'image entière, cartes reconnues.
            app.settings.source = app.monitors.first().map(|m| Source::Monitor { id: m.id });
            app.settings.detect_cards = true;
        }
        if app.settings.source.is_none() {
            app.settings.source = app.primary_monitor().map(|m| Source::Monitor { id: m.id });
        }
        app
    }

    pub(crate) fn primary_monitor(&self) -> Option<&Monitor> {
        self.monitors
            .iter()
            .find(|m| m.primary)
            .or_else(|| self.monitors.first())
    }

    /// Relit la liste des écrans (écran branché ou débranché).
    pub(crate) fn refresh_monitors(&mut self) {
        match self.launch.open_source().monitors() {
            Ok(monitors) => {
                self.monitors = monitors;
                self.notify(fill(tr().screens_found, &[&self.monitors.len()]));
            }
            Err(e) => self.notify(fill(tr().screens_missing, &[&capture_error(&e)])),
        }
    }

    /// Zone choisie dans les réglages, si elle existe encore.
    pub(crate) fn source_region(&self) -> Option<Region> {
        match self.settings.source? {
            Source::Zone => self.settings.zone,
            Source::Monitor { id } => self.monitors.iter().find(|m| m.id == id).map(|m| m.area),
        }
    }

    /// Zone à capturer : pendant un tracé, l'écran entier où il se fait.
    pub(crate) fn capture_region(&self) -> Option<Region> {
        let region = self.source_region();
        if let Some(tracing) = self.tracing {
            return self
                .settings
                .dealer_zone
                .filter(|_| tracing.dealer)
                .or(region)
                .and_then(|r| r.best_monitor(&self.monitors))
                .or(self.primary_monitor())
                .map(|m| m.area);
        }
        region
    }

    /// Change de source ; la reconnaissance repart de zéro.
    pub(crate) fn set_source(&mut self, source: Source) {
        if self.settings.source != Some(source) {
            self.settings.source = Some(source);
            self.detection.reset();
        }
    }

    /// Commence le tracé d'une zone sur l'aperçu : la source, ou la zone du croupier.
    pub(crate) fn start_tracing(&mut self, dealer: bool) {
        self.placing = None;
        self.tracing = Some(Tracing { start: None, dealer });
        let what = if dealer {
            tr().trace_dealer_hint
        } else {
            tr().trace_hint
        };
        self.notify(what.to_owned());
    }

    /// Termine le tracé : la zone devient la source, ou celle du croupier.
    pub(crate) fn finish_tracing(&mut self, zone: Region) {
        let dealer = self.tracing.take().is_some_and(|t| t.dealer);
        if zone.width < 10 || zone.height < 10 {
            self.notify(tr().zone_too_small.to_owned());
        } else if dealer {
            self.settings.dealer_zone = Some(zone);
            self.settings.detect_cards = true;
            self.dealer_detection.reset();
            self.notify(fill(tr().dealer_zone_saved, &[&lang::region(&zone)]));
        } else {
            self.settings.zone = Some(zone);
            self.set_source(Source::Zone);
            self.detection.reset();
            self.notify(fill(tr().zone_saved, &[&lang::region(&zone)]));
        }
    }

    /// Commence à indiquer les places de la table, par un clic sur chacune.
    pub(crate) fn start_placing(&mut self) {
        self.tracing = None;
        self.placing = Some(Vec::new());
    }

    /// Ajoute une place ; la dernière possible termine.
    pub(crate) fn place_slot(&mut self, at: (i32, i32)) {
        if let Some(slots) = &mut self.placing {
            slots.push(at);
            if slots.len() == MAX_SLOTS {
                self.finish_placing();
            }
        }
    }

    /// Garde les places indiquées ; sans aucune, les anciennes restent.
    pub(crate) fn finish_placing(&mut self) {
        let Some(slots) = self.placing.take().filter(|s| !s.is_empty()) else {
            return;
        };
        self.notify(fill(tr().slots_saved, &[&slots.len()]));
        self.settings.my_slot = self.settings.my_slot.filter(|&n| n <= slots.len());
        self.settings.slots = slots;
        self.settings.detect_cards = true;
    }

    /// Enregistre les zones et les places en cours sous le nom saisi.
    pub(crate) fn save_table(&mut self) {
        self.settings.save_table(&self.table_name);
        self.notify(fill(tr().table_saved, &[&self.table_name.trim()]));
    }

    /// Rappelle une table enregistrée. Si ce n'est pas celle qu'on regardait, le compte repart de zéro : c'est un autre
    /// sabot.
    pub(crate) fn use_table(&mut self, index: usize) {
        let Some(table) = self.settings.tables.get(index).cloned() else {
            return;
        };
        self.table_name.clone_from(&table.name);
        if self.settings.current_table() == Some(index) {
            return;
        }
        self.tracing = None;
        self.placing = None;
        self.settings.apply_table(table);
        self.settings.detect_cards = true;
        self.detection.reset();
        self.dealer_detection.reset();
        let mut counter = self.counter.lock();
        counter.forget_dealer_zone();
        counter.reset();
        drop(counter);
        let on_screen = self
            .source_region()
            .is_some_and(|r| r.best_monitor(&self.monitors).is_some());
        let text = if on_screen {
            tr().table_used
        } else {
            tr().table_unplugged
        };
        self.notify(fill(text, &[&self.table_name]));
    }

    /// Oublie la zone du croupier : ses cartes sont de nouveau lues sur la table.
    pub(crate) fn remove_dealer_zone(&mut self) {
        self.settings.dealer_zone = None;
        self.dealer_detection.reset();
        self.counter.lock().forget_dealer_zone();
    }

    /// Cartes reconnues, celles de la zone du croupier comprises.
    pub(crate) fn cards(&self) -> Option<Detection> {
        let table = self.detection.result()?;
        let dealer = self.dealer_detection.result();
        Some(match dealer.filter(|_| self.settings.dealer_zone.is_some()) {
            Some(dealer) => table.with_dealer(&dealer),
            None => table,
        })
    }

    pub(crate) fn notify(&mut self, message: String) {
        self.toast = Some((message, Instant::now()));
    }

    /// Message à afficher dans la barre d'état, s'il est encore récent.
    pub(crate) fn toast(&self) -> Option<&str> {
        self.toast
            .as_ref()
            .filter(|(_, at)| at.elapsed() < TOAST)
            .map(|(m, _)| m.as_str())
    }

    /// Dernière image capturée.
    pub(crate) fn latest_frame(&self) -> Option<Frame> {
        self.capture.latest()
    }

    /// Enregistre la dernière image en PNG dans le dossier Images.
    pub(crate) fn save_snapshot(&mut self) {
        let Some(frame) = self.latest_frame() else {
            self.notify(tr().no_image.to_owned());
            return;
        };
        let dir = directories::UserDirs::new()
            .and_then(|d| d.picture_dir().map(std::path::Path::to_path_buf))
            .unwrap_or_else(std::env::temp_dir)
            .join("ScreenLive");
        let name = jiff::Zoned::now()
            .strftime("capture_%Y-%m-%d_%H-%M-%S.png")
            .to_string();
        let path = dir.join(name);
        let result = std::fs::create_dir_all(&dir)
            .map_err(anyhow::Error::from)
            .and_then(|()| frame.image.save(&path).map_err(anyhow::Error::from));
        match result {
            Ok(()) => self.notify(fill(tr().snapshot_saved, &[&path.display()])),
            Err(e) => self.notify(fill(tr().capture_failed, &[&e])),
        }
    }

    /// Fait suivre les réglages aux threads, à la fenêtre et au cadre de zone.
    fn sync(&mut self, ctx: &egui::Context) {
        self.capture.configure(CaptureConfig {
            region: self.capture_region(),
            fps: self.settings.fps,
            paused: self.paused,
        });
        self.counter.lock().hot_signal = self.settings.hot_sound.then_some(self.settings.decks);
        let detection = DetectionConfig {
            enabled: self.settings.detect_cards,
            precise: self.settings.precise,
            onnxruntime: self.settings.onnxruntime.clone(),
            gpu: self.settings.gpu,
        };
        let dealer_zone = self.settings.dealer_zone.filter(|_| detection.enabled);
        self.dealer_capture.configure(CaptureConfig {
            region: dealer_zone,
            fps: self.settings.fps.min(DEALER_FPS),
            paused: self.paused,
        });
        self.dealer_detection.configure(DetectionConfig {
            enabled: dealer_zone.is_some(),
            ..detection.clone()
        });
        self.detection.configure(detection);
        if self.applied_on_top != Some(self.settings.always_on_top) {
            let level = if self.settings.always_on_top {
                egui::WindowLevel::AlwaysOnTop
            } else {
                egui::WindowLevel::Normal
            };
            ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
            self.applied_on_top = Some(self.settings.always_on_top);
        }
        if self.applied_hidden != Some(self.settings.hide_from_capture) {
            if let Some(window) = self.window {
                let ok = platform::exclude_from_capture(window, self.settings.hide_from_capture);
                if self.settings.hide_from_capture && !ok {
                    self.notify(tr().hide_failed.to_owned());
                }
            }
            self.applied_hidden = Some(self.settings.hide_from_capture);
        }
        self.sync_zone_frame();
    }

    fn sync_zone_frame(&mut self) {
        let visible = self.settings.show_zone_frame && self.tracing.is_none();
        let source = (self.settings.source == Some(Source::Zone))
            .then_some(self.settings.zone)
            .flatten();
        let dealer = self.settings.dealer_zone.filter(|_| self.settings.detect_cards);
        for (zone, frame) in [(source, &mut self.zone_frame), (dealer, &mut self.dealer_frame)] {
            match (zone.filter(|_| visible), frame.as_mut()) {
                (Some(zone), Some(frame)) => frame.move_to(zone),
                (Some(zone), None) => *frame = ZoneFrame::show(zone),
                (None, _) => *frame = None,
            }
        }
    }

    /// `--screenshot` : capture de la fenêtre une fois l'analyse affichée (ou après 20 s), puis fermeture.
    fn auto_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.launch.screenshot.clone() else {
            return;
        };
        let ready = !self.settings.detect_cards
            || self.detection.result().is_some_and(|d| d.analyses >= 2)
            || matches!(self.detection.state(), DetectionState::Failed(_));
        let waited = self.started.elapsed();
        if self.screenshot_requested
            // Le temps que les cartes soient assez relues pour entrer dans le compte.
            || waited < Duration::from_secs(6)
            || (!ready && waited < Duration::from_secs(20))
        {
            return;
        }
        self.screenshot_requested = true;
        let close = ctx.clone();
        ctx.request_screenshot(move |image| {
            let [w, h] = image.resolution();
            let pixels: Vec<u8> = image.pixels().iter().flat_map(egui::Color32::to_array).collect();
            match image::RgbaImage::from_raw(w as u32, h as u32, pixels).map(|img| img.save(&path)) {
                Some(Ok(())) => log::info!("capture de la fenêtre : {}", path.display()),
                Some(Err(e)) => log::error!("capture de la fenêtre impossible : {e}"),
                None => log::error!("capture de la fenêtre illisible"),
            }
            close.send_viewport_cmd(egui::ViewportCommand::Close);
        });
        ctx.request_repaint();
    }

    /// Enregistre les réglages quelque temps après leur dernière modification.
    fn autosave(&mut self) {
        if !self.launch.persists_settings() {
            return;
        }
        if self.settings != self.saved {
            let at = *self.changed_at.get_or_insert_with(Instant::now);
            if at.elapsed() >= SAVE_DELAY {
                self.save_settings();
            }
        }
    }

    fn save_settings(&mut self) {
        match self.settings.save() {
            Ok(()) => self.saved = self.settings.clone(),
            Err(e) => log::warn!("réglages non enregistrés : {e}"),
        }
        self.changed_at = None;
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let (f11, space, escape, enter) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::F11),
                i.key_pressed(egui::Key::Space),
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::Enter),
            )
        });
        if f11 {
            self.toggle_fullscreen(ctx);
        }
        if space && !ctx.egui_wants_keyboard_input() {
            self.paused = !self.paused;
        }
        if enter && self.placing.is_some() {
            self.finish_placing();
        }
        if escape {
            if self.placing.take().is_some() {
                self.notify(tr().placing_cancelled.to_owned());
            } else if self.tracing.is_some() {
                self.tracing = None;
                self.notify(tr().tracing_cancelled.to_owned());
            } else if self.fullscreen {
                self.toggle_fullscreen(ctx);
            }
        }
    }

    /// Retient la position et la taille de la fenêtre (hors plein écran), pour le prochain lancement.
    fn remember_placement(&mut self, ctx: &egui::Context) {
        if self.fullscreen {
            return;
        }
        let (outer, inner, minimized) = ctx.input(|i| {
            (
                i.viewport().outer_rect,
                i.viewport().inner_rect,
                i.viewport().minimized,
            )
        });
        if minimized == Some(true) {
            return;
        }
        if let (Some(outer), Some(inner)) = (outer, inner) {
            let placement = WindowPlacement {
                x: outer.min.x,
                y: outer.min.y,
                width: inner.width(),
                height: inner.height(),
            };
            if self.settings.window != Some(placement) {
                self.settings.window = Some(placement);
            }
        }
    }

    pub(crate) fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.fullscreen = !self.fullscreen;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
    }
}

impl eframe::App for ScreenLiveApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.shortcuts(&ctx);
        self.remember_placement(&ctx);
        if !self.fullscreen {
            egui::Panel::top("barre").show(ui, |ui| self.toolbar(ui));
            egui::Panel::bottom("etat").show(ui, |ui| self.status_bar(ui));
            if self.settings.detect_cards {
                egui::Panel::right("cartes")
                    .resizable(true)
                    .default_size(340.0)
                    .min_size(280.0)
                    .show(ui, |ui| {
                        self.cards_panel(ui);
                    });
            }
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(crate::ui::theme::STAGE))
            .show(ui, |ui| self.preview(ui));
        self.trainer.show(&ctx);
        self.sync(&ctx);
        self.autosave();
        self.auto_screenshot(&ctx);
        // Barre d'état et curseur se mettent à jour même sans nouvelle image.
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

impl Drop for ScreenLiveApp {
    fn drop(&mut self) {
        if self.launch.persists_settings() && self.settings != self.saved {
            self.save_settings();
        }
    }
}

//! Capture en continu dans un thread : l'interface lit la dernière image, sans jamais attendre la capture.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use image::RgbImage;
use screen_capture::{Region, ScreenSource};

/// Une image capturée.
#[derive(Debug, Clone)]
pub(crate) struct Frame {
    /// Image, pleine résolution.
    pub(crate) image: Arc<RgbImage>,
    /// Zone du bureau qu'elle montre (la zone demandée, limitée à un écran).
    pub(crate) region: Region,
    /// Numéro, croissant d'une image à l'autre.
    pub(crate) number: u64,
}

/// Ce que le thread doit capturer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CaptureConfig {
    /// Zone à capturer (rien si aucune).
    pub(crate) region: Option<Region>,
    /// Images par seconde visées.
    pub(crate) fps: u32,
    /// Capture suspendue.
    pub(crate) paused: bool,
}

/// État de la capture, pour la barre d'état.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct CaptureStats {
    /// Images par seconde réellement obtenues.
    pub(crate) fps: f32,
    /// Dernière erreur, effacée à la capture réussie suivante.
    pub(crate) error: Option<String>,
}

#[derive(Debug)]
struct Shared {
    config: Mutex<CaptureConfig>,
    latest: Mutex<Option<Frame>>,
    stats: Mutex<CaptureStats>,
    stop: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // Un thread qui panique ne doit pas bloquer l'interface : on reprend la valeur telle quelle.
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Accès en lecture aux images capturées, à partager avec d'autres threads (reconnaissance).
#[derive(Debug, Clone)]
pub(crate) struct Frames(Arc<Shared>);

impl Frames {
    /// Dernière image capturée.
    pub(crate) fn latest(&self) -> Option<Frame> {
        lock(&self.0.latest).clone()
    }

    /// La capture s'arrête-t-elle ?
    pub(crate) fn stopping(&self) -> bool {
        self.0.stop.load(Ordering::Relaxed)
    }
}

/// Le thread de capture. S'arrête quand l'objet est détruit.
#[derive(Debug)]
pub(crate) struct CaptureWorker {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl CaptureWorker {
    /// Démarre la capture. `make_source` est appelé dans le thread (les sources d'écran n'y sont pas forcément
    /// transférables) ; `on_frame` est appelé à chaque image (pour redessiner l'interface).
    pub(crate) fn start<S, M, F>(config: CaptureConfig, make_source: M, on_frame: F) -> Self
    where
        S: ScreenSource,
        M: FnOnce() -> S + Send + 'static,
        F: Fn() + Send + 'static,
    {
        let shared = Arc::new(Shared {
            config: Mutex::new(config),
            latest: Mutex::new(None),
            stats: Mutex::new(CaptureStats::default()),
            stop: AtomicBool::new(false),
        });
        let worker = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("capture".into())
            .spawn(move || run(&worker, make_source(), on_frame))
            .inspect_err(|e| log::error!("le thread de capture ne démarre pas : {e}"))
            .ok();
        Self { shared, thread }
    }

    /// Change ce qui est capturé.
    pub(crate) fn configure(&self, config: CaptureConfig) {
        *lock(&self.shared.config) = config;
    }

    /// Accès partageable aux images.
    pub(crate) fn frames(&self) -> Frames {
        Frames(Arc::clone(&self.shared))
    }

    /// Dernière image capturée.
    pub(crate) fn latest(&self) -> Option<Frame> {
        lock(&self.shared.latest).clone()
    }

    /// État de la capture.
    pub(crate) fn stats(&self) -> CaptureStats {
        lock(&self.shared.stats).clone()
    }
}

impl Drop for CaptureWorker {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Boucle de capture, cadencée sur une échéance absolue : les arrondis du minuteur (environ 15 ms sous
/// Windows) se compensent d'une image à l'autre.
fn run(shared: &Shared, mut source: impl ScreenSource, on_frame: impl Fn()) {
    let mut times: VecDeque<Instant> = VecDeque::with_capacity(30);
    let mut next = Instant::now();
    let mut number = 0;
    while !shared.stop.load(Ordering::Relaxed) {
        let config = *lock(&shared.config);
        let Some(region) = config.region.filter(|r| !config.paused && !r.is_empty()) else {
            times.clear();
            lock(&shared.stats).fps = 0.0;
            std::thread::sleep(Duration::from_millis(100));
            next = Instant::now();
            continue;
        };
        match source.capture(region) {
            Ok(capture) => {
                number += 1;
                *lock(&shared.latest) = Some(Frame {
                    image: Arc::new(capture.image),
                    region: capture.region,
                    number,
                });
                let now = Instant::now();
                if times.len() == 30 {
                    times.pop_front();
                }
                times.push_back(now);
                let mut stats = lock(&shared.stats);
                stats.error = None;
                stats.fps = match (times.front(), times.len()) {
                    (Some(&first), n) if n > 1 && now > first => (n - 1) as f32 / (now - first).as_secs_f32(),
                    _ => 0.0,
                };
                drop(stats);
                on_frame();
            }
            Err(e) => {
                lock(&shared.stats).error = Some(crate::lang::capture_error(&e));
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        let period = Duration::from_secs_f64(1.0 / f64::from(config.fps.max(1)));
        let now = Instant::now();
        next = (next + period).max(now.checked_sub(period).unwrap_or(now));
        if next > now {
            std::thread::sleep(next - now);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use screen_capture::ImageScreen;

    use super::*;

    fn wait_for(mut f: impl FnMut() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if f() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn captures_the_configured_region_and_counts_frames() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let config = CaptureConfig {
            region: Some(Region::new(10, 10, 20, 15)),
            fps: 60,
            paused: false,
        };
        let worker = CaptureWorker::start(
            config,
            || ImageScreen::new(RgbImage::new(100, 100)),
            move || {
                counter.fetch_add(1, Ordering::Relaxed);
            },
        );
        assert!(wait_for(|| worker.latest().is_some_and(|f| f.number >= 3)));
        let frame = worker.latest().unwrap();
        assert_eq!(frame.image.dimensions(), (20, 15));
        assert_eq!(frame.region, Region::new(10, 10, 20, 15));
        assert!(calls.load(Ordering::Relaxed) >= 3);
        assert!(wait_for(|| worker.stats().fps > 0.0));
    }

    #[test]
    fn pause_stops_capturing_and_errors_are_reported() {
        let config = CaptureConfig {
            region: Some(Region::new(500, 500, 5, 5)),
            fps: 30,
            paused: false,
        };
        let worker = CaptureWorker::start(config, || ImageScreen::new(RgbImage::new(10, 10)), || {});
        assert!(wait_for(|| worker.stats().error.is_some()));
        worker.configure(CaptureConfig {
            paused: true,
            region: Some(Region::new(0, 0, 5, 5)),
            fps: 30,
        });
        std::thread::sleep(Duration::from_millis(200));
        assert!(worker.latest().is_none());
    }
}

//! Ce qui dépend du système : masquer une fenêtre des captures, cadre rouge autour de la zone regardée, son.
//! Existe sous Windows et sous Linux (X11).
//! Ailleurs, ces fonctions ne font rien.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use screen_capture::Region;

/// Poignée de fenêtre native, transférable entre threads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NativeWindow(isize);

impl NativeWindow {
    /// Poignée de la fenêtre de l'appli, si le système en donne une.
    pub(crate) fn of(window: &impl HasWindowHandle) -> Option<Self> {
        match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(Self(handle.hwnd.get())),
            RawWindowHandle::Xlib(handle) => Some(Self(handle.window as isize)),
            RawWindowHandle::Xcb(handle) => Some(Self(handle.window.get() as isize)),
            _ => None,
        }
    }
}

/// Rend la fenêtre invisible à toutes les captures d'écran (Windows 10 version 2004 et plus) ; sinon, elle n'est
/// masquée que dans les nôtres. Sous Linux, `exclude` dit s'il faut la masquer dans les nôtres. Renvoie `false` si le
/// système refuse.
pub(crate) fn exclude_from_capture(window: NativeWindow, exclude: bool) -> bool {
    imp::exclude_from_capture(window.0, exclude)
}

/// Joue un fichier WAV entier, et attend la fin.
pub(crate) fn play_wav(wav: &[u8]) -> anyhow::Result<()> {
    imp::play_wav(wav)
}

/// Cadre rouge autour d'une zone du bureau. Disparaît quand l'objet est détruit.
#[derive(Debug)]
pub(crate) struct ZoneFrame {
    inner: imp::Frame,
    region: Region,
}

impl ZoneFrame {
    /// Affiche le cadre autour de `region`.
    pub(crate) fn show(region: Region) -> Option<Self> {
        imp::Frame::open(region).map(|inner| Self { inner, region })
    }

    /// Déplace le cadre.
    pub(crate) fn move_to(&mut self, region: Region) {
        if region != self.region {
            self.inner.place(region);
            self.region = region;
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::sync::Once;
    use std::sync::mpsc;
    use std::thread::JoinHandle;

    use screen_capture::Region;
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, HGDIOBJ, PAINTSTRUCT,
    };
    use windows::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect,
        GetMessageW, HWND_TOPMOST, LWA_COLORKEY, MSG, PostMessageW, PostQuitMessage, RegisterClassExW,
        SWP_NOACTIVATE, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowDisplayAffinity, SetWindowPos,
        TranslateMessage, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_CLOSE, WM_DESTROY, WM_PAINT, WNDCLASSEXW,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::w;

    /// Épaisseur du cadre, en pixels.
    const BORDER: i32 = 3;
    /// Couleur rendue transparente (et qui laisse passer les clics).
    const KEY: COLORREF = COLORREF(0x00FE_00FF);
    const RED: COLORREF = COLORREF(0x0030_3BFF);
    const CLASS: windows::core::PCWSTR = w!("ScreenLiveZoneFrame");

    fn hwnd(raw: isize) -> HWND {
        HWND(raw as *mut core::ffi::c_void)
    }

    pub(super) fn exclude_from_capture(raw: isize, exclude: bool) -> bool {
        let affinity = if exclude { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
        // SAFETY: `raw` vient d'une fenêtre vivante de l'appli ; l'appel échoue proprement sinon.
        let done = unsafe { SetWindowDisplayAffinity(hwnd(raw), affinity) }.is_ok();
        // Visible des captures, elle l'est aussi des nôtres : on l'y masque nous-mêmes.
        screen_capture::exclude_window((!exclude || !done).then_some(raw));
        done
    }

    pub(super) fn play_wav(wav: &[u8]) -> anyhow::Result<()> {
        let sound = windows::core::PCWSTR(wav.as_ptr().cast());
        // SAFETY: avec SND_MEMORY, le pointeur désigne un WAV complet ; SND_SYNC ne rend la main qu'à la fin, `wav` vit
        // donc assez longtemps.
        let played = unsafe { PlaySoundW(sound, None, SND_MEMORY | SND_SYNC | SND_NODEFAULT) };
        anyhow::ensure!(played.as_bool(), "refusé par Windows");
        Ok(())
    }

    extern "system" fn window_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: appelée par Windows avec une fenêtre valide de notre classe ; les appels GDI utilisent les
        // structures fournies par BeginPaint et les libèrent avant de rendre la main.
        unsafe {
            match message {
                WM_PAINT => {
                    let mut paint = PAINTSTRUCT::default();
                    let dc = BeginPaint(window, &raw mut paint);
                    let mut client = RECT::default();
                    if GetClientRect(window, &raw mut client).is_ok() {
                        let key = CreateSolidBrush(KEY);
                        let red = CreateSolidBrush(RED);
                        FillRect(dc, &raw const client, red);
                        let inner = RECT {
                            left: client.left + BORDER,
                            top: client.top + BORDER,
                            right: client.right - BORDER,
                            bottom: client.bottom - BORDER,
                        };
                        FillRect(dc, &raw const inner, key);
                        let _ = DeleteObject(HGDIOBJ(key.0));
                        let _ = DeleteObject(HGDIOBJ(red.0));
                    }
                    let _ = EndPaint(window, &raw const paint);
                    LRESULT(0)
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    LRESULT(0)
                }
                _ => DefWindowProcW(window, message, wparam, lparam),
            }
        }
    }

    fn register_class() {
        static REGISTER: Once = Once::new();
        REGISTER.call_once(|| {
            // SAFETY: structure complète, nom de classe statique, procédure `extern "system"` valide.
            unsafe {
                let instance = GetModuleHandleW(None).unwrap_or_default();
                let class = WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(window_proc),
                    hInstance: instance.into(),
                    lpszClassName: CLASS,
                    ..Default::default()
                };
                RegisterClassExW(&raw const class);
            }
        });
    }

    /// Position de la fenêtre : la zone, plus le cadre tout autour (le cadre reste hors de la zone capturée).
    fn place(window: HWND, region: Region) {
        // SAFETY: fenêtre de notre classe, encore vivante (détruite seulement au Drop de `Frame`).
        let _ = unsafe {
            SetWindowPos(
                window,
                Some(HWND_TOPMOST),
                region.x - BORDER,
                region.y - BORDER,
                region.width as i32 + 2 * BORDER,
                region.height as i32 + 2 * BORDER,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        };
    }

    /// Fenêtre du cadre, avec son thread et sa boucle de messages.
    #[derive(Debug)]
    pub(super) struct Frame {
        window: isize,
        thread: Option<JoinHandle<()>>,
    }

    impl Frame {
        pub(super) fn open(region: Region) -> Option<Self> {
            let (tx, rx) = mpsc::channel();
            let thread = std::thread::Builder::new()
                .name("cadre".into())
                .spawn(move || {
                    register_class();
                    // SAFETY: classe enregistrée ci-dessus ; la fenêtre vit dans ce thread jusqu'à WM_CLOSE.
                    let created = unsafe {
                        CreateWindowExW(
                            WS_EX_LAYERED
                                | WS_EX_TRANSPARENT
                                | WS_EX_TOPMOST
                                | WS_EX_TOOLWINDOW
                                | WS_EX_NOACTIVATE,
                            CLASS,
                            w!("Screen Live"),
                            WS_POPUP,
                            0,
                            0,
                            1,
                            1,
                            None,
                            None,
                            None,
                            None,
                        )
                    };
                    let Ok(window) = created else {
                        let _ = tx.send(None);
                        return;
                    };
                    // SAFETY: fenêtre tout juste créée dans ce thread.
                    unsafe {
                        let _ = SetLayeredWindowAttributes(window, KEY, 0, LWA_COLORKEY);
                        let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
                    }
                    place(window, region);
                    let _ = tx.send(Some(window.0 as isize));
                    let mut message = MSG::default();
                    // SAFETY: boucle de messages classique, sur le thread propriétaire de la fenêtre.
                    unsafe {
                        while GetMessageW(&raw mut message, None, 0, 0).as_bool() {
                            let _ = TranslateMessage(&raw const message);
                            DispatchMessageW(&raw const message);
                        }
                    }
                })
                .ok()?;
            let window = rx.recv().ok().flatten()?;
            Some(Self {
                window,
                thread: Some(thread),
            })
        }

        pub(super) fn place(&self, region: Region) {
            place(hwnd(self.window), region);
        }
    }

    impl Drop for Frame {
        fn drop(&mut self) {
            // SAFETY: la fenêtre appartient au thread du cadre ; WM_CLOSE la détruit, puis la boucle s'arrête.
            let _ = unsafe { PostMessageW(Some(hwnd(self.window)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::process::{Command, Stdio};

    use screen_capture::Region;
    use x11rb::connection::Connection as _;
    use x11rb::protocol::shape::{self, ConnectionExt as _};
    use x11rb::protocol::xproto::{
        ClipOrdering, ConfigureWindowAux, ConnectionExt as _, CreateWindowAux, EventMask, StackMode, Window,
        WindowClass,
    };
    use x11rb::rust_connection::RustConnection;

    /// Épaisseur du cadre, en pixels.
    const BORDER: u32 = 3;
    const RED: u32 = 0x00FF_3B30;

    pub(super) fn exclude_from_capture(raw: isize, exclude: bool) -> bool {
        screen_capture::exclude_window(exclude.then_some(raw));
        true
    }

    /// Passe par le lecteur du système : `PipeWire`, `PulseAudio` ou ALSA, le premier qui marche.
    pub(super) fn play_wav(wav: &[u8]) -> anyhow::Result<()> {
        let dirs = directories::ProjectDirs::from("", "", "ScreenLive")
            .ok_or_else(|| anyhow::anyhow!("dossier de cache introuvable"))?;
        std::fs::create_dir_all(dirs.cache_dir())?;
        let file = dirs.cache_dir().join("table-chaude.wav");
        std::fs::write(&file, wav)?;
        let played = ["pw-play", "paplay", "aplay"].into_iter().any(|player| {
            Command::new(player)
                .arg(&file)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
        });
        anyhow::ensure!(played, "ni pw-play, ni paplay, ni aplay n'a pu le jouer");
        Ok(())
    }

    /// Les quatre bords du cadre, juste à l'extérieur de la zone (le cadre n'est pas capturé).
    fn borders(zone: Region) -> [Region; 4] {
        let b = BORDER as i32;
        let wide = zone.width + 2 * BORDER;
        [
            Region::new(zone.x - b, zone.y - b, wide, BORDER),
            Region::new(zone.x - b, zone.bottom(), wide, BORDER),
            Region::new(zone.x - b, zone.y, BORDER, zone.height),
            Region::new(zone.right(), zone.y, BORDER, zone.height),
        ]
    }

    /// Quatre fenêtres rouges, que le serveur X peint seul ; il les détruit quand la connexion se ferme.
    #[derive(Debug)]
    pub(super) struct Frame {
        connection: RustConnection,
        windows: [Window; 4],
    }

    impl Frame {
        pub(super) fn open(region: Region) -> Option<Self> {
            Self::create(region)
                .inspect_err(|e| log::warn!("cadre de zone impossible : {e}"))
                .ok()
        }

        fn create(region: Region) -> anyhow::Result<Self> {
            let (connection, screen) = x11rb::connect(None)?;
            let root = connection.setup().roots[screen].root;
            let look = CreateWindowAux::new()
                .background_pixel(RED)
                .override_redirect(1)
                .event_mask(EventMask::NO_EVENT);
            let mut windows = [x11rb::NONE; 4];
            for (window, r) in windows.iter_mut().zip(borders(region)) {
                *window = connection.generate_id()?;
                connection
                    .create_window(
                        x11rb::COPY_DEPTH_FROM_PARENT,
                        *window,
                        root,
                        r.x as i16,
                        r.y as i16,
                        r.width as u16,
                        r.height as u16,
                        0,
                        WindowClass::INPUT_OUTPUT,
                        x11rb::COPY_FROM_PARENT,
                        &look,
                    )?
                    .check()?;
                // Aucune zone sensible : les clics traversent le cadre.
                connection
                    .shape_rectangles(
                        shape::SO::SET,
                        shape::SK::INPUT,
                        ClipOrdering::UNSORTED,
                        *window,
                        0,
                        0,
                        &[],
                    )?
                    .check()?;
                connection.map_window(*window)?.check()?;
            }
            Ok(Self { connection, windows })
        }

        pub(super) fn place(&self, region: Region) {
            for (&window, r) in self.windows.iter().zip(borders(region)) {
                let position = ConfigureWindowAux::new()
                    .x(r.x)
                    .y(r.y)
                    .width(r.width)
                    .height(r.height)
                    .stack_mode(StackMode::ABOVE);
                let _ = self.connection.configure_window(window, &position);
            }
            let _ = self.connection.flush();
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn borders_stay_outside_the_zone() {
            let zone = Region::new(100, 50, 30, 20);
            assert!(borders(zone).iter().all(|b| b.intersection(&zone).is_empty()));
            let total: u64 = borders(zone).iter().map(Region::area).sum();
            assert_eq!(total, 36 * 26 - 30 * 20);
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    use screen_capture::Region;

    pub(super) fn exclude_from_capture(_raw: isize, _exclude: bool) -> bool {
        false
    }

    pub(super) fn play_wav(_wav: &[u8]) -> anyhow::Result<()> {
        anyhow::bail!("pas de son sur ce système")
    }

    #[derive(Debug)]
    pub(super) struct Frame;

    impl Frame {
        pub(super) fn open(_region: Region) -> Option<Self> {
            None
        }

        #[expect(clippy::unused_self, reason = "même signature que la version Windows")]
        pub(super) fn place(&self, _region: Region) {}
    }
}

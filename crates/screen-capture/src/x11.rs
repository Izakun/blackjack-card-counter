//! Capture sous Linux, dans une session X11 : écrans par `RandR`, image lue sur la fenêtre racine.
//!
//! X11 ne sait pas rendre une fenêtre invisible aux captures. Pour éviter l'effet miroir (et des cartes reconnues
//! deux fois), la partie visible de la fenêtre déclarée par [`exclude_window`] est remplacée par un aplat.
//!
//! Sous Wayland, `XWayland` ne donnerait qu'une image noire : on répond [`CaptureError::Wayland`].

use std::fmt::Display;
use std::sync::OnceLock;

use image::RgbImage;
use x11rb::connection::Connection as _;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{
    AtomEnum, ConnectionExt as _, ImageFormat, ImageOrder, MapState, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;

use crate::error::{CaptureError, Result};
use crate::own_window::{excluded, mask, subtract};
use crate::region::{Monitor, Region};
use crate::source::Capture;

x11rb::atom_manager! {
    #[allow(clippy::struct_field_names, reason = "noms fixés par la norme EWMH")]
    /// Propriétés des fenêtres posées par le gestionnaire de fenêtres.
    Atoms: AtomsCookie {
        _NET_CURRENT_DESKTOP,
        _NET_FRAME_EXTENTS,
        _NET_WM_DESKTOP,
        _NET_WM_STATE,
        _NET_WM_STATE_HIDDEN,
    }
}

fn fail(e: impl Display) -> CaptureError {
    CaptureError::Backend(format!("X11 : {e}"))
}

/// Connexion au serveur X.
#[derive(Debug)]
struct Display11 {
    connection: RustConnection,
    root: Window,
    atoms: Atoms,
}

impl Display11 {
    fn open() -> Result<Self> {
        let set = |name| std::env::var_os(name).filter(|v| !v.is_empty());
        if set("WAYLAND_DISPLAY").is_some() || set("XDG_SESSION_TYPE").is_some_and(|v| v == "wayland") {
            return Err(CaptureError::Wayland);
        }
        let (connection, screen) = x11rb::connect(None).map_err(fail)?;
        let setup = connection.setup();
        let screen = &setup.roots[screen];
        // Seul format lu : 4 octets par pixel, bleu en premier. C'est celui de tous les serveurs X courants.
        let four_bytes = setup
            .pixmap_formats
            .iter()
            .any(|f| f.depth == screen.root_depth && f.bits_per_pixel == 32);
        let rgb = screen
            .allowed_depths
            .iter()
            .flat_map(|d| &d.visuals)
            .any(|v| v.visual_id == screen.root_visual && v.red_mask == 0xFF_0000 && v.blue_mask == 0xFF);
        if !four_bytes || !rgb || setup.image_byte_order != ImageOrder::LSB_FIRST {
            return Err(fail("format d'écran non pris en charge (24 bits attendus)"));
        }
        let root = screen.root;
        let atoms = Atoms::new(&connection).map_err(fail)?.reply().map_err(fail)?;
        Ok(Self {
            connection,
            root,
            atoms,
        })
    }

    fn monitors(&self) -> Result<Vec<Monitor>> {
        let reply = self
            .connection
            .randr_get_monitors(self.root, true)
            .map_err(fail)?
            .reply()
            .map_err(fail)?;
        reply
            .monitors
            .iter()
            .map(|m| {
                let name = self
                    .connection
                    .get_atom_name(m.name)
                    .map_err(fail)?
                    .reply()
                    .map_err(fail)?
                    .name;
                Ok(Monitor {
                    id: stable_id(&name),
                    name: String::from_utf8_lossy(&name).into_owned(),
                    area: Region::new(m.x.into(), m.y.into(), m.width.into(), m.height.into()),
                    primary: m.primary,
                })
            })
            .collect()
    }

    /// Image de `region`, qui doit tenir dans la fenêtre racine.
    fn image(&self, region: Region) -> Result<RgbImage> {
        let reply = self
            .connection
            .get_image(
                ImageFormat::Z_PIXMAP,
                self.root,
                region.x as i16,
                region.y as i16,
                region.width as u16,
                region.height as u16,
                u32::MAX,
            )
            .map_err(fail)?
            .reply()
            .map_err(fail)?;
        let mut rgb = vec![0; region.width as usize * region.height as usize * 3];
        for (out, px) in rgb
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .zip(reply.data.as_chunks::<4>().0)
        {
            *out = [px[2], px[1], px[0]];
        }
        RgbImage::from_raw(region.width, region.height, rgb).ok_or_else(|| fail("image incomplète"))
    }

    /// Valeurs 32 bits d'une propriété de fenêtre ; vide si elle est absente.
    fn property(&self, window: Window, name: u32) -> Result<Vec<u32>> {
        let reply = self
            .connection
            .get_property(false, window, name, AtomEnum::ANY, 0, 64)
            .map_err(fail)?
            .reply()
            .map_err(fail)?;
        Ok(reply.value32().map(Iterator::collect).unwrap_or_default())
    }

    /// Parties de `window` visibles à l'écran (cadre compris), sans ce que d'autres fenêtres recouvrent.
    fn visible_parts(&self, window: Window) -> Result<Vec<Region>> {
        let c = &self.connection;
        let attributes = c
            .get_window_attributes(window)
            .map_err(fail)?
            .reply()
            .map_err(fail)?;
        if attributes.map_state != MapState::VIEWABLE
            || self
                .property(window, self.atoms._NET_WM_STATE)?
                .contains(&self.atoms._NET_WM_STATE_HIDDEN)
        {
            return Ok(Vec::new());
        }
        // Sur un autre bureau virtuel (0xFFFFFFFF : sur tous).
        let desktop = self.property(window, self.atoms._NET_WM_DESKTOP)?;
        let current = self.property(self.root, self.atoms._NET_CURRENT_DESKTOP)?;
        if let (Some(&d), Some(&now)) = (desktop.first(), current.first())
            && d != u32::MAX
            && d != now
        {
            return Ok(Vec::new());
        }
        let size = c.get_geometry(window).map_err(fail)?.reply().map_err(fail)?;
        let origin = c
            .translate_coordinates(window, self.root, 0, 0)
            .map_err(fail)?
            .reply()
            .map_err(fail)?;
        let extents = self.property(window, self.atoms._NET_FRAME_EXTENTS)?;
        let side = |i: usize| extents.get(i).map_or(0, |&v| v.min(200) as i32);
        let (x, y) = (i32::from(origin.dst_x), i32::from(origin.dst_y));
        // Ordre de _NET_FRAME_EXTENTS : gauche, droite, haut, bas.
        let mut parts = vec![Region::from_corners(
            x - side(0),
            y - side(2),
            x + i32::from(size.width) + side(1),
            y + i32::from(size.height) + side(3),
        )];

        // Fenêtre de premier niveau qui contient la nôtre (le cadre posé par le gestionnaire de fenêtres).
        let mut top = window;
        loop {
            let parent = c.query_tree(top).map_err(fail)?.reply().map_err(fail)?.parent;
            if parent == self.root || parent == x11rb::NONE {
                break;
            }
            top = parent;
        }
        let stack = c
            .query_tree(self.root)
            .map_err(fail)?
            .reply()
            .map_err(fail)?
            .children;
        // Requêtes envoyées ensemble : un seul aller-retour pour toutes les fenêtres du dessus.
        let above: Vec<_> = stack
            .iter()
            .skip_while(|&&w| w != top)
            .skip(1)
            .map(|&w| Ok((c.get_window_attributes(w)?, c.get_geometry(w)?)))
            .collect::<Result<_, x11rb::errors::ConnectionError>>()
            .map_err(fail)?;
        for (attributes, geometry) in above {
            // Une fenêtre fermée entre-temps ne répond plus : elle ne recouvre rien.
            let (Ok(a), Ok(g)) = (attributes.reply(), geometry.reply()) else {
                continue;
            };
            if a.map_state == MapState::VIEWABLE && a.class == WindowClass::INPUT_OUTPUT {
                let border = 2 * u32::from(g.border_width);
                let cover = Region::new(
                    g.x.into(),
                    g.y.into(),
                    u32::from(g.width) + border,
                    u32::from(g.height) + border,
                );
                parts = parts.iter().flat_map(|p| subtract(*p, cover)).collect();
            }
        }
        Ok(parts)
    }
}

/// Identifiant d'un écran d'après le nom de sa prise (« eDP-1 ») : le même d'une session à l'autre, contrairement
/// aux numéros du serveur X. Condensé FNV-1a.
fn stable_id(name: &[u8]) -> u32 {
    name.iter().fold(0x811C_9DC5, |hash, &b| {
        (hash ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}

/// L'écran X11. La connexion est ouverte au premier besoin, et rouverte après une erreur.
#[derive(Debug, Default)]
pub(crate) struct X11Screen {
    display: Option<Display11>,
}

impl X11Screen {
    fn with<T>(&mut self, f: impl FnOnce(&Display11) -> Result<T>) -> Result<T> {
        let display = match self.display.take() {
            Some(display) => display,
            None => Display11::open()?,
        };
        let result = f(&display);
        if !matches!(result, Err(CaptureError::Backend(_))) {
            self.display = Some(display);
        }
        result
    }

    pub(crate) fn monitors(&mut self) -> Result<Vec<Monitor>> {
        let monitors = self.with(Display11::monitors)?;
        if monitors.is_empty() {
            Err(CaptureError::NoMonitor)
        } else {
            Ok(monitors)
        }
    }

    pub(crate) fn capture(&mut self, region: Region) -> Result<Capture> {
        self.with(|display| {
            // Relus à chaque capture (un aller-retour) : un écran peut être branché, débranché ou tourné.
            let monitors = display.monitors()?;
            let monitor = region
                .best_monitor(&monitors)
                .ok_or(CaptureError::OutsideScreens)?;
            let region = region.intersection(&monitor.area);
            let mut image = display.image(region)?;
            if let Some(window) = excluded() {
                // Un échec (fenêtre en cours de fermeture) ne doit pas faire perdre l'image.
                match display.visible_parts(window as u32) {
                    Ok(parts) => parts.into_iter().for_each(|p| mask(&mut image, region, p)),
                    Err(e) => log::debug!("fenêtre non masquée : {e}"),
                }
            }
            Ok(Capture { image, region })
        })
    }
}

/// Position du curseur sur le bureau.
pub(crate) fn cursor_position() -> Option<(i32, i32)> {
    static DISPLAY: OnceLock<Option<Display11>> = OnceLock::new();
    let display = DISPLAY.get_or_init(|| Display11::open().ok()).as_ref()?;
    let pointer = display
        .connection
        .query_pointer(display.root)
        .ok()?
        .reply()
        .ok()?;
    pointer
        .same_screen
        .then(|| (pointer.root_x.into(), pointer.root_y.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_depend_on_the_name() {
        assert_eq!(stable_id(b"eDP-1"), stable_id(b"eDP-1"));
        assert_ne!(stable_id(b"HDMI-1"), stable_id(b"HDMI-2"));
    }

    /// Avec un vrai serveur X ; sauté sans lui (intégration continue, Wayland).
    #[test]
    fn captures_the_real_screen_when_there_is_one() {
        let mut screen = X11Screen::default();
        let Ok(monitors) = screen.monitors() else { return };
        let area = monitors[0].area;
        let asked = Region::new(area.x + 10, area.y + 20, 64, 48);
        let capture = screen.capture(asked).unwrap();
        assert_eq!(capture.region, asked);
        assert_eq!(capture.image.dimensions(), (64, 48));
        assert!(matches!(
            screen.capture(Region::new(30_000, 30_000, 5, 5)),
            Err(CaptureError::OutsideScreens)
        ));
        assert!(cursor_position().is_some());
    }
}

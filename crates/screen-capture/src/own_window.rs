//! La fenêtre de l'appli, remplacée par un aplat dans nos propres captures : pas d'effet miroir, ni de cartes de
//! l'interface prises pour celles de la table. Les autres logiciels de capture la voient normalement.

use std::sync::atomic::{AtomicIsize, Ordering};

use image::RgbImage;

use crate::region::Region;

/// Aplat posé sur la fenêtre : trop sombre pour passer pour du papier.
const MASK: [u8; 3] = [40, 40, 44];

/// Fenêtre à masquer (0 : aucune).
static EXCLUDED: AtomicIsize = AtomicIsize::new(0);

/// Masque la fenêtre native `window` (HWND, ou numéro X11) dans les captures de ce processus ; `None` pour n'en
/// masquer aucune.
pub fn exclude_window(window: Option<isize>) {
    EXCLUDED.store(window.unwrap_or(0), Ordering::Relaxed);
}

/// Fenêtre à masquer, s'il y en a une.
pub(crate) fn excluded() -> Option<isize> {
    Some(EXCLUDED.load(Ordering::Relaxed)).filter(|&w| w != 0)
}

/// Ce qui reste de `a` sans `b` : au plus quatre rectangles.
pub(crate) fn subtract(a: Region, b: Region) -> Vec<Region> {
    let cut = a.intersection(&b);
    if cut.is_empty() {
        return vec![a];
    }
    [
        (a.x, a.y, a.right(), cut.y),
        (a.x, cut.bottom(), a.right(), a.bottom()),
        (a.x, cut.y, cut.x, cut.bottom()),
        (cut.right(), cut.y, a.right(), cut.bottom()),
    ]
    .into_iter()
    .map(|(x0, y0, x1, y1)| Region::from_corners(x0, y0, x1, y1))
    .filter(|r| !r.is_empty())
    .collect()
}

/// Remplit d'un aplat la partie `part` (coordonnées du bureau) d'une image qui montre `region`.
pub(crate) fn mask(image: &mut RgbImage, region: Region, part: Region) {
    let cut = region.intersection(&part);
    if cut.is_empty() {
        return;
    }
    let (x, y) = ((cut.x - region.x) as usize, (cut.y - region.y) as usize);
    let stride = region.width as usize * 3;
    for row in image.chunks_exact_mut(stride).skip(y).take(cut.height as usize) {
        row[x * 3..(x + cut.width as usize) * 3]
            .as_chunks_mut::<3>()
            .0
            .fill(MASK);
    }
}

#[cfg(windows)]
pub(crate) use windows_impl::visible_parts;

#[cfg(windows)]
mod windows_impl {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Dwm::{
        DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE, DwmGetWindowAttribute,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GW_HWNDPREV, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, IsIconic, IsWindowVisible, WS_EX_LAYERED,
        WS_EX_TRANSPARENT,
    };

    use super::subtract;
    use crate::region::Region;

    /// Fenêtres examinées au plus au-dessus de la nôtre : l'ordre peut changer pendant qu'on le parcourt.
    const MAX_ABOVE: usize = 2000;

    fn attribute<T: Default>(window: HWND, name: DWMWINDOWATTRIBUTE) -> Option<T> {
        let mut value = T::default();
        // SAFETY: `value` est une structure valide de la taille annoncée ; une fenêtre fermée donne une erreur.
        unsafe { DwmGetWindowAttribute(window, name, (&raw mut value).cast(), size_of::<T>() as u32) }
            .ok()
            .map(|()| value)
    }

    /// Rectangle affiché d'une fenêtre, sans son ombre ; `None` si elle n'est pas à l'écran.
    fn shown(window: HWND) -> Option<Region> {
        // SAFETY: ces appels acceptent n'importe quelle poignée, même périmée.
        let visible = unsafe { IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() };
        // « Cloaked » : sur un autre bureau virtuel, ou application suspendue.
        if !visible || attribute::<u32>(window, DWMWA_CLOAKED).is_some_and(|c| c != 0) {
            return None;
        }
        let r: RECT = attribute(window, DWMWA_EXTENDED_FRAME_BOUNDS)?;
        Some(Region::from_corners(r.left, r.top, r.right, r.bottom)).filter(|r| !r.is_empty())
    }

    /// Parties de la fenêtre `raw` visibles à l'écran, sans ce que d'autres fenêtres recouvrent.
    pub(crate) fn visible_parts(raw: isize) -> Vec<Region> {
        let mut window = HWND(raw as *mut core::ffi::c_void);
        let mut parts: Vec<Region> = shown(window).into_iter().collect();
        for _ in 0..MAX_ABOVE {
            if parts.is_empty() {
                break;
            }
            // SAFETY: comme plus haut ; la fin de la liste est une erreur.
            let Ok(above) = (unsafe { GetWindow(window, GW_HWNDPREV) }) else {
                break;
            };
            window = above;
            // SAFETY: comme plus haut.
            let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32;
            // Une fenêtre peut-être transparente ne cache rien à coup sûr.
            if style & (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) != 0 {
                continue;
            }
            if let Some(cover) = shown(window) {
                parts = parts.iter().flat_map(|p| subtract(*p, cover)).collect();
            }
        }
        parts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_fills_the_common_part_only() {
        let region = Region::new(-10, 5, 20, 10);
        let mut image = RgbImage::from_pixel(20, 10, image::Rgb([255; 3]));
        mask(&mut image, region, Region::new(0, 10, 100, 100));
        assert_eq!(image.get_pixel(10, 5).0, MASK);
        assert_eq!(image.get_pixel(19, 9).0, MASK);
        assert_eq!(image.get_pixel(9, 5).0, [255; 3]);
        assert_eq!(image.get_pixel(10, 4).0, [255; 3]);
    }

    #[test]
    fn subtract_keeps_only_what_is_not_covered() {
        let a = Region::new(0, 0, 100, 100);
        assert_eq!(subtract(a, Region::new(200, 0, 10, 10)), vec![a]);
        assert!(subtract(a, Region::new(-5, -5, 200, 200)).is_empty());
        let hole = Region::new(20, 30, 40, 50);
        let parts = subtract(a, hole);
        assert_eq!(parts.len(), 4);
        assert_eq!(parts.iter().map(Region::area).sum::<u64>(), 10_000 - hole.area());
        assert!(parts.iter().all(|p| p.intersection(&hole).is_empty()));
    }

    /// Une vraie fenêtre, un instant dans le coin de l'écran principal.
    #[cfg(windows)]
    #[test]
    fn our_window_is_masked_in_our_captures_only_while_shown() {
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, SW_HIDE, ShowWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
        };
        use windows::core::w;

        use crate::{ScreenSource, SystemScreen};

        // SAFETY: classe du système, sans données ; la fenêtre est détruite à la fin du test.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!(""),
                WS_POPUP | WS_VISIBLE,
                20,
                20,
                80,
                60,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        let raw = window.0 as isize;
        assert_eq!(visible_parts(raw), [Region::new(20, 20, 80, 60)]);
        exclude_window(Some(raw));
        let shot = SystemScreen::new().capture(Region::new(0, 0, 200, 200)).unwrap();
        exclude_window(None);
        for (x, y) in [(20, 20), (60, 50), (99, 79)] {
            assert_eq!(shot.image.get_pixel(x, y).0, MASK);
        }
        // SAFETY: fenêtre créée plus haut, par ce même thread.
        unsafe {
            let _ = ShowWindow(window, SW_HIDE);
        }
        assert!(visible_parts(raw).is_empty());
        // SAFETY: idem.
        unsafe { DestroyWindow(window) }.unwrap();
    }
}

//! Sources d'images : l'écran (Windows, Linux sous X11) ou une image fixe.

use image::RgbImage;

use crate::error::{CaptureError, Result};
use crate::region::{Monitor, Region};

/// Une image capturée et la zone du bureau qu'elle montre.
#[derive(Debug, Clone, PartialEq)]
pub struct Capture {
    /// Image, en pixels physiques.
    pub image: RgbImage,
    /// Zone réellement capturée : la zone demandée, limitée à un écran.
    pub region: Region,
}

/// Une source d'images du bureau.
///
/// Pas forcément `Send` (les poignées d'écran de Windows sont liées à leur thread) : créez la source dans le
/// thread qui capture.
pub trait ScreenSource {
    /// Écrans du bureau, dans l'ordre du système.
    ///
    /// # Errors
    /// Si le système ne répond pas.
    fn monitors(&mut self) -> Result<Vec<Monitor>>;

    /// Capture une zone du bureau. Une zone à cheval sur plusieurs écrans est limitée à celui qui en contient la
    /// plus grande part ; [`Capture::region`] dit ce qui a été capturé.
    ///
    /// # Errors
    /// Si la zone ne touche aucun écran, ou si le système refuse la capture.
    fn capture(&mut self, region: Region) -> Result<Capture>;
}

impl<T: ScreenSource + ?Sized> ScreenSource for Box<T> {
    fn monitors(&mut self) -> Result<Vec<Monitor>> {
        (**self).monitors()
    }

    fn capture(&mut self, region: Region) -> Result<Capture> {
        (**self).capture(region)
    }
}

/// Une image fixe, vue comme un écran unique en (0, 0).
#[derive(Debug, Clone)]
pub struct ImageScreen {
    image: RgbImage,
}

impl ImageScreen {
    /// Sert toujours `image`.
    #[must_use]
    pub fn new(image: RgbImage) -> Self {
        Self { image }
    }

    fn area(&self) -> Region {
        Region::new(0, 0, self.image.width(), self.image.height())
    }
}

impl ScreenSource for ImageScreen {
    fn monitors(&mut self) -> Result<Vec<Monitor>> {
        Ok(vec![Monitor {
            id: 0,
            name: "Image".to_owned(),
            area: self.area(),
            primary: true,
        }])
    }

    fn capture(&mut self, region: Region) -> Result<Capture> {
        let part = region.intersection(&self.area());
        if part.is_empty() {
            return Err(CaptureError::OutsideScreens);
        }
        let image =
            image::imageops::crop_imm(&self.image, part.x as u32, part.y as u32, part.width, part.height)
                .to_image();
        Ok(Capture { image, region: part })
    }
}

/// L'écran du système. Sous Windows, capture par DXGI ou xcap ; sous Linux, par X11 ; ailleurs, [`CaptureError::NotSupported`].
#[derive(Debug, Default)]
pub struct SystemScreen {
    #[cfg(windows)]
    inner: windows_impl::XcapScreen,
    #[cfg(target_os = "linux")]
    inner: crate::x11::X11Screen,
}

impl SystemScreen {
    /// Ouvre l'écran du système.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl ScreenSource for SystemScreen {
    #[cfg(any(windows, target_os = "linux"))]
    fn monitors(&mut self) -> Result<Vec<Monitor>> {
        self.inner.monitors()
    }

    #[cfg(any(windows, target_os = "linux"))]
    fn capture(&mut self, region: Region) -> Result<Capture> {
        self.inner.capture(region)
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    fn monitors(&mut self) -> Result<Vec<Monitor>> {
        Err(CaptureError::NotSupported)
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    fn capture(&mut self, _region: Region) -> Result<Capture> {
        Err(CaptureError::NotSupported)
    }
}

#[cfg(windows)]
mod windows_impl {
    use super::Capture;
    use crate::error::{CaptureError, Result};
    use crate::own_window::{excluded, mask, visible_parts};
    use crate::region::{Monitor, Region};

    /// Capture par xcap. Garde la liste des écrans, relue si une capture échoue (écran branché ou débranché).
    #[derive(Debug, Default)]
    pub(super) struct XcapScreen {
        monitors: Vec<(Monitor, xcap::Monitor)>,
        /// Capture rapide par duplication d'écran ; GDI (xcap) quand elle ne peut pas servir.
        duplicator: crate::dxgi::Duplicator,
    }

    #[expect(
        clippy::needless_pass_by_value,
        reason = "s'utilise directement dans `map_err`"
    )]
    fn backend(e: xcap::XCapError) -> CaptureError {
        CaptureError::Backend(e.to_string())
    }

    impl XcapScreen {
        fn refresh(&mut self) -> Result<()> {
            self.monitors = xcap::Monitor::all()
                .map_err(backend)?
                .into_iter()
                .map(|m| {
                    let info = Monitor {
                        id: m.id().map_err(backend)?,
                        name: m.friendly_name().or_else(|_| m.name()).map_err(backend)?,
                        area: Region::new(
                            m.x().map_err(backend)?,
                            m.y().map_err(backend)?,
                            m.width().map_err(backend)?,
                            m.height().map_err(backend)?,
                        ),
                        primary: m.is_primary().map_err(backend)?,
                    };
                    Ok((info, m))
                })
                .collect::<Result<_>>()?;
            if self.monitors.is_empty() {
                Err(CaptureError::NoMonitor)
            } else {
                Ok(())
            }
        }

        pub(super) fn monitors(&mut self) -> Result<Vec<Monitor>> {
            self.refresh()?;
            Ok(self.monitors.iter().map(|(info, _)| info.clone()).collect())
        }

        pub(super) fn capture(&mut self, region: Region) -> Result<Capture> {
            if self.monitors.is_empty() {
                self.refresh()?;
            }
            let mut capture = if let Ok(capture) = self.capture_once(region) {
                capture
            } else {
                self.refresh()?;
                self.capture_once(region)?
            };
            if let Some(window) = excluded() {
                for part in visible_parts(window) {
                    mask(&mut capture.image, capture.region, part);
                }
            }
            Ok(capture)
        }

        fn capture_once(&mut self, region: Region) -> Result<Capture> {
            let infos: Vec<Monitor> = self.monitors.iter().map(|(i, _)| i.clone()).collect();
            let best = region.best_monitor(&infos).ok_or(CaptureError::OutsideScreens)?;
            let (info, monitor) = self
                .monitors
                .iter()
                .find(|(i, _)| i.id == best.id)
                .ok_or(CaptureError::OutsideScreens)?;
            let part = region.intersection(&info.area);
            if let Some(image) = self.duplicator.capture(part) {
                return Ok(Capture { image, region: part });
            }
            let (x, y) = ((part.x - info.area.x) as u32, (part.y - info.area.y) as u32);
            let rgba = monitor
                .capture_region(x, y, part.width, part.height)
                .map_err(backend)?;
            Ok(Capture {
                image: image::DynamicImage::ImageRgba8(rgba).into_rgb8(),
                region: part,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_screen_crops_and_rejects_outside() {
        let img = RgbImage::from_fn(100, 50, |x, y| image::Rgb([x as u8, y as u8, 0]));
        let mut screen = ImageScreen::new(img);
        assert_eq!(screen.monitors().unwrap()[0].area, Region::new(0, 0, 100, 50));
        let part = screen.capture(Region::new(90, 40, 30, 30)).unwrap();
        assert_eq!(part.region, Region::new(90, 40, 10, 10));
        assert_eq!(part.image.dimensions(), (10, 10));
        assert_eq!(part.image.get_pixel(0, 0).0, [90, 40, 0]);
        assert!(matches!(
            screen.capture(Region::new(200, 0, 5, 5)),
            Err(CaptureError::OutsideScreens)
        ));
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    #[test]
    fn system_screen_is_unsupported_elsewhere() {
        assert!(matches!(
            SystemScreen::new().monitors(),
            Err(CaptureError::NotSupported)
        ));
    }
}

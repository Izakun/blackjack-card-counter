//! Options de la ligne de commande.

use std::path::PathBuf;
use std::sync::Arc;

use crate::lang::Lang;
use image::RgbImage;
use screen_capture::{ImageScreen, ScreenSource, SystemScreen};

/// Ce qui a été demandé au lancement.
#[derive(Debug, Clone, Default)]
pub(crate) struct Launch {
    /// `--image <fichier>` : regarder une image fixe au lieu de l'écran (démonstration, tests de l'interface).
    pub(crate) image: Option<Arc<RgbImage>>,
    /// `--screenshot <fichier>` : enregistrer une capture de la fenêtre une fois l'analyse prête, puis quitter.
    pub(crate) screenshot: Option<PathBuf>,
    /// `--size <largeur>x<hauteur>` : taille de la fenêtre, en points (tests de l'interface).
    pub(crate) size: Option<[f32; 2]>,
    /// `--lang <code>` : langue de l'interface, sans toucher aux réglages (`en`, `zh`…).
    pub(crate) lang: Option<Lang>,
}

impl Launch {
    /// Lit les options `--image` et `--screenshot`.
    pub(crate) fn from_args(args: &[String]) -> anyhow::Result<Self> {
        let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1));
        let image = value("--image")
            .map(|path| -> anyhow::Result<_> {
                let img = image::open(path).map_err(|e| anyhow::anyhow!("image illisible ({path}) : {e}"))?;
                Ok(Arc::new(img.to_rgb8()))
            })
            .transpose()?;
        let size = value("--size")
            .map(|s| -> anyhow::Result<[f32; 2]> {
                let (w, h) = s
                    .split_once('x')
                    .ok_or_else(|| anyhow::anyhow!("--size attend LARGEURxHAUTEUR"))?;
                Ok([w.trim().parse()?, h.trim().parse()?])
            })
            .transpose()?;
        let lang = value("--lang")
            .map(|tag| Lang::from_tag(tag).ok_or_else(|| anyhow::anyhow!("langue inconnue : {tag}")))
            .transpose()?;
        Ok(Self {
            image,
            screenshot: value("--screenshot").map(PathBuf::from),
            size,
            lang,
        })
    }

    /// En mode démonstration, les réglages ne sont pas enregistrés (pour ne pas écraser ceux de l'utilisateur).
    pub(crate) fn persists_settings(&self) -> bool {
        self.image.is_none() && self.screenshot.is_none()
    }

    /// Ouvre la source d'images : l'écran, ou l'image fixe.
    pub(crate) fn open_source(&self) -> Box<dyn ScreenSource> {
        match &self.image {
            Some(img) => Box::new(ImageScreen::new(RgbImage::clone(img))),
            None => Box::new(SystemScreen::new()),
        }
    }
}

//! Thème de l'appli : un tapis de jeu dans la pénombre, des cartes ivoire. La couleur vive est réservée à ce qui
//! demande l'attention (carte à vérifier, table chaude ou froide, main qui saute).

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Theme,
};

/// Couleur d'accent (sélection, « en direct »).
pub(crate) const ACCENT: Color32 = Color32::from_rgb(47, 158, 113);
/// Carte sûre, ou main à 21.
pub(crate) const SURE: Color32 = Color32::from_rgb(92, 214, 152);
/// Carte à vérifier.
pub(crate) const UNSURE: Color32 = Color32::from_rgb(255, 190, 46);
/// Table chaude, table froide.
pub(crate) const HOT: Color32 = Color32::from_rgb(255, 128, 82);
pub(crate) const COLD: Color32 = Color32::from_rgb(112, 178, 255);
/// Erreur.
pub(crate) const ERROR: Color32 = Color32::from_rgb(255, 116, 108);
/// Couleur des cœurs et carreaux.
pub(crate) const RED_SUIT: Color32 = Color32::from_rgb(206, 38, 44);
/// Couleur des piques et trèfles.
pub(crate) const BLACK_SUIT: Color32 = Color32::from_rgb(28, 28, 32);
/// Papier des cartes dessinées dans l'interface.
pub(crate) const PAPER: Color32 = Color32::from_rgb(250, 247, 238);
/// Fond derrière l'aperçu.
pub(crate) const STAGE: Color32 = Color32::from_rgb(11, 19, 17);
/// Fond des panneaux.
const PANEL: Color32 = Color32::from_rgb(21, 35, 31);
/// Surface posée sur un panneau : main du croupier, boutons.
pub(crate) const RAISED: Color32 = Color32::from_rgb(33, 51, 46);
/// Traits de séparation.
pub(crate) const LINE: Color32 = Color32::from_rgb(47, 68, 61);
/// Texte principal.
pub(crate) const TEXT: Color32 = Color32::from_rgb(240, 236, 224);
/// Texte secondaire.
pub(crate) const MUTED: Color32 = Color32::from_rgb(158, 178, 169);

/// Nom de la graisse épaisse, pour [`bold`].
const BOLD: &str = "epais";

/// Police épaisse : titres, totaux, hauteurs des cartes.
pub(crate) fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

/// Barlow Semi Condensed, suivie des polices d'egui pour les symboles qu'elle n'a pas.
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let regular: &[u8] = include_bytes!("../../assets/fonts/BarlowSemiCondensed-Medium.ttf");
    let thick: &[u8] = include_bytes!("../../assets/fonts/BarlowSemiCondensed-SemiBold.ttf");
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (family, name, data) in [
        (FontFamily::Proportional, "barlow", regular),
        (FontFamily::Name(BOLD.into()), "barlow-epais", thick),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(data)));
        let mut names = vec![name.to_owned()];
        names.extend(fallback.iter().cloned());
        fonts.families.insert(family, names);
    }
    fonts
}

/// Applique le thème à toute l'interface.
pub(crate) fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(Theme::Dark);
    ctx.style_mut_of(Theme::Dark, |style| {
        style.text_styles = [
            (TextStyle::Heading, bold(18.0)),
            (TextStyle::Body, FontId::new(15.0, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(15.0, FontFamily::Proportional)),
            (TextStyle::Small, FontId::new(13.0, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(13.0, FontFamily::Monospace)),
        ]
        .into();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(11.0, 5.0);
        style.spacing.interact_size.y = 30.0;
        style.spacing.slider_width = 150.0;
        style.spacing.menu_margin = egui::Margin::same(12);
        // Barre de défilement toujours visible, à côté du contenu et non par-dessus.
        style.spacing.scroll = egui::style::ScrollStyle::solid();
        style.spacing.scroll.bar_width = 7.0;

        let v = &mut style.visuals;
        v.panel_fill = PANEL;
        v.window_fill = Color32::from_rgb(27, 43, 38);
        v.extreme_bg_color = STAGE;
        v.faint_bg_color = RAISED;
        v.window_corner_radius = CornerRadius::same(10);
        v.menu_corner_radius = CornerRadius::same(10);
        v.window_stroke = Stroke::new(1.0, LINE);
        v.selection.bg_fill = Color32::from_rgb(32, 112, 80);
        v.selection.stroke = Stroke::new(1.0, TEXT);
        v.hyperlink_color = SURE;
        v.slider_trailing_fill = true;
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
            &mut v.widgets.noninteractive,
        ] {
            w.corner_radius = CornerRadius::same(7);
            w.fg_stroke.color = TEXT;
        }
        v.widgets.inactive.weak_bg_fill = RAISED;
        v.widgets.inactive.bg_fill = Color32::from_rgb(58, 82, 74);
        for w in [&mut v.widgets.hovered, &mut v.widgets.open] {
            w.weak_bg_fill = Color32::from_rgb(47, 71, 64);
            w.bg_fill = Color32::from_rgb(78, 108, 98);
            w.bg_stroke = Stroke::new(1.0, Color32::from_rgb(88, 120, 109));
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    });
}

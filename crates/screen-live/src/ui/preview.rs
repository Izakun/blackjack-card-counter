//! Aperçu en direct : image, cadres des cartes reconnues, curseur, tracé de zone.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, StrokeKind};
use screen_capture::Region;

use crate::app::{ScreenLiveApp, Tracing};
use crate::capture::Frame;
use crate::lang::tr;
use crate::ui::suit;
use crate::ui::theme::{ACCENT, LINE, MUTED, RAISED, STAGE, TEXT, bold};

const TRACE: Color32 = Color32::from_rgb(255, 59, 48);
/// Confiance à partir de laquelle une carte est « sûre ».
pub(crate) const SURE_FROM: f32 = 0.8;

/// Correspondance entre l'image capturée (zone du bureau) et le rectangle où elle est affichée.
#[derive(Debug, Clone, Copy)]
struct Placement {
    rect: Rect,
    region: Region,
    image_size: (u32, u32),
}

impl Placement {
    /// Image ajustée au rectangle disponible, sans déformation, centrée.
    fn fit(available: Rect, region: Region, image_size: (u32, u32)) -> Self {
        let (w, h) = (image_size.0.max(1) as f32, image_size.1.max(1) as f32);
        let scale = (available.width() / w).min(available.height() / h);
        let rect = Rect::from_center_size(available.center(), egui::vec2(w * scale, h * scale));
        Self {
            rect,
            region,
            image_size,
        }
    }

    fn scale(self) -> f32 {
        self.rect.width() / self.image_size.0.max(1) as f32
    }

    /// Pixel de l'image → point de l'écran de l'appli.
    fn to_screen(self, x: f32, y: f32) -> Pos2 {
        self.rect.min + egui::vec2(x, y) * self.scale()
    }

    /// Point du bureau → point de l'écran de l'appli.
    fn desktop_to_screen(self, x: i32, y: i32) -> Pos2 {
        let sx = self.image_size.0 as f32 / self.region.width.max(1) as f32;
        self.to_screen((x - self.region.x) as f32 * sx, (y - self.region.y) as f32 * sx)
    }

    /// Point de l'écran de l'appli → point du bureau (limité à la zone affichée).
    fn screen_to_desktop(self, p: Pos2) -> (i32, i32) {
        let p = self.rect.clamp(p);
        let k = self.region.width as f32 / self.rect.width().max(1.0);
        (
            self.region.x + ((p.x - self.rect.min.x) * k).round() as i32,
            self.region.y + ((p.y - self.rect.min.y) * k).round() as i32,
        )
    }
}

impl ScreenLiveApp {
    pub(crate) fn preview(&mut self, ui: &mut egui::Ui) {
        let available = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(available, egui::Sense::click_and_drag());
        if response.double_clicked() && self.tracing.is_none() && self.placing.is_none() {
            self.toggle_fullscreen(ui.ctx());
        }
        let Some(frame) = self.latest_frame() else {
            self.empty_state(ui, available);
            return;
        };
        let texture = upload(&mut self.texture, "apercu", ui.ctx(), &frame);
        let place = Placement::fit(available, frame.region, frame.image.dimensions());
        let painter = ui.painter_at(available);
        painter.rect_filled(available, 0.0, STAGE);
        painter.image(
            texture,
            place.rect,
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        if self.settings.detect_cards && self.tracing.is_none() {
            self.draw_cards(&painter, &place);
        }
        self.draw_slots(&painter, &place);
        if self.placing.is_some()
            && response.clicked()
            && let Some(p) = response
                .interact_pointer_pos()
                .filter(|&p| place.rect.contains(p))
        {
            self.place_slot(place.screen_to_desktop(p));
        }
        if self.settings.show_cursor {
            draw_cursor(&painter, &place);
        }
        if let Some(tracing) = self.tracing {
            self.trace(&painter, &response, &place, tracing);
        }
        self.draw_toast(&painter, available);
    }

    /// Aucune image encore : on dit pourquoi et quoi faire.
    fn empty_state(&self, ui: &egui::Ui, available: Rect) {
        let painter = ui.painter_at(available);
        painter.rect_filled(available, 0.0, STAGE);
        let (title, hint) = if self.paused {
            (tr().paused, tr().press_space)
        } else if self.source_region().is_none() {
            (tr().nothing, tr().nothing_hint)
        } else if self.capture.stats().error.is_some() {
            (tr().no_capture, tr().see_below)
        } else {
            (tr().starting, tr().first_image)
        };
        let c = available.center();
        painter.text(
            c - egui::vec2(0.0, 12.0),
            egui::Align2::CENTER_CENTER,
            title,
            bold(24.0),
            TEXT,
        );
        painter.text(
            c + egui::vec2(0.0, 16.0),
            egui::Align2::CENTER_CENTER,
            hint,
            egui::FontId::proportional(14.0),
            MUTED,
        );
        self.draw_toast(&painter, available);
    }

    /// Message récent, en bas au centre de l'aperçu.
    fn draw_toast(&self, painter: &egui::Painter, available: Rect) {
        let Some(message) = self.toast() else { return };
        let galley = painter.layout(
            message.to_owned(),
            egui::FontId::proportional(14.0),
            Color32::WHITE,
            available.width() - 80.0,
        );
        let size = galley.size() + egui::vec2(28.0, 16.0);
        let rect = Rect::from_center_size(
            egui::pos2(available.center().x, available.bottom() - 24.0 - size.y / 2.0),
            size,
        );
        painter.rect(rect, 8.0, RAISED, Stroke::new(1.0, LINE), StrokeKind::Inside);
        painter.galley(rect.min + egui::vec2(14.0, 8.0), galley, Color32::WHITE);
    }

    /// Numéro de chaque place de la table ; celle de l'utilisateur ressort.
    fn draw_slots(&self, painter: &egui::Painter, place: &Placement) {
        let slots = match &self.placing {
            Some(slots) => slots,
            None if self.settings.detect_cards && self.tracing.is_none() => &self.settings.slots,
            None => return,
        };
        for (i, &(x, y)) in slots.iter().enumerate() {
            if !place.region.contains(x, y) {
                continue;
            }
            let mine = self.placing.is_none() && self.settings.my_slot == Some(i + 1);
            let (fill, line) = if mine {
                (ACCENT, TEXT)
            } else {
                (Color32::from_black_alpha(170), MUTED)
            };
            let at = place.desktop_to_screen(x, y);
            painter.circle(at, 11.0, fill, Stroke::new(1.5, line));
            painter.text(at, egui::Align2::CENTER_CENTER, i + 1, bold(14.0), TEXT);
        }
    }

    /// Cadres des coins et nom de chaque carte reconnue.
    fn draw_cards(&self, painter: &egui::Painter, place: &Placement) {
        let Some(detection) = self.detection.result() else {
            return;
        };
        if detection.region != place.region {
            return; // analyse d'une autre zone : on attend la suivante
        }
        let at = Placement {
            image_size: detection.image_size,
            ..*place
        };
        for card in &detection.cards {
            let color = suit::confidence_color(card.confidence);
            for corner in &card.corners {
                let [x0, y0, x1, y1] = corner.bounds();
                painter.rect_stroke(
                    Rect::from_min_max(at.to_screen(x0, y0), at.to_screen(x1, y1)),
                    1.0,
                    Stroke::new(2.0, color),
                    StrokeKind::Outside,
                );
            }
            // Carte lue par ses symboles : son contour.
            if let Some(quad) = card.outline.filter(|_| card.corners.is_empty()) {
                let points: Vec<Pos2> = quad.0.iter().map(|p| at.to_screen(p.x, p.y)).collect();
                painter.add(egui::Shape::closed_line(points, Stroke::new(2.0, color)));
            }
            // Étiquette au-dessus du coin le plus haut (ou du contour).
            let top = card
                .corners
                .iter()
                .min_by(|a, b| a.bounds()[1].total_cmp(&b.bounds()[1]))
                .map(|c| (c.center.x, c.bounds()[1]))
                .or_else(|| {
                    card.outline.and_then(|q| {
                        q.0.into_iter()
                            .min_by(|a, b| a.y.total_cmp(&b.y))
                            .map(|p| (p.x, p.y))
                    })
                });
            let Some((top_x, top_y)) = top else { continue };
            let anchor = at.to_screen(top_x, top_y) - egui::vec2(0.0, 6.0);
            let font = bold(16.0);
            let text_color = suit::ink_on_dark(card.label.suit);
            let size = egui::vec2(suit::label_width(painter, card.label, &font), font.size + 3.0);
            let label = Rect::from_center_size(anchor - egui::vec2(0.0, size.y / 2.0), size)
                .expand2(egui::vec2(5.0, 2.0));
            painter.rect(
                label,
                4.0,
                Color32::from_black_alpha(215),
                Stroke::new(1.5, color),
                StrokeKind::Inside,
            );
            suit::paint_label(
                painter,
                label.min + egui::vec2(5.0, 2.0),
                card.label,
                &font,
                text_color,
            );
        }
    }

    /// Tracé d'une zone au glisser ; au relâchement, la zone devient la source.
    fn trace(
        &mut self,
        painter: &egui::Painter,
        response: &egui::Response,
        place: &Placement,
        mut tracing: Tracing,
    ) {
        painter.rect_filled(place.rect, 0.0, Color32::from_black_alpha(90));
        if response.drag_started() {
            tracing.start = response
                .interact_pointer_pos()
                .map(|p| place.screen_to_desktop(p));
            self.tracing = Some(tracing);
        }
        let (Some(start), Some(pointer)) = (
            tracing.start,
            response.interact_pointer_pos().or(response.hover_pos()),
        ) else {
            return;
        };
        let end = place.screen_to_desktop(pointer);
        let zone = Region::from_corners(start.0, start.1, end.0, end.1);
        let rect = Rect::from_two_pos(
            place.desktop_to_screen(zone.x, zone.y),
            place.desktop_to_screen(zone.right(), zone.bottom()),
        );
        painter.rect_stroke(rect, 0.0, Stroke::new(2.0, TRACE), StrokeKind::Outside);
        painter.text(
            rect.left_top() - egui::vec2(0.0, 4.0),
            egui::Align2::LEFT_BOTTOM,
            format!("{} × {}", zone.width, zone.height),
            egui::FontId::proportional(13.0),
            TRACE,
        );
        if response.drag_stopped() {
            self.finish_tracing(zone);
        }
    }
}

/// Met l'image dans la texture `slot` si elle a changé.
pub(crate) fn upload(
    slot: &mut Option<(egui::TextureHandle, u64)>,
    name: &str,
    ctx: &egui::Context,
    frame: &Frame,
) -> egui::TextureId {
    let (w, h) = frame.image.dimensions();
    let color = || egui::ColorImage::from_rgb([w as usize, h as usize], frame.image.as_raw());
    if let Some((texture, number)) = slot {
        if *number != frame.number {
            texture.set(color(), egui::TextureOptions::LINEAR);
            *number = frame.number;
        }
        return texture.id();
    }
    let texture = ctx.load_texture(name, color(), egui::TextureOptions::LINEAR);
    let id = texture.id();
    *slot = Some((texture, frame.number));
    id
}

/// Flèche du curseur (pointe en (0, 0)), découpée en triangles pour le remplissage.
const ARROW: [(f32, f32); 7] = [
    (0.0, 0.0),
    (0.0, 17.0),
    (4.0, 13.0),
    (7.0, 20.0),
    (10.0, 19.0),
    (7.0, 12.0),
    (12.0, 12.0),
];
const ARROW_TRIANGLES: [[usize; 3]; 5] = [[0, 1, 2], [0, 2, 5], [0, 5, 6], [2, 3, 4], [2, 4, 5]];

/// Redessine le curseur de la souris s'il est dans la zone affichée (la capture ne le contient pas).
fn draw_cursor(painter: &egui::Painter, place: &Placement) {
    let Some((x, y)) = screen_capture::cursor_position() else {
        return;
    };
    if !place.region.contains(x, y) {
        return;
    }
    let tip = place.desktop_to_screen(x, y);
    let points: Vec<Pos2> = ARROW.iter().map(|&(dx, dy)| tip + egui::vec2(dx, dy)).collect();
    let mut mesh = egui::Mesh::default();
    for &p in &points {
        mesh.colored_vertex(p, Color32::WHITE);
    }
    for [a, b, c] in ARROW_TRIANGLES {
        mesh.add_triangle(a as u32, b as u32, c as u32);
    }
    painter.add(egui::Shape::mesh(mesh));
    painter.add(egui::Shape::closed_line(points, Stroke::new(1.0, Color32::BLACK)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_round_trips_desktop_coordinates() {
        let region = Region::new(-1920, 0, 1920, 1080);
        let place = Placement::fit(
            Rect::from_min_size(Pos2::ZERO, egui::vec2(960.0, 1000.0)),
            region,
            (1920, 1080),
        );
        assert!((place.rect.width() - 960.0).abs() < 1e-3);
        assert!((place.rect.height() - 540.0).abs() < 1e-3);
        let p = place.desktop_to_screen(-960, 540);
        assert_eq!(place.screen_to_desktop(p), (-960, 540));
        // Hors de l'image : ramené au bord.
        assert_eq!(place.screen_to_desktop(Pos2::new(-50.0, -50.0)), (-1920, 0));
    }
}

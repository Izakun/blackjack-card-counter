//! Opérations d'image : redimensionnement, réduction, vignettes tournées, conversion en tenseur.

use image::{Rgb, RgbImage, imageops};

use crate::geometry::Point;

/// Gris de remplissage des deux modèles (hors image, bords des carrés).
pub(crate) const GRAY: u8 = 114;

/// Redimensionne avec un filtre bilinéaire anticrénelé (équivalent de `Image.resize(..., BILINEAR)` de Pillow).
#[must_use]
pub(crate) fn resize(img: &RgbImage, width: u32, height: u32) -> RgbImage {
    if img.dimensions() == (width, height) {
        return img.clone();
    }
    imageops::resize(img, width.max(1), height.max(1), imageops::FilterType::Triangle)
}

/// Réduit d'un facteur entier en faisant la moyenne de chaque bloc (équivalent de `Image.reduce` de Pillow).
#[must_use]
pub(crate) fn reduce(img: &RgbImage, factor: u32) -> RgbImage {
    if factor <= 1 {
        return img.clone();
    }
    let (w, h) = img.dimensions();
    let (ow, oh) = (w.div_ceil(factor), h.div_ceil(factor));
    RgbImage::from_fn(ow, oh, |ox, oy| {
        let (x0, y0) = (ox * factor, oy * factor);
        let (x1, y1) = ((x0 + factor).min(w), (y0 + factor).min(h));
        let mut sum = [0u32; 3];
        for y in y0..y1 {
            for x in x0..x1 {
                let p = img.get_pixel(x, y).0;
                (0..3).for_each(|c| sum[c] += u32::from(p[c]));
            }
        }
        let n = (x1 - x0) * (y1 - y0);
        Rgb(sum.map(|s| ((s + n / 2) / n) as u8))
    })
}

/// Copie `src` dans `dst` en (`dx`, `dy`), en coupant ce qui dépasse.
pub(crate) fn paste(dst: &mut RgbImage, src: &RgbImage, dx: i64, dy: i64) {
    imageops::replace(dst, src, dx, dy);
}

/// Lecture bilinéaire d'une image ; hors image, le gris des modèles.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Bilinear<'a> {
    data: &'a [u8],
    width: i64,
    height: i64,
}

impl<'a> Bilinear<'a> {
    pub(crate) fn new(img: &'a RgbImage) -> Self {
        Self {
            data: img.as_raw(),
            width: i64::from(img.width()),
            height: i64::from(img.height()),
        }
    }

    #[inline]
    fn pixel(&self, x: i64, y: i64) -> [f32; 3] {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return [f32::from(GRAY); 3];
        }
        let i = ((y * self.width + x) * 3) as usize;
        [
            f32::from(self.data[i]),
            f32::from(self.data[i + 1]),
            f32::from(self.data[i + 2]),
        ]
    }

    /// Valeur en (`x`, `y`), coordonnées d'index de pixel (centre du pixel (0, 0) en (0, 0)), comme `cv2.remap`.
    #[inline]
    pub(crate) fn at(&self, x: f32, y: f32) -> [f32; 3] {
        let (fx0, fy0) = (x.floor(), y.floor());
        let (x0, y0) = (fx0 as i64, fy0 as i64);
        let (ax, ay) = (x - fx0, y - fy0);
        let (p00, p10, p01, p11) = (
            self.pixel(x0, y0),
            self.pixel(x0 + 1, y0),
            self.pixel(x0, y0 + 1),
            self.pixel(x0 + 1, y0 + 1),
        );
        std::array::from_fn(|c| {
            let top = p00[c] + (p10[c] - p00[c]) * ax;
            let bottom = p01[c] + (p11[c] - p01[c]) * ax;
            top + (bottom - top) * ay
        })
    }
}

/// Une prise de vue d'une vignette : sens (radians) et agrandissement autour du coin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct View {
    pub(crate) turn: f32,
    pub(crate) zoom: f32,
}

/// Côté des vignettes du lecteur.
pub(crate) const CROP: usize = 48;

/// Écrit dans `out` (3 plans `CROP` × `CROP`, ordre bleu-vert-rouge, valeurs 0..1, ce qu'attend le lecteur) la
/// vignette centrée sur `center`, où un coin de diagonale `diagonal` occupe `CROP / zoom` pixels, tournée de
/// `view.turn`.
pub(crate) fn sample_patch_bgr(
    src: &Bilinear<'_>,
    center: Point,
    diagonal: f32,
    view: View,
    out: &mut [f32],
) {
    debug_assert_eq!(out.len(), 3 * CROP * CROP);
    let k = CROP as f32 / (diagonal * view.zoom);
    let (c, s) = (view.turn.cos() / k, view.turn.sin() / k);
    let half = CROP as f32 / 2.0;
    let plane = CROP * CROP;
    for j in 0..CROP {
        let v = j as f32 + 0.5 - half;
        for i in 0..CROP {
            let u = i as f32 + 0.5 - half;
            let rgb = src.at(center.x + c * u + s * v - 0.5, center.y - s * u + c * v - 0.5);
            let q = j * CROP + i;
            out[q] = rgb[2] / 255.0;
            out[plane + q] = rgb[1] / 255.0;
            out[2 * plane + q] = rgb[0] / 255.0;
        }
    }
}

/// Écrit `img` dans un tenseur NCHW rouge-vert-bleu, valeurs 0..1 (entrée du détecteur).
pub(crate) fn write_rgb_planes(img: &RgbImage, out: &mut [f32]) {
    let plane = (img.width() * img.height()) as usize;
    debug_assert_eq!(out.len(), 3 * plane);
    for (i, p) in img.as_raw().as_chunks::<3>().0.iter().enumerate() {
        out[i] = f32::from(p[0]) / 255.0;
        out[plane + i] = f32::from(p[1]) / 255.0;
        out[2 * plane + i] = f32::from(p[2]) / 255.0;
    }
}

/// Tourne `src` de `turn` radians autour de son centre, sur un fond gris assez grand pour tout contenir, dans le
/// sens où le détecteur le voit (voir `finder::unproject`).
#[must_use]
pub(crate) fn rotate_expand(src: &RgbImage, turn: f32) -> RgbImage {
    let (w, h) = (src.width() as f32, src.height() as f32);
    let (tw, th) = crate::geometry::turned(w, h, turn);
    let (ow, oh) = (tw.round().max(1.0) as u32, th.round().max(1.0) as u32);
    let (c, s) = (turn.cos(), turn.sin());
    let sampler = Bilinear::new(src);
    RgbImage::from_fn(ow, oh, |x, y| {
        let (dx, dy) = (x as f32 + 0.5 - ow as f32 / 2.0, y as f32 + 0.5 - oh as f32 / 2.0);
        let (u, v) = (w / 2.0 + c * dx + s * dy - 0.5, h / 2.0 - s * dx + c * dy - 0.5);
        Rgb(sampler.at(u, v).map(|x| x.round().clamp(0.0, 255.0) as u8))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(w: u32, h: u32) -> RgbImage {
        RgbImage::from_fn(w, h, |x, y| Rgb([(x * 10) as u8, (y * 10) as u8, 200]))
    }

    #[test]
    fn bilinear_matches_pixels_and_interpolates() {
        let img = gradient(8, 8);
        let b = Bilinear::new(&img);
        assert_eq!(b.at(3.0, 2.0), [30.0, 20.0, 200.0]);
        assert_eq!(b.at(3.5, 2.0), [35.0, 20.0, 200.0]);
        assert_eq!(b.at(-5.0, 2.0), [114.0; 3]);
    }

    #[test]
    fn patch_is_centered_and_turns() {
        // Une image dont seul le pixel (50, 50) est blanc : il doit arriver au centre de la vignette, quel que
        // soit le sens.
        let mut img = RgbImage::from_pixel(101, 101, Rgb([0, 0, 0]));
        img.put_pixel(50, 50, Rgb([255, 255, 255]));
        let b = Bilinear::new(&img);
        let mut out = vec![0.0; 3 * CROP * CROP];
        for turn in [0.0, std::f32::consts::FRAC_PI_2, std::f32::consts::PI] {
            // diagonal × zoom = 48 : échelle 1, un pixel de vignette par pixel d'image.
            sample_patch_bgr(
                &b,
                Point::new(50.0, 50.0),
                48.0,
                View { turn, zoom: 1.0 },
                &mut out,
            );
            let brightest = (0..CROP * CROP)
                .max_by(|&a, &b| out[a].total_cmp(&out[b]))
                .unwrap();
            let (i, j) = (brightest % CROP, brightest / CROP);
            assert!(
                (23..=24).contains(&i) && (23..=24).contains(&j),
                "sens {turn} : maximum en ({i}, {j})"
            );
        }
    }

    #[test]
    fn reduce_averages_blocks() {
        let img = RgbImage::from_fn(4, 2, |x, _| Rgb([if x < 2 { 0 } else { 200 }, 0, 0]));
        let small = reduce(&img, 2);
        assert_eq!(small.dimensions(), (2, 1));
        assert_eq!(small.get_pixel(0, 0).0[0], 0);
        assert_eq!(small.get_pixel(1, 0).0[0], 200);
        assert_eq!(reduce(&gradient(5, 5), 2).dimensions(), (3, 3));
    }

    #[test]
    fn rotate_quarter_turn_swaps_sides() {
        let img = gradient(6, 2);
        assert_eq!(
            rotate_expand(&img, std::f32::consts::FRAC_PI_2).dimensions(),
            (2, 6)
        );
        assert_eq!(rotate_expand(&img, 0.0), img);
    }

    #[test]
    fn rgb_planes_layout() {
        let img = RgbImage::from_fn(2, 1, |x, _| Rgb([if x == 0 { 255 } else { 0 }, 51, 0]));
        let mut out = vec![0.0; 6];
        write_rgb_planes(&img, &mut out);
        assert_eq!(out, vec![1.0, 0.0, 0.2, 0.2, 0.0, 0.0]);
    }
}

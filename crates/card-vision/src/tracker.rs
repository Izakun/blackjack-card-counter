//! Suivi des cartes d'une table de casino d'une image à l'autre.
//!
//! Une carte vue est gardée tant qu'elle est sur la table, même quand la main du croupier passe devant ou qu'une autre
//! carte la recouvre. Elle est oubliée lorsque le tapis est de nouveau visible à sa place, que plus aucune carte n'est
//! lisible (la donne est ramassée), ou qu'elle est restée cachée trop longtemps. Ses lectures s'additionnent : une lecture fausse au passage d'une main ne change pas son nom, et une carte incertaine se précise.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use image::RgbImage;

use crate::casino::paper;
use crate::geometry::{Card, Point};
use crate::hands::offset;
use crate::label::CardLabel;

/// Temps pendant lequel le tapis doit rester visible à la place d'une carte pour qu'elle soit partie.
const GONE_AFTER: Duration = Duration::from_millis(1500);
/// Tapis vu pendant ce temps à la place d'une carte : si du papier y reparaît sans qu'on la relise, c'en est une autre.
const EMPTIED_AFTER: Duration = Duration::from_millis(300);
/// Une carte jamais confirmée est oubliée après ce temps sans être revue.
const FORGET_DOUBT: Duration = Duration::from_millis(1000);
/// Une carte vue moins de `STEADY` fois (au passage, dans la main du croupier) est oubliée après ce temps sans être
/// revue, même si quelque chose cache sa place.
const FORGET_GLIMPSE: Duration = Duration::from_millis(4000);
const STEADY: u32 = 4;
/// Plus aucune carte lue nulle part pendant ce temps : le croupier a tout ramassé, quoi qu'on voie à leur place.
const CLEARED_AFTER: Duration = Duration::from_millis(2500);
/// Temps maximal d'une carte cachée par une main.
const UNDER_HAND: Duration = Duration::from_secs(6);
/// Temps maximal d'une carte illisible là où il y a du papier, sans qu'une carte lue la recouvre.
const UNREADABLE: Duration = Duration::from_secs(15);
/// Écart maximal entre deux vues d'une même carte, en largeurs et hauteurs de carte.
const SAME_PLACE: f32 = 0.3;
/// Même chose quand elles portent le même nom.
const SAME_CARD: f32 = 0.45;
/// Écart maximal d'une carte que le croupier a fait glisser : son ancienne place peut être couverte par ses voisines.
const SLID: f32 = 1.6;
/// Écart maximal d'une carte déplacée (paire séparée), dont l'ancienne place est vide.
const MOVED: f32 = 2.5;
/// Poids gardé par les anciennes lectures à chaque nouvelle : une carte remplacée finit par changer de nom.
const MEMORY: f32 = 0.9;
/// Une carte partie qui reparaît à la même place avant ce temps est la même (la caméra avait changé de plan).
const BACK_WITHIN: Duration = Duration::from_secs(12);
/// Confiance à partir de laquelle une carte n'a plus besoin d'être relue.
const SURE: f32 = 0.8;

/// Une carte suivie.
#[derive(Debug, Clone)]
struct Track {
    /// Numéro unique, d'un suivi à l'autre aussi.
    id: u64,
    /// Dernière vue de la carte.
    card: Card,
    /// Noms lus : poids, et meilleure confiance.
    votes: Vec<(CardLabel, f32, f32)>,
    /// Vue une fois sûrement, ou deux fois au même endroit.
    confirmed: bool,
    sightings: u32,
    last_seen: Instant,
    /// Depuis quand le tapis est visible à sa place.
    bare_since: Option<Instant>,
    /// Sa place est restée vide au moins [`EMPTIED_AFTER`].
    emptied: bool,
}

impl Track {
    fn new(card: Card, now: Instant) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            votes: vec![(card.label, card.confidence, card.confidence)],
            confirmed: card.confidence > 0.9 && card.corners.len() > 1,
            card,
            sightings: 1,
            last_seen: now,
            bare_since: None,
            emptied: false,
        }
    }

    fn see(&mut self, card: Card, now: Instant) {
        for vote in &mut self.votes {
            vote.1 *= MEMORY;
        }
        match self.votes.iter_mut().find(|v| v.0 == card.label) {
            Some(vote) => {
                vote.1 += card.confidence;
                vote.2 = vote.2.max(card.confidence);
                self.confirmed = true;
            }
            None => self.votes.push((card.label, card.confidence, card.confidence)),
        }
        self.card = card;
        self.sightings += 1;
        self.last_seen = now;
        self.bare_since = None;
        self.emptied = false;
    }

    /// Est-elle encore sur la table ? `read` : les cartes lues sur cette image.
    fn stays(&mut self, img: &RgbImage, read: &[Card], now: Instant) -> bool {
        if self.last_seen == now {
            return true;
        }
        let hidden = now - self.last_seen;
        let patience = match look_at(img, &self.card) {
            Place::Bare => {
                let since = *self.bare_since.get_or_insert(now);
                if now - since >= GONE_AFTER {
                    return false;
                }
                self.emptied |= now - since >= EMPTIED_AFTER;
                Duration::MAX
            }
            // La donne suivante est posée là où était cette carte.
            Place::Paper if self.emptied => return false,
            place => {
                self.bare_since = None;
                if place == Place::Hand {
                    UNDER_HAND
                } else if read.iter().any(|c| gap(&self.card, c) < 1.0) {
                    Duration::MAX
                } else {
                    UNREADABLE
                }
            }
        };
        let patience = match (self.confirmed, self.sightings) {
            (false, _) => FORGET_DOUBT,
            (true, ..STEADY) => patience.min(FORGET_GLIMPSE),
            (true, _) => patience,
        };
        hidden < patience
    }

    /// La carte telle qu'on la connaît, toutes lectures réunies.
    fn known(&self) -> Card {
        let mut card = self.card.clone();
        card.track = (self.sightings >= STEADY).then_some(self.id);
        let total: f32 = self.votes.iter().map(|v| v.1).sum();
        if let Some(&(label, weight, best)) = self.votes.iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
            card.label = label;
            card.confidence = best * weight / total.max(1e-6);
            for corner in &mut card.corners {
                corner.label = label;
                corner.confidence = card.confidence;
            }
        }
        card
    }
}

/// Ce qu'on voit à la place d'une carte qui n'a pas été relue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// Du papier : la carte, ou une autre par-dessus.
    Paper,
    /// Une main.
    Hand,
    /// Le tapis : la carte n'est plus là.
    Bare,
}

fn look_at(img: &RgbImage, card: &Card) -> Place {
    const STEPS: u8 = 12;
    let Some(quad) = card.outline else {
        return Place::Bare;
    };
    let [a, b, c, d] = quad.0;
    let mix = |p: Point, q: Point, t: f32| Point::new(p.x + (q.x - p.x) * t, p.y + (q.y - p.y) * t);
    let (mut white, mut skin, mut all) = (0_u32, 0_u32, 0_u32);
    for (i, j) in (0..STEPS).flat_map(|i| (0..STEPS).map(move |j| (i, j))) {
        let at = |k: u8| (f32::from(k) + 0.5) / f32::from(STEPS);
        let p = mix(mix(a, b, at(i)), mix(d, c, at(i)), at(j));
        if p.x < 0.0 || p.y < 0.0 || p.x >= img.width() as f32 || p.y >= img.height() as f32 {
            continue;
        }
        let pixel = img.get_pixel(p.x as u32, p.y as u32).0;
        all += 1;
        white += u32::from(paper(pixel));
        skin += u32::from(is_skin(pixel));
    }
    // Le tapis porte des inscriptions blanches ; elles n'en couvrent jamais près de la moitié.
    if all > 0 && white * 20 > all * 9 {
        Place::Paper
    } else if all > 0 && skin * 4 > all {
        Place::Hand
    } else {
        Place::Bare
    }
}

/// Peau éclairée : rouge plus fort que le vert, lui-même plus fort que le bleu, sans être vif.
fn is_skin([r, g, b]: [u8; 3]) -> bool {
    let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
    r > 80 && (12..90).contains(&(r - g)) && (0..70).contains(&(g - b))
}

/// Écart entre deux cartes, dans leur plus grande direction.
fn gap(a: &Card, b: &Card) -> f32 {
    let (x, y) = offset(a, b);
    x.max(y)
}

/// Le suivi des cartes d'une table.
#[derive(Debug, Default)]
pub(crate) struct TableTracker {
    tracks: Vec<Track>,
    /// Cartes parties depuis peu, et quand.
    gone: Vec<(Track, Instant)>,
    /// Depuis quand plus aucune carte n'est lue.
    unread_since: Option<Instant>,
}

impl TableTracker {
    /// Ajoute les cartes lues sur `img` et rend toutes celles qui sont sur la table.
    pub(crate) fn update(&mut self, img: &RgbImage, cards: Vec<Card>, now: Instant) -> Vec<Card> {
        if cards.is_empty() {
            self.unread_since.get_or_insert(now);
        } else {
            self.unread_since = None;
        }
        let cleared = self.unread_since.is_some_and(|t| now - t >= CLEARED_AFTER);
        if self.collected(img, &cards) {
            let old = self.tracks.drain(..).filter(|t| t.sightings >= STEADY);
            self.gone.extend(old.map(|t| (t, now)));
        }
        let mut left: Vec<Option<Card>> = cards.into_iter().map(Some).collect();
        self.recognize_again(img, &mut left, now);
        let read: Vec<Card> = self
            .tracks
            .iter()
            .filter(|t| t.last_seen == now)
            .map(|t| t.card.clone())
            .collect();
        let left_table = self
            .tracks
            .extract_if(.., |t| !t.stays(img, &read, now) || cleared && t.last_seen != now);
        self.gone
            .extend(left_table.filter(|t| t.sightings >= STEADY).map(|t| (t, now)));
        self.gone.retain(|(_, at)| now - *at < BACK_WITHIN);
        for card in left.into_iter().flatten() {
            let same =
                |(t, _): &(Track, Instant)| t.known().label == card.label && gap(&t.card, &card) < SAME_CARD;
            let track = if let Some(i) = self.gone.iter().position(same) {
                let mut back = self.gone.swap_remove(i).0;
                back.see(card, now);
                back
            } else {
                Track::new(card, now)
            };
            self.tracks.push(track);
        }
        self.tracks
            .iter()
            .filter(|t| t.confirmed)
            .map(Track::known)
            .collect()
    }

    /// Le croupier vient-il de tout ramasser ? Aucune carte connue n'est relue, et le tapis se voit à presque toutes
    /// leurs places. Sans attendre, car la donne suivante peut suivre de près ; si c'était un changement de plan, les
    /// cartes reprendront leur numéro en reparaissant.
    fn collected(&self, img: &RgbImage, read: &[Card]) -> bool {
        let known: Vec<&Track> = self.tracks.iter().filter(|t| t.confirmed).collect();
        let again = |t: &&Track| {
            let label = t.known().label;
            read.iter()
                .any(|c| c.label == label && gap(&t.card, c) < SAME_CARD)
        };
        let bare = |t: &&&Track| look_at(img, &t.card) == Place::Bare;
        known.len() >= 3
            && !known.iter().any(again)
            && known.iter().filter(bare).count() * 10 >= known.len() * 7
    }

    /// Donne chaque carte lue à la carte suivie la plus proche, d'abord parmi celles du même nom ; `left` garde les autres.
    fn recognize_again(&mut self, img: &RgbImage, left: &mut [Option<Card>], now: Instant) {
        let mut seen = vec![false; self.tracks.len()];
        // Une carte qui a glissé passe avant celle qu'on a posée à sa place, qui prendrait sinon son identité.
        for (same_name, reach) in [
            (true, SAME_CARD),
            (true, SLID),
            (false, SAME_PLACE),
            (true, MOVED),
        ] {
            let mut pairs = Vec::new();
            for (t, track) in self.tracks.iter().enumerate() {
                let name = track.known().label;
                if seen[t] {
                    continue;
                }
                for (c, card) in left.iter().enumerate() {
                    let Some(card) = card else { continue };
                    let distance = gap(&track.card, card);
                    let possible = match reach {
                        SLID => track.confirmed,
                        MOVED => track.confirmed && look_at(img, &track.card) == Place::Bare,
                        _ => true,
                    };
                    if distance < reach && (!same_name || name == card.label) && possible {
                        pairs.push((distance, t, c));
                    }
                }
            }
            pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, t, c) in pairs {
                if !seen[t]
                    && let Some(card) = left[c].take()
                {
                    self.tracks[t].see(card, now);
                    seen[t] = true;
                }
            }
        }
    }

    /// Rien à gagner à relire la même image : toutes les cartes sont sûres et à leur place.
    pub(crate) fn settled(&self) -> bool {
        self.tracks
            .iter()
            .all(|t| t.sightings >= STEADY && t.bare_since.is_none() && t.known().confidence >= SURE)
    }

    /// Oublie tout (changement de source).
    pub(crate) fn reset(&mut self) {
        self.tracks.clear();
        self.gone.clear();
        self.unread_since = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Corner;
    use crate::outline::Quad;

    const FELT: [u8; 3] = [20, 30, 45];
    const PAPER: [u8; 3] = [235, 232, 238];
    const SKIN: [u8; 3] = [200, 150, 120];

    /// Une carte de 80 × 60 centrée en (`x`, `y`).
    fn card(label: &str, x: f32, y: f32, confidence: f32) -> Card {
        let at = |dx: f32, dy: f32| Point::new(x + dx, y + dy);
        let label = label.parse().unwrap();
        Card {
            label,
            corners: vec![Corner {
                center: at(-25.0, -15.0),
                width: 20.0,
                height: 15.0,
                confidence,
                label,
            }],
            confidence,
            center: at(0.0, 0.0),
            outline: Some(Quad([
                at(-40.0, -30.0),
                at(40.0, -30.0),
                at(40.0, 30.0),
                at(-40.0, 30.0),
            ])),
            pips: None,
            track: None,
        }
    }

    /// Un tapis avec des rectangles de 80 × 60 centrés aux endroits donnés.
    fn table(spots: &[(f32, f32, [u8; 3])]) -> RgbImage {
        RgbImage::from_fn(600, 400, |x, y| {
            let on = |&&(cx, cy, _): &&(f32, f32, [u8; 3])| {
                (x as f32 - cx).abs() < 40.0 && (y as f32 - cy).abs() < 30.0
            };
            image::Rgb(spots.iter().find(on).map_or(FELT, |s| s.2))
        })
    }

    fn names(cards: &[Card]) -> Vec<String> {
        cards.iter().map(|c| c.label.code()).collect()
    }

    fn after(start: Instant, ms: u64) -> Instant {
        start + Duration::from_millis(ms)
    }

    #[test]
    fn the_next_deal_does_not_inherit_the_old_cards() {
        let places = [(100.0, 100.0), (250.0, 100.0), (400.0, 100.0)];
        let shown = table(&places.map(|(x, y)| (x, y, PAPER)));
        let deal = |names: [&str; 3]| -> Vec<Card> {
            names
                .iter()
                .zip(places)
                .map(|(n, (x, y))| card(n, x, y, 0.95))
                .collect()
        };
        let (mut t, start) = (TableTracker::default(), Instant::now());
        let mut old = Vec::new();
        for ms in [0, 200, 400, 600] {
            old = t.update(&shown, deal(["6D", "9D", "KS"]), after(start, ms));
        }
        // Une seule image de tapis nu, puis d'autres cartes aux mêmes places.
        assert!(t.update(&table(&[]), vec![], after(start, 800)).is_empty());
        let mut new = Vec::new();
        for ms in [1000, 1200, 1400, 1600] {
            new = t.update(&shown, deal(["10C", "2H", "5S"]), after(start, ms));
        }
        assert_eq!(names(&new), ["10C", "2H", "5S"]);
        assert!(new.iter().all(|n| old.iter().all(|o| o.track != n.track)));
    }

    #[test]
    fn a_card_whose_place_was_empty_is_not_under_the_new_one() {
        let (mut t, start) = (TableTracker::default(), Instant::now());
        for ms in [0, 200, 400, 600] {
            t.update(
                &table(&[(100.0, 100.0, PAPER)]),
                vec![card("6D", 100.0, 100.0, 0.95)],
                after(start, ms),
            );
        }
        for ms in [800, 1200] {
            t.update(&table(&[]), vec![], after(start, ms));
        }
        // La nouvelle carte recouvre la place de l'ancienne, un peu décalée.
        let now = table(&[(130.0, 100.0, PAPER)]);
        let seen = t.update(&now, vec![card("KS", 130.0, 100.0, 0.95)], after(start, 1400));
        assert!(!names(&seen).contains(&"6D".to_owned()));
    }

    #[test]
    fn a_card_under_a_hand_is_kept_until_the_felt_shows() {
        let (mut t, start) = (TableTracker::default(), Instant::now());
        let shown = table(&[(100.0, 100.0, PAPER)]);
        for ms in [0, 200, 400, 600] {
            t.update(&shown, vec![card("8C", 100.0, 100.0, 0.85)], after(start, ms));
        }
        let hidden = table(&[(100.0, 100.0, SKIN)]);
        assert_eq!(names(&t.update(&hidden, vec![], after(start, 2000))), ["8C"]);
        let empty = table(&[]);
        assert_eq!(names(&t.update(&empty, vec![], after(start, 2200))), ["8C"]);
        assert!(!t.settled());
        assert!(t.update(&empty, vec![], after(start, 4000)).is_empty());
        assert!(t.settled());
    }

    #[test]
    fn collected_cards_go_even_if_something_pale_lies_there() {
        let (mut t, start) = (TableTracker::default(), Instant::now());
        let pale = table(&[(100.0, 100.0, PAPER), (300.0, 100.0, SKIN), (500.0, 300.0, PAPER)]);
        let all = || {
            vec![
                card("8C", 100.0, 100.0, 0.9),
                card("KD", 300.0, 100.0, 0.9),
                card("5S", 500.0, 300.0, 0.9),
            ]
        };
        for ms in [0, 200, 400, 600] {
            t.update(&pale, all(), after(start, ms));
        }
        // Une seule carte encore lue : les autres sont gardées un moment, puis oubliées.
        let one = || vec![card("5S", 500.0, 300.0, 0.9)];
        assert_eq!(t.update(&pale, one(), after(start, 5000)).len(), 3);
        assert_eq!(names(&t.update(&pale, one(), after(start, 8000))), ["8C", "5S"]);
        assert_eq!(names(&t.update(&pale, one(), after(start, 16_000))), ["5S"]);
        // Plus rien de lisible : la table est vide.
        assert_eq!(t.update(&pale, vec![], after(start, 17_000)).len(), 1);
        assert!(t.update(&pale, vec![], after(start, 19_600)).is_empty());
    }

    #[test]
    fn a_card_keeps_its_number_when_the_camera_comes_back() {
        let (mut t, start) = (TableTracker::default(), Instant::now());
        let shown = table(&[(100.0, 100.0, PAPER)]);
        let cards = || vec![card("8C", 100.0, 100.0, 0.95)];
        t.update(&shown, cards(), start);
        assert_eq!(t.update(&shown, cards(), after(start, 200))[0].track, None);
        t.update(&shown, cards(), after(start, 400));
        let number = t.update(&shown, cards(), after(start, 600))[0].track;
        assert!(number.is_some());
        let elsewhere = table(&[]);
        t.update(&elsewhere, vec![], after(start, 1000));
        assert!(t.update(&elsewhere, vec![], after(start, 3000)).is_empty());
        assert_eq!(t.update(&shown, cards(), after(start, 6000))[0].track, number);
        // Bien plus tard, c'est une autre carte.
        t.update(&elsewhere, vec![], after(start, 7000));
        t.update(&elsewhere, vec![], after(start, 9000));
        for ms in [30_000, 30_200, 30_400] {
            t.update(&shown, cards(), after(start, ms));
        }
        let other = t.update(&shown, cards(), after(start, 30_600))[0].track;
        assert!(other.is_some() && other != number);
    }

    #[test]
    fn a_wrong_reading_in_passing_does_not_rename_the_card() {
        let (mut t, start) = (TableTracker::default(), Instant::now());
        let img = table(&[(100.0, 100.0, PAPER)]);
        for ms in [0, 200, 400] {
            t.update(&img, vec![card("8C", 100.0, 100.0, 0.8)], after(start, ms));
        }
        let cards = t.update(&img, vec![card("6C", 104.0, 101.0, 0.7)], after(start, 600));
        assert_eq!(names(&cards), ["8C"]);
        // Une autre carte vraiment posée là finit par l'emporter.
        for ms in 0..20 {
            t.update(
                &img,
                vec![card("6C", 104.0, 101.0, 0.9)],
                after(start, 800 + ms * 200),
            );
        }
        let cards = t.update(&img, vec![], after(start, 6000));
        assert_eq!(names(&cards), ["6C"]);
    }

    #[test]
    fn a_card_glimpsed_in_a_hand_does_not_stick() {
        let (mut t, start) = (TableTracker::default(), Instant::now());
        let img = table(&[(100.0, 100.0, SKIN)]);
        for ms in [0, 200] {
            t.update(&img, vec![card("8C", 100.0, 100.0, 0.8)], after(start, ms));
        }
        assert_eq!(t.update(&img, vec![], after(start, 1000)).len(), 1);
        assert!(t.update(&img, vec![], after(start, 5000)).is_empty());
    }

    #[test]
    fn a_split_moves_the_card_without_doubling_it() {
        let (mut t, start) = (TableTracker::default(), Instant::now());
        let pair = table(&[(200.0, 200.0, PAPER), (225.0, 175.0, PAPER)]);
        for ms in [0, 200] {
            let cards = vec![card("8C", 200.0, 200.0, 0.9), card("8H", 225.0, 175.0, 0.9)];
            t.update(&pair, cards, after(start, ms));
        }
        let split = table(&[(200.0, 200.0, PAPER), (330.0, 200.0, PAPER)]);
        let cards = vec![card("8C", 200.0, 200.0, 0.9), card("8H", 330.0, 200.0, 0.9)];
        let cards = t.update(&split, cards, after(start, 400));
        assert_eq!(names(&cards), ["8C", "8H"]);
        assert!((cards[1].center.x - 330.0).abs() < 1.0);
    }

    #[test]
    fn a_card_pushed_aside_is_not_counted_twice() {
        // Le croupier décale son roi pour poser une carte, qui couvre l'ancienne place.
        let (mut t, start) = (TableTracker::default(), Instant::now());
        let img = table(&[(200.0, 200.0, PAPER), (270.0, 200.0, PAPER)]);
        for ms in [0, 200, 400, 600] {
            t.update(&img, vec![card("KD", 250.0, 200.0, 0.9)], after(start, ms));
        }
        let cards = || vec![card("KD", 200.0, 200.0, 0.9), card("3S", 235.0, 200.0, 0.9)];
        t.update(&img, cards(), after(start, 800));
        assert_eq!(names(&t.update(&img, cards(), after(start, 1000))), ["KD", "3S"]);
    }

    #[test]
    fn a_hand_shifted_to_make_room_keeps_its_cards() {
        let (mut t, start) = (TableTracker::default(), Instant::now());
        let img = table(&[
            (200.0, 200.0, PAPER),
            (270.0, 200.0, PAPER),
            (340.0, 200.0, PAPER),
        ]);
        for ms in [0, 200, 400, 600] {
            let cards = vec![card("KD", 270.0, 200.0, 0.9), card("3S", 305.0, 200.0, 0.9)];
            t.update(&img, cards, after(start, ms));
        }
        // Les deux glissent d'une demi-carte ; la nouvelle prend la place de la dernière.
        for ms in [800, 1000, 1200, 1400] {
            let cards = vec![
                card("KD", 230.0, 200.0, 0.9),
                card("3S", 265.0, 200.0, 0.9),
                card("4S", 305.0, 200.0, 0.9),
            ];
            t.update(&img, cards, after(start, ms));
        }
        assert_eq!(
            names(&t.update(&img, vec![], after(start, 6000))),
            ["KD", "3S", "4S"]
        );
    }

    #[test]
    fn two_identical_cards_stay_two_and_a_doubtful_one_must_be_seen_twice() {
        let (mut t, start) = (TableTracker::default(), Instant::now());
        let img = table(&[(200.0, 200.0, PAPER), (225.0, 170.0, PAPER)]);
        let both = || vec![card("QC", 200.0, 200.0, 0.7), card("QC", 240.0, 170.0, 0.7)];
        assert!(t.update(&img, both(), start).is_empty());
        assert_eq!(names(&t.update(&img, both(), after(start, 200))), ["QC", "QC"]);
        assert!(!t.settled());
    }
}

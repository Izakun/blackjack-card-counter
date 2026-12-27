//! Règles du blackjack : total d'une main, et comptage des cartes sorties du sabot (méthode Hi-Lo).

use crate::lang::{fill, tr};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use card_vision::{Card, CardLabel, Hand, Holder, Rank};
use screen_capture::Region;

use crate::detection::Detection;

/// Total d'une main.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Total {
    /// Meilleur total, un as valant 11 s'il ne fait pas dépasser 21.
    pub(crate) points: u32,
    /// Un as y vaut 11 : le total peut baisser de 10.
    pub(crate) soft: bool,
    /// Un as et une bûche ou un 10, en deux cartes.
    natural: bool,
}

impl Total {
    /// Total des cartes `ranks`.
    pub(crate) fn of(ranks: impl IntoIterator<Item = Rank>) -> Self {
        let (mut low, mut aces, mut cards) = (0, 0, 0);
        for rank in ranks {
            low += points(rank);
            aces += u32::from(rank == Rank::Ace);
            cards += 1;
        }
        let soft = aces > 0 && low <= 11;
        let points = if soft { low + 10 } else { low };
        Self {
            points,
            soft,
            natural: cards == 2 && points == 21,
        }
    }

    /// Total d'une main séparée : un as et un 10 n'y font qu'un simple 21.
    pub(crate) fn after_split(self) -> Self {
        Self {
            natural: false,
            ..self
        }
    }

    /// Total de `hand`, dont les cartes sont `cards`.
    pub(crate) fn of_hand<'a>(hand: &Hand, cards: impl IntoIterator<Item = &'a Card>) -> Self {
        let total = Self::of(cards.into_iter().map(|c| c.label.rank));
        if hand.split.is_some() {
            total.after_split()
        } else {
            total
        }
    }

    /// La main a dépassé 21.
    pub(crate) fn bust(self) -> bool {
        self.points > 21
    }

    /// « 17 », « 7/17 » avec un as souple, « Blackjack », « 23 sauté ».
    pub(crate) fn text(self) -> String {
        if self.natural {
            tr().blackjack.to_owned()
        } else if self.bust() {
            fill(tr().bust, &[&self.points])
        } else if self.soft && self.points < 21 {
            format!("{}/{}", self.points - 10, self.points)
        } else {
            self.points.to_string()
        }
    }
}

/// Valeur d'une carte, l'as comptant 1.
pub(crate) fn points(rank: Rank) -> u32 {
    let place = Rank::ALL.iter().position(|&r| r == rank).unwrap_or(0) as u32;
    (place + 1).min(10)
}

/// Valeur Hi-Lo : +1 du 2 au 6, 0 du 7 au 9, −1 du 10 à l'as.
fn hi_lo(rank: Rank) -> i32 {
    match points(rank) {
        2..=6 => 1,
        7..=9 => 0,
        _ => -1,
    }
}

/// Où en est la table, d'après le compte vrai.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Heat {
    /// Il reste surtout des grosses cartes : favorable au joueur.
    Hot,
    Neutral,
    /// Il reste surtout des petites cartes : favorable au croupier.
    Cold,
}

/// Le compte du sabot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Count {
    /// Somme des valeurs Hi-Lo des cartes sorties.
    pub(crate) running: i32,
    /// Cartes sorties.
    pub(crate) seen: u32,
}

impl Count {
    /// Compte vrai à partir duquel la table est chaude (ou froide, en négatif).
    pub(crate) const THRESHOLD: f32 = 2.0;

    fn of(ranks: impl IntoIterator<Item = Rank>) -> Self {
        ranks.into_iter().fold(Self::default(), |c, rank| Self {
            running: c.running + hi_lo(rank),
            seen: c.seen + 1,
        })
    }

    fn plus(self, o: Self) -> Self {
        Self {
            running: self.running + o.running,
            seen: self.seen + o.seen,
        }
    }

    /// Compte par jeu restant dans un sabot de `decks` jeux.
    pub(crate) fn per_deck(self, decks: u32) -> f32 {
        let left = decks as f32 - self.seen as f32 / 52.0;
        self.running as f32 / left.max(0.5)
    }

    /// La table est-elle chaude, froide ou neutre ?
    pub(crate) fn heat(self, decks: u32) -> Heat {
        let count = self.per_deck(decks);
        if count >= Self::THRESHOLD {
            Heat::Hot
        } else if count <= -Self::THRESHOLD {
            Heat::Cold
        } else {
            Heat::Neutral
        }
    }
}

/// Une carte comptée depuis moins longtemps peut être une ancienne carte déplacée.
const JUST_ARRIVED: Duration = Duration::from_secs(4);

/// Table vide depuis ce temps, plus long que les mises entre deux donnes : le sabot est sans doute changé.
const SHOE_PAUSE: Duration = Duration::from_secs(30);

/// La table doit rester chaude ce temps avant le signal : une carte mal lue est souvent corrigée entre-temps.
const HOT_FOR: Duration = Duration::from_secs(3);
/// Le signal ne resonne qu'après être redescendu sous ce compte par jeu : pas de répétition autour du seuil.
const COOLED: f32 = 1.0;

/// Cartes sorties pendant une donne.
#[derive(Debug, Default)]
struct Round {
    /// Cartes vues sur la table, par numéro de suivi : une carte n'y est qu'une fois, et son nom peut être corrigé.
    table: HashMap<u64, TableCard>,
    /// Main du croupier vue dans sa zone, avec les numéros de suivi.
    dealer: Vec<(u64, Rank)>,
}

#[derive(Debug, Clone, Copy)]
struct TableCard {
    label: CardLabel,
    dealer: bool,
    /// Première fois qu'elle a été comptée.
    since: Instant,
}

impl Round {
    fn count(&self) -> Count {
        // Le croupier peut être vu deux fois, sur la table et dans sa zone : la zone l'emporte.
        let from_table = |c: &&TableCard| !c.dealer || self.dealer.is_empty();
        Count::of(self.table.values().filter(from_table).map(|c| c.label.rank))
            .plus(Count::of(self.dealer.iter().map(|c| c.1)))
    }

    fn is_empty(&self) -> bool {
        self.table.is_empty() && self.dealer.is_empty()
    }
}

/// Période pendant laquelle la table est chaude.
#[derive(Debug, Clone, Copy, Default)]
enum HotSpell {
    #[default]
    None,
    /// Chaude depuis cet instant, le signal n'a pas encore sonné.
    Since(Instant),
    /// Le signal a sonné.
    Signalled,
}

/// Compte les cartes au fil des donnes.
#[expect(
    clippy::struct_excessive_bools,
    reason = "faits indépendants, vus sur l'écran"
)]
#[derive(Debug, Default)]
pub(crate) struct ShoeCounter {
    /// Donnes terminées, sauf la dernière.
    past: Count,
    /// Dernière donne terminée : elle reprend si ses cartes reparaissent (la caméra avait changé de plan).
    last: Round,
    round: Round,
    region: Option<Region>,
    dealer_region: Option<Region>,
    /// La zone du croupier vient de changer : sa main va être relue sous d'autres numéros.
    dealer_moved: bool,
    dealer_shown: bool,
    table_shown: bool,
    /// Numéros des cartes de la dernière image de la table.
    on_table: Vec<u64>,
    /// Depuis quand il n'y a plus de carte nulle part.
    empty_since: Option<Instant>,
    /// Compte au moment où le sabot a paru fini, tant que l'utilisateur n'a pas répondu.
    finished: Option<Count>,
    /// Il a répondu non pendant cette pause.
    dismissed: bool,
    /// Nombre de jeux du sabot, si le signal « table chaude » est demandé.
    pub(crate) hot_signal: Option<u32>,
    spell: HotSpell,
}

impl ShoeCounter {
    /// Compte de toutes les cartes sorties.
    pub(crate) fn count(&self) -> Count {
        self.past.plus(self.last.count()).plus(self.round.count())
    }

    /// Nouveau sabot : tout repart de zéro.
    pub(crate) fn reset(&mut self) {
        self.past = Count::default();
        self.last = Round::default();
        self.round = Round::default();
        self.finished = None;
    }

    /// Faut-il sonner ? Vrai une seule fois, quand la table est restée chaude assez longtemps.
    pub(crate) fn turns_hot(&mut self, now: Instant) -> bool {
        let Some(decks) = self.hot_signal else {
            self.spell = HotSpell::None;
            return false;
        };
        let count = self.count();
        let hot = count.heat(decks) == Heat::Hot;
        let cooled = count.per_deck(decks) < COOLED;
        self.spell = match self.spell {
            HotSpell::None if hot => HotSpell::Since(now),
            HotSpell::Since(start) if hot && now - start >= HOT_FOR => {
                self.spell = HotSpell::Signalled;
                return true;
            }
            HotSpell::Since(_) if !hot => HotSpell::None,
            HotSpell::Signalled if cooled => HotSpell::None,
            same => same,
        };
        false
    }

    /// Le sabot paraît-il fini ? Vrai quand la carte de coupe, prévue après `cut` cartes, a dû sortir et que la table
    /// reste vide ; et jusqu'à la réponse, [`Self::accept_end`] ou [`Self::dismiss_end`].
    pub(crate) fn seems_over(&mut self, cut: u32, now: Instant) -> bool {
        let count = self.count();
        // Des cartes ont pu échapper à la lecture : on n'attend pas que le nombre y soit tout à fait.
        let enough = count.seen * 4 >= cut * 3;
        let paused = self.empty_since.is_some_and(|t| now - t >= SHOE_PAUSE);
        if self.finished.is_none() && !self.dismissed && enough && paused {
            self.past = count;
            self.last = Round::default();
            self.finished = Some(count);
        }
        self.finished.is_some()
    }

    /// Le sabot était bien fini : ses cartes sont retirées du compte, pas celles sorties depuis.
    pub(crate) fn accept_end(&mut self) {
        if let Some(old) = self.finished.take() {
            self.past = Count {
                running: self.past.running - old.running,
                seen: self.past.seen.saturating_sub(old.seen),
            };
        }
    }

    /// Le sabot continue ; la question ne sera pas reposée pendant cette pause.
    pub(crate) fn dismiss_end(&mut self) {
        self.finished = None;
        self.dismissed = true;
    }

    /// La zone du croupier n'est plus regardée.
    pub(crate) fn forget_dealer_zone(&mut self) {
        self.dealer_region = None;
        self.dealer_shown = false;
    }

    /// Cartes lues sur la table.
    pub(crate) fn table(&mut self, seen: &Detection) {
        if self.region.replace(seen.region).is_some_and(|r| r != seen.region) {
            // Autre cadrage : les cartes de la donne en cours vont être relues sous d'autres numéros.
            self.round = Round::default();
        }
        let now = Instant::now();
        let dealers: Vec<usize> = seen
            .hands
            .iter()
            .filter(|h| h.holder == Holder::Dealer)
            .flat_map(|h| h.cards.iter().copied())
            .collect();
        let live: Vec<(u64, TableCard)> = seen
            .cards
            .iter()
            .enumerate()
            .filter(|(_, c)| !self.dealer_region.is_some_and(|zone| seen.shows(c, zone)))
            .filter_map(|(i, c)| {
                let card = TableCard {
                    label: c.label,
                    dealer: dealers.contains(&i),
                    since: now,
                };
                Some((c.track?, card))
            })
            .collect();
        if live.iter().any(|(id, _)| self.last.table.contains_key(id)) {
            self.resume_last();
        }
        for (id, card) in &live {
            let known = self.round.table.entry(*id).or_insert(*card);
            (known.label, known.dealer) = (card.label, card.dealer);
        }
        self.merge_moved(&live, now);
        self.on_table = live.into_iter().map(|(id, _)| id).collect();
        self.table_shown = !seen.cards.is_empty();
        self.end_round();
    }

    /// Cartes lues dans la zone du croupier.
    pub(crate) fn dealer(&mut self, seen: &Detection) {
        if self.dealer_region.replace(seen.region) != Some(seen.region) {
            self.dealer_moved = true;
        }
        if self.dealer_moved && seen.cards.is_empty() && seen.analyses < 2 {
            return; // une carte n'est rendue qu'à sa deuxième lecture : la zone n'est peut-être pas vide
        }
        self.dealer_shown = !seen.cards.is_empty();
        let hand: Vec<(u64, Rank)> = seen
            .cards
            .iter()
            .filter_map(|c| Some((c.track?, c.label.rank)))
            .collect();
        if !hand.is_empty() {
            let shared = |old: &[(u64, Rank)]| old.iter().any(|o| hand.iter().any(|c| c.0 == o.0));
            if shared(&self.last.dealer) {
                self.resume_last();
            }
            if !shared(&self.round.dealer) {
                let old = std::mem::take(&mut self.round.dealer);
                let same_hand = self.dealer_moved && old.iter().any(|o| hand.iter().any(|c| c.1 == o.1));
                if !same_hand {
                    // Une tout autre main : l'ancienne est finie, même si la table n'a jamais été vue vide.
                    self.past = self.past.plus(Count::of(old.into_iter().map(|c| c.1)));
                }
            }
            self.dealer_moved = false;
            // Sa main ne fait que grandir : une lecture plus courte a manqué une carte.
            if hand.len() >= self.round.dealer.len() {
                self.round.dealer = hand;
            }
        }
        self.end_round();
    }

    /// Une carte disparaît alors qu'une autre du même nom vient d'apparaître : c'est la même, déplacée trop loin pour
    /// avoir été suivie. Elle ne compte qu'une fois.
    fn merge_moved(&mut self, live: &[(u64, TableCard)], now: Instant) {
        let mut arrived: Vec<(u64, CardLabel)> = live
            .iter()
            .filter(|(id, _)| {
                let known = self.round.table.get(id);
                known.is_some_and(|c| now - c.since < JUST_ARRIVED)
            })
            .map(|(id, c)| (*id, c.label))
            .collect();
        for id in &self.on_table {
            if live.iter().any(|(other, _)| other == id) {
                continue;
            }
            let Some(gone) = self.round.table.get(id).copied() else {
                continue;
            };
            if let Some(i) = arrived.iter().position(|a| a.0 > *id && a.1 == gone.label) {
                arrived.swap_remove(i);
                self.round.table.remove(id);
            }
        }
    }

    /// Les cartes de la dernière donne ont reparu : elle n'était pas finie.
    fn resume_last(&mut self) {
        let last = std::mem::take(&mut self.last);
        self.round.table.extend(last.table);
        if self.round.dealer.is_empty() {
            self.round.dealer = last.dealer;
        }
    }

    /// Finit la donne s'il n'y a plus aucune carte nulle part.
    fn end_round(&mut self) {
        if self.dealer_shown || self.table_shown {
            self.empty_since = None;
            self.dismissed = false;
            return;
        }
        self.empty_since.get_or_insert_with(Instant::now);
        if !self.round.is_empty() {
            let last = std::mem::replace(&mut self.last, std::mem::take(&mut self.round));
            self.past = self.past.plus(last.count());
        }
    }
}

/// Le compteur, partagé entre l'interface et les threads de reconnaissance.
#[derive(Debug, Clone, Default)]
pub(crate) struct SharedCounter(Arc<Mutex<ShoeCounter>>);

impl SharedCounter {
    pub(crate) fn lock(&self) -> MutexGuard<'_, ShoeCounter> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use card_vision::Point;

    use super::*;

    fn total(codes: &str) -> Total {
        Total::of(codes.split(' ').map(rank))
    }

    fn rank(symbol: &str) -> Rank {
        Rank::ALL.into_iter().find(|r| r.symbol() == symbol).unwrap()
    }

    /// Une image : cartes (numéro de suivi, hauteur, abscisse), les `dealers` premières étant celles du croupier.
    fn seen(cards: &[(u64, &str, f32)], dealers: usize) -> Detection {
        Detection {
            cards: cards
                .iter()
                .map(|&(id, symbol, x)| Card {
                    label: format!("{symbol}S").parse().unwrap(),
                    corners: Vec::new(),
                    confidence: 0.9,
                    center: Point::new(x, 100.0),
                    outline: None,
                    pips: None,
                    track: Some(id),
                })
                .collect(),
            hands: vec![Hand {
                holder: Holder::Dealer,
                split: None,
                cards: (0..dealers).collect(),
            }],
            region: Region::new(0, 0, 800, 600),
            image_size: (800, 600),
            elapsed: Duration::ZERO,
            analyses: 1,
        }
    }

    #[test]
    fn totals_follow_the_rules() {
        assert_eq!(total("K 7").text(), "17");
        assert_eq!(total("A 6").text(), "7/17");
        assert_eq!(total("A A 9").text(), "21");
        assert_eq!(total("A 6 K").text(), "17");
        assert_eq!(total("A K").text(), "Blackjack");
        assert_eq!(total("A K").after_split().text(), "21");
        assert_eq!(total("7 7 7").text(), "21");
        assert_eq!(total("4 9 2 8").text(), "23 sauté");
        assert!(total("4 9 2 8").bust());
    }

    #[test]
    fn heat_depends_on_the_decks_left() {
        let count = Count { running: 8, seen: 52 };
        assert!((count.per_deck(5) - 2.0).abs() < 1e-6);
        assert_eq!(count.heat(5), Heat::Hot);
        assert_eq!(count.heat(8), Heat::Neutral);
        assert_eq!(
            Count {
                running: -8,
                seen: 52
            }
            .heat(5),
            Heat::Cold
        );
    }

    #[test]
    fn each_card_counts_once_from_deal_to_deal() {
        let mut shoe = ShoeCounter::default();
        for _ in 0..3 {
            shoe.table(&seen(&[(1, "5", 100.0), (2, "K", 200.0)], 0));
        }
        assert_eq!(shoe.count(), Count { running: 0, seen: 2 });
        // Un nom corrigé remplace l'ancien ; une carte ramassée reste comptée.
        shoe.table(&seen(&[(1, "5", 100.0), (2, "6", 200.0)], 0));
        shoe.table(&seen(&[(2, "6", 200.0)], 0));
        assert_eq!(shoe.count(), Count { running: 2, seen: 2 });
        // La caméra change de plan, puis revient : rien n'est compté deux fois.
        shoe.table(&seen(&[], 0));
        shoe.table(&seen(&[(2, "6", 200.0)], 0));
        assert_eq!(shoe.count(), Count { running: 2, seen: 2 });
        // Donne suivante.
        shoe.table(&seen(&[], 0));
        shoe.table(&seen(&[(3, "A", 100.0)], 0));
        assert_eq!(shoe.count(), Count { running: 1, seen: 3 });
        shoe.reset();
        assert_eq!(shoe.count(), Count::default());
    }

    #[test]
    fn the_end_of_the_shoe_is_noticed_and_new_cards_are_kept() {
        let mut shoe = ShoeCounter::default();
        shoe.table(&seen(&[(1, "5", 100.0), (2, "6", 200.0), (3, "4", 300.0)], 0));
        let later = Instant::now() + SHOE_PAUSE * 2;
        assert!(!shoe.seems_over(4, later)); // des cartes sur la table
        shoe.table(&seen(&[], 0));
        assert!(!shoe.seems_over(4, Instant::now())); // pause trop courte
        assert!(!shoe.seems_over(100, later)); // loin de la coupe
        assert!(shoe.seems_over(4, later));
        // Réponse tardive : le nouveau sabot a commencé, sa carte reste comptée.
        shoe.table(&seen(&[(9, "K", 100.0)], 0));
        assert!(shoe.seems_over(4, later));
        assert_eq!(shoe.count(), Count { running: 2, seen: 4 });
        shoe.accept_end();
        assert_eq!(shoe.count(), Count { running: -1, seen: 1 });
        assert!(!shoe.seems_over(4, later));
    }

    #[test]
    fn a_refused_end_is_not_asked_again_during_the_pause() {
        let mut shoe = ShoeCounter::default();
        shoe.table(&seen(&[(1, "5", 100.0)], 0));
        shoe.table(&seen(&[], 0));
        let later = Instant::now() + SHOE_PAUSE * 2;
        assert!(shoe.seems_over(1, later));
        shoe.dismiss_end();
        shoe.table(&seen(&[], 0));
        assert!(!shoe.seems_over(1, later));
        assert_eq!(shoe.count(), Count { running: 1, seen: 1 });
        shoe.table(&seen(&[(2, "6", 100.0)], 0));
        shoe.table(&seen(&[], 0));
        assert!(shoe.seems_over(1, Instant::now() + SHOE_PAUSE * 2));
    }

    #[test]
    fn the_hot_signal_sounds_once_per_hot_spell() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let mut shoe = ShoeCounter::default();
        let count = |running| Count { running, seen: 0 };
        shoe.past = count(4);
        assert!(!shoe.turns_hot(at(0)) && !shoe.turns_hot(at(9))); // signal non demandé
        shoe.hot_signal = Some(2);
        assert!(!shoe.turns_hot(at(10)) && !shoe.turns_hot(at(12)));
        assert!(shoe.turns_hot(at(13)));
        assert!(!shoe.turns_hot(at(30)));
        // Juste sous le seuil, puis de nouveau dessus : même période.
        shoe.past = count(3);
        assert!(!shoe.turns_hot(at(31)));
        shoe.past = count(4);
        assert!(!shoe.turns_hot(at(32)) && !shoe.turns_hot(at(40)));
        // Vraiment refroidie, puis chaude un instant (lecture corrigée), puis pour de bon.
        shoe.past = count(1);
        assert!(!shoe.turns_hot(at(41)));
        shoe.past = count(5);
        assert!(!shoe.turns_hot(at(42)));
        shoe.past = count(1);
        assert!(!shoe.turns_hot(at(44)));
        shoe.past = count(5);
        assert!(!shoe.turns_hot(at(46)));
        assert!(shoe.turns_hot(at(49)));
    }

    #[test]
    fn a_card_moved_far_away_counts_once() {
        let mut shoe = ShoeCounter::default();
        shoe.table(&seen(&[(1, "5", 100.0), (2, "K", 200.0)], 0));
        // Le 5 est relu plus loin sous un autre numéro, avant que l'ancien ne disparaisse.
        shoe.table(&seen(&[(1, "5", 100.0), (2, "K", 200.0), (3, "5", 500.0)], 0));
        assert_eq!(shoe.count(), Count { running: 1, seen: 3 });
        shoe.table(&seen(&[(2, "K", 200.0), (3, "5", 500.0)], 0));
        assert_eq!(shoe.count(), Count { running: 0, seen: 2 });
        // Le roi est ramassé sans qu'un autre arrive : il reste compté.
        shoe.table(&seen(&[(3, "5", 500.0)], 0));
        assert_eq!(shoe.count(), Count { running: 0, seen: 2 });
    }

    #[test]
    fn a_dealer_zone_drawn_again_does_not_count_its_hand_twice() {
        let at = |x: i32, cards: &[(u64, &str, f32)]| {
            let mut zone = seen(cards, cards.len());
            zone.region = Region::new(x, 0, 200, 100);
            zone
        };
        let once = Count { running: 2, seen: 2 };
        let mut shoe = ShoeCounter::default();
        shoe.dealer(&at(1000, &[(7, "5", 10.0), (8, "4", 50.0)]));
        assert_eq!(shoe.count(), once);
        // Zone retracée : rien à la première lecture, puis les mêmes cartes sous d'autres numéros, une à une.
        shoe.dealer(&at(990, &[]));
        shoe.dealer(&at(990, &[(17, "5", 12.0)]));
        shoe.dealer(&at(990, &[(17, "5", 12.0), (18, "4", 52.0)]));
        assert_eq!(shoe.count(), once);
        // Zone retirée, puis tracée de nouveau.
        shoe.forget_dealer_zone();
        shoe.dealer(&at(990, &[(27, "5", 12.0), (28, "4", 52.0)]));
        assert_eq!(shoe.count(), once);
        // Une vraie nouvelle main compte, même identique.
        shoe.dealer(&at(990, &[(37, "5", 12.0), (38, "4", 52.0)]));
        assert_eq!(shoe.count(), Count { running: 4, seen: 4 });
    }

    #[test]
    fn a_dealer_seen_in_both_zones_counts_once() {
        let mut shoe = ShoeCounter::default();
        let table = seen(&[(1, "5", 300.0), (2, "9", 100.0)], 1);
        let mut zone = seen(&[(7, "5", 10.0), (8, "4", 50.0)], 2);
        zone.region = Region::new(1000, 0, 200, 100);
        shoe.table(&table);
        shoe.dealer(&zone);
        shoe.table(&table);
        assert_eq!(shoe.count(), Count { running: 2, seen: 3 });
        // La donne ne finit que lorsque les deux zones sont vides.
        shoe.table(&seen(&[], 0));
        assert!(!shoe.round.is_empty());
        zone.cards.clear();
        shoe.dealer(&zone);
        assert!(shoe.round.is_empty());
        assert_eq!(shoe.count(), Count { running: 2, seen: 3 });
        // Les mêmes cartes reparaissent, puis une autre main prend leur place.
        zone.cards = seen(&[(7, "5", 10.0), (8, "4", 50.0)], 2).cards;
        shoe.dealer(&zone);
        assert_eq!(shoe.count(), Count { running: 2, seen: 3 });
        zone.cards = seen(&[(9, "K", 10.0)], 1).cards;
        shoe.dealer(&zone);
        assert_eq!(shoe.count(), Count { running: 1, seen: 4 });
    }
}

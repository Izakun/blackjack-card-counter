//! Conseils en direct : les places de la table (« slots »), le coup à jouer pour la main de l'utilisateur, et la mise.

use crate::lang::{fill, tr};
use card_vision::{Card, Hand, Holder};

use crate::analyze::holder_name;
use crate::blackjack::{Count, Total};
use crate::detection::Detection;
use crate::strategy::{Play, best_play};

/// Nombre de places d'une table, au plus.
pub(crate) const MAX_SLOTS: usize = 7;

/// Confiance sous laquelle une carte est à vérifier avant de suivre le conseil.
const SURE_FROM: f32 = 0.8;

/// Ce qu'on peut dire d'une main.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Advice {
    /// Le coup à jouer ; `doubtful` si une des cartes utilisées est mal lue.
    Play { play: Play, doubtful: bool },
    /// Rien à décider, ou pas encore : on dit pourquoi.
    Nothing(&'static str),
}

/// Place, numérotée à partir de 1, de la main `hand` : la plus proche de ses cartes. `None` si elle est loin de toutes.
pub(crate) fn slot_of(seen: &Detection, hand: &Hand, slots: &[(i32, i32)]) -> Option<usize> {
    if hand.holder == Holder::Dealer {
        return None;
    }
    // Les mains d'un joueur qui a séparé ses cartes sont à la même place : on les regarde ensemble.
    let spots: Vec<(i32, i32)> = seen
        .hands
        .iter()
        .filter(|h| h.holder == hand.holder)
        .flat_map(|h| h.cards.iter().filter_map(|&i| seen.cards.get(i)))
        .map(|c| seen.on_desktop(c))
        .collect();
    let n = spots.len().max(1) as f32;
    let middle = (
        spots.iter().map(|s| s.0 as f32).sum::<f32>() / n,
        spots.iter().map(|s| s.1 as f32).sum::<f32>() / n,
    );
    let distance = |a: (f32, f32), b: (i32, i32)| (a.0 - b.0 as f32).hypot(a.1 - b.1 as f32);
    // Plus loin que l'écart entre deux places voisines, la main est à une place qui n'a pas été indiquée.
    let reach = slots
        .iter()
        .enumerate()
        .flat_map(|(i, a)| slots[i + 1..].iter().map(move |b| (a, b)))
        .map(|(a, b)| distance((a.0 as f32, a.1 as f32), *b))
        .fold(seen.region.width as f32 / MAX_SLOTS as f32, f32::min);
    slots
        .iter()
        .enumerate()
        .map(|(i, &slot)| (distance(middle, slot), i + 1))
        .filter(|&(d, _)| !spots.is_empty() && d <= reach)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, slot)| slot)
}

/// Nom d'une main : « Croupier », « Slot 4 », « Slot 4, main 1 » ; « Joueur 2 » si sa place n'est pas connue.
pub(crate) fn hand_name(hand: &Hand, slot: Option<usize>) -> String {
    match (slot, hand.split) {
        (None, _) => holder_name(hand),
        (Some(slot), None) => fill(tr().slot, &[&slot]),
        (Some(slot), Some(k)) => fill(tr().slot_hand, &[&slot, &k]),
    }
}

/// Les mains de la place `mine`, avec un conseil pour chacune.
pub(crate) fn advise<'a>(seen: &'a Detection, slots: &[(i32, i32)], mine: usize) -> Vec<(&'a Hand, Advice)> {
    let hands: Vec<&Hand> = seen
        .hands
        .iter()
        .filter(|h| slot_of(seen, h, slots) == Some(mine))
        .collect();
    // Deux joueurs à une même place : une main coupée en deux par une carte non lue, ou un voisin mal rangé.
    let unclear = hands.windows(2).any(|w| w[0].holder != w[1].holder);
    let dealer = seen.hands.iter().find(|h| h.holder == Holder::Dealer);
    hands
        .into_iter()
        .map(|hand| {
            let advice = if unclear {
                Advice::Nothing(tr().unclear)
            } else {
                advise_hand(seen, hand, dealer)
            };
            (hand, advice)
        })
        .collect()
}

fn advise_hand(seen: &Detection, hand: &Hand, dealer: Option<&Hand>) -> Advice {
    let cards = |h: &Hand| -> Vec<Card> {
        h.cards
            .iter()
            .filter_map(|&i| seen.cards.get(i))
            .cloned()
            .collect()
    };
    let own = cards(hand);
    let total = Total::of_hand(hand, &own);
    if total.bust() {
        return Advice::Nothing(tr().lost);
    }
    if total.points == 21 {
        return Advice::Nothing(tr().nothing_to_do);
    }
    if own.len() < 2 {
        return Advice::Nothing(tr().second_card);
    }
    let shown = dealer.map(cards).unwrap_or_default();
    let [shown] = shown.as_slice() else {
        return Advice::Nothing(if shown.is_empty() {
            tr().dealer_unread
        } else {
            tr().dealer_plays
        });
    };
    let ranks: Vec<_> = own.iter().map(|c| c.label.rank).collect();
    Advice::Play {
        play: best_play(&ranks, shown.label.rank, hand.split.is_none()),
        doubtful: own.iter().chain([shown]).any(|c| c.confidence < SURE_FROM),
    }
}

/// Mise conseillée pour la prochaine donne : `base` tant que le compte ne donne pas d'avantage, puis `base` par point
/// du compte vrai au-dessus de 1, sans dépasser `max`.
pub(crate) fn bet(count: Count, decks: u32, base: u32, max: u32) -> u32 {
    let points = count.per_deck(decks).floor().max(0.0) as u32;
    base.saturating_mul(points.saturating_sub(1).max(1))
        .min(max.max(base))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use card_vision::Point;
    use screen_capture::Region;

    use super::*;
    use crate::strategy::Move;

    /// Quatre places, de droite à gauche.
    const SLOTS: [(i32, i32); 4] = [(1700, 500), (1500, 500), (1300, 500), (1100, 500)];

    /// Une main : à qui, numéro de split, cartes (nom, abscisse).
    type Dealt<'a> = (Holder, Option<usize>, &'a [(&'a str, f32)]);

    /// Une image de ces mains, deux fois plus petite que la zone.
    fn table(hands: &[Dealt<'_>]) -> Detection {
        let mut seen = Detection {
            cards: Vec::new(),
            hands: Vec::new(),
            region: Region::new(1000, 0, 800, 600),
            image_size: (400, 300),
            elapsed: Duration::ZERO,
            analyses: 1,
        };
        for &(holder, split, cards) in hands {
            let first = seen.cards.len();
            let y = if holder == Holder::Dealer { 30.0 } else { 245.0 };
            seen.cards.extend(cards.iter().map(|&(label, x)| Card {
                label: label.parse().unwrap(),
                corners: Vec::new(),
                confidence: 0.9,
                center: Point::new(x, y),
                outline: None,
                pips: None,
                track: None,
            }));
            seen.hands.push(Hand {
                holder,
                split,
                cards: (first..seen.cards.len()).collect(),
            });
        }
        seen
    }

    fn moves(seen: &Detection, mine: usize) -> Vec<Advice> {
        advise(seen, &SLOTS, mine).into_iter().map(|a| a.1).collect()
    }

    #[test]
    fn hands_are_named_after_their_slot() {
        let seen = table(&[
            (Holder::Dealer, None, &[("6H", 200.0)]),
            (Holder::Player(1), None, &[("KH", 345.0), ("6S", 355.0)]),
            (Holder::Player(2), None, &[("9H", 45.0), ("2S", 55.0)]),
        ]);
        let name = |i: usize| hand_name(&seen.hands[i], slot_of(&seen, &seen.hands[i], &SLOTS));
        assert_eq!([name(0), name(1), name(2)], ["Croupier", "Slot 1", "Slot 4"]);
        // Une place qui n'a pas été indiquée, ou aucune place : le numéro du joueur.
        assert_eq!(slot_of(&seen, &seen.hands[2], &SLOTS[..3]), None);
        assert_eq!(hand_name(&seen.hands[2], None), "Joueur 2");
        assert_eq!(slot_of(&seen, &seen.hands[1], &[]), None);
    }

    #[test]
    fn only_my_slot_gets_advice() {
        let seen = table(&[
            (Holder::Dealer, None, &[("6H", 200.0)]),
            (Holder::Player(1), None, &[("KH", 345.0), ("6S", 355.0)]),
            (Holder::Player(2), None, &[("9H", 45.0), ("2S", 55.0)]),
        ]);
        let best = |slot| match moves(&seen, slot)[..] {
            [
                Advice::Play {
                    play,
                    doubtful: false,
                },
            ] => play.best,
            ref other => panic!("{other:?}"),
        };
        assert_eq!(best(1), Move::Stand);
        assert_eq!(best(4), Move::Double);
        assert!(moves(&seen, 2).is_empty());
    }

    #[test]
    fn both_split_hands_are_mine() {
        let seen = table(&[
            (Holder::Dealer, None, &[("10H", 200.0)]),
            (Holder::Player(1), Some(1), &[("8H", 355.0), ("8S", 358.0)]),
            (Holder::Player(1), Some(2), &[("8C", 325.0)]),
        ]);
        let advice = moves(&seen, 1);
        // Pas de deuxième séparation : la paire de 8 se joue comme un 16.
        assert!(matches!(advice[0], Advice::Play { play, .. } if play.best == Move::Hit));
        assert_eq!(advice[1], Advice::Nothing("Deuxième carte attendue"));
    }

    #[test]
    fn no_move_without_everything_it_needs() {
        let mine: Dealt<'_> = (Holder::Player(1), None, &[("KH", 345.0), ("6S", 355.0)]);
        let nothing = |seen: &Detection| matches!(moves(seen, 1)[..], [Advice::Nothing(_)]);
        assert!(nothing(&table(&[mine]))); // croupier pas lu
        let playing: Dealt<'_> = (Holder::Dealer, None, &[("10H", 200.0), ("6C", 230.0)]);
        assert!(nothing(&table(&[playing, mine])));
        let dealer: Dealt<'_> = (Holder::Dealer, None, &[("10H", 200.0)]);
        assert!(nothing(&table(&[
            dealer,
            (Holder::Player(1), None, &[("KH", 345.0), ("AS", 355.0)])
        ])));
        // Deux joueurs trouvés à ma place.
        let two = table(&[dealer, mine, (Holder::Player(2), None, &[("5H", 330.0)])]);
        assert!(moves(&two, 1).iter().all(|a| matches!(a, Advice::Nothing(_))));
        // Une carte mal lue : le coup est donné, avec un avertissement.
        let mut unsure = table(&[dealer, mine]);
        unsure.cards[0].confidence = 0.5;
        assert!(matches!(
            moves(&unsure, 1)[..],
            [Advice::Play { doubtful: true, .. }]
        ));
    }

    #[test]
    fn the_bet_follows_the_count() {
        // Six jeux restants sur huit.
        let at = |running| bet(Count { running, seen: 104 }, 8, 5, 20);
        assert_eq!([at(-12), at(0), at(6), at(12)], [5, 5, 5, 5]);
        assert_eq!([at(17), at(18), at(24), at(30), at(60)], [5, 10, 15, 20, 20]);
        assert_eq!(bet(Count::default(), 8, 10, 2), 10);
    }
}

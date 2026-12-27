//! Stratégie de base du blackjack, et tirage des mains de l'entraînement.
//!
//! Règles retenues, les plus courantes : 4 à 8 jeux, le croupier reste sur tous les 17 et vérifie son blackjack, on peut
//! doubler deux cartes quelconques, même après un split, sans abandon.

use crate::lang::{fill, tr};
use std::time::{SystemTime, UNIX_EPOCH};

use card_vision::{CardLabel, Rank, Suit};

use crate::blackjack::{Total, points};

/// Ce qu'on peut faire de ses deux premières cartes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Move {
    Hit,
    Stand,
    Double,
    Split,
}

impl Move {
    pub(crate) const ALL: [Self; 4] = [Self::Hit, Self::Stand, Self::Double, Self::Split];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Hit => tr().hit,
            Self::Stand => tr().stand,
            Self::Double => tr().double,
            Self::Split => tr().split,
        }
    }
}

/// Un coup, et celui qui le remplace si la table ne le permet pas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Play {
    pub(crate) best: Move,
    /// Quoi faire si on ne peut pas doubler.
    pub(crate) otherwise: Option<Move>,
}

/// Le meilleur coup pour les deux premières cartes `hand` quand le croupier montre `dealer`.
pub(crate) fn best_move(hand: [Rank; 2], dealer: Rank) -> Move {
    best_play(&hand, dealer, true).best
}

/// Le meilleur coup pour une main de deux cartes ou plus ; on ne double et ne sépare que deux cartes.
pub(crate) fn best_play(hand: &[Rank], dealer: Rank, can_split: bool) -> Play {
    let only = |best| Play {
        best,
        otherwise: None,
    };
    // L'as du croupier est sa carte la plus forte.
    let shown = match points(dealer) {
        1 => 11,
        n => n,
    };
    if let [a, b] = *hand
        && can_split
        && points(a) == points(b)
        && splits(points(a), shown)
    {
        return only(Move::Split);
    }
    let total = Total::of(hand.iter().copied());
    let best = if total.soft {
        soft(total.points, shown)
    } else {
        hard(total.points, shown)
    };
    if best != Move::Double {
        return only(best);
    }
    // Sans doubler, seul 8/18 est assez bon pour en rester là.
    let single = if total.soft && total.points == 18 {
        Move::Stand
    } else {
        Move::Hit
    };
    if hand.len() == 2 {
        Play {
            best,
            otherwise: Some(single),
        }
    } else {
        only(single)
    }
}

/// Faut-il séparer une paire de `card` ?
fn splits(card: u32, shown: u32) -> bool {
    match card {
        1 | 8 => true,
        2 | 3 | 7 => shown <= 7,
        4 => matches!(shown, 5 | 6),
        6 => shown <= 6,
        9 => !matches!(shown, 7 | 10 | 11),
        _ => false,
    }
}

/// Main avec un as qui vaut 11.
fn soft(total: u32, shown: u32) -> Move {
    let double_from = match total {
        13 | 14 => 5,
        15 | 16 => 4,
        17 | 18 => 3,
        _ => return if total >= 19 { Move::Stand } else { Move::Hit },
    };
    if (double_from..=6).contains(&shown) {
        Move::Double
    } else if total == 18 && shown <= 8 {
        Move::Stand
    } else {
        Move::Hit
    }
}

/// Main sans as, ou dont l'as vaut 1.
fn hard(total: u32, shown: u32) -> Move {
    let (double, stand) = match total {
        9 => ((3..=6).contains(&shown), false),
        10 => (shown <= 9, false),
        11 => (shown <= 10, false),
        12 => (false, (4..=6).contains(&shown)),
        13..=16 => (false, shown <= 6),
        _ => (false, total >= 17),
    };
    if double {
        Move::Double
    } else if stand {
        Move::Stand
    } else {
        Move::Hit
    }
}

/// Une main à jouer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Question {
    pub(crate) hand: [CardLabel; 2],
    pub(crate) dealer: CardLabel,
}

impl Question {
    pub(crate) fn answer(self) -> Move {
        best_move(self.hand.map(|c| c.rank), self.dealer.rank)
    }

    /// Deux cartes de même valeur : on peut les séparer.
    pub(crate) fn is_pair(self) -> bool {
        let [a, b] = self.hand.map(|c| points(c.rank));
        a == b
    }

    /// « Paire de 8 contre 10 », « 7/17 contre as ».
    pub(crate) fn text(self) -> String {
        let name = |rank| match points(rank) {
            1 => tr().versus_ace.to_owned(),
            n => n.to_string(),
        };
        let [a, b] = self.hand.map(|c| c.rank);
        let hand = if self.is_pair() {
            fill(tr().pair_of, &[&name(a)])
        } else {
            Total::of([a, b]).text()
        };
        fill(tr().versus, &[&hand, &name(self.dealer.rank)])
    }
}

/// Une question ratée est reposée après ce nombre de mains.
const ASK_AGAIN_EVERY: u32 = 3;

/// L'entraînement : une question après l'autre, et le score de la séance.
#[derive(Debug)]
pub(crate) struct Trainer {
    pub(crate) open: bool,
    pub(crate) question: Question,
    /// Coup choisi pour la question en cours.
    pub(crate) chosen: Option<Move>,
    pub(crate) good: u32,
    pub(crate) played: u32,
    missed: Vec<Question>,
    seed: u64,
}

impl Default for Trainer {
    fn default() -> Self {
        let clock = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(1, |d| d.as_nanos() as u64);
        Self::seeded(clock)
    }
}

impl Trainer {
    fn seeded(seed: u64) -> Self {
        let any = CardLabel::new(Rank::Ace, Suit::Spades);
        let mut trainer = Self {
            open: false,
            question: Question {
                hand: [any; 2],
                dealer: any,
            },
            chosen: None,
            good: 0,
            played: 0,
            missed: Vec::new(),
            seed: seed | 1,
        };
        trainer.question = trainer.draw();
        trainer
    }

    /// Joue `choice` ; seul le premier choix compte.
    pub(crate) fn play(&mut self, choice: Move) {
        if self.chosen.is_some() {
            return;
        }
        self.chosen = Some(choice);
        self.played += 1;
        if choice == self.question.answer() {
            self.good += 1;
        } else {
            self.missed.push(self.question);
        }
    }

    /// Passe à la main suivante.
    pub(crate) fn next(&mut self) {
        self.chosen = None;
        self.question = if self.played.is_multiple_of(ASK_AGAIN_EVERY) && !self.missed.is_empty() {
            self.missed.remove(0)
        } else {
            self.draw()
        };
    }

    /// Une main au hasard ; paires et mains avec un as, rares mais difficiles, sont plus fréquentes qu'au jeu.
    fn draw(&mut self) -> Question {
        let dealer = self.card(&Rank::ALL);
        let kind = self.random(4);
        let first = match kind {
            0 => self.card(&Rank::ALL),
            1 => self.card(&[Rank::Ace]),
            _ => self.card(&Rank::ALL[1..]),
        };
        let others: Vec<Rank> = Rank::ALL
            .into_iter()
            .filter(|&r| match kind {
                0 => r == first.rank,
                1 => (2..=9).contains(&points(r)),
                _ => r != Rank::Ace && points(r) != points(first.rank),
            })
            .collect();
        Question {
            hand: [first, self.card(&others)],
            dealer,
        }
    }

    fn card(&mut self, ranks: &[Rank]) -> CardLabel {
        let rank = ranks[self.random(ranks.len())];
        CardLabel::new(rank, Suit::ALL[self.random(4)])
    }

    /// Un nombre sous `n` (xorshift : bien assez pour tirer des cartes).
    fn random(&mut self, n: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        ((self.seed >> 32) as usize) % n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Une ligne du tableau : le coup contre 2, 3… 10, as. T tirer, R rester, D doubler, S séparer.
    fn line(a: &str, b: &str) -> String {
        let rank = |s: &str| Rank::ALL.into_iter().find(|r| r.symbol() == s).unwrap();
        ["2", "3", "4", "5", "6", "7", "8", "9", "10", "A"]
            .map(|d| match best_move([rank(a), rank(b)], rank(d)) {
                Move::Hit => 'T',
                Move::Stand => 'R',
                Move::Double => 'D',
                Move::Split => 'S',
            })
            .iter()
            .collect()
    }

    #[test]
    fn matches_the_basic_strategy_chart() {
        for (a, b, expected) in [
            ("3", "5", "TTTTTTTTTT"),
            ("4", "5", "TDDDDTTTTT"),
            ("4", "6", "DDDDDDDDTT"),
            ("5", "6", "DDDDDDDDDT"),
            ("K", "2", "TTRRRTTTTT"),
            ("K", "3", "RRRRRTTTTT"),
            ("9", "7", "RRRRRTTTTT"),
            ("K", "7", "RRRRRRRRRR"),
            ("A", "2", "TTTDDTTTTT"),
            ("A", "3", "TTTDDTTTTT"),
            ("A", "4", "TTDDDTTTTT"),
            ("A", "5", "TTDDDTTTTT"),
            ("A", "6", "TDDDDTTTTT"),
            ("A", "7", "RDDDDRRTTT"),
            ("A", "8", "RRRRRRRRRR"),
            ("A", "A", "SSSSSSSSSS"),
            ("2", "2", "SSSSSSTTTT"),
            ("3", "3", "SSSSSSTTTT"),
            ("4", "4", "TTTSSTTTTT"),
            ("5", "5", "DDDDDDDDTT"),
            ("6", "6", "SSSSSTTTTT"),
            ("7", "7", "SSSSSSTTTT"),
            ("8", "8", "SSSSSSSSSS"),
            ("9", "9", "SSSSSRSSRR"),
            ("K", "Q", "RRRRRRRRRR"),
        ] {
            assert_eq!(line(a, b), expected, "{a} {b}");
        }
    }

    #[test]
    fn longer_hands_are_never_doubled_nor_split() {
        let play = |hand: &str, dealer: &str, can_split| {
            let rank = |s: &str| Rank::ALL.into_iter().find(|r| r.symbol() == s).unwrap();
            let hand: Vec<Rank> = hand.split(' ').map(rank).collect();
            let play = best_play(&hand, rank(dealer), can_split);
            (play.best, play.otherwise)
        };
        assert_eq!(play("5 6", "6", true), (Move::Double, Some(Move::Hit)));
        assert_eq!(play("2 3 6", "6", true), (Move::Hit, None));
        assert_eq!(play("A 7", "5", true), (Move::Double, Some(Move::Stand)));
        assert_eq!(play("A 3 4", "5", true), (Move::Stand, None));
        assert_eq!(play("A 3 4", "9", true), (Move::Hit, None));
        assert_eq!(play("A 2 3", "5", true), (Move::Hit, None));
        assert_eq!(play("4 4 8", "10", true), (Move::Hit, None));
        assert_eq!(play("8 8", "6", false), (Move::Stand, None));
        assert_eq!(play("A A", "6", false), (Move::Hit, None));
    }

    #[test]
    fn a_missed_hand_comes_back() {
        let mut t = Trainer::seeded(42);
        let missed = t.question;
        let wrong = Move::ALL.into_iter().find(|&m| m != missed.answer()).unwrap();
        t.play(wrong);
        t.play(missed.answer()); // trop tard
        assert_eq!((t.good, t.played), (0, 1));
        for _ in 0..2 {
            t.next();
            t.play(t.question.answer());
        }
        t.next();
        assert_eq!(t.question, missed);
        assert_eq!((t.good, t.played), (2, 3));
    }

    #[test]
    fn drawn_hands_are_varied_and_never_a_blackjack() {
        let mut t = Trainer::seeded(7);
        let mut seen = [0; 4];
        for _ in 0..2000 {
            let q = t.draw();
            assert_ne!(Total::of(q.hand.map(|c| c.rank)).points, 21);
            assert!(q.is_pair() || q.answer() != Move::Split);
            seen[q.answer() as usize] += 1;
        }
        assert!(seen.iter().all(|&n| n > 100), "{seen:?}");
    }
}

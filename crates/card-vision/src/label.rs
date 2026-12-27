//! Noms des cartes : hauteur, couleur, et leurs écritures (symbole, nom français, code court).

use std::fmt;
use std::str::FromStr;

/// Hauteur d'une carte, de l'as au roi.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Rank {
    /// As.
    Ace,
    /// 2.
    Two,
    /// 3.
    Three,
    /// 4.
    Four,
    /// 5.
    Five,
    /// 6.
    Six,
    /// 7.
    Seven,
    /// 8.
    Eight,
    /// 9.
    Nine,
    /// 10.
    Ten,
    /// Valet.
    Jack,
    /// Dame.
    Queen,
    /// Roi.
    King,
}

impl Rank {
    /// Les 13 hauteurs, dans l'ordre des sorties du lecteur de coins.
    pub const ALL: [Self; 13] = [
        Self::Ace,
        Self::Two,
        Self::Three,
        Self::Four,
        Self::Five,
        Self::Six,
        Self::Seven,
        Self::Eight,
        Self::Nine,
        Self::Ten,
        Self::Jack,
        Self::Queen,
        Self::King,
    ];

    /// Écriture courte, internationale : `A`, `2`…`10`, `J`, `Q`, `K`.
    #[must_use]
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Ace => "A",
            Self::Two => "2",
            Self::Three => "3",
            Self::Four => "4",
            Self::Five => "5",
            Self::Six => "6",
            Self::Seven => "7",
            Self::Eight => "8",
            Self::Nine => "9",
            Self::Ten => "10",
            Self::Jack => "J",
            Self::Queen => "Q",
            Self::King => "K",
        }
    }

    /// Nom en français : `As`, `2`…`10`, `Valet`, `Dame`, `Roi`.
    #[must_use]
    pub const fn french_name(self) -> &'static str {
        match self {
            Self::Ace => "As",
            Self::Jack => "Valet",
            Self::Queen => "Dame",
            Self::King => "Roi",
            other => other.symbol(),
        }
    }
}

/// Couleur d'une carte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Suit {
    /// Trèfle.
    Clubs,
    /// Carreau.
    Diamonds,
    /// Cœur.
    Hearts,
    /// Pique.
    Spades,
}

impl Suit {
    /// Les 4 couleurs, dans l'ordre des sorties des deux modèles.
    pub const ALL: [Self; 4] = [Self::Clubs, Self::Diamonds, Self::Hearts, Self::Spades];

    /// Symbole : ♣ ♦ ♥ ♠.
    #[must_use]
    pub const fn symbol(self) -> char {
        match self {
            Self::Clubs => '♣',
            Self::Diamonds => '♦',
            Self::Hearts => '♥',
            Self::Spades => '♠',
        }
    }

    /// Lettre anglaise : `C`, `D`, `H`, `S`.
    #[must_use]
    pub const fn letter(self) -> char {
        match self {
            Self::Clubs => 'C',
            Self::Diamonds => 'D',
            Self::Hearts => 'H',
            Self::Spades => 'S',
        }
    }

    /// Nom en français.
    #[must_use]
    pub const fn french_name(self) -> &'static str {
        match self {
            Self::Clubs => "trèfle",
            Self::Diamonds => "carreau",
            Self::Hearts => "cœur",
            Self::Spades => "pique",
        }
    }

    /// Carreau et cœur sont rouges.
    #[must_use]
    pub const fn is_red(self) -> bool {
        matches!(self, Self::Diamonds | Self::Hearts)
    }
}

/// Une carte : hauteur et couleur.
///
/// S'affiche avec son symbole (`Q♠`) ; [`CardLabel::code`] donne l'écriture ASCII (`QS`), qui se relit avec
/// [`str::parse`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CardLabel {
    /// Hauteur.
    pub rank: Rank,
    /// Couleur.
    pub suit: Suit,
}

impl CardLabel {
    /// Crée un nom de carte.
    #[must_use]
    pub const fn new(rank: Rank, suit: Suit) -> Self {
        Self { rank, suit }
    }

    /// Écriture ASCII : `QS`, `10H`…
    #[must_use]
    pub fn code(self) -> String {
        format!("{}{}", self.rank.symbol(), self.suit.letter())
    }

    /// Nom complet en français : « Dame de pique ».
    #[must_use]
    pub fn french_name(self) -> String {
        format!("{} de {}", self.rank.french_name(), self.suit.french_name())
    }
}

impl fmt::Display for CardLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.rank.symbol(), self.suit.symbol())
    }
}

/// Écriture de carte illisible.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("nom de carte inconnu : « {0} » (attendu par exemple QS, 10H, AC)")]
pub struct ParseLabelError(String);

impl FromStr for CardLabel {
    type Err = ParseLabelError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || ParseLabelError(s.to_owned());
        let (rank, suit) = s.split_at_checked(s.len().saturating_sub(1)).ok_or_else(err)?;
        let rank = Rank::ALL
            .into_iter()
            .find(|r| r.symbol() == rank)
            .ok_or_else(err)?;
        let suit = Suit::ALL
            .into_iter()
            .find(|c| suit.eq_ignore_ascii_case(&c.letter().to_string()))
            .ok_or_else(err)?;
        Ok(Self::new(rank, suit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_code_and_french_name() {
        let q = CardLabel::new(Rank::Queen, Suit::Spades);
        assert_eq!(q.to_string(), "Q♠");
        assert_eq!(q.code(), "QS");
        assert_eq!(q.french_name(), "Dame de pique");
        assert_eq!(
            CardLabel::new(Rank::Ten, Suit::Hearts).french_name(),
            "10 de cœur"
        );
    }

    #[test]
    fn parse_round_trip_for_all_cards() {
        for rank in Rank::ALL {
            for suit in Suit::ALL {
                let card = CardLabel::new(rank, suit);
                assert_eq!(card.code().parse::<CardLabel>(), Ok(card));
            }
        }
        assert!("1X".parse::<CardLabel>().is_err());
        assert!("".parse::<CardLabel>().is_err());
    }

    #[test]
    fn red_suits() {
        assert!(Suit::Hearts.is_red() && Suit::Diamonds.is_red());
        assert!(!Suit::Spades.is_red() && !Suit::Clubs.is_red());
    }
}

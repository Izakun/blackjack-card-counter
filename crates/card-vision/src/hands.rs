//! Regroupement des cartes d'une table de blackjack en mains : le croupier, puis chaque joueur.
//!
//! Les cartes d'un joueur se chevauchent ou se touchent, en escalier. Celles du croupier sont côte à côte, tout en
//! haut de l'image.

use crate::geometry::{Card, Point};

/// Espace, en largeurs de carte, sous lequel deux cartes sont de la même main. Mesuré sur de vraies tables : 0 à 0,05
/// dans une main, 0,26 et plus d'un joueur à l'autre. Les deux mains d'un split peuvent laisser voir un peu de tapis.
const TOUCHING: f32 = 0.22;
/// Espace sous lequel une carte seule rejoint une main déjà formée.
const NEARBY: f32 = 0.35;

/// Deux mains d'un joueur qui a séparé ses cartes se touchent, mais chacune est un escalier bien aligné. Positions en
/// largeurs et hauteurs de carte. Écart de côté à partir duquel deux cartes ne sont pas du même escalier.
const ASIDE: f32 = 0.4;
/// Écart de côté maximal entre toutes les cartes d'un escalier.
const STRAIGHT: f32 = 0.5;
/// Ce que coûte une main de plus, comparé à la longueur des marches ; aussi la plus longue marche possible.
const NEW_HAND: f32 = 1.6;

/// À qui est une main.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Holder {
    /// Le croupier : la rangée du haut.
    Dealer,
    /// Un joueur, numéroté à partir de 1, de droite à gauche (l'ordre dans lequel le croupier sert).
    Player(usize),
}

/// Les cartes d'une même main.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hand {
    /// À qui elle est.
    pub holder: Holder,
    /// Si le joueur a séparé ses cartes, numéro de cette main, à partir de 1 et de droite à gauche.
    pub split: Option<usize>,
    /// Numéros des cartes, dans la liste donnée à [`group_hands`].
    pub cards: Vec<usize>,
}

/// Demi-largeur et demi-hauteur d'une carte, en vecteurs de l'image.
fn axes(card: &Card) -> (Point, Point) {
    card.outline.map_or_else(
        || {
            let s = card.corner_size();
            (Point::new(1.45 * s, 0.0), Point::new(0.0, 2.0 * s))
        },
        |q| {
            let half = |a: Point, b: Point| Point::new((b.x - a.x) / 2.0, (b.y - a.y) / 2.0);
            (half(q.0[0], q.0[1]), half(q.0[0], q.0[3]))
        },
    )
}

/// Écart entre deux cartes, en largeurs et en hauteurs de `a`.
pub(crate) fn offset(a: &Card, b: &Card) -> (f32, f32) {
    let (u, v) = axes(a);
    let d = Point::new(b.center.x - a.center.x, b.center.y - a.center.y);
    let along = |e: Point| (d.x * e.x + d.y * e.y) / (2.0 * (e.x * e.x + e.y * e.y)).max(1e-3);
    (along(u).abs(), along(v).abs())
}

/// Contour d'une carte.
fn outline(card: &Card) -> [Point; 4] {
    let (u, v) = axes(card);
    let c = card.center;
    card.outline.map_or_else(
        || {
            [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .map(|(a, b)| Point::new(c.x + a * u.x + b * v.x, c.y + a * u.y + b * v.y))
        },
        |q| q.0,
    )
}

/// Espace libre entre les bords de deux cartes, en largeurs de carte ; 0 si elles se chevauchent. Contrairement à
/// l'écart entre les centres, il ne dépend ni de l'inclinaison des cartes ni de la façon dont elles sont étalées.
fn space(a: &Card, b: &Card) -> f32 {
    let (p, q) = (outline(a), outline(b));
    let side = |a: Point, b: Point, c: Point| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    let inside = |c: Point, quad: &[Point; 4]| {
        let sides = [0, 1, 2, 3].map(|i| side(quad[i], quad[(i + 1) % 4], c));
        sides.iter().all(|&s| s >= 0.0) || sides.iter().all(|&s| s <= 0.0)
    };
    let crossing = |i: usize, j: usize| {
        let (a, b, c, d) = (p[i], p[(i + 1) % 4], q[j], q[(j + 1) % 4]);
        side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
    };
    if p.iter().any(|&c| inside(c, &q))
        || q.iter().any(|&c| inside(c, &p))
        || (0..16).any(|k| crossing(k / 4, k % 4))
    {
        return 0.0;
    }
    let to_edges = |c: Point, quad: &[Point; 4]| {
        (0..4)
            .map(|i| {
                let (a, b) = (quad[i], quad[(i + 1) % 4]);
                let (dx, dy) = (b.x - a.x, b.y - a.y);
                let t = ((c.x - a.x) * dx + (c.y - a.y) * dy) / (dx * dx + dy * dy).max(1e-3);
                let t = t.clamp(0.0, 1.0);
                c.distance(Point::new(a.x + t * dx, a.y + t * dy))
            })
            .fold(f32::MAX, f32::min)
    };
    let gap = p
        .iter()
        .map(|&c| to_edges(c, &q))
        .chain(q.iter().map(|&c| to_edges(c, &p)))
        .fold(f32::MAX, f32::min);
    2.0 * gap / (p[0].distance(p[1]) + q[0].distance(q[1])).max(1e-3)
}

/// La main d'au moins deux cartes la plus proche de la carte seule `players[alone]`, si elle est tout près.
fn nearest_hand(cards: &[Card], players: &[Vec<usize>], alone: usize) -> Option<usize> {
    let card = &cards[*players[alone].first()?];
    players
        .iter()
        .enumerate()
        .filter(|(_, hand)| hand.len() > 1)
        .map(|(i, hand)| {
            let gap = hand
                .iter()
                .map(|&c| space(card, &cards[c]))
                .fold(f32::MAX, f32::min);
            (gap, i)
        })
        .filter(|&(gap, _)| gap < NEARBY)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, i)| i)
}

/// Sépare les mains d'un même joueur : deux escaliers côte à côte après un « split ».
fn split_hands(cards: &[Card], group: &[usize]) -> Vec<Vec<usize>> {
    let whole = || vec![group.to_vec()];
    if group.len() < 3 {
        return whole();
    }
    // Positions dans le repère des cartes du groupe : la perspective et l'inclinaison n'y comptent plus.
    let along = |p: Point, q: Point| p.x * q.x + p.y * q.y;
    let (first_u, first_v) = axes(&cards[group[0]]);
    let (mut u, mut v) = (Point::default(), Point::default());
    let k = 2.0 / group.len() as f32;
    for &i in group {
        let (a, b) = axes(&cards[i]);
        let (s, t) = (k * along(a, first_u).signum(), k * along(b, first_v).signum());
        u = Point::new(u.x + s * a.x, u.y + s * a.y);
        v = Point::new(v.x + t * b.x, v.y + t * b.y);
    }
    let area = u.x * v.y - u.y * v.x;
    if area.abs() < 1.0 {
        return whole();
    }
    let spots: Vec<(usize, Point)> = group
        .iter()
        .map(|&i| {
            let c = cards[i].center;
            let place = Point::new((c.x * v.y - c.y * v.x) / area, (u.x * c.y - u.y * c.x) / area);
            (i, place)
        })
        .collect();
    let mut best: Option<(f32, Vec<Vec<usize>>)> = None;
    for (n, (_, a)) in spots.iter().enumerate() {
        for (_, b) in &spots[n + 1..] {
            let length = a.distance(*b);
            if length < 1e-3 {
                continue;
            }
            let way = Point::new((b.x - a.x) / length, (b.y - a.y) / length);
            if let Some((cost, hands)) = staircases(&spots, way)
                && best.as_ref().is_none_or(|(least, _)| cost < *least)
            {
                best = Some((cost, hands));
            }
        }
    }
    best.map_or_else(whole, |(_, hands)| hands)
}

/// Range les cartes en escaliers de direction `way`. Le coût est la longueur des marches, plus [`NEW_HAND`] par main ;
/// `None` si les cartes ne s'alignent pas dans cette direction.
fn staircases(spots: &[(usize, Point)], way: Point) -> Option<(f32, Vec<Vec<usize>>)> {
    let aside = |p: Point| p.x * way.y - p.y * way.x;
    let along = |p: Point| p.x * way.x + p.y * way.y;
    let mut sorted = spots.to_vec();
    sorted.sort_by(|a, b| aside(a.1).total_cmp(&aside(b.1)));
    let (mut cost, mut hands) = (0.0, Vec::new());
    for column in sorted.chunk_by_mut(|a, b| aside(b.1) - aside(a.1) < ASIDE) {
        if aside(column[column.len() - 1].1) - aside(column[0].1) > STRAIGHT {
            return None;
        }
        column.sort_by(|a, b| along(a.1).total_cmp(&along(b.1)));
        for hand in column.chunk_by(|a, b| a.1.distance(b.1) < NEW_HAND) {
            cost += NEW_HAND + hand.windows(2).map(|w| w[0].1.distance(w[1].1)).sum::<f32>();
            hands.push(hand.iter().map(|s| s.0).collect());
        }
    }
    Some((cost, hands))
}

/// Suit les liens de proche en proche depuis `start`, parmi les cartes encore libres.
fn chain(
    cards: &[Card],
    free: &mut Vec<usize>,
    start: usize,
    linked: impl Fn(&Card, &Card) -> bool,
) -> Vec<usize> {
    free.retain(|&i| i != start);
    let mut group = vec![start];
    let mut next = 0;
    while next < group.len() {
        let from = &cards[group[next]];
        next += 1;
        free.retain(|&i| {
            let near = linked(from, &cards[i]) || linked(&cards[i], from);
            if near {
                group.push(i);
            }
            !near
        });
    }
    group
}

/// Réunit les cartes en mains : le croupier d'abord, puis les joueurs de droite à gauche.
///
/// Le croupier n'est nommé que si sa rangée est nettement au-dessus de toutes les autres cartes ; sinon (une seule
/// main visible, par exemple), rien ne dit à qui sont les cartes et toutes les mains sont celles de joueurs.
#[must_use]
pub fn group_hands(cards: &[Card]) -> Vec<Hand> {
    let mut free: Vec<usize> = (0..cards.len()).collect();
    let mut hands = Vec::new();
    let top = (0..cards.len()).min_by(|&a, &b| cards[a].center.y.total_cmp(&cards[b].center.y));
    if let Some(top) = top {
        let mut rest = free.clone();
        let row = chain(cards, &mut rest, top, |a, b| {
            let (x, y) = offset(a, b);
            x < 1.5 && y < 0.4
        });
        let bottom = row.iter().map(|&i| cards[i].center.y).fold(f32::MIN, f32::max);
        let height = 2.0 * axes(&cards[top]).1.y.abs();
        if !rest.is_empty() && rest.iter().all(|&i| cards[i].center.y > bottom + 1.4 * height) {
            free = rest;
            hands.push(Hand {
                holder: Holder::Dealer,
                split: None,
                cards: row,
            });
        }
    }
    let mut players = Vec::new();
    while let Some(&start) = free.first() {
        players.push(chain(cards, &mut free, start, |a, b| space(a, b) < TOUCHING));
    }
    // Une carte seule tout près d'une main : la carte qui les reliait n'a pas été lue.
    let mut i = 0;
    while i < players.len() {
        let home = (players[i].len() == 1)
            .then(|| nearest_hand(cards, &players, i))
            .flatten();
        if let Some(home) = home {
            let alone = players[i].clone();
            players[home].extend(alone);
            players.remove(i);
        } else {
            i += 1;
        }
    }
    let middle = |group: &[usize]| group.iter().map(|&i| cards[i].center.x).sum::<f32>() / group.len() as f32;
    players.sort_by(|a, b| middle(b).total_cmp(&middle(a)));
    for (i, player) in players.iter().enumerate() {
        let mut own = split_hands(cards, player);
        own.sort_by(|a, b| middle(b).total_cmp(&middle(a)));
        let several = own.len() > 1;
        hands.extend(own.into_iter().enumerate().map(|(k, cards)| Hand {
            holder: Holder::Player(i + 1),
            split: several.then_some(k + 1),
            cards,
        }));
    }
    for hand in &mut hands {
        hand.cards
            .sort_by(|&a, &b| cards[a].center.x.total_cmp(&cards[b].center.x));
    }
    hands
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::Quad;

    /// Une carte de 80 × 60.
    fn card(x: f32, y: f32) -> Card {
        let corner = |dx: f32, dy: f32| Point::new(x + dx, y + dy);
        Card {
            label: "7C".parse().unwrap(),
            corners: Vec::new(),
            confidence: 0.9,
            center: Point::new(x, y),
            outline: Some(Quad([
                corner(-40.0, -30.0),
                corner(40.0, -30.0),
                corner(40.0, 30.0),
                corner(-40.0, 30.0),
            ])),
            pips: None,
            track: None,
        }
    }

    #[test]
    fn dealer_row_then_players_from_right_to_left() {
        let cards = [
            card(500.0, 230.0), // joueur 1
            card(300.0, 40.0),  // croupier
            card(470.0, 270.0), // joueur 1
            card(120.0, 280.0), // joueur 2
            card(390.0, 42.0),  // croupier
            card(150.0, 240.0), // joueur 2
        ];
        let hands = group_hands(&cards);
        let seen: Vec<_> = hands.iter().map(|h| (h.holder, h.cards.clone())).collect();
        assert_eq!(
            seen,
            [
                (Holder::Dealer, vec![1, 4]),
                (Holder::Player(1), vec![2, 0]),
                (Holder::Player(2), vec![3, 5]),
            ]
        );
    }

    #[test]
    fn the_top_of_a_staircase_is_not_the_dealer() {
        // La carte du milieu n'a pas été lue : il reste un écart, trop petit pour être celui du croupier.
        let hands = group_hands(&[card(100.0, 200.0), card(180.0, 130.0)]);
        assert!(hands.iter().all(|h| h.holder != Holder::Dealer));
    }

    #[test]
    fn cards_side_by_side_make_one_player_and_a_stray_card_joins_its_hand() {
        // Deux cartes inclinées qui se touchent à peine, comme aux places de côté.
        let tilted = |x: f32, y: f32| {
            let mut c = card(x, y);
            c.outline = c.outline.map(|q| {
                Quad(q.0.map(|p| {
                    let (dx, dy) = (p.x - x, p.y - y);
                    Point::new(x + 0.9 * dx + 0.43 * dy, y - 0.43 * dx + 0.9 * dy)
                }))
            });
            c
        };
        assert_eq!(group_hands(&[tilted(67.0, 168.0), tilted(141.0, 137.0)]).len(), 1);
        // Une main, une carte dont la voisine n'a pas été lue, et un autre joueur.
        let cards = [
            card(100.0, 300.0),
            card(130.0, 270.0),
            card(230.0, 270.0),
            card(420.0, 270.0),
        ];
        let hands = group_hands(&cards);
        assert_eq!(hands.len(), 2);
        assert_eq!(hands[1].cards, [0, 1, 2]);
    }

    /// Une carte de centre (`x`, `y`), de bord haut `u` et de bord gauche `v`.
    fn seen_from(x: f32, y: f32, u: (f32, f32), v: (f32, f32)) -> Card {
        let at = |a: f32, b: f32| Point::new(x + a * u.0 + b * v.0, y + a * u.1 + b * v.1);
        let mut c = card(x, y);
        c.outline = Some(Quad([at(-0.5, -0.5), at(0.5, -0.5), at(0.5, 0.5), at(-0.5, 0.5)]));
        c
    }

    fn splits(cards: &[Card]) -> Vec<(Option<usize>, Vec<usize>)> {
        let hands = group_hands(cards);
        assert!(hands.iter().all(|h| h.holder == Holder::Player(1)));
        hands.into_iter().map(|h| (h.split, h.cards)).collect()
    }

    #[test]
    fn split_hands_are_told_apart() {
        // Relevé sur une vraie table : 9♥ sur K♦, et 6♥ sur K♠, juste à côté.
        let front = |x, y| seen_from(x, y, (149.0, -5.0), (40.0, 115.0));
        let cards = [
            front(1243.0, 304.0),
            front(1262.0, 391.0),
            front(1404.0, 283.0),
            front(1446.0, 366.0),
        ];
        assert_eq!(splits(&cards), [(Some(1), vec![2, 3]), (Some(2), vec![0, 1])]);
        // La deuxième main n'a encore qu'une carte.
        assert_eq!(splits(&cards[..3]), [(Some(1), vec![2]), (Some(2), vec![0, 1])]);
        // Place de côté, très inclinée : cinq cartes et trois cartes.
        let side = |x, y| seen_from(x, y, (230.0, -120.0), (190.0, 190.0));
        let cards = [
            side(530.0, 297.0),
            side(660.0, 355.0),
            side(750.0, 450.0),
            side(865.0, 545.0),
            side(1010.0, 650.0),
            side(1040.0, 325.0),
            side(1160.0, 412.0),
            side(1293.0, 500.0),
        ];
        assert_eq!(
            splits(&cards),
            [(Some(1), vec![5, 6, 7]), (Some(2), vec![0, 1, 2, 3, 4])]
        );
    }

    #[test]
    fn three_split_hands_and_a_long_hand() {
        let six: Vec<Card> = (0..3_u8)
            .flat_map(|i| [0.0, 1.0].map(|k| card(100.0 + 90.0 * f32::from(i) + 8.0 * k, 200.0 + 40.0 * k)))
            .collect();
        assert_eq!(splits(&six).len(), 3);
        // Un escalier irrégulier de cinq cartes reste une seule main.
        let long = [
            card(100.0, 300.0),
            card(125.0, 272.0),
            card(140.0, 240.0),
            card(172.0, 215.0),
            card(190.0, 180.0),
        ];
        assert_eq!(splits(&long), [(None, vec![0, 1, 2, 3, 4])]);
    }

    #[test]
    fn a_single_hand_is_not_called_the_dealer() {
        let hands = group_hands(&[card(100.0, 100.0), card(130.0, 60.0)]);
        assert_eq!(hands.len(), 1);
        assert_eq!(hands[0].holder, Holder::Player(1));
        assert!(group_hands(&[]).is_empty());
    }
}

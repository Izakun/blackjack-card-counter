//! Écrans et zones du bureau virtuel.

/// Un écran du bureau.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Monitor {
    /// Identifiant stable du système.
    pub id: u32,
    /// Nom donné par le système.
    pub name: String,
    /// Zone occupée sur le bureau virtuel.
    pub area: Region,
    /// Écran principal.
    pub primary: bool,
}

/// Rectangle du bureau virtuel, en pixels physiques.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Region {
    /// Bord gauche.
    pub x: i32,
    /// Bord haut.
    pub y: i32,
    /// Largeur.
    pub width: u32,
    /// Hauteur.
    pub height: u32,
}

impl Region {
    /// Crée une zone.
    #[must_use]
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self { x, y, width, height }
    }

    /// Zone de coins opposés (`x0`, `y0`) et (`x1`, `y1`), dans n'importe quel ordre.
    #[must_use]
    pub fn from_corners(x0: i32, y0: i32, x1: i32, y1: i32) -> Self {
        Self::new(x0.min(x1), y0.min(y1), x0.abs_diff(x1), y0.abs_diff(y1))
    }

    /// Bord droit (exclu).
    #[must_use]
    pub const fn right(&self) -> i32 {
        self.x.saturating_add_unsigned(self.width)
    }

    /// Bord bas (exclu).
    #[must_use]
    pub const fn bottom(&self) -> i32 {
        self.y.saturating_add_unsigned(self.height)
    }

    /// Zone vide.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// Surface, en pixels.
    #[must_use]
    pub const fn area(&self) -> u64 {
        self.width as u64 * self.height as u64
    }

    /// Le point est-il dans la zone ?
    #[must_use]
    pub const fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }

    /// Partie commune aux deux zones (vide si elles ne se touchent pas).
    #[must_use]
    pub fn intersection(&self, other: &Self) -> Self {
        let (x0, y0) = (self.x.max(other.x), self.y.max(other.y));
        let (x1, y1) = (self.right().min(other.right()), self.bottom().min(other.bottom()));
        if x1 <= x0 || y1 <= y0 {
            Self::new(x0, y0, 0, 0)
        } else {
            Self::from_corners(x0, y0, x1, y1)
        }
    }

    /// Écran qui contient la plus grande part de la zone.
    #[must_use]
    pub fn best_monitor<'a>(&self, monitors: &'a [Monitor]) -> Option<&'a Monitor> {
        monitors
            .iter()
            .map(|m| (m, self.intersection(&m.area).area()))
            .filter(|&(_, area)| area > 0)
            .max_by_key(|&(_, area)| area)
            .map(|(m, _)| m)
    }
}

impl std::fmt::Display for Region {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}×{} à ({}, {})", self.width, self.height, self.x, self.y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(id: u32, x: i32, y: i32, width: u32, height: u32) -> Monitor {
        Monitor {
            id,
            name: format!("écran {id}"),
            area: Region::new(x, y, width, height),
            primary: x == 0,
        }
    }

    #[test]
    fn corners_in_any_order() {
        assert_eq!(Region::from_corners(10, 50, -5, 20), Region::new(-5, 20, 15, 30));
    }

    #[test]
    fn intersection_and_containment() {
        let a = Region::new(0, 0, 100, 100);
        assert_eq!(
            a.intersection(&Region::new(50, -20, 100, 40)),
            Region::new(50, 0, 50, 20)
        );
        assert!(a.intersection(&Region::new(200, 0, 10, 10)).is_empty());
        assert!(a.contains(0, 99) && !a.contains(100, 50));
    }

    #[test]
    fn best_monitor_handles_negative_coordinates() {
        // Disposition réelle à trois écrans : un à gauche, un vertical à droite, décalé vers le haut.
        let monitors = [
            monitor(1, -1920, 0, 1920, 1080),
            monitor(2, 1920, -545, 1080, 1920),
            monitor(3, 0, 0, 1920, 1080),
        ];
        assert_eq!(
            Region::new(-1860, 630, 590, 420)
                .best_monitor(&monitors)
                .map(|m| m.id),
            Some(1)
        );
        assert_eq!(
            Region::new(1900, -100, 200, 50)
                .best_monitor(&monitors)
                .map(|m| m.id),
            Some(2)
        );
        assert_eq!(Region::new(5000, 5000, 10, 10).best_monitor(&monitors), None);
    }

    #[test]
    fn display() {
        assert_eq!(
            Region::new(-1860, 630, 590, 420).to_string(),
            "590×420 à (-1860, 630)"
        );
    }
}

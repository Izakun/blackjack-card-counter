//! Réglages de l'appli, enregistrés en JSON dans le dossier de configuration de l'utilisateur.

use std::path::PathBuf;

use crate::advice::MAX_SLOTS;
use crate::lang::Lang;
use screen_capture::Region;
use serde::{Deserialize, Serialize};

/// Ce que l'appli regarde.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum Source {
    /// Un écran entier, par son identifiant système.
    Monitor { id: u32 },
    /// La zone enregistrée.
    Zone,
}

/// Place de la carte de coupe : quand elle sort, la donne en cours est la dernière du sabot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Cut {
    /// Au milieu du sabot.
    Half,
    /// Aux trois quarts.
    ThreeQuarters,
}

impl Cut {
    /// Cartes sorties d'un sabot de `decks` jeux quand la carte de coupe apparaît.
    pub(crate) fn cards(self, decks: u32) -> u32 {
        match self {
            Self::Half => decks * 26,
            Self::ThreeQuarters => decks * 39,
        }
    }
}

/// Position et taille de la fenêtre, en points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) struct WindowPlacement {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
}

impl WindowPlacement {
    /// Taille minimale de la fenêtre.
    pub(crate) const MIN_SIZE: [f32; 2] = [640.0, 320.0];
    /// Taille au premier lancement.
    pub(crate) const DEFAULT_SIZE: [f32; 2] = [1240.0, 760.0];

    /// Le coin haut gauche est-il sur un des écrans ? (Sinon l'écran a été débranché : on oublie la position.)
    pub(crate) fn is_visible_on(&self, monitors: &[screen_capture::Monitor]) -> bool {
        // Un peu de marge : la barre de titre peut dépasser légèrement du bord.
        monitors
            .iter()
            .any(|m| m.area.contains(self.x as i32 + 40, self.y as i32 + 10))
    }
}

/// Configuration d'une table de casino, rappelée par son nom.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SavedTable {
    pub(crate) name: String,
    pub(crate) source: Option<Source>,
    /// Zone de jeu ; `None` si la table est regardée sur un écran entier.
    pub(crate) zone: Option<Region>,
    pub(crate) dealer_zone: Option<Region>,
    pub(crate) slots: Vec<(i32, i32)>,
    pub(crate) my_slot: Option<usize>,
    pub(crate) decks: u32,
    pub(crate) cut: Cut,
}

impl SavedTable {
    /// Porte-t-elle ce nom, aux majuscules et espaces près ?
    pub(crate) fn is_named(&self, name: &str) -> bool {
        self.name.trim().to_lowercase() == name.trim().to_lowercase()
    }

    /// Montre-t-elle la même chose que `other`, quels que soient leurs noms et la place de l'utilisateur ?
    fn same_view(&self, other: &Self) -> bool {
        let key = |t: &Self| (t.source, t.zone, t.dealer_zone, t.decks, t.cut);
        key(self) == key(other) && self.slots == other.slots
    }
}

/// Réglages enregistrés d'une session à l'autre.
#[expect(
    clippy::struct_excessive_bools,
    reason = "réglages indépendants, cochés un à un dans l'interface"
)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    /// Version du fichier ; 0 pour un fichier d'avant ce champ.
    #[serde(default)]
    version: u32,
    /// Langue de l'interface ; `None` : celle du système.
    pub(crate) language: Option<Lang>,
    /// Source regardée.
    pub(crate) source: Option<Source>,
    /// Zone tracée par l'utilisateur.
    pub(crate) zone: Option<Region>,
    /// Deuxième zone, facultative : l'endroit de l'écran où les cartes du croupier sont montrées à part.
    pub(crate) dealer_zone: Option<Region>,
    /// Centre de chaque place de la table, sur le bureau, dans l'ordre de leurs numéros.
    pub(crate) slots: Vec<(i32, i32)>,
    /// Place de l'utilisateur, à partir de 1 : la seule qui reçoit des conseils.
    pub(crate) my_slot: Option<usize>,
    /// Tables enregistrées.
    pub(crate) tables: Vec<SavedTable>,
    /// Mise de base et mise maximale, en euros.
    pub(crate) bet_base: u32,
    pub(crate) bet_max: u32,
    /// Images capturées par seconde.
    pub(crate) fps: u32,
    /// Redessiner le curseur sur l'aperçu.
    pub(crate) show_cursor: bool,
    /// Fenêtre toujours au premier plan.
    pub(crate) always_on_top: bool,
    /// Sous Windows, rendre la fenêtre invisible à tous les logiciels de capture (sinon, seulement à l'appli) ; sous
    /// Linux, la masquer dans l'image regardée.
    pub(crate) hide_from_capture: bool,
    /// Cadre rouge autour de la zone regardée.
    pub(crate) show_zone_frame: bool,
    /// Nombre de jeux dans le sabot, pour le comptage.
    pub(crate) decks: u32,
    /// Place de la carte de coupe.
    pub(crate) cut: Cut,
    /// Signal sonore quand la table devient chaude.
    pub(crate) hot_sound: bool,
    /// Une ligne par main dans le panneau des cartes, au lieu de grandes cartes.
    pub(crate) compact_hands: bool,
    /// Reconnaissance des cartes.
    pub(crate) detect_cards: bool,
    /// Reconnaissance en mode précis.
    pub(crate) precise: bool,
    /// Calculer la reconnaissance sur la carte graphique (`DirectML`).
    pub(crate) gpu: bool,
    /// Chemin d'`onnxruntime.dll`, s'il n'est pas à côté de l'exécutable.
    pub(crate) onnxruntime: Option<PathBuf>,
    /// Dernière position de la fenêtre.
    pub(crate) window: Option<WindowPlacement>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            source: None,
            zone: None,
            dealer_zone: None,
            slots: Vec::new(),
            my_slot: None,
            tables: Vec::new(),
            bet_base: 5,
            bet_max: 40,
            version: VERSION,
            language: None,
            fps: 30,
            compact_hands: false,
            show_cursor: true,
            always_on_top: false,
            hide_from_capture: HIDE_FROM_CAPTURE,
            show_zone_frame: true,
            decks: 8,
            cut: Cut::Half,
            hot_sound: true,
            detect_cards: false,
            precise: false,
            gpu: false,
            onnxruntime: None,
            window: None,
        }
    }
}

/// Version actuelle du fichier de réglages.
const VERSION: u32 = 2;
/// Sous Windows, les autres logiciels de capture doivent voir la fenêtre.
const HIDE_FROM_CAPTURE: bool = !cfg!(windows);
/// Cadence par défaut des fichiers de version 0.
const OLD_FPS: u32 = 15;

/// Bornes du nombre d'images par seconde.
pub(crate) const FPS_RANGE: std::ops::RangeInclusive<u32> = 1..=60;

/// Bornes du nombre de jeux dans le sabot.
pub(crate) const DECKS_RANGE: std::ops::RangeInclusive<u32> = 1..=8;

/// Bornes des mises, en euros.
pub(crate) const BET_RANGE: std::ops::RangeInclusive<u32> = 1..=10_000;

impl Settings {
    /// Fichier des réglages.
    fn path() -> Option<PathBuf> {
        directories::ProjectDirs::from("", "", "ScreenLive").map(|d| d.config_dir().join("settings.json"))
    }

    /// Relit les réglages ; les valeurs par défaut si le fichier est absent ou illisible.
    pub(crate) fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str::<Self>(&text)
                .inspect_err(|e| log::warn!("réglages illisibles ({}) : {e}", path.display()))
                .unwrap_or_default()
                .sanitized(),
            Err(_) => Self::default(),
        }
    }

    /// Enregistre les réglages.
    pub(crate) fn save(&self) -> anyhow::Result<()> {
        let path = Self::path().ok_or_else(|| anyhow::anyhow!("dossier de configuration introuvable"))?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }

    /// La configuration en cours, sous le nom `name`.
    fn as_table(&self, name: &str) -> SavedTable {
        SavedTable {
            name: name.trim().to_owned(),
            source: self.source,
            zone: self.zone.filter(|_| self.source == Some(Source::Zone)),
            dealer_zone: self.dealer_zone,
            slots: self.slots.clone(),
            my_slot: self.my_slot,
            decks: self.decks,
            cut: self.cut,
        }
    }

    /// Rang de la table enregistrée qui est regardée en ce moment.
    pub(crate) fn current_table(&self) -> Option<usize> {
        let now = self.as_table("");
        self.tables.iter().position(|t| t.same_view(&now))
    }

    /// Enregistre la configuration en cours ; une table du même nom est remplacée.
    pub(crate) fn save_table(&mut self, name: &str) {
        let table = self.as_table(name);
        match self.tables.iter_mut().find(|t| t.is_named(name)) {
            Some(old) => *old = table,
            None => self.tables.push(table),
        }
    }

    /// Reprend la configuration `table`.
    pub(crate) fn apply_table(&mut self, table: SavedTable) {
        self.source = table.source;
        // Sur un écran entier, la zone tracée reste proposée dans la liste.
        self.zone = table.zone.or(self.zone);
        self.dealer_zone = table.dealer_zone;
        self.slots = table.slots;
        self.my_slot = table.my_slot;
        self.decks = table.decks;
        self.cut = table.cut;
        *self = self.clone().sanitized();
    }

    /// Ramène les valeurs dans leurs bornes (fichier modifié à la main, ancienne version…).
    #[must_use]
    pub(crate) fn sanitized(mut self) -> Self {
        // L'ancienne cadence par défaut, enregistrée sans avoir été choisie, suit la nouvelle.
        if self.version == 0 && self.fps == OLD_FPS {
            self.fps = Self::default().fps;
        }
        // Même chose pour la fenêtre, cachée d'office à toutes les captures jusqu'à la version 1.
        if self.version < 2 {
            self.hide_from_capture = HIDE_FROM_CAPTURE;
        }
        self.version = VERSION;
        self.fps = self.fps.clamp(*FPS_RANGE.start(), *FPS_RANGE.end());
        self.decks = self.decks.clamp(*DECKS_RANGE.start(), *DECKS_RANGE.end());
        self.bet_base = self.bet_base.clamp(*BET_RANGE.start(), *BET_RANGE.end());
        self.bet_max = self.bet_max.clamp(self.bet_base, *BET_RANGE.end());
        self.slots.truncate(MAX_SLOTS);
        self.my_slot = self.my_slot.filter(|n| (1..=self.slots.len()).contains(n));
        if self.zone.is_some_and(|z| z.is_empty()) {
            self.zone = None;
        }
        self.dealer_zone = self.dealer_zone.filter(|z| !z.is_empty());
        if self.source == Some(Source::Zone) && self.zone.is_none() {
            self.source = None;
        }
        if let Some(w) = &mut self.window {
            w.width = w.width.max(WindowPlacement::MIN_SIZE[0]);
            w.height = w.height.max(WindowPlacement::MIN_SIZE[1]);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_missing_fields() {
        let settings = Settings {
            zone: Some(Region::new(-100, 20, 300, 200)),
            source: Some(Source::Zone),
            ..Settings::default()
        };
        let text = serde_json::to_string(&settings).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), settings);
        let partial: Settings = serde_json::from_str(r#"{"fps": 30}"#).unwrap();
        assert_eq!(partial.fps, 30);
        assert_eq!(partial.hide_from_capture, HIDE_FROM_CAPTURE);
    }

    #[test]
    fn the_old_default_rate_is_raised_once() {
        let read = |text: &str| serde_json::from_str::<Settings>(text).unwrap().sanitized().fps;
        assert_eq!(read(r#"{"fps": 15}"#), 30);
        assert_eq!(read(r#"{"fps": 20}"#), 20);
        assert_eq!(read(r#"{"fps": 15, "version": 1}"#), 15);
    }

    #[test]
    fn the_window_becomes_visible_to_captures_once() {
        let read = |text: &str| {
            let settings = serde_json::from_str::<Settings>(text).unwrap();
            settings.sanitized().hide_from_capture
        };
        assert_eq!(
            read(r#"{"version": 1, "hide_from_capture": true}"#),
            !cfg!(windows)
        );
        // Un choix fait depuis est gardé.
        assert!(read(r#"{"version": 2, "hide_from_capture": true}"#));
        assert!(!read(r#"{"version": 2, "hide_from_capture": false}"#));
    }

    #[test]
    fn saved_tables_bring_everything_back() {
        let first = Settings {
            source: Some(Source::Zone),
            zone: Some(Region::new(-1566, 668, 1232, 286)),
            dealer_zone: Some(Region::new(-1049, 610, 194, 77)),
            slots: vec![(-500, 800), (-900, 850)],
            my_slot: Some(2),
            decks: 6,
            cut: Cut::ThreeQuarters,
            ..Settings::default()
        };
        let mut s = first.clone();
        s.save_table(" Casino A ");
        assert_eq!(
            (s.tables[0].name.as_str(), s.current_table()),
            ("Casino A", Some(0))
        );
        // Changer de place ne change pas de table.
        s.my_slot = Some(1);
        assert_eq!(s.current_table(), Some(0));
        // Une autre table, sur un écran entier.
        s.source = Some(Source::Monitor { id: 7 });
        s.dealer_zone = None;
        s.slots.clear();
        s.my_slot = None;
        s.decks = 8;
        assert_eq!(s.current_table(), None);
        s.save_table("Casino B");
        assert_eq!((s.tables[1].zone, s.current_table()), (None, Some(1)));
        // Les tables survivent au fichier, et chacune revient entière.
        let mut s: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        s.apply_table(s.tables[0].clone());
        let tables = s.tables.clone();
        assert_eq!(s, Settings { tables, ..first });
        s.apply_table(s.tables[1].clone());
        assert_eq!(
            (s.current_table(), s.dealer_zone, s.my_slot),
            (Some(1), None, None)
        );
        // Même nom : la table est remplacée.
        s.decks = 4;
        s.save_table("casino b");
        assert_eq!((s.tables.len(), s.tables[1].decks), (2, 4));
    }

    #[test]
    fn sanitize_fixes_out_of_range_values() {
        let s = Settings {
            fps: 500,
            source: Some(Source::Zone),
            zone: None,
            dealer_zone: Some(Region::new(5, 5, 0, 0)),
            slots: vec![(10, 10); 3],
            my_slot: Some(4),
            bet_base: 0,
            bet_max: 0,
            ..Settings::default()
        }
        .sanitized();
        assert_eq!(s.fps, 60);
        assert_eq!(s.source, None);
        assert_eq!(s.dealer_zone, None);
        assert_eq!(s.my_slot, None);
        assert_eq!((s.bet_base, s.bet_max), (1, 1));
    }
}

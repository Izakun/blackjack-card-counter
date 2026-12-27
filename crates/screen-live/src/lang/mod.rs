//! Langues de l'interface : un fichier de textes par langue, vérifié à la compilation (un texte oublié ne compile pas).
//!
//! Dans les textes, `{0}`, `{1}`… sont remplacés par [`fill`], dans l'ordre qui convient à la langue.

mod bn;
mod de;
mod en;
mod es;
mod fr;
mod hi;
mod id;
mod it;
mod ja;
mod ko;
mod nl;
mod pl;
mod pt;
mod ru;
mod tr;
mod vi;
mod zh;

use std::fmt::{Display, Write as _};
use std::sync::atomic::{AtomicUsize, Ordering};

use card_vision::{CardLabel, Rank, Suit};
use screen_capture::{CaptureError, Region};
use serde::{Deserialize, Serialize};

/// Langues proposées. Pas encore d'arabe ni d'ourdou : egui n'écrit pas de droite à gauche.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Lang {
    Fr,
    En,
    Zh,
    Hi,
    Es,
    Bn,
    Pt,
    Ru,
    Id,
    De,
    It,
    Nl,
    Pl,
    Tr,
    Vi,
    Ja,
    Ko,
}

impl Lang {
    /// Dans l'ordre de déclaration : le rang dans cette liste est la valeur de [`CURRENT`].
    pub(crate) const ALL: [Self; 17] = [
        Self::Fr,
        Self::En,
        Self::Zh,
        Self::Hi,
        Self::Es,
        Self::Bn,
        Self::Pt,
        Self::Ru,
        Self::Id,
        Self::De,
        Self::It,
        Self::Nl,
        Self::Pl,
        Self::Tr,
        Self::Vi,
        Self::Ja,
        Self::Ko,
    ];

    /// Son nom, dans la langue elle-même.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Fr => "Français",
            Self::En => "English",
            Self::Zh => "简体中文",
            Self::Hi => "हिन्दी",
            Self::Es => "Español",
            Self::Bn => "বাংলা",
            Self::Pt => "Português",
            Self::Ru => "Русский",
            Self::Id => "Bahasa Indonesia",
            Self::De => "Deutsch",
            Self::It => "Italiano",
            Self::Nl => "Nederlands",
            Self::Pl => "Polski",
            Self::Tr => "Türkçe",
            Self::Vi => "Tiếng Việt",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Fr => "fr",
            Self::En => "en",
            Self::Zh => "zh",
            Self::Hi => "hi",
            Self::Es => "es",
            Self::Bn => "bn",
            Self::Pt => "pt",
            Self::Ru => "ru",
            Self::Id => "id",
            Self::De => "de",
            Self::It => "it",
            Self::Nl => "nl",
            Self::Pl => "pl",
            Self::Tr => "tr",
            Self::Vi => "vi",
            Self::Ja => "ja",
            Self::Ko => "ko",
        }
    }

    fn texts(self) -> &'static Texts {
        match self {
            Self::Fr => &fr::TEXTS,
            Self::En => &en::TEXTS,
            Self::Zh => &zh::TEXTS,
            Self::Hi => &hi::TEXTS,
            Self::Es => &es::TEXTS,
            Self::Bn => &bn::TEXTS,
            Self::Pt => &pt::TEXTS,
            Self::Ru => &ru::TEXTS,
            Self::Id => &id::TEXTS,
            Self::De => &de::TEXTS,
            Self::It => &it::TEXTS,
            Self::Nl => &nl::TEXTS,
            Self::Pl => &pl::TEXTS,
            Self::Tr => &tr::TEXTS,
            Self::Vi => &vi::TEXTS,
            Self::Ja => &ja::TEXTS,
            Self::Ko => &ko::TEXTS,
        }
    }

    /// La langue d'un code comme `fr`, `pt-BR` ou `zh_CN.UTF-8`.
    pub(crate) fn from_tag(tag: &str) -> Option<Self> {
        let code = tag.split(['-', '_', '.']).next()?.to_lowercase();
        Self::ALL.into_iter().find(|l| l.code() == code)
    }

    /// Celle du système ; l'anglais si elle n'est pas proposée.
    pub(crate) fn of_system() -> Self {
        sys_locale::get_locales()
            .find_map(|tag| Self::from_tag(&tag))
            .unwrap_or(Self::En)
    }

    /// Celle dans laquelle [`tr`] répond en ce moment.
    pub(crate) fn current() -> Self {
        Self::ALL[CURRENT.load(Ordering::Relaxed)]
    }

    /// La choisit pour toute l'appli.
    pub(crate) fn select(self) {
        CURRENT.store(self as usize, Ordering::Relaxed);
    }
}

/// Langue en cours : le français tant qu'aucune n'est choisie (tests, ligne de commande).
static CURRENT: AtomicUsize = AtomicUsize::new(0);

/// Les textes de la langue en cours.
pub(crate) fn tr() -> &'static Texts {
    Lang::current().texts()
}

macro_rules! texts {
    ($($name:ident),* $(,)?) => {
        /// Tous les textes de l'interface.
        #[derive(Debug)]
        pub(crate) struct Texts {
            $(pub(crate) $name: &'static str,)*
        }

        #[cfg(test)]
        impl Texts {
            fn all(&self) -> Vec<(&'static str, &'static str)> {
                vec![$((stringify!($name), self.$name)),*]
            }
        }
    };
}

texts! {
    decimal,
    language,
    watch,
    cards_short,
    cards_long,
    cards_tip,
    fullscreen,
    fullscreen_tip,
    snapshot,
    snapshot_tip,
    training,
    training_tip,
    resume,
    pause,
    space,
    zone_short,
    zone_long,
    zone_tip,
    dealer_zone,
    dealer_zone_tip,
    done,
    slots_short,
    slots_long,
    slots_tip,
    settings,
    capture,
    fps,
    show_cursor,
    zone_frame,
    recognition,
    precise,
    precise_tip,
    gpu,
    gpu_tip,
    window,
    on_top,
    hide_windows,
    hide_windows_tip,
    hide_linux,
    hide_linux_tip,
    hide_failed,
    reload_screens,
    decks,
    cut_card,
    cut_half,
    cut_three_quarters,
    hot_sound,
    hot_sound_tip,
    listen,
    bet_base,
    bet_max,
    screen,
    primary,
    screen_unplugged,
    choose,
    screens_tip,
    zone_size,
    region,
    tables,
    tables_tip,
    no_table,
    delete,
    save_current,
    save,
    replace,
    table_hint,
    table_contents,
    whole_screen,
    n_slots,
    n_decks,
    table_deleted,
    table_saved,
    table_used,
    table_unplugged,
    remove,
    remove_tip,
    hot,
    neutral,
    cold,
    count_help,
    count_line,
    count_tip,
    new_shoe,
    new_shoe_tip,
    new_shoe_done,
    next_bet,
    next_bet_tip,
    need_slots,
    my_slot,
    no_card_at,
    shoe_over,
    shoe_over_hint,
    shoe_yes,
    shoe_no,
    loading,
    unavailable,
    analysing,
    one_card,
    n_cards,
    one_player,
    n_players,
    compact,
    compact_tip,
    normal,
    normal_tip,
    no_card,
    details,
    timing,
    in_precise,
    on_gpu,
    check_yellow,
    by_pips,
    by_pips_tip,
    confirmed_tip,
    hand_total,
    no_double,
    doubtful,
    dealer,
    player,
    player_hand,
    player_hand_short,
    slot,
    slot_hand,
    slot_hand_short,
    unclear,
    lost,
    nothing_to_do,
    second_card,
    dealer_unread,
    dealer_plays,
    hit,
    stand,
    double,
    split,
    blackjack,
    bust,
    pair_of,
    versus,
    versus_ace,
    dealer_shows,
    your_hand,
    well_done,
    missed,
    answer,
    next_hand,
    what_do,
    comes_back,
    rules,
    score,
    capture_failed,
    recognition_failed,
    paused_hint,
    trace_hint,
    trace_dealer_hint,
    place_hint,
    live,
    no_source,
    shortcuts,
    rate,
    paused,
    press_space,
    nothing,
    nothing_hint,
    no_capture,
    see_below,
    starting,
    first_image,
    screens_missing,
    screens_found,
    zone_too_small,
    zone_saved,
    dealer_zone_saved,
    slots_saved,
    no_image,
    snapshot_saved,
    placing_cancelled,
    tracing_cancelled,
    err_unsupported,
    err_wayland,
    err_no_screen,
    err_outside,
    err_runtime_missing,
    err_runtime,
    err_model,
    ace,
    jack,
    queen,
    king,
    clubs,
    diamonds,
    hearts,
    spades,
    card_name,
    sure_at,
}

/// Remplace `{0}`, `{1}`… dans `text` par `values`.
pub(crate) fn fill(text: &str, values: &[&dyn Display]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let value = after
            .split_once('}')
            .and_then(|(n, tail)| Some((values.get(n.parse::<usize>().ok()?)?, tail)));
        if let Some((value, tail)) = value {
            // Écrire dans une chaîne n'échoue pas.
            let _ = write!(out, "{value}");
            rest = tail;
        } else {
            out.push('{');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Un nombre déjà écrit à l'anglaise, avec le séparateur décimal de la langue.
pub(crate) fn decimal(number: &str) -> String {
    number.replace('.', tr().decimal)
}

/// « Dame de pique ».
pub(crate) fn card_name(card: CardLabel) -> String {
    let t = tr();
    let rank = match card.rank {
        Rank::Ace => t.ace,
        Rank::Jack => t.jack,
        Rank::Queen => t.queen,
        Rank::King => t.king,
        other => other.symbol(),
    };
    let suit = match card.suit {
        Suit::Clubs => t.clubs,
        Suit::Diamonds => t.diamonds,
        Suit::Hearts => t.hearts,
        Suit::Spades => t.spades,
    };
    fill(t.card_name, &[&rank, &suit])
}

/// « 590×420 à (-1860, 630) ».
pub(crate) fn region(r: &Region) -> String {
    fill(tr().region, &[&r.width, &r.height, &r.x, &r.y])
}

/// Pourquoi la capture échoue ; le détail donné par le système reste tel quel.
pub(crate) fn capture_error(error: &CaptureError) -> String {
    let t = tr();
    match error {
        CaptureError::NotSupported => t.err_unsupported.to_owned(),
        CaptureError::Wayland => t.err_wayland.to_owned(),
        CaptureError::NoMonitor => t.err_no_screen.to_owned(),
        CaptureError::OutsideScreens => t.err_outside.to_owned(),
        CaptureError::Backend(detail) => detail.clone(),
        other => other.to_string(),
    }
}

/// Pourquoi la reconnaissance échoue.
pub(crate) fn recognition_error(error: &card_vision::Error) -> String {
    use card_vision::Error;
    let t = tr();
    match error {
        Error::Runtime(detail) => fill(t.err_runtime, &[detail]),
        Error::Model { name, reason }
        | Error::Inference { name, reason }
        | Error::UnexpectedOutput { name, reason } => fill(t.err_model, &[name, reason]),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les `{n}` d'un texte, triés.
    fn slots(text: &str) -> Vec<&str> {
        let mut found: Vec<&str> = text
            .split('{')
            .skip(1)
            .filter_map(|s| s.split_once('}').map(|(n, _)| n))
            .collect();
        found.sort_unstable();
        found
    }

    #[test]
    fn every_language_says_everything_with_the_same_values() {
        let french = fr::TEXTS.all();
        for lang in Lang::ALL {
            for ((name, text), (_, reference)) in lang.texts().all().into_iter().zip(&french) {
                assert!(!text.trim().is_empty(), "{lang:?} : {name} est vide");
                assert_eq!(slots(text), slots(reference), "{lang:?} : {name}");
            }
        }
    }

    #[test]
    fn languages_are_found_by_code_and_rank() {
        assert_eq!(Lang::from_tag("pt-BR"), Some(Lang::Pt));
        assert_eq!(Lang::from_tag("zh_CN.UTF-8"), Some(Lang::Zh));
        assert_eq!(Lang::from_tag("ar-EG"), None);
        for (i, lang) in Lang::ALL.into_iter().enumerate() {
            assert_eq!(lang as usize, i);
            // Le code du fichier de réglages est celui du système.
            assert_eq!(
                serde_json::to_string(&lang).unwrap(),
                format!("\"{}\"", lang.code())
            );
        }
    }

    #[test]
    fn values_are_filled_once_and_in_any_order() {
        assert_eq!(fill("{1} de {0}", &[&"a", &2]), "2 de a");
        // Un nom de table peut contenir des accolades.
        assert_eq!(fill("« {0} » {1}", &[&"{1}", &3]), "« {1} » 3");
        assert_eq!(fill("{x} {", &[&1]), "{x} {");
    }

    #[test]
    fn cards_have_their_french_name() {
        assert_eq!(card_name("QS".parse().unwrap()), "Dame de pique");
        assert_eq!(card_name("10H".parse().unwrap()), "10 de cœur");
    }
}

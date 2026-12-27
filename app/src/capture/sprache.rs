//! Sprache der Oberflaeche (ab 0.1.8): Deutsch oder Englisch.
//! Gewaehlt wird im Einstellungsfenster, gespeichert als `sprache` ("de" oder "en") in einstellungen.json.
//! Fehlt der Wert, richtet sich VICA nach der Anzeigesprache von Windows: Deutsch bei deutschem Windows,
//! sonst Englisch. An der Aufrufstelle stehen beide Texte: `t("Verwerfen", "Discard")`.
//! Nicht uebersetzt werden das Protokoll, die Schluessel der Einstellungsdatei und die Dateinamen im Postfach.

use std::sync::OnceLock;

use serde::{Deserialize, Deserializer, Serialize};

use super::config;

/// Sichtbarer Produktname: VICA, ausgeschrieben "Virtual Capture Assistant", in beiden Sprachen.
/// Ab 3.0.0 tragen auch die technischen Namen VICA: EXE, Datenordner, Protokoll, Autostart-Eintrag, Fensterklassen, VICA_*.
pub const PRODUKT: &str = "VICA";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sprache {
    De,
    En,
}

impl Sprache {
    pub const ALLE: [Sprache; 2] = [Sprache::De, Sprache::En];

    pub fn key(self) -> &'static str {
        match self {
            Sprache::De => "de",
            Sprache::En => "en",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        Self::ALLE.into_iter().find(|q| q.key() == s)
    }

    /// Aus einer Sprachkennung von Windows (LANGID): Hauptsprache Deutsch (0x07, also auch Oesterreich
    /// und Schweiz) ergibt Deutsch, alles andere Englisch.
    pub fn aus_langid(id: u16) -> Sprache {
        if id & 0x3FF == 0x07 {
            Sprache::De
        } else {
            Sprache::En
        }
    }

    /// Der Text in dieser Sprache.
    pub fn waehle<T>(self, de: T, en: T) -> T {
        match self {
            Sprache::De => de,
            Sprache::En => en,
        }
    }
}

/// Liest `sprache` aus der Einstellungsdatei. Ein fehlender oder unbekannter Wert ergibt None (Windows
/// entscheidet), statt dass die ganze Datei als unlesbar gilt.
pub fn lesen<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Sprache>, D::Error> {
    Ok(serde_json::Value::deserialize(d)?.as_str().and_then(Sprache::from_key))
}

// Ohne zusaetzliches Feature des windows-Crates: die eine Funktion direkt aus kernel32.
#[link(name = "kernel32")]
extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

/// Anzeigesprache von Windows fuer den angemeldeten Benutzer.
pub fn windows() -> Sprache {
    static W: OnceLock<Sprache> = OnceLock::new();
    *W.get_or_init(|| Sprache::aus_langid(unsafe { GetUserDefaultUILanguage() }))
}

/// Aktuelle Sprache: aus den Einstellungen, sonst von Windows. Wird bei jedem Gebrauch gelesen,
/// Umstellen wirkt also ohne Neustart.
pub fn aktuell() -> Sprache {
    ERZWUNGEN.get().copied().unwrap_or_else(|| config::sprache().unwrap_or_else(windows))
}

static ERZWUNGEN: OnceLock<Sprache> = OnceLock::new();

/// Nur fuer Vorschau-Bilder (VICA_FREISTELLER): Sprache fuer diesen Lauf festlegen, ohne die
/// Einstellungen anzufassen.
pub fn erzwingen(s: Sprache) {
    let _ = ERZWUNGEN.set(s);
}

/// Text in der aktuellen Sprache.
pub fn t(de: &'static str, en: &'static str) -> &'static str {
    aktuell().waehle(de, en)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schluessel() {
        assert_eq!(Sprache::from_key("de"), Some(Sprache::De));
        assert_eq!(Sprache::from_key("en"), Some(Sprache::En));
        for s in ["", "DE", "fr", "deutsch", "en-US"] {
            assert_eq!(Sprache::from_key(s), None, "{s}");
        }
        for s in Sprache::ALLE {
            assert_eq!(Sprache::from_key(s.key()), Some(s));
        }
    }

    #[test]
    fn windows_sprache() {
        // de-DE, de-AT, de-CH
        for id in [0x0407, 0x0C07, 0x0807] {
            assert_eq!(Sprache::aus_langid(id), Sprache::De, "{id:#06x}");
        }
        // en-US, en-GB, fr-FR, nl-NL, ja-JP, unbekannt
        for id in [0x0409, 0x0809, 0x040C, 0x0413, 0x0411, 0x0000] {
            assert_eq!(Sprache::aus_langid(id), Sprache::En, "{id:#06x}");
        }
    }

    #[test]
    fn auswahl() {
        assert_eq!(Sprache::De.waehle("Verwerfen", "Discard"), "Verwerfen");
        assert_eq!(Sprache::En.waehle("Verwerfen", "Discard"), "Discard");
    }
}

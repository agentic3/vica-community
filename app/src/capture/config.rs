//! Einstellungen von VICA: Postfach-Ort und -Ordner, Overlay-Staerke, Videoqualitaet, letzte Wahl beim Markieren, Tasten, Sprache, Korrektur.
//! Gespeichert in %LOCALAPPDATA%\VICA\einstellungen.json. Der Aufnahme-Kern liest sie bei jedem Gebrauch,
//! Aenderungen wirken also ohne Neustart.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Serialize};

use super::sprache::{self, Sprache};
use super::util::{app_dir, log};

/// Standard-Abdunkelung in Prozent.
pub const DIM_STANDARD: u8 = 55;
pub const DIM_MIN: u8 = 20;
pub const DIM_MAX: u8 = 85;

/// Videoqualitaet: bestimmt die hoechste Aufloesung des Videos. Kodiert wird in jeder
/// Stufe mit Mindestqualitaet und Deckel fuer starke Bewegung (siehe video::recorder::settings_for).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Videoqualitaet {
    /// Bereich 1:1, hoechstens 3840 x 2160
    #[default]
    Original,
    /// hoechstens 1920 x 1080
    Fullhd,
    /// hoechstens 1280 x 720 (frueheres WhatsApp-Profil)
    Kompakt,
}

impl Videoqualitaet {
    pub const ALLE: [Videoqualitaet; 3] = [Videoqualitaet::Original, Videoqualitaet::Fullhd, Videoqualitaet::Kompakt];

    /// Groesster Rahmen (quer); hochkant werden Breite und Hoehe getauscht.
    pub fn max_box(self) -> (u32, u32) {
        match self {
            Videoqualitaet::Original => (3840, 2160),
            Videoqualitaet::Fullhd => (1920, 1080),
            Videoqualitaet::Kompakt => (1280, 720),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Videoqualitaet::Original => "original",
            Videoqualitaet::Fullhd => "fullhd",
            Videoqualitaet::Kompakt => "kompakt",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        Self::ALLE.into_iter().find(|q| q.key() == s)
    }
}

/// Ordner im Postfach: je Tag (wie bisher), je Kalenderwoche oder je Monat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ordner {
    #[default]
    Tag,
    Woche,
    Monat,
}

impl Ordner {
    pub const ALLE: [Ordner; 3] = [Ordner::Tag, Ordner::Woche, Ordner::Monat];

    pub fn key(self) -> &'static str {
        match self {
            Ordner::Tag => "tag",
            Ordner::Woche => "woche",
            Ordner::Monat => "monat",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        Self::ALLE.into_iter().find(|o| o.key() == s)
    }
}

/// Letzte Wahl beim Markieren (Alt+Q): Werkzeug, Farbe, Staerke. VICA merkt sie sich bis zum naechsten Mal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Markieren {
    pub werkzeug: String,
    pub farbe: u8,
    pub staerke: u8,
}

impl Default for Markieren {
    fn default() -> Self {
        // Standard: duennste Staerke
        Markieren { werkzeug: "pfeil".into(), farbe: 0, staerke: 0 }
    }
}

/// Welche KI die Korrektur fragt: waehlbar, auch lokal ueber Ollama.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Anbieter {
    #[default]
    Anthropic,
    Openai,
    Openrouter,
    /// lokal auf diesem Rechner oder im eigenen Netz, ohne Schluessel
    Ollama,
    /// eigener Dienst, der wie OpenAI angesprochen wird
    Custom,
}

impl Anbieter {
    pub const ALLE: [Anbieter; 5] = [Anbieter::Anthropic, Anbieter::Openai, Anbieter::Openrouter, Anbieter::Ollama, Anbieter::Custom];

    pub fn key(self) -> &'static str {
        match self {
            Anbieter::Anthropic => "anthropic",
            Anbieter::Openai => "openai",
            Anbieter::Openrouter => "openrouter",
            Anbieter::Ollama => "ollama",
            Anbieter::Custom => "custom",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        Self::ALLE.into_iter().find(|a| a.key() == s)
    }
}

/// Was die Korrektur-Taste ausfuehrt: eine Taste, drei Arbeitsweisen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Korrekturmodus {
    /// Rechtschreibung, Zeichensetzung, Gross- und Kleinschreibung; Grammatik bleibt
    #[default]
    Rechtschreibung,
    /// zusaetzlich Grammatik, ohne umzuschreiben
    Grammatik,
    /// eigener Befehl oder Sprachprofil: schreibt um
    Custom,
}

impl Korrekturmodus {
    pub const ALLE: [Korrekturmodus; 3] = [Korrekturmodus::Rechtschreibung, Korrekturmodus::Grammatik, Korrekturmodus::Custom];

    pub fn key(self) -> &'static str {
        match self {
            Korrekturmodus::Rechtschreibung => "rechtschreibung",
            Korrekturmodus::Grammatik => "grammatik",
            Korrekturmodus::Custom => "custom",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        Self::ALLE.into_iter().find(|m| m.key() == s)
    }
}

/// Woher der eigene Befehl kommt: selbst geschrieben oder aus einer .md-Datei (Sprachprofil).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Befehlsquelle {
    #[default]
    Text,
    Profil,
}

impl Befehlsquelle {
    pub const ALLE: [Befehlsquelle; 2] = [Befehlsquelle::Text, Befehlsquelle::Profil];

    pub fn key(self) -> &'static str {
        match self {
            Befehlsquelle::Text => "text",
            Befehlsquelle::Profil => "profil",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        Self::ALLE.into_iter().find(|q| q.key() == s)
    }
}

/// Korrektur per KI (ab 0.1.9). Im Standard aus; der API-Schluessel steht nie hier, sondern in der
/// Windows-Anmeldeinformationsverwaltung (siehe korrektur.rs).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Korrektur {
    /// Die Taste ist angemeldet und VICA sendet auf Tastendruck. Setzt einen gespeicherten Schluessel voraus.
    pub aktiv: bool,
    pub modus: Korrekturmodus,
    pub quelle: Befehlsquelle,
    /// Eigener Befehl; None = das Beispiel in der aktuellen Sprache
    #[serde(skip_serializing_if = "Option::is_none")]
    pub befehl: Option<String>,
    /// Sprachprofil (.md); wird bei jedem Aufruf frisch gelesen
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profil: Option<PathBuf>,
    /// Welche KI gefragt wird
    pub anbieter: Anbieter,
    /// Adresse des Dienstes, nur bei Ollama und beim eigenen Dienst; None = Standard des Anbieters
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adresse: Option<String>,
    /// Modell-Kennung beim gewaehlten Anbieter; None = sein Standard (siehe korrektur::info)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modell: Option<String>,
}

/// Liest `korrektur` nachsichtig: Ein unbekannter Wert darin schaltet die Korrektur aus, statt dass die
/// ganze Einstellungsdatei als unlesbar gilt.
fn korrektur_lesen<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Korrektur, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).unwrap_or_default())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// None = Standard (Bilder\Postfach)
    pub postfach: Option<PathBuf>,
    /// Neuer Ordner im Postfach je Tag, Woche oder Monat
    pub ordner: Ordner,
    /// Abdunkelung des Overlays in Prozent
    pub abdunkelung: u8,
    /// Hoechste Aufloesung der Videos
    pub videoqualitaet: Videoqualitaet,
    /// Letzte Wahl beim Markieren
    pub markieren: Markieren,
    /// Geaenderte Tasten je Aktion, z. B. "video": "ctrl+shift+v"; leerer Text = keine Taste.
    /// Was hier fehlt, hat die Standardtaste (siehe crate::tasten).
    pub tasten: BTreeMap<String, String>,
    /// Sprache der Oberflaeche: "de" oder "en". None = wie die Anzeigesprache von Windows (siehe sprache.rs).
    #[serde(deserialize_with = "sprache::lesen", skip_serializing_if = "Option::is_none")]
    pub sprache: Option<Sprache>,
    /// Korrektur per KI (Alt+A)
    #[serde(deserialize_with = "korrektur_lesen")]
    pub korrektur: Korrektur,
}

impl Default for Config {
    fn default() -> Self {
        Config { postfach: None, ordner: Ordner::default(), abdunkelung: DIM_STANDARD, videoqualitaet: Videoqualitaet::default(), markieren: Markieren::default(), tasten: BTreeMap::new(), sprache: None, korrektur: Korrektur::default() }
    }
}

fn file() -> PathBuf {
    app_dir().join("einstellungen.json")
}

fn cell() -> &'static RwLock<Config> {
    static C: OnceLock<RwLock<Config>> = OnceLock::new();
    C.get_or_init(|| {
        let c = std::fs::read_to_string(file()).ok().and_then(|s| serde_json::from_str::<Config>(&s).ok()).unwrap_or_default();
        RwLock::new(c)
    })
}

pub fn get() -> Config {
    cell().read().unwrap().clone()
}

/// Gewaehlte Sprache, None = nichts gewaehlt (ohne die ganzen Einstellungen zu kopieren).
pub fn sprache() -> Option<Sprache> {
    cell().read().unwrap().sprache
}

/// Aendern und sofort speichern.
pub fn update(f: impl FnOnce(&mut Config)) -> Config {
    let mut c = cell().write().unwrap();
    f(&mut c);
    c.abdunkelung = c.abdunkelung.clamp(DIM_MIN, DIM_MAX);
    match serde_json::to_string_pretty(&*c) {
        Ok(s) => {
            if let Err(e) = std::fs::write(file(), s) {
                log(&format!("Einstellungen nicht gespeichert: {e}"));
            }
        }
        Err(e) => log(&format!("Einstellungen nicht serialisiert: {e}")),
    }
    c.clone()
}

/// Alpha der Abdunkelung (0..=255).
pub fn dim_alpha() -> u32 {
    (get().abdunkelung.clamp(DIM_MIN, DIM_MAX) as u32 * 255 + 50) / 100
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lesen(s: &str) -> Config {
        serde_json::from_str(s).expect(s)
    }

    #[test]
    fn sprache_lesen() {
        assert_eq!(lesen(r#"{"sprache":"de"}"#).sprache, Some(Sprache::De));
        assert_eq!(lesen(r#"{"sprache":"en"}"#).sprache, Some(Sprache::En));
        // Ohne Wert entscheidet Windows
        assert_eq!(Config::default().sprache, None);
        assert_eq!(lesen("{}").sprache, None);
        assert_eq!(lesen(r#"{"sprache":null}"#).sprache, None);
    }

    /// Ein unbekannter Wert verwirft nicht die uebrigen Einstellungen.
    #[test]
    fn unbekannte_sprache() {
        for s in [r#"{"abdunkelung":33,"sprache":"fr"}"#, r#"{"abdunkelung":33,"sprache":7}"#, r#"{"abdunkelung":33,"sprache":""}"#] {
            let c = lesen(s);
            assert_eq!(c.sprache, None, "{s}");
            assert_eq!(c.abdunkelung, 33, "{s}");
        }
    }

    /// Einstellungsdatei von 0.1.7 (ohne `sprache`) laedt unveraendert.
    #[test]
    fn alte_datei_ohne_sprache() {
        let alt = r#"{
  "postfach": null,
  "ordner": "woche",
  "abdunkelung": 33,
  "videoqualitaet": "fullhd",
  "markieren": { "werkzeug": "pfeil", "farbe": 5, "staerke": 0 },
  "tasten": { "video": "ctrl+shift+v", "ton": "" }
}"#;
        let c = lesen(alt);
        assert_eq!(c.sprache, None);
        assert_eq!(c.postfach, None);
        assert_eq!(c.ordner, Ordner::Woche);
        assert_eq!(c.abdunkelung, 33);
        assert_eq!(c.videoqualitaet, Videoqualitaet::Fullhd);
        assert_eq!(c.markieren, Markieren { werkzeug: "pfeil".into(), farbe: 5, staerke: 0 });
        assert_eq!(c.tasten.get("video").map(String::as_str), Some("ctrl+shift+v"));
        assert_eq!(c.tasten.get("ton").map(String::as_str), Some(""));
    }

    /// Gespeichert wird der Schluessel; ohne Wahl steht nichts in der Datei.
    #[test]
    fn sprache_speichern() {
        let mut c = Config::default();
        let ohne: serde_json::Value = serde_json::to_value(&c).unwrap();
        assert!(ohne.get("sprache").is_none());
        c.sprache = Some(Sprache::En);
        let mit: serde_json::Value = serde_json::to_value(&c).unwrap();
        assert_eq!(mit.get("sprache").and_then(|v| v.as_str()), Some("en"));
        assert_eq!(lesen(&serde_json::to_string(&c).unwrap()).sprache, Some(Sprache::En));
    }

    /// Die Korrektur ist im Standard aus; eine Datei von 0.1.8 (ohne `korrektur`) laedt unveraendert.
    #[test]
    fn korrektur_standard_ist_aus() {
        let c = Config::default();
        assert!(!c.korrektur.aktiv);
        assert_eq!(c.korrektur.modus, Korrekturmodus::Rechtschreibung);
        assert_eq!(c.korrektur.quelle, Befehlsquelle::Text);
        assert_eq!(lesen(r#"{"abdunkelung":33,"sprache":"en"}"#).korrektur, Korrektur::default());
    }

    #[test]
    fn korrektur_lesen_und_speichern() {
        let c = lesen(r#"{"korrektur":{"aktiv":true,"modus":"custom","quelle":"profil","profil":"C:\\x\\stil.md"}}"#);
        assert!(c.korrektur.aktiv);
        assert_eq!(c.korrektur.modus, Korrekturmodus::Custom);
        assert_eq!(c.korrektur.quelle, Befehlsquelle::Profil);
        assert_eq!(c.korrektur.profil, Some(PathBuf::from(r"C:\x\stil.md")));
        assert_eq!(c.korrektur.befehl, None);
        let v: serde_json::Value = serde_json::to_value(&c).unwrap();
        assert_eq!(v["korrektur"]["modus"], "custom");
        // Der Schluessel steht nie in der Datei, das Beispiel und das Standardmodell auch nicht
        let k = v["korrektur"].as_object().unwrap();
        assert!(!k.contains_key("befehl") && !k.contains_key("modell") && !k.contains_key("schluessel") && !k.contains_key("adresse"));
        assert_eq!(lesen(&serde_json::to_string(&c).unwrap()).korrektur, c.korrektur);
        // Ohne Angabe gilt Anthropic, so wie vor der Anbieterwahl
        assert_eq!((c.korrektur.anbieter, v["korrektur"]["anbieter"].as_str()), (Anbieter::Anthropic, Some("anthropic")));
        let c = lesen(r#"{"korrektur":{"anbieter":"ollama","adresse":"http://localhost:11434/v1","modell":"gemma"}}"#);
        assert_eq!((c.korrektur.anbieter, c.korrektur.adresse.as_deref(), c.korrektur.modell.as_deref()), (Anbieter::Ollama, Some("http://localhost:11434/v1"), Some("gemma")));
        assert_eq!(Anbieter::ALLE.map(|a| Anbieter::from_key(a.key())), Anbieter::ALLE.map(Some));
    }

    /// Ein unbekannter Wert in `korrektur` schaltet sie aus und verwirft nicht die uebrigen Einstellungen.
    #[test]
    fn unbekannte_korrektur() {
        for s in [r#"{"abdunkelung":33,"korrektur":{"aktiv":true,"modus":"zauber"}}"#, r#"{"abdunkelung":33,"korrektur":7}"#, r#"{"abdunkelung":33,"korrektur":null}"#] {
            let c = lesen(s);
            assert_eq!(c.korrektur, Korrektur::default(), "{s}");
            assert_eq!(c.abdunkelung, 33, "{s}");
        }
        for m in Korrekturmodus::ALLE {
            assert_eq!(Korrekturmodus::from_key(m.key()), Some(m));
        }
        for q in Befehlsquelle::ALLE {
            assert_eq!(Befehlsquelle::from_key(q.key()), Some(q));
        }
    }
}

//! Einstellbare globale Tasten: je Aktion eine Tastenkombination. Fuenf Aktionen fuer Aufnahmen,
//! dazu ab 0.1.9 die Korrektur, die nur zaehlt, solange sie eingeschaltet ist.
//! Gespeichert wird je Aktion ein Text wie "alt+1", "ctrl+shift+f9" oder "printscreen"; leer heisst: keine Taste.
//! Dasselbe Format versteht tauri-plugin-global-shortcut, der Text geht also unveraendert an die Anmeldung.
//! Hier liegen nur Regeln und Umrechnung; angemeldet wird in main.rs.

use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, MapVirtualKeyExW, ToUnicodeEx, MAPVK_VK_TO_VSC, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::capture::config::Config;
use crate::capture::sprache::Sprache;
use crate::capture::Cmd;

pub struct Aktion {
    /// Schluessel in der Einstellungsdatei
    pub id: &'static str,
    /// Name im Einstellungsfenster (Deutsch, Englisch)
    pub name: (&'static str, &'static str),
    /// Name im Tray-Menue (Deutsch, Englisch)
    pub menue: (&'static str, &'static str),
    /// Standardtaste
    pub standard: &'static str,
    pub cmd: Cmd,
}

pub const AKTIONEN: [Aktion; 6] = [
    Aktion { id: "screenshot", name: ("Screenshot", "Screenshot"), menue: ("Screenshot", "Screenshot"), standard: "alt+1", cmd: Cmd::Shot },
    Aktion { id: "markieren", name: ("Screenshot markieren", "Annotate screenshot"), menue: ("Markieren", "Annotate"), standard: "alt+q", cmd: Cmd::Markup },
    Aktion { id: "video", name: ("Video starten und stoppen", "Start and stop video"), menue: ("Video", "Video"), standard: "alt+2", cmd: Cmd::Video },
    Aktion { id: "ton", name: ("Tonaufnahme starten und stoppen", "Start and stop sound recording"), menue: ("Tonaufnahme", "Sound recording"), standard: "alt+3", cmd: Cmd::Audio },
    Aktion { id: "postfach", name: ("Postfach öffnen", "Open inbox"), menue: ("Postfach öffnen", "Open inbox"), standard: "alt+w", cmd: Cmd::Postfach },
    // Immer die letzte: Sie steht nicht im Tray-Menue (main.rs zaehlt die Punkte davor ab).
    Aktion { id: KORREKTUR, name: ("Markierten Text korrigieren", "Correct selected text"), menue: ("Text korrigieren", "Correct text"), standard: "alt+a", cmd: Cmd::Korrektur },
];

/// Schluessel der Korrektur. Ihre Taste gilt nur, solange die Korrektur eingeschaltet ist: Ist sie aus,
/// steht sie nicht in der Liste, ist nicht angemeldet und sperrt die Kombination fuer keine andere Aktion.
pub const KORREKTUR: &str = "korrektur";

/// Zaehlt die Aktion gerade? Die Korrektur nur, wenn sie eingeschaltet ist.
pub fn gilt(cfg: &Config, a: &Aktion) -> bool {
    a.id != KORREKTUR || cfg.korrektur.aktiv
}

/// Name im Einstellungsfenster. Die Korrektur heisst nach dem, was die Taste gerade ausfuehrt.
pub fn name(cfg: &Config, a: &Aktion, sp: Sprache) -> &'static str {
    if a.id == KORREKTUR && cfg.korrektur.modus == crate::capture::config::Korrekturmodus::Custom {
        sp.waehle("Markierten Text umschreiben", "Rewrite selected text")
    } else {
        a.name(sp)
    }
}

/// Die andere geltende Aktion, die diese Kombination schon hat.
pub fn vergeben_an(cfg: &Config, a: &Aktion, text: &str) -> Option<&'static Aktion> {
    AKTIONEN.iter().find(|b| b.id != a.id && gilt(cfg, b) && kombi(cfg, b) == text)
}

impl Aktion {
    /// Name im Einstellungsfenster. Das Protokoll nimmt immer `Sprache::De`.
    pub fn name(&self, sp: Sprache) -> &'static str {
        sp.waehle(self.name.0, self.name.1)
    }

    /// Name im Tray-Menue.
    pub fn menue(&self, sp: Sprache) -> &'static str {
        sp.waehle(self.menue.0, self.menue.1)
    }
}

pub fn aktion(id: &str) -> Option<&'static Aktion> {
    AKTIONEN.iter().find(|a| a.id == id)
}

/// Warum eine Taste abgelehnt wird. Der Text entsteht erst bei der Ausgabe: Deutsch fuer das Protokoll,
/// die gewaehlte Sprache fuer das Einstellungsfenster.
pub enum Fehler {
    UnbekannteAktion(String),
    /// Haupttaste ist weder Buchstabe, Ziffer, F-Taste noch Druck
    TasteGehtNicht,
    /// Buchstabe oder Ziffer ohne Alt oder Strg+Umschalt
    BrauchtZusatz,
    /// Alt+F4
    SchliesstFenster(Kombi),
    /// Strg+Alt schreibt im Tastaturlayout ein Zeichen
    AltGr(Kombi, char),
    /// Gehoert schon zu einer anderen Aktion von VICA
    Vergeben(Kombi, &'static Aktion),
    /// Ein anderes Programm haelt die Kombination
    Belegt(Kombi),
}

// Fuer unwrap und assert in den Tests: der deutsche Text.
impl std::fmt::Debug for Fehler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.text(Sprache::De))
    }
}

impl Fehler {
    pub fn text(&self, sp: Sprache) -> String {
        let nimm = sp.waehle("Nimm eine andere Kombination.", "Pick another combination.");
        match self {
            Fehler::UnbekannteAktion(id) => format!("{}: {id}", sp.waehle("unbekannte Aktion", "unknown action")),
            Fehler::TasteGehtNicht => sp.waehle("Diese Taste geht nicht. Möglich sind Buchstaben, Ziffern, F1 bis F24 und Druck.", "This key does not work. Use letters, digits, F1 to F24 or PrtSc.").into(),
            Fehler::BrauchtZusatz => sp.waehle("Buchstaben und Ziffern brauchen Alt oder Strg+Umschalt dazu.", "Letters and digits need Alt or Ctrl+Shift.").into(),
            Fehler::SchliesstFenster(k) => format!("{} {} {nimm}", k.anzeige(sp), sp.waehle("schließt Fenster.", "closes windows.")),
            Fehler::AltGr(k, c) => match sp {
                Sprache::De => format!("{} ist AltGr+{} und schreibt „{c}“. {nimm}", k.anzeige(sp), k.taste_anzeige(sp)),
                Sprache::En => format!("{} is AltGr+{} and types “{c}”. {nimm}", k.anzeige(sp), k.taste_anzeige(sp)),
            },
            Fehler::Vergeben(k, a) => match sp {
                Sprache::De => format!("{} gehört schon zu „{}“.", k.anzeige(sp), a.name(sp)),
                Sprache::En => format!("{} is already used for “{}”.", k.anzeige(sp), a.name(sp)),
            },
            Fehler::Belegt(k) => format!("{} {}", k.anzeige(sp), sp.waehle("ist von einem anderen Programm belegt.", "is in use by another program.")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taste {
    /// 'a'..='z'
    Buchstabe(char),
    /// '0'..='9'
    Ziffer(char),
    /// F1 bis F24
    F(u8),
    /// Druck-Taste
    Druck,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Zusatz {
    pub strg: bool,
    pub alt: bool,
    pub umschalt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kombi {
    pub zusatz: Zusatz,
    pub taste: Taste,
}

impl Kombi {
    /// Aus dem, was das Einstellungsfenster meldet: Zusatztasten und der virtuelle Tastencode von Windows.
    pub fn aus_vk(zusatz: Zusatz, vk: u32) -> Result<Kombi, Fehler> {
        let taste = match vk {
            0x30..=0x39 => Taste::Ziffer(vk as u8 as char),
            0x41..=0x5A => Taste::Buchstabe((vk as u8 as char).to_ascii_lowercase()),
            0x70..=0x87 => Taste::F((vk - 0x70 + 1) as u8),
            0x2C => Taste::Druck,
            _ => return Err(Fehler::TasteGehtNicht),
        };
        Ok(Kombi { zusatz, taste })
    }

    /// Virtueller Tastencode der Haupttaste.
    pub fn vk(&self) -> u32 {
        match self.taste {
            Taste::Ziffer(c) => c as u32,
            Taste::Buchstabe(c) => c.to_ascii_uppercase() as u32,
            Taste::F(n) => 0x70 + n as u32 - 1,
            Taste::Druck => 0x2C,
        }
    }

    /// Liest den gespeicherten Text. Gross- und Kleinschreibung und Leerzeichen sind egal.
    pub fn parse(s: &str) -> Option<Kombi> {
        let mut zusatz = Zusatz::default();
        let mut taste = None;
        for teil in s.split('+') {
            let t = teil.trim().to_ascii_lowercase();
            match t.as_str() {
                "ctrl" | "control" | "strg" => zusatz.strg = true,
                "alt" => zusatz.alt = true,
                "shift" | "umschalt" => zusatz.umschalt = true,
                "printscreen" | "druck" if taste.is_none() => taste = Some(Taste::Druck),
                _ if taste.is_some() => return None,
                _ => {
                    let c = t.chars().next()?;
                    let rest = &t[c.len_utf8()..];
                    taste = Some(if rest.is_empty() && c.is_ascii_digit() {
                        Taste::Ziffer(c)
                    } else if rest.is_empty() && c.is_ascii_lowercase() {
                        Taste::Buchstabe(c)
                    } else if c == 'f' && !rest.starts_with('0') {
                        match rest.parse::<u8>() {
                            Ok(n) if (1..=24).contains(&n) => Taste::F(n),
                            _ => return None,
                        }
                    } else {
                        return None;
                    });
                }
            }
        }
        Some(Kombi { zusatz, taste: taste? })
    }

    /// Text fuer die Einstellungsdatei und die Anmeldung, immer in derselben Reihenfolge.
    pub fn text(&self) -> String {
        let mut s = String::new();
        if self.zusatz.strg {
            s.push_str("ctrl+");
        }
        if self.zusatz.alt {
            s.push_str("alt+");
        }
        if self.zusatz.umschalt {
            s.push_str("shift+");
        }
        match self.taste {
            Taste::Ziffer(c) | Taste::Buchstabe(c) => s.push(c),
            Taste::F(n) => s.push_str(&format!("f{n}")),
            Taste::Druck => s.push_str("printscreen"),
        }
        s
    }

    /// Beschriftung der Haupttaste, wie sie auf der Tastatur steht (deutsch "Druck", englisch "PrtSc").
    pub fn taste_anzeige(&self, sp: Sprache) -> String {
        match self.taste {
            Taste::Ziffer(c) => c.to_string(),
            Taste::Buchstabe(c) => c.to_ascii_uppercase().to_string(),
            Taste::F(n) => format!("F{n}"),
            Taste::Druck => sp.waehle("Druck", "PrtSc").into(),
        }
    }

    /// Beschriftung der ganzen Kombination, z. B. "Strg+Umschalt+F9", englisch "Ctrl+Shift+F9".
    pub fn anzeige(&self, sp: Sprache) -> String {
        let mut s = String::new();
        if self.zusatz.strg {
            s.push_str(sp.waehle("Strg+", "Ctrl+"));
        }
        if self.zusatz.alt {
            s.push_str("Alt+");
        }
        if self.zusatz.umschalt {
            s.push_str(sp.waehle("Umschalt+", "Shift+"));
        }
        s.push_str(&self.taste_anzeige(sp));
        s
    }

    /// Regeln, die nicht vom Tastaturlayout abhaengen. Eine globale Taste nimmt die Kombination allen
    /// Programmen weg, darum sind Kombinationen gesperrt, die man zum Schreiben oder Bedienen braucht.
    pub fn pruefen(&self) -> Result<(), Fehler> {
        let z = self.zusatz;
        match self.taste {
            Taste::Buchstabe(_) | Taste::Ziffer(_) if !(z.alt || (z.strg && z.umschalt)) => Err(Fehler::BrauchtZusatz),
            Taste::F(4) if z.alt => Err(Fehler::SchliesstFenster(*self)),
            _ => Ok(()),
        }
    }
}

/// Strg+Alt ist auf deutschen Tastaturen AltGr. Schreibt die Kombination im aktuellen Layout ein Zeichen
/// (Strg+Alt+Q = @), gibt es das Zeichen zurueck: Als globale Taste waere es dann nicht mehr tippbar.
pub fn altgr_zeichen(k: &Kombi) -> Option<char> {
    if !(k.zusatz.strg && k.zusatz.alt) {
        return None;
    }
    unsafe {
        // Layout des Fensters, das gerade vorne ist (das Einstellungsfenster)
        let hkl = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None));
        let mut zustand = [0u8; 256];
        zustand[VK_CONTROL.0 as usize] = 0x80;
        zustand[VK_MENU.0 as usize] = 0x80;
        if k.zusatz.umschalt {
            zustand[VK_SHIFT.0 as usize] = 0x80;
        }
        let scan = MapVirtualKeyExW(k.vk(), MAPVK_VK_TO_VSC, Some(hkl));
        let mut puffer = [0u16; 8];
        // Schalter 4: den Tastaturzustand des Systems nicht veraendern (tote Tasten bleiben, wie sie sind)
        let n = ToUnicodeEx(k.vk(), scan, &zustand, &mut puffer, 4, Some(hkl));
        if n == 0 {
            return None;
        }
        let c = char::decode_utf16(puffer.iter().copied().take(n.unsigned_abs() as usize)).next()?.ok()?;
        (!c.is_control()).then_some(c)
    }
}

/// Gespeicherte Kombination einer Aktion, leer = keine Taste. Fehlt der Eintrag oder ist er unlesbar, gilt der Standard.
pub fn kombi(cfg: &Config, a: &Aktion) -> String {
    match cfg.tasten.get(a.id) {
        Some(s) if s.trim().is_empty() => String::new(),
        Some(s) => Kombi::parse(s).map(|k| k.text()).unwrap_or_else(|| a.standard.to_string()),
        None => a.standard.to_string(),
    }
}

/// Beschriftung zu einem gespeicherten Text, leer bei "keine Taste".
pub fn anzeige(text: &str, sp: Sprache) -> String {
    Kombi::parse(text).map(|k| k.anzeige(sp)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn z(strg: bool, alt: bool, umschalt: bool) -> Zusatz {
        Zusatz { strg, alt, umschalt }
    }

    #[test]
    fn standardtasten_sind_lesbar_und_verschieden() {
        let mut gesehen = Vec::new();
        for a in &AKTIONEN {
            let k = Kombi::parse(a.standard).expect(a.standard);
            assert_eq!(k.text(), a.standard);
            assert!(k.pruefen().is_ok(), "{}", a.standard);
            assert!(!gesehen.contains(&k.text()));
            gesehen.push(k.text());
        }
        assert_eq!(anzeige("alt+q", Sprache::De), "Alt+Q");
        assert_eq!(anzeige("alt+q", Sprache::En), "Alt+Q");
    }

    #[test]
    fn text_und_anzeige() {
        let k = Kombi::aus_vk(z(true, false, true), 0x78).unwrap();
        assert_eq!(k.text(), "ctrl+shift+f9");
        assert_eq!(k.anzeige(Sprache::De), "Strg+Umschalt+F9");
        assert_eq!(k.anzeige(Sprache::En), "Ctrl+Shift+F9");
        assert_eq!(Kombi::parse(" Strg + Umschalt + F9 "), Some(k));
        assert_eq!(k.vk(), 0x78);
        let d = Kombi::aus_vk(z(false, false, false), 0x2C).unwrap();
        assert_eq!((d.text().as_str(), d.anzeige(Sprache::De).as_str()), ("printscreen", "Druck"));
        assert_eq!(d.anzeige(Sprache::En), "PrtSc");
        assert_eq!(Kombi::parse("printscreen"), Some(d));
        assert_eq!(Kombi::aus_vk(z(false, true, false), 0x51).unwrap().text(), "alt+q");
        assert_eq!(Kombi::aus_vk(z(true, true, true), 0x30).unwrap().text(), "ctrl+alt+shift+0");
    }

    #[test]
    fn unlesbares_wird_abgelehnt() {
        for s in ["", "alt", "alt+", "alt+q+w", "alt+f0", "alt+f25", "alt+f01", "win+q", "alt+ä", "alt+space", "fx", "f1x"] {
            assert_eq!(Kombi::parse(s), None, "{s}");
        }
        assert_eq!(Kombi::parse("alt+f"), Some(Kombi { zusatz: z(false, true, false), taste: Taste::Buchstabe('f') }));
        assert_eq!(Kombi::parse("f24"), Some(Kombi { zusatz: z(false, false, false), taste: Taste::F(24) }));
        // Leertaste, Enter, Esc und Tab sind keine waehlbaren Tasten
        for vk in [0x20, 0x0D, 0x1B, 0x09, 0x5B] {
            assert!(Kombi::aus_vk(z(false, true, false), vk).is_err());
        }
    }

    #[test]
    fn regeln() {
        let q = |zz| Kombi { zusatz: zz, taste: Taste::Buchstabe('q') };
        assert!(q(z(false, false, false)).pruefen().is_err());
        assert!(q(z(false, false, true)).pruefen().is_err());
        assert!(q(z(true, false, false)).pruefen().is_err(), "Strg+Buchstabe gehoert den Programmen");
        assert!(q(z(false, true, false)).pruefen().is_ok());
        assert!(q(z(true, false, true)).pruefen().is_ok());
        assert!(q(z(true, true, false)).pruefen().is_ok());
        let f = |zz, n| Kombi { zusatz: zz, taste: Taste::F(n) };
        assert!(f(z(false, false, false), 9).pruefen().is_ok());
        assert!(f(z(false, true, false), 4).pruefen().is_err());
        assert!(f(z(false, true, false), 5).pruefen().is_ok());
        assert!(Kombi { zusatz: z(false, false, false), taste: Taste::Druck }.pruefen().is_ok());
    }

    #[test]
    fn gespeicherte_kombination() {
        let mut cfg = Config::default();
        let video = aktion("video").unwrap();
        assert_eq!(kombi(&cfg, video), "alt+2");
        cfg.tasten.insert("video".into(), "Strg+Umschalt+V".into());
        assert_eq!(kombi(&cfg, video), "ctrl+shift+v");
        cfg.tasten.insert("video".into(), "".into());
        assert_eq!(kombi(&cfg, video), "");
        assert_eq!(anzeige("", Sprache::De), "");
        cfg.tasten.insert("video".into(), "quatsch".into());
        assert_eq!(kombi(&cfg, video), "alt+2");
    }

    /// Die Korrektur ist die letzte Aktion und zaehlt nur eingeschaltet: Ausgeschaltet sperrt Alt+A nichts.
    #[test]
    fn korrektur_zaehlt_nur_eingeschaltet() {
        use crate::capture::config::Korrekturmodus;
        let k = aktion(KORREKTUR).unwrap();
        assert_eq!(AKTIONEN.last().unwrap().id, KORREKTUR);
        assert_eq!(k.standard, "alt+a");
        let shot = aktion("screenshot").unwrap();
        let mut cfg = Config::default();
        assert!(!gilt(&cfg, k));
        assert!(AKTIONEN.iter().filter(|a| a.id != KORREKTUR).all(|a| gilt(&cfg, a)));
        assert!(vergeben_an(&cfg, shot, "alt+a").is_none());
        cfg.korrektur.aktiv = true;
        assert!(gilt(&cfg, k));
        assert_eq!(vergeben_an(&cfg, shot, "alt+a").map(|a| a.id), Some(KORREKTUR));
        assert_eq!(vergeben_an(&cfg, k, "alt+1").map(|a| a.id), Some("screenshot"));
        assert!(vergeben_an(&cfg, k, "alt+a").is_none());
        assert_eq!(name(&cfg, k, Sprache::De), "Markierten Text korrigieren");
        cfg.korrektur.modus = Korrekturmodus::Custom;
        assert_eq!(name(&cfg, k, Sprache::De), "Markierten Text umschreiben");
        assert_eq!(name(&cfg, k, Sprache::En), "Rewrite selected text");
        assert_eq!(name(&cfg, shot, Sprache::De), "Screenshot");
    }

    /// Meldungen beim Tasten-Aendern: Deutsch fuer das Protokoll (der Selbsttest sucht diese Zeilen), Englisch im Fenster.
    #[test]
    fn meldungen_in_beiden_sprachen() {
        let alt2 = Kombi::parse("alt+2").unwrap();
        let video = aktion("video").unwrap();
        let f = Fehler::Vergeben(alt2, video);
        assert_eq!(f.text(Sprache::De), "Alt+2 gehört schon zu „Video starten und stoppen“.");
        assert_eq!(f.text(Sprache::En), "Alt+2 is already used for “Start and stop video”.");
        let druck = Kombi::parse("ctrl+printscreen").unwrap();
        assert_eq!(Fehler::Belegt(druck).text(Sprache::De), "Strg+Druck ist von einem anderen Programm belegt.");
        assert_eq!(Fehler::Belegt(druck).text(Sprache::En), "Ctrl+PrtSc is in use by another program.");
        let q = Kombi::parse("ctrl+alt+q").unwrap();
        assert_eq!(Fehler::AltGr(q, '@').text(Sprache::De), "Strg+Alt+Q ist AltGr+Q und schreibt „@“. Nimm eine andere Kombination.");
        assert_eq!(Fehler::AltGr(q, '@').text(Sprache::En), "Ctrl+Alt+Q is AltGr+Q and types “@”. Pick another combination.");
        let f4 = Kombi::parse("alt+f4").unwrap();
        assert_eq!(f4.pruefen().unwrap_err().text(Sprache::De), "Alt+F4 schließt Fenster. Nimm eine andere Kombination.");
        assert_eq!(f4.pruefen().unwrap_err().text(Sprache::En), "Alt+F4 closes windows. Pick another combination.");
        let q = Kombi::parse("q").unwrap();
        assert_eq!(q.pruefen().unwrap_err().text(Sprache::En), "Letters and digits need Alt or Ctrl+Shift.");
        assert!(Kombi::aus_vk(Zusatz::default(), 0x20).unwrap_err().text(Sprache::En).starts_with("This key does not work."));
        // Jede Aktion hat in beiden Sprachen einen Namen
        for a in &AKTIONEN {
            for sp in Sprache::ALLE {
                assert!(!a.name(sp).is_empty() && !a.menue(sp).is_empty(), "{}", a.id);
            }
        }
    }

    #[test]
    fn altgr_nur_bei_strg_alt() {
        let q = Kombi { zusatz: z(false, true, false), taste: Taste::Buchstabe('q') };
        assert_eq!(altgr_zeichen(&q), None);
        // F-Tasten schreiben nie ein Zeichen
        assert_eq!(altgr_zeichen(&Kombi { zusatz: z(true, true, false), taste: Taste::F(9) }), None);
    }

    /// Nur auf einer deutschen Tastatur aussagekraeftig: AltGr+Q = @, AltGr+E = Euro, AltGr+P schreibt nichts.
    #[test]
    fn altgr_auf_deutscher_tastatur() {
        let hkl = unsafe { GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None)) };
        let sprache = hkl.0 as usize & 0xFFFF;
        println!("Tastaturlayout: {sprache:#06x}");
        if sprache != 0x0407 {
            return;
        }
        let k = |c| Kombi { zusatz: z(true, true, false), taste: Taste::Buchstabe(c) };
        assert_eq!(altgr_zeichen(&k('q')), Some('@'));
        assert_eq!(altgr_zeichen(&k('e')), Some('€'));
        assert_eq!(altgr_zeichen(&k('p')), None);
        assert_eq!(altgr_zeichen(&Kombi { zusatz: z(true, true, false), taste: Taste::Ziffer('7') }), Some('{'));
    }
}

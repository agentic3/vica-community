// VICA (Testversion): Tray-Werkzeug fuer Screenshot, Markieren, Video und Tonaufnahme, dazu die Korrektur per Taste.
// Tauri liefert Tray, Einzelinstanz, globale Tasten, Autostart und das Einstellungsfenster.
// Das Einstellungsfenster ist das einzige WebView; es entsteht erst beim Oeffnen und wird beim
// Schliessen zerstoert, damit im Leerlauf kein WebView2 laeuft.
// Overlays, Aufnahme, Kodierung und Ton laufen nativ im Modul `capture`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod capture;
mod tasten;

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;

use capture::sprache::{self, t, Sprache, PRODUKT};
use capture::config::{Anbieter, Befehlsquelle, Korrekturmodus};
use capture::{korrektur, util::log, Cmd};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::Wry;
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use windows::core::HSTRING;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND};

// Tray-Symbol im Leerlauf: das VA-Icon, Ink fuer die helle Taskleiste, Weiss fuer die dunkle. Beide sind aus
// ..\logo\VICA-Icon.png und VICA-Icon-invers.png auf 64 px verkleinert, sonst unveraendert.
const ICON_HELL: &[u8] = include_bytes!("../icons/tray-hell.png");
const ICON_DUNKEL: &[u8] = include_bytes!("../icons/tray-dunkel.png");
// Waehrend einer Aufnahme: der rote Punkt
const ICON_REC: &[u8] = include_bytes!("../icons/rec.png");

/// Ist die Taskleiste hell? (Windows: Personalisierung, Farben, Windows-Modus.) Fehlt der Wert, gilt dunkel,
/// der Standard von Windows.
fn taskleiste_hell() -> bool {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    let mut wert = 0u32;
    let mut n = std::mem::size_of::<u32>() as u32;
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            windows::core::w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            windows::core::w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut wert as *mut u32 as *mut core::ffi::c_void),
            Some(&mut n),
        )
    };
    r.is_ok() && wert != 0
}

/// Zuletzt gesetztes Tray-Symbol: 0 dunkle Leiste, 1 helle Leiste, 2 Aufnahme, 255 noch keins
static TRAY_BILD: AtomicU8 = AtomicU8::new(255);

/// Setzt das Tray-Symbol passend zu Aufnahme und Taskleiste, aber nur, wenn es sich aendert. Ein Wechsel des
/// Windows-Modus wirkt beim naechsten Aufruf: beim Start, bei jeder Aufnahme und sobald die Maus auf das Symbol kommt.
fn tray_bild_setzen(app: &AppHandle) {
    let aufnahme = LAEUFT.load(Ordering::Relaxed) != 0;
    let soll = if aufnahme { 2 } else { taskleiste_hell() as u8 };
    if TRAY_BILD.swap(soll, Ordering::Relaxed) == soll {
        return;
    }
    let bytes = match soll {
        2 => ICON_REC,
        1 => ICON_HELL,
        _ => ICON_DUNKEL,
    };
    if let (Some(tray), Ok(img)) = (app.tray_by_id("vica"), Image::from_bytes(bytes)) {
        let _ = tray.set_icon(Some(img));
        log(&format!("Tray-Symbol: {}", ["VA-Icon in Weiss (dunkle Taskleiste)", "VA-Icon in Ink (helle Taskleiste)", "Punkt (Aufnahme)"][soll as usize]));
    }
}

struct Core(capture::Handle);

/// Stand der globalen Tasten. Aktionen und Standardtasten stehen in `tasten::AKTIONEN`.
#[derive(Default)]
struct TastenStand {
    /// Je Aktion: Taste bei Windows angemeldet
    aktiv: Vec<bool>,
    /// Alle Tasten abgemeldet, weil im Einstellungsfenster gerade eine neue Kombination gedrueckt wird
    pausiert: bool,
}
struct Tasten(Mutex<TastenStand>);
/// Die Punkte im Tray-Menue, damit ihre Beschriftung der Taste und der Sprache folgt.
struct MenuePunkte {
    /// Die fuenf Aktionen des Menues, Reihenfolge wie der Anfang von tasten::AKTIONEN (die Korrektur steht nicht im Menue)
    aktionen: Vec<MenuItem<Wry>>,
    einstellungen: MenuItem<Wry>,
    beenden: MenuItem<Wry>,
}
/// Was gerade aufgenommen wird (Bit 0 Video, Bit 1 Ton), damit der Tooltip beim Sprachwechsel stimmt.
static LAEUFT: AtomicU8 = AtomicU8::new(0);

#[derive(serde::Serialize)]
struct Taste {
    id: String,
    /// Beschriftung wie "Alt+1", leer = keine Taste
    taste: String,
    aktion: String,
    aktiv: bool,
    standard: bool,
}

/// Die Tasten fuer das Einstellungsfenster: die fuenf Aufnahme-Aktionen, dazu die Korrektur, solange sie eingeschaltet ist.
fn tasten_liste(app: &AppHandle) -> Vec<Taste> {
    let aktiv = app.state::<Tasten>().0.lock().unwrap().aktiv.clone();
    let cfg = capture::config::get();
    let sp = sprache::aktuell();
    tasten::AKTIONEN
        .iter()
        .enumerate()
        .filter(|(_, a)| tasten::gilt(&cfg, a))
        .map(|(i, a)| {
            let k = tasten::kombi(&cfg, a);
            Taste { id: a.id.to_string(), taste: tasten::anzeige(&k, sp), aktion: tasten::name(&cfg, a, sp).to_string(), aktiv: aktiv.get(i).copied().unwrap_or(false), standard: k == a.standard }
        })
        .collect()
}

/// Beschriftet das Tray-Menue in der aktuellen Sprache, die fuenf Aktionen mit ihrer Taste.
fn menue_beschriften(app: &AppHandle) {
    let Some(m) = app.try_state::<MenuePunkte>() else { return };
    let cfg = capture::config::get();
    let sp = sprache::aktuell();
    for (punkt, a) in m.aktionen.iter().zip(&tasten::AKTIONEN) {
        let label = tasten::anzeige(&tasten::kombi(&cfg, a), sp);
        let _ = punkt.set_text(if label.is_empty() { a.menue(sp).to_string() } else { format!("{} ({label})", a.menue(sp)) });
    }
    let _ = m.einstellungen.set_text(t("Einstellungen …", "Settings …"));
    let _ = m.beenden.set_text(t("Beenden", "Quit"));
}

/// Meldet alle Tasten aus den Einstellungen neu an (vorher alle ab) und beschriftet das Tray-Menue.
/// Gibt zurueck, welche nicht angemeldet werden konnten. Die Tasten gelten nur, solange VICA laeuft.
fn tasten_anmelden(app: &AppHandle) -> Vec<String> {
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    let cfg = capture::config::get();
    let mut aktiv = Vec::new();
    let mut failed = Vec::new();
    let sp = sprache::aktuell();
    for a in &tasten::AKTIONEN {
        // Die Korrektur hat nur eine Taste, solange sie eingeschaltet ist
        if !tasten::gilt(&cfg, a) {
            aktiv.push(false);
            continue;
        }
        let kombi = tasten::kombi(&cfg, a);
        // Das Protokoll bleibt deutsch, die Meldung an den Nutzer folgt der Sprache
        let name = a.name(Sprache::De);
        if kombi.is_empty() {
            log(&format!("Keine Taste fuer {name}"));
            aktiv.push(false);
            continue;
        }
        let label = tasten::anzeige(&kombi, Sprache::De);
        let cmd = a.cmd;
        let r = gs.on_shortcut(kombi.as_str(), move |app, _s, ev| {
            if ev.state == ShortcutState::Pressed {
                app.state::<Core>().0.send(cmd);
            }
        });
        match &r {
            Ok(()) => log(&format!("Taste {label} ({name}) angemeldet")),
            Err(e) => {
                log(&format!("Taste {label} ({name}) NICHT angemeldet: {e}"));
                failed.push(format!("{} ({})", tasten::anzeige(&kombi, sp), tasten::name(&cfg, a, sp)));
            }
        }
        aktiv.push(r.is_ok());
    }
    {
        let stand = app.state::<Tasten>();
        let mut s = stand.0.lock().unwrap();
        s.aktiv = aktiv;
        s.pausiert = false;
    }
    menue_beschriften(app);
    failed
}

/// Meldet die Tasten wieder an, falls sie fuer eine Eingabe im Einstellungsfenster abgemeldet waren.
fn tasten_fortsetzen(app: &AppHandle) {
    if app.state::<Tasten>().0.lock().unwrap().pausiert {
        tasten_anmelden(app);
        log("Tasten wieder angemeldet");
    }
}

/// Alle Tasten abmelden, solange im Einstellungsfenster eine neue Kombination gedrueckt wird. Sonst
/// wuerde die bisherige Taste ausloesen (etwa der Screenshot), statt im Fenster anzukommen.
fn tasten_pausieren(app: &AppHandle) {
    let _ = app.global_shortcut().unregister_all();
    app.state::<Tasten>().0.lock().unwrap().pausiert = true;
}

#[tauri::command]
fn tasten_pause(app: AppHandle, an: bool) -> Vec<Taste> {
    if an {
        tasten_pausieren(&app);
        log("Tasten abgemeldet (Eingabe einer neuen Taste)");
    } else {
        tasten_fortsetzen(&app);
    }
    tasten_liste(&app)
}

/// Neue Taste fuer eine Aktion. Bei einem Fehler bleibt die alte Taste gespeichert und die Eingabe laeuft
/// weiter (Tasten bleiben abgemeldet), bei Erfolg sind alle Tasten wieder angemeldet.
#[tauri::command]
fn taste_setzen(app: AppHandle, id: String, strg: bool, alt: bool, umschalt: bool, vk: u32) -> Result<Vec<Taste>, String> {
    taste_pruefen_und_setzen(&app, &id, tasten::Zusatz { strg, alt, umschalt }, vk).map_err(|e| fehler_melden(&e))
}

/// Abgelehnte Taste: deutsch ins Protokoll, in der aktuellen Sprache ans Einstellungsfenster.
fn fehler_melden(e: &tasten::Fehler) -> String {
    log(&format!("Taste abgelehnt: {}", e.text(Sprache::De)));
    e.text(sprache::aktuell())
}

fn taste_pruefen_und_setzen(app: &AppHandle, id: &str, zusatz: tasten::Zusatz, vk: u32) -> Result<Vec<Taste>, tasten::Fehler> {
    use tasten::Fehler;
    let a = tasten::aktion(id).ok_or_else(|| Fehler::UnbekannteAktion(id.to_string()))?;
    let k = tasten::Kombi::aus_vk(zusatz, vk)?;
    k.pruefen()?;
    if let Some(c) = tasten::altgr_zeichen(&k) {
        return Err(Fehler::AltGr(k, c));
    }
    let text = k.text();
    let cfg = capture::config::get();
    if let Some(b) = tasten::vergeben_an(&cfg, a, &text) {
        return Err(Fehler::Vergeben(k, b));
    }
    // Probe: Haelt ein anderes Programm die Kombination? Die eigenen Tasten sind dafuer abgemeldet.
    tasten_pausieren(app);
    let gs = app.global_shortcut();
    if let Err(e) = gs.register(text.as_str()) {
        log(&format!("Anmeldung von {} ({}) scheitert: {e}", k.anzeige(Sprache::De), a.name(Sprache::De)));
        return Err(Fehler::Belegt(k));
    }
    let _ = gs.unregister(text.as_str());
    capture::config::update(|c| {
        c.tasten.insert(a.id.to_string(), text.clone());
    });
    log(&format!("Taste fuer {} jetzt: {}", a.name(Sprache::De), k.anzeige(Sprache::De)));
    tasten_anmelden(app);
    Ok(tasten_liste(app))
}

/// Aktion ohne Taste; sie bleibt ueber das Tray-Menue erreichbar.
#[tauri::command]
fn taste_entfernen(app: AppHandle, id: String) -> Result<Vec<Taste>, String> {
    let a = tasten::aktion(&id).ok_or_else(|| fehler_melden(&tasten::Fehler::UnbekannteAktion(id.clone())))?;
    capture::config::update(|c| {
        c.tasten.insert(a.id.to_string(), String::new());
    });
    log(&format!("Taste fuer {} entfernt", a.name(Sprache::De)));
    tasten_anmelden(&app);
    Ok(tasten_liste(&app))
}

/// Alle Tasten zurueck auf den Standard.
#[tauri::command]
fn tasten_standard(app: AppHandle) -> Vec<Taste> {
    capture::config::update(|c| c.tasten.clear());
    log("Tasten zurueck auf Standard");
    tasten_anmelden(&app);
    tasten_liste(&app)
}

/// Tooltip am Tray-Symbol: sagt bei laufender Aufnahme, welche Taste stoppt.
fn tray_tip(video: bool, audio: bool) -> String {
    let cfg = capture::config::get();
    let sp = sprache::aktuell();
    let was = match (video, audio) {
        (true, true) => t("Video und Ton laufen", "Recording video and sound"),
        (true, false) => t("Video läuft", "Recording video"),
        (false, true) => t("Tonaufnahme läuft", "Recording sound"),
        (false, false) => return PRODUKT.to_string(),
    };
    let basis = format!("{PRODUKT} · {was}");
    let stopp: Vec<String> = [("video", video), ("ton", audio)]
        .into_iter()
        .filter(|(_, laeuft)| *laeuft)
        .filter_map(|(id, _)| tasten::aktion(id).map(|a| tasten::anzeige(&tasten::kombi(&cfg, a), sp)))
        .filter(|l| !l.is_empty())
        .collect();
    if stopp.is_empty() {
        basis
    } else {
        format!("{basis} ({} {})", stopp.join(" / "), t("stoppt", "stops"))
    }
}

/// Tooltip am Tray-Symbol fuer den aktuellen Stand setzen.
fn tray_tip_setzen(app: &AppHandle) {
    let l = LAEUFT.load(Ordering::Relaxed);
    if let Some(tray) = app.tray_by_id("vica") {
        let _ = tray.set_tooltip(Some(tray_tip(l & 1 != 0, l & 2 != 0)));
    }
}

#[derive(serde::Serialize)]
struct Einstellungen {
    autostart: bool,
    postfach: String,
    postfach_standard: bool,
    ordner: String,
    ordner_aktuell: String,
    abdunkelung: u8,
    abdunkelung_min: u8,
    abdunkelung_max: u8,
    abdunkelung_standard: u8,
    videoqualitaet: String,
    /// Sprache der Oberflaeche, "de" oder "en" (gewaehlt oder von Windows)
    sprache: String,
    version: String,
    tasten: Vec<Taste>,
    korrektur: KorrekturStand,
}

/// Stand der Korrektur fuer das Einstellungsfenster. Der Schluessel selbst verlaesst die Ablage nie in diese Richtung.
#[derive(serde::Serialize)]
struct KorrekturStand {
    /// Eingeschaltet: Die Taste ist angemeldet
    aktiv: bool,
    /// Ein Schluessel ist gespeichert
    eingerichtet: bool,
    /// "rechtschreibung", "grammatik" oder "custom"
    modus: String,
    /// "text" oder "profil"
    quelle: String,
    /// Der eigene Befehl, wie er gilt (gespeichert oder das Beispiel)
    befehl: String,
    beispiel: String,
    /// Pfad des Sprachprofils, leer = keins gewaehlt
    profil: String,
    /// Name des gewaehlten Anbieters
    anbieter: String,
    /// "anthropic", "openai", "openrouter", "ollama" oder "custom"
    anbieter_id: String,
    /// Alle Anbieter fuer die Auswahl
    anbieter_liste: Vec<AnbieterEintrag>,
    /// Adresse des Dienstes, wie sie gilt (leer = noch keine)
    adresse: String,
    /// Name des Modells fuer die Anzeige, leer = noch keins gewaehlt
    modell: String,
    /// Kennung des Modells beim Anbieter
    modell_id: String,
    /// Fuer den gewaehlten Anbieter ist ein Schluessel gespeichert
    schluessel_da: bool,
    /// Der Text bleibt auf diesem Rechner
    lokal: bool,
    /// Beschriftung der Taste, leer = keine oder ausgeschaltet
    taste: String,
    /// Laengste Markierung in Zeichen
    max_zeichen: usize,
}

/// Ein Anbieter in der Auswahl des Einstellungsfensters.
#[derive(serde::Serialize)]
struct AnbieterEintrag {
    id: String,
    name: String,
    /// "noetig", "moeglich" oder "keiner"
    schluessel: String,
    adresse_aenderbar: bool,
    /// Adresse, die ohne Eingabe gilt (leer = muss eingetragen werden)
    standardadresse: String,
    /// Es gibt eine Seite, auf der man einen Schluessel erstellt
    konsole: bool,
    /// Fuer diesen Anbieter ist ein Schluessel gespeichert
    schluessel_da: bool,
}

/// Antwort auf jede Aenderung an der Korrektur: ihr Stand und die Tastenliste (die Korrektur steht nur eingeschaltet darin).
#[derive(serde::Serialize)]
struct KorrekturAntwort {
    korrektur: KorrekturStand,
    tasten: Vec<Taste>,
}

fn korrektur_stand() -> KorrekturStand {
    let cfg = capture::config::get();
    let k = &cfg.korrektur;
    let sp = sprache::aktuell();
    let eingerichtet = korrektur::eingerichtet();
    let aktiv = k.aktiv && eingerichtet;
    let taste = if aktiv { tasten::aktion(tasten::KORREKTUR).map(|a| tasten::anzeige(&tasten::kombi(&cfg, a), sp)).unwrap_or_default() } else { String::new() };
    KorrekturStand {
        aktiv,
        eingerichtet,
        modus: k.modus.key().to_string(),
        quelle: k.quelle.key().to_string(),
        befehl: korrektur::befehl(k, sp),
        beispiel: korrektur::beispiel(sp).to_string(),
        profil: k.profil.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
        anbieter: korrektur::anbieter_name(k.anbieter, sp).to_string(),
        anbieter_id: k.anbieter.key().to_string(),
        anbieter_liste: Anbieter::ALLE
            .into_iter()
            .map(|a| {
                let i = korrektur::info(a);
                AnbieterEintrag {
                    id: a.key().to_string(),
                    name: korrektur::anbieter_name(a, sp).to_string(),
                    schluessel: i.schluessel.key().to_string(),
                    adresse_aenderbar: i.adresse_aenderbar,
                    standardadresse: i.basis.to_string(),
                    konsole: i.konsole.is_some(),
                    schluessel_da: i.schluessel != korrektur::Bedarf::Keiner && korrektur::schluessel_da(a),
                }
            })
            .collect(),
        adresse: korrektur::basis(k).unwrap_or_default(),
        modell: korrektur::modell_name(k),
        modell_id: korrektur::modell(k),
        schluessel_da: korrektur::schluessel_da(k.anbieter),
        lokal: korrektur::bleibt_lokal(k),
        taste,
        max_zeichen: korrektur::MAX_ZEICHEN,
    }
}

fn korrektur_antwort(app: &AppHandle) -> KorrekturAntwort {
    KorrekturAntwort { korrektur: korrektur_stand(), tasten: tasten_liste(app) }
}

/// Fehler der Korrektur: deutsch ins Protokoll, in der aktuellen Sprache ans Einstellungsfenster.
fn korrektur_fehler(e: korrektur::Fehler) -> String {
    log(&format!("Korrektur (Einstellungen): {}", e.text(Sprache::De)));
    e.text(sprache::aktuell())
}

/// Speichert den API-Schluessel in der Windows-Anmeldeinformationsverwaltung. Schaltet noch nichts ein.
#[tauri::command]
fn korrektur_schluessel_setzen(app: AppHandle, schluessel: String) -> Result<KorrekturAntwort, String> {
    korrektur::schluessel_setzen(capture::config::get().korrektur.anbieter, &schluessel).map_err(korrektur_fehler)?;
    Ok(korrektur_antwort(&app))
}

/// Anbieter waehlen, bei Ollama und beim eigenen Dienst mit Adresse. Ein Wechsel schaltet die Korrektur aus,
/// bis der Test mit dem neuen Anbieter gelaufen ist: So geht kein Text an einen Dienst, den niemand geprueft hat.
#[tauri::command]
fn korrektur_anbieter_setzen(app: AppHandle, wert: String, adresse: Option<String>) -> Result<KorrekturAntwort, String> {
    let a = Anbieter::from_key(&wert).ok_or_else(|| format!("{}: {wert}", t("unbekannter Anbieter", "unknown provider")))?;
    let adresse = korrektur::adresse_pruefen(a, adresse.as_deref().unwrap_or("")).map_err(korrektur_fehler)?;
    let alt = capture::config::get().korrektur;
    let wechsel = alt.anbieter != a || alt.adresse != adresse;
    if wechsel {
        capture::config::update(|c| {
            if c.korrektur.anbieter != a {
                c.korrektur.modell = None;
            }
            c.korrektur.anbieter = a;
            c.korrektur.adresse = adresse.clone();
            c.korrektur.aktiv = false;
        });
        log(&format!("Korrektur: Anbieter jetzt {}{}, Korrektur aus bis zum Test", a.key(), if adresse.is_some() { " mit eigener Adresse" } else { "" }));
        tasten_anmelden(&app);
    }
    Ok(korrektur_antwort(&app))
}

/// Die Modelle, die der gewaehlte Anbieter anbietet. Laeuft neben der Oberflaeche.
#[tauri::command(async)]
fn korrektur_modelle_laden() -> Result<Vec<korrektur::Modell>, String> {
    korrektur::modelle_laden().map_err(korrektur_fehler)
}

/// Ergebnis des Verbindungstests: der Probesatz vorher und nachher, dazu der neue Stand.
#[derive(serde::Serialize)]
struct TestAntwort {
    vorher: String,
    nachher: String,
    korrektur: KorrekturStand,
}

/// Verbindungstest mit einem Probesatz und dem Modell aus dem Fenster. Laeuft neben der Oberflaeche, weil die
/// Antwort auf sich warten lassen kann. Das Modell wird erst gespeichert, wenn der Test gelungen ist; der
/// Standard des Anbieters wird nicht gespeichert.
#[tauri::command(async)]
fn korrektur_testen(modell: String) -> Result<TestAntwort, String> {
    let modell = modell.trim().to_string();
    if modell.is_empty() {
        return Err(korrektur_fehler(korrektur::Fehler::ModellFehlt));
    }
    if modell.len() > 200 || !modell.chars().all(|c| c.is_ascii_graphic()) {
        return Err(t("Das sieht nicht nach einer Modell-Kennung aus (keine Leerzeichen, keine Umlaute).", "This does not look like a model id (no spaces, plain characters only).").into());
    }
    let anbieter = capture::config::get().korrektur.anbieter;
    let p = korrektur::testen(&modell).map_err(|e| e.text(sprache::aktuell()))?;
    capture::config::update(|c| {
        if c.korrektur.anbieter == anbieter {
            c.korrektur.modell = if modell == korrektur::info(anbieter).modell { None } else { Some(modell.clone()) };
        }
    });
    log(&format!("Korrektur: Modell jetzt {modell}"));
    Ok(TestAntwort { vorher: p.vorher, nachher: p.nachher, korrektur: korrektur_stand() })
}

/// Korrektur ein- oder ausschalten. Eingeschaltet meldet VICA ihre Taste an. Hat inzwischen eine andere
/// Aktion dieselbe Kombination, startet die Korrektur ohne Taste; die Liste im Bereich Tasten zeigt das.
#[tauri::command]
fn korrektur_aktiv_setzen(app: AppHandle, an: bool) -> Result<KorrekturAntwort, String> {
    if an && !korrektur::eingerichtet() {
        return Err(korrektur_fehler(korrektur::Fehler::NichtEingerichtet));
    }
    let cfg = capture::config::get();
    let k = tasten::aktion(tasten::KORREKTUR).expect("Aktion Korrektur");
    let text = tasten::kombi(&cfg, k);
    let vergeben = an && !text.is_empty() && tasten::AKTIONEN.iter().any(|b| b.id != k.id && tasten::kombi(&cfg, b) == text);
    capture::config::update(|c| {
        c.korrektur.aktiv = an;
        if vergeben {
            c.tasten.insert(k.id.to_string(), String::new());
        }
    });
    log(&format!("Korrektur {}{}", if an { "an" } else { "aus" }, if vergeben { " (ohne Taste: Kombination gehoert schon zu einer anderen Aktion)" } else { "" }));
    tasten_anmelden(&app);
    Ok(korrektur_antwort(&app))
}

/// Was die Korrektur-Taste ausfuehrt: "rechtschreibung", "grammatik" oder "custom".
#[tauri::command]
fn korrektur_modus_setzen(app: AppHandle, wert: String) -> Result<KorrekturAntwort, String> {
    let m = Korrekturmodus::from_key(&wert).ok_or_else(|| format!("{}: {wert}", t("unbekannte Arbeitsweise", "unknown option")))?;
    capture::config::update(|c| c.korrektur.modus = m);
    log(&format!("Korrektur fuehrt jetzt aus: {}", m.key()));
    Ok(korrektur_antwort(&app))
}

/// Vorgabe fuer den eigenen Befehl: "text" (selbst geschrieben) oder "profil" (Sprachprofil als .md-Datei).
#[tauri::command]
fn korrektur_quelle_setzen(app: AppHandle, wert: String) -> Result<KorrekturAntwort, String> {
    let q = Befehlsquelle::from_key(&wert).ok_or_else(|| format!("{}: {wert}", t("unbekannte Vorgabe", "unknown option")))?;
    capture::config::update(|c| c.korrektur.quelle = q);
    log(&format!("Korrektur: Vorgabe jetzt {}", q.key()));
    Ok(korrektur_antwort(&app))
}

/// Der eigene Befehl. Das Beispiel wird nicht gespeichert, damit es der Sprache folgt.
#[tauri::command]
fn korrektur_befehl_setzen(app: AppHandle, text: String) -> Result<KorrekturAntwort, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(t("Bitte einen Befehl eintragen.", "Please enter a command.").into());
    }
    if text.chars().count() > 4000 {
        return Err(t("Der Befehl ist zu lang (höchstens 4000 Zeichen). Für mehr gibt es das Sprachprofil.", "The command is too long (at most 4000 characters). Use a language profile for more.").into());
    }
    let ist_beispiel = Sprache::ALLE.into_iter().any(|sp| korrektur::beispiel(sp) == text);
    capture::config::update(|c| c.korrektur.befehl = if ist_beispiel { None } else { Some(text.to_string()) });
    log(&format!("Korrektur: eigener Befehl {} ({} Zeichen)", if ist_beispiel { "ist das Beispiel" } else { "geaendert" }, text.chars().count()));
    Ok(korrektur_antwort(&app))
}

/// Sprachprofil waehlen (Windows-Dialog, .md-Datei). None bei Abbruch.
#[tauri::command]
async fn korrektur_profil_waehlen(app: AppHandle) -> Result<Option<KorrekturAntwort>, String> {
    use tauri_plugin_dialog::DialogExt;
    let mut d = app.dialog().file().set_title(t("Sprachprofil wählen", "Choose a language profile")).add_filter("Markdown", &["md", "markdown", "txt"]);
    if let Some(ordner) = capture::config::get().korrektur.profil.as_ref().and_then(|p| p.parent().map(|o| o.to_path_buf())).filter(|o| o.is_dir()) {
        d = d.set_directory(ordner);
    }
    if let Some(w) = app.get_webview_window("einstellungen") {
        d = d.set_parent(&w);
    }
    let Some(p) = d.blocking_pick_file() else { return Ok(None) };
    let p = p.into_path().map_err(|e| e.to_string())?;
    let inhalt = korrektur::profil_lesen(&p).map_err(korrektur_fehler)?;
    capture::config::update(|c| c.korrektur.profil = Some(p.clone()));
    log(&format!("Korrektur: Sprachprofil gewaehlt ({} Zeichen)", inhalt.chars().count()));
    Ok(Some(korrektur_antwort(&app)))
}

/// Einrichtung entfernen: die Schluessel aller Anbieter, Modell und Adresse. Die Korrektur ist danach aus
/// und nicht mehr eingerichtet. Befehl und Sprachprofil bleiben.
#[tauri::command]
fn korrektur_schluessel_entfernen(app: AppHandle) -> KorrekturAntwort {
    for a in Anbieter::ALLE {
        if korrektur::info(a).schluessel != korrektur::Bedarf::Keiner {
            korrektur::schluessel_entfernen(a);
        }
    }
    capture::config::update(|c| {
        c.korrektur.aktiv = false;
        c.korrektur.modell = None;
        c.korrektur.adresse = None;
        c.korrektur.anbieter = Anbieter::default();
    });
    tasten_anmelden(&app);
    korrektur_antwort(&app)
}

/// Oeffnet im Browser die Seite des gewaehlten Anbieters, auf der man einen Schluessel erstellt.
#[tauri::command]
fn korrektur_konsole_oeffnen() {
    let a = capture::config::get().korrektur.anbieter;
    if let Some(seite) = korrektur::info(a).konsole {
        let _ = std::process::Command::new("explorer.exe").arg(seite).spawn();
        log(&format!("Korrektur: Schluessel-Seite von {} im Browser geoeffnet", a.key()));
    }
}

#[tauri::command]
fn einstellungen_lesen(app: AppHandle) -> Einstellungen {
    let cfg = capture::config::get();
    Einstellungen {
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        postfach: capture::postfach::base().display().to_string(),
        postfach_standard: cfg.postfach.is_none(),
        ordner: cfg.ordner.key().to_string(),
        ordner_aktuell: ordner_aktuell(cfg.ordner),
        abdunkelung: cfg.abdunkelung,
        abdunkelung_min: capture::config::DIM_MIN,
        abdunkelung_max: capture::config::DIM_MAX,
        abdunkelung_standard: capture::config::DIM_STANDARD,
        videoqualitaet: cfg.videoqualitaet.key().to_string(),
        sprache: sprache::aktuell().key().to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        tasten: tasten_liste(&app),
        korrektur: korrektur_stand(),
    }
}

#[tauri::command]
fn autostart_setzen(app: AppHandle, an: bool) -> Result<bool, String> {
    let al = app.autolaunch();
    let r = if an { al.enable() } else { al.disable() };
    r.map_err(|e| e.to_string())?;
    let jetzt = al.is_enabled().map_err(|e| e.to_string())?;
    log(&format!("Autostart {}", if jetzt { "an" } else { "aus" }));
    Ok(jetzt)
}

#[tauri::command]
fn postfach_oeffnen(app: AppHandle) {
    app.state::<Core>().0.send(Cmd::Postfach);
}

/// Ordner fuer das Postfach waehlen (Windows-Dialog). Gibt den neuen Ort zurueck, None bei Abbruch.
#[tauri::command]
async fn postfach_waehlen(app: AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let mut d = app.dialog().file().set_title(t("Ordner für das Postfach wählen", "Choose a folder for the inbox")).set_directory(capture::postfach::base());
    if let Some(w) = app.get_webview_window("einstellungen") {
        d = d.set_parent(&w);
    }
    let Some(p) = d.blocking_pick_folder() else { return Ok(None) };
    let p = p.into_path().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&p).map_err(|e| format!("{}: {e}", t("Ordner nicht nutzbar", "Folder cannot be used")))?;
    capture::config::update(|c| c.postfach = Some(p.clone()));
    log(&format!("Postfach jetzt: {}", p.display()));
    Ok(Some(p.display().to_string()))
}

/// Postfach zurueck auf den Standard (Bilder\Postfach).
#[tauri::command]
fn postfach_standard() -> String {
    capture::config::update(|c| c.postfach = None);
    let p = capture::postfach::base();
    log(&format!("Postfach zurueck auf Standard: {}", p.display()));
    p.display().to_string()
}

/// Aktueller Ordner unterhalb des Postfachs, z. B. 2026-KW49 (fuer die Anzeige).
fn ordner_aktuell(o: capture::config::Ordner) -> String {
    capture::postfach::rel_dir(o, &capture::postfach::stamp_now()).display().to_string()
}

#[derive(serde::Serialize)]
struct OrdnerStand {
    ordner: String,
    aktuell: String,
}

/// Neuer Ordner im Postfach je "tag", "woche" oder "monat". Gilt ab der naechsten Aufnahme, verschiebt nichts.
#[tauri::command]
fn ordner_setzen(wert: String) -> Result<OrdnerStand, String> {
    let o = capture::config::Ordner::from_key(&wert).ok_or_else(|| format!("{}: {wert}", t("unbekannte Stufe", "unknown option")))?;
    let c = capture::config::update(|c| c.ordner = o);
    log(&format!("Postfach-Ordner jetzt je {}", c.ordner.key()));
    Ok(OrdnerStand { ordner: c.ordner.key().to_string(), aktuell: ordner_aktuell(c.ordner) })
}

/// Staerke des Overlays (Abdunkelung in Prozent). Wirkt ab dem naechsten Overlay.
#[tauri::command]
fn abdunkelung_setzen(wert: u8) -> u8 {
    let c = capture::config::update(|c| c.abdunkelung = wert);
    c.abdunkelung
}

/// Videoqualitaet: "original", "fullhd" oder "kompakt". Wirkt ab dem naechsten Video.
#[tauri::command]
fn videoqualitaet_setzen(wert: String) -> Result<String, String> {
    let q = capture::config::Videoqualitaet::from_key(&wert).ok_or_else(|| format!("{}: {wert}", t("unbekannte Stufe", "unknown option")))?;
    let c = capture::config::update(|c| c.videoqualitaet = q);
    log(&format!("Videoqualitaet jetzt: {}", c.videoqualitaet.key()));
    Ok(c.videoqualitaet.key().to_string())
}

/// Sprache der Oberflaeche: "de" oder "en". Wirkt sofort: Tray-Menue, Tooltip und Fenstertitel wechseln hier,
/// das Einstellungsfenster beschriftet sich aus der Antwort neu, die naechste Karte liest die Sprache selbst.
#[tauri::command]
fn sprache_setzen(app: AppHandle, wert: String) -> Result<Einstellungen, String> {
    let sp = Sprache::from_key(&wert).ok_or_else(|| format!("{}: {wert}", t("unbekannte Sprache", "unknown language")))?;
    capture::config::update(|c| c.sprache = Some(sp));
    log(&format!("Sprache jetzt: {}", sp.key()));
    menue_beschriften(&app);
    tray_tip_setzen(&app);
    if let Some(w) = app.get_webview_window("einstellungen") {
        let _ = w.set_title(&fenstertitel());
    }
    Ok(einstellungen_lesen(app))
}

fn fenstertitel() -> String {
    format!("{PRODUKT} {}", t("Einstellungen", "Settings"))
}

#[tauri::command]
fn einstellungen_schliessen(app: AppHandle) {
    if let Some(w) = app.get_webview_window("einstellungen") {
        let _ = w.destroy();
    }
}

/// Das Einstellungsfenster hat keinen Rahmen von Windows; die Kopfzeile der Glas-Karte verschiebt es.
#[tauri::command]
fn fenster_ziehen(window: tauri::WebviewWindow) {
    let _ = window.start_dragging();
}

/// Groesse des Einstellungsfensters: die Glas-Karte (792 x 540) samt Glasrand und Luft fuer den Lichtschweif.
/// Dieselben Masse stehen in dist/fenster.css.
const FENSTER_B: f64 = 792.0;
const FENSTER_H: f64 = 588.0;

/// Oeffnet das Einstellungsfenster oder holt es nach vorn.
fn einstellungen_zeigen(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("einstellungen") {
        let _ = w.unminimize();
        let _ = w.set_focus();
        return;
    }
    // Glas-Karte wie die Overlays: ohne Rahmen und Schatten von Windows, durchsichtig bis auf die Karte
    let r = WebviewWindowBuilder::new(app, "einstellungen", WebviewUrl::App("einstellungen.html".into()))
        .title(fenstertitel())
        .inner_size(FENSTER_B, FENSTER_H)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .center()
        .focused(true)
        .build();
    match r {
        Ok(w) => {
            // Nach vorn holen, auch wenn ein anderes Programm gerade den Fokus hat
            let _ = w.set_always_on_top(true);
            let _ = w.set_always_on_top(false);
            let _ = w.set_focus();
            // Schliesst das Fenster mitten in der Eingabe einer Taste, die Tasten wieder anmelden
            let h = app.clone();
            w.on_window_event(move |ev| {
                if let tauri::WindowEvent::Destroyed = ev {
                    tasten_fortsetzen(&h);
                }
            });
            log("Einstellungen geoeffnet")
        }
        Err(e) => log(&format!("Einstellungen nicht geoeffnet: {e}")),
    }
}

fn main() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    // Nur fuer die Sichtpruefung: Glas-Karten als PNG in den Ordner zeichnen und beenden.
    if let Some(d) = std::env::var_os("VICA_VORSCHAU") {
        capture::ui::preview(std::path::Path::new(&d));
        return;
    }
    // Vorschau der App-Karten: Glas-Karten freigestellt (mit Transparenz) als PNG und
    // Bildfolgen in den Ordner zeichnen und beenden.
    if let Some(d) = std::env::var_os("VICA_FREISTELLER") {
        capture::ui::freisteller(std::path::Path::new(&d));
        return;
    }
    // Nur fuer den Selbsttest: Ton ohne Oberflaeche aufnehmen (System und Mikrofon) und beenden.
    if let Some(f) = std::env::var_os("VICA_TONTEST") {
        let secs = std::env::var("VICA_TONTEST_S").ok().and_then(|v| v.parse().ok()).unwrap_or(5);
        capture::audiorec::selftest(std::path::Path::new(&f), secs);
        return;
    }
    // Nur fuer den Selbsttest: Video mit Ton ohne Oberflaeche aufnehmen und beenden.
    if let Some(f) = std::env::var_os("VICA_VIDEOTEST") {
        let secs = std::env::var("VICA_VIDEOTEST_S").ok().and_then(|v| v.parse().ok()).unwrap_or(5);
        capture::video::recorder::selftest(std::path::Path::new(&f), secs);
        return;
    }
    // Nur fuer Messungen: Bilder von stdin durch die Video-Kette schicken (siehe recorder::filetest).
    if let Some(f) = std::env::var_os("VICA_DATEITEST") {
        let wh = std::env::var("VICA_DATEITEST_WH").unwrap_or_default();
        let (w, h) = wh.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).unwrap_or((0u32, 0u32));
        let q = std::env::var("VICA_DATEITEST_Q").ok().and_then(|v| capture::config::Videoqualitaet::from_key(&v)).unwrap_or_default();
        let r = if w == 0 || h == 0 { Err("VICA_DATEITEST_WH fehlt (z. B. 3840x1904)".to_string()) } else { capture::video::recorder::filetest(std::path::Path::new(&f), w, h, q) };
        if let Err(e) = &r {
            log(&format!("Dateitest Fehler: {e}"));
        }
        std::process::exit(if r.is_ok() { 0 } else { 1 });
    }
    // Nur fuer den Selbsttest: Ablauf der Tonaufnahme ueber die echte Steuerung (Karte, Stopp, Beenden).
    if let Some(secs) = std::env::var("VICA_TONABLAUF_S").ok().and_then(|v| v.parse().ok()) {
        capture::ui::selftest_audio(secs);
        return;
    }
    log(&format!("VICA {} startet", env!("CARGO_PKG_VERSION")));
    // Nur fuer den Selbsttest: eine Test-Instanz neben dem installierten VICA. Sie meldet sich nicht als
    // einzige Instanz an, fasst den Autostart nicht an und zeigt gleich die Einstellungen (ein zweiter
    // Start, der sie sonst oeffnet, ginge an das installierte VICA). Eigene Daten: LOCALAPPDATA setzen.
    let testinstanz = std::env::var_os("VICA_TESTINSTANZ").is_some();
    if testinstanz {
        log("Test-Instanz: ohne Einzelinstanz, Autostart bleibt unberuehrt");
    }

    let mut bau = tauri::Builder::default();
    if !testinstanz {
        bau = bau.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // Zweiter Start: statt einer zweiten Instanz die Einstellungen zeigen
            einstellungen_zeigen(app);
        }));
    }
    let app = bau
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            einstellungen_lesen,
            autostart_setzen,
            postfach_oeffnen,
            postfach_waehlen,
            postfach_standard,
            ordner_setzen,
            abdunkelung_setzen,
            videoqualitaet_setzen,
            sprache_setzen,
            tasten_pause,
            taste_setzen,
            taste_entfernen,
            tasten_standard,
            einstellungen_schliessen,
            fenster_ziehen,
            korrektur_schluessel_setzen,
            korrektur_anbieter_setzen,
            korrektur_modelle_laden,
            korrektur_testen,
            korrektur_aktiv_setzen,
            korrektur_modus_setzen,
            korrektur_quelle_setzen,
            korrektur_befehl_setzen,
            korrektur_profil_waehlen,
            korrektur_schluessel_entfernen,
            korrektur_konsole_oeffnen
        ])
        .setup(move |app| {
            // Aufnahme-Kern starten; er meldet nur zurueck, ob gerade aufgenommen wird.
            let h = app.handle().clone();
            let core = capture::start(Box::new(move |o| match o {
                capture::Out::Recording { video, audio } => {
                    LAEUFT.store(video as u8 | (audio as u8) << 1, Ordering::Relaxed);
                    tray_bild_setzen(&h);
                    tray_tip_setzen(&h);
                }
            }));
            app.manage(Core(core));
            app.manage(Tasten(Mutex::new(TastenStand::default())));

            // Die Beschriftung (Sprache, Taste) setzt menue_beschriften ueber tasten_anmelden; Reihenfolge wie der Anfang von tasten::AKTIONEN.
            let shot = MenuItem::with_id(app, "shot", "Screenshot", true, None::<&str>)?;
            let markup = MenuItem::with_id(app, "markup", "Markieren", true, None::<&str>)?;
            let video = MenuItem::with_id(app, "video", "Video", true, None::<&str>)?;
            let audio = MenuItem::with_id(app, "audio", "Tonaufnahme", true, None::<&str>)?;
            let post = MenuItem::with_id(app, "postfach", "Postfach öffnen", true, None::<&str>)?;
            let sep1 = PredefinedMenuItem::separator(app)?;
            let settings = MenuItem::with_id(app, "einstellungen", "Einstellungen …", true, None::<&str>)?;
            let sep2 = PredefinedMenuItem::separator(app)?;
            let quit = MenuItem::with_id(app, "quit", "Beenden", true, None::<&str>)?;
            app.manage(MenuePunkte { aktionen: vec![shot.clone(), markup.clone(), video.clone(), audio.clone(), post.clone()], einstellungen: settings.clone(), beenden: quit.clone() });
            let menu = Menu::with_items(app, &[&shot, &markup, &video, &audio, &post, &sep1, &settings, &sep2, &quit])?;
            TrayIconBuilder::with_id("vica")
                .icon(Image::from_bytes(if taskleiste_hell() { ICON_HELL } else { ICON_DUNKEL })?)
                .on_tray_icon_event(|tray, ev| {
                    if matches!(ev, tauri::tray::TrayIconEvent::Enter { .. }) {
                        tray_bild_setzen(tray.app_handle());
                    }
                })
                .tooltip(PRODUKT)
                .menu(&menu)
                .show_menu_on_left_click(true)
                .on_menu_event(|app, ev| {
                    let core = app.state::<Core>();
                    match ev.id.as_ref() {
                        "shot" => core.0.send(Cmd::Shot),
                        "markup" => core.0.send(Cmd::Markup),
                        "video" => core.0.send(Cmd::Video),
                        "audio" => core.0.send(Cmd::Audio),
                        "postfach" => core.0.send(Cmd::Postfach),
                        "einstellungen" => einstellungen_zeigen(app),
                        "quit" => {
                            log("Beenden ueber das Tray-Menue");
                            core.0.shutdown(std::time::Duration::from_secs(20));
                            app.exit(0)
                        }
                        _ => {}
                    }
                })
                .build(app)?;
            tray_bild_setzen(app.handle());

            // Globale Tasten aus den Einstellungen. Gelten nur, solange VICA laeuft.
            let failed = tasten_anmelden(app.handle());
            if !failed.is_empty() {
                let liste = failed.join("\n");
                let text = match sprache::aktuell() {
                    Sprache::De => format!("Diese Tasten sind schon von einem anderen Programm belegt:\n\n{liste}\n\nDie Funktionen gehen weiter über das Tray-Menü. Andere Tasten lassen sich in den Einstellungen wählen (Tray-Menü, Einstellungen, Abschnitt Tasten)."),
                    Sprache::En => format!("These shortcuts are already in use by another program:\n\n{liste}\n\nThe functions still work from the tray menu. You can choose other shortcuts in the settings (tray menu, Settings, section Shortcuts)."),
                };
                std::thread::spawn(move || unsafe {
                    MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(PRODUKT), MB_OK | MB_ICONWARNING | MB_SETFOREGROUND);
                });
            }
            if testinstanz {
                einstellungen_zeigen(app.handle());
                return Ok(());
            }
            // Ist Autostart an, den Eintrag auf diese EXE nachziehen (sonst zeigt er auf einen alten Ort).
            let al = app.autolaunch();
            if al.is_enabled().unwrap_or(false) {
                let r = al.enable();
                log(&format!("Autostart ist an, Pfad nachgezogen: {}", if r.is_ok() { "ok" } else { "Fehler" }));
            } else {
                log("Autostart ist aus");
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("VICA laesst sich nicht starten");

    app.run(|_app, event| {
        // Ohne Fenster nie von selbst beenden (auch nicht, wenn die Einstellungen schliessen).
        if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
            if code.is_none() {
                api.prevent_exit();
            }
        }
    });
}

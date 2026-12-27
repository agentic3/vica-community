//! Postfach: <Bilder>\Postfach\<Ordner>\JJJJ-MM-TT_HH-MM-SS_<art>.<endung>
//! Ordner je nach Einstellung: JJJJ-MM\JJJJ-MM-TT (Tag, Standard), JJJJ-KWnn (ISO-Woche) oder JJJJ-MM (Monat).
//! Datum und Uhrzeit werden einmal gelesen, damit um Mitternacht nichts im falschen Ordner landet.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{FOLDERID_Pictures, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

use super::config::Ordner;

/// Postfach-Ort: aus den Einstellungen, sonst Bilder/Postfach. VICA_POSTFACH nur fuer Selbsttests.
pub fn base() -> PathBuf {
    if let Some(p) = std::env::var_os("VICA_POSTFACH") {
        return PathBuf::from(p);
    }
    if let Some(p) = super::config::get().postfach {
        return p;
    }
    standard()
}

/// Standardort Bilder/Postfach (Bilder-Ordner von Windows, auch wenn er verschoben ist).
pub fn standard() -> PathBuf {
    let pics = unsafe {
        match SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None) {
            Ok(p) => {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as _));
                PathBuf::from(s)
            }
            Err(_) => PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("Pictures"),
        }
    };
    pics.join("Postfach")
}

/// Zeitpunkt einer Aufnahme, einmal gelesen.
#[derive(Clone, Copy, Debug)]
pub struct Stamp {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

pub fn stamp_now() -> Stamp {
    let t = unsafe { GetLocalTime() };
    Stamp { year: t.wYear, month: t.wMonth, day: t.wDay, hour: t.wHour, minute: t.wMinute, second: t.wSecond }
}

fn leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

/// Wochentag, 1 = Montag … 7 = Sonntag (Sakamoto).
fn weekday(y: i32, m: i32, d: i32) -> i32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    let w = (y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + d) % 7; // 0 = Sonntag
    if w == 0 { 7 } else { w }
}

/// Ein Jahr hat 53 ISO-Wochen, wenn der 1.1. ein Donnerstag ist, im Schaltjahr auch bei Mittwoch.
fn weeks_in(y: i32) -> i32 {
    let jan1 = weekday(y, 1, 1);
    if jan1 == 4 || (leap(y) && jan1 == 3) { 53 } else { 52 }
}

/// Kalenderwoche nach ISO 8601 (Montag bis Sonntag): (Jahr der Woche, Woche 1..=53).
pub fn iso_week(year: u16, month: u16, day: u16) -> (u16, u16) {
    const CUM: [i32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let (y, m, d) = (year as i32, month.clamp(1, 12) as i32, day as i32);
    let doy = CUM[(m - 1) as usize] + d + if m > 2 && leap(y) { 1 } else { 0 };
    let w = (doy - weekday(y, m, d) + 10) / 7;
    if w < 1 {
        ((y - 1) as u16, weeks_in(y - 1) as u16)
    } else if w > weeks_in(y) {
        ((y + 1) as u16, 1)
    } else {
        (y as u16, w as u16)
    }
}

/// Ordner der Aufnahme unterhalb des Postfachs, je nach Stufe.
pub fn rel_dir(ordner: Ordner, st: &Stamp) -> PathBuf {
    let month = format!("{:04}-{:02}", st.year, st.month);
    match ordner {
        Ordner::Tag => PathBuf::from(&month).join(format!("{month}-{:02}", st.day)),
        Ordner::Woche => {
            let (wy, w) = iso_week(st.year, st.month, st.day);
            PathBuf::from(format!("{wy:04}-KW{w:02}"))
        }
        Ordner::Monat => PathBuf::from(month),
    }
}

/// Dateiname mit Datum und Uhrzeit (seit 0.1.6 immer mit Datum, weil Wochen- und Monatsordner mehrere
/// Tage enthalten); n > 1 haengt bei Gleichstand -n an.
pub fn file_name(st: &Stamp, kind: &str, n: u32, ext: &str) -> String {
    let nr = if n > 1 { format!("-{n}") } else { String::new() };
    format!(
        "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}_{kind}{nr}.{ext}",
        st.year, st.month, st.day, st.hour, st.minute, st.second
    )
}

/// Aktueller Ordner der Aufnahme (Einstellung wird bei jedem Aufruf gelesen).
pub fn dir_for(st: &Stamp) -> PathBuf {
    base().join(rel_dir(super::config::get().ordner, st))
}

/// Neuer, freier Dateiname im aktuellen Ordner (Ordner wird angelegt).
pub fn new_file(st: &Stamp, kind: &str, ext: &str) -> std::io::Result<PathBuf> {
    let dir = dir_for(st);
    std::fs::create_dir_all(&dir)?;
    let mut n = 1;
    loop {
        let p = dir.join(file_name(st, kind, n, ext));
        if !p.exists() {
            return Ok(p);
        }
        n += 1;
    }
}

fn newest_file(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .filter(|e| !e.file_name().to_string_lossy().ends_with(".tmp"))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
}

/// Explorer mit markierter Datei oeffnen.
pub fn show_file(f: &Path) {
    let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", f.display())).spawn();
}

/// Alt+W: aktuellen Ordner (Tag, Woche oder Monat) anlegen und oeffnen, die neueste Datei markieren.
pub fn open_today() {
    let dir = dir_for(&stamp_now());
    let _ = std::fs::create_dir_all(&dir);
    match newest_file(&dir) {
        Some(f) => show_file(&f),
        None => {
            let _ = std::process::Command::new("explorer.exe").raw_arg(format!("\"{}\"", dir.display())).spawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(year: u16, month: u16, day: u16) -> Stamp {
        Stamp { year, month, day, hour: 9, minute: 5, second: 7 }
    }

    #[test]
    fn kalenderwoche_nach_iso() {
        assert_eq!(iso_week(2026, 12, 3), (2026, 49));
        assert_eq!(iso_week(2026, 11, 30), (2026, 49));
        assert_eq!(iso_week(2026, 12, 6), (2026, 49));
        assert_eq!(iso_week(2026, 12, 31), (2026, 53));
        assert_eq!(iso_week(2027, 1, 3), (2026, 53));
        assert_eq!(iso_week(2027, 1, 4), (2027, 1));
        assert_eq!(iso_week(2021, 1, 1), (2020, 53));
        assert_eq!(iso_week(2024, 12, 30), (2025, 1));
        assert_eq!(iso_week(2024, 2, 29), (2024, 9));
        assert_eq!(iso_week(2025, 12, 29), (2026, 1));
        assert_eq!(iso_week(2023, 1, 1), (2022, 52));
    }

    #[test]
    fn ordner_je_stufe() {
        let s = st(2026, 12, 3);
        assert_eq!(rel_dir(Ordner::Tag, &s), PathBuf::from("2026-12").join("2026-12-03"));
        assert_eq!(rel_dir(Ordner::Woche, &s), PathBuf::from("2026-KW49"));
        assert_eq!(rel_dir(Ordner::Monat, &s), PathBuf::from("2026-12"));
        // Woche ueber den Jahreswechsel gehoert zum Jahr der Woche
        assert_eq!(rel_dir(Ordner::Woche, &st(2027, 1, 2)), PathBuf::from("2026-KW53"));
    }

    #[test]
    fn dateiname_mit_datum() {
        let s = st(2026, 12, 3);
        assert_eq!(file_name(&s, "screenshot", 1, "png"), "2026-12-03_09-05-07_screenshot.png");
        assert_eq!(file_name(&s, "markiert", 2, "png"), "2026-12-03_09-05-07_markiert-2.png");
    }
}

//! Zeitbasis (QPC in 100 ns, dieselbe wie WGC und WASAPI), Protokoll, Kleinkram.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::SystemInformation::GetLocalTime;

fn freq() -> i64 {
    static F: OnceLock<i64> = OnceLock::new();
    *F.get_or_init(|| {
        let mut f = 0i64;
        unsafe { QueryPerformanceFrequency(&mut f).ok() };
        f
    })
}

/// Jetzt als QPC in 100-ns-Einheiten.
pub fn now_100ns() -> i64 {
    let mut v = 0i64;
    unsafe { QueryPerformanceCounter(&mut v).ok() };
    ((v as i128) * 10_000_000 / freq() as i128) as i64
}

pub fn sleep_until_100ns(t: i64) {
    loop {
        let rem = t - now_100ns();
        if rem <= 0 {
            return;
        }
        std::thread::sleep(Duration::from_micros((rem / 10).min(4000) as u64));
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Arbeitsordner von VICA: %LOCALAPPDATA%\VICA (Protokoll, Zwischendateien).
pub fn app_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let d = base.join("VICA");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn tmp_dir() -> PathBuf {
    let d = app_dir().join("tmp");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Eine Zeile ins Protokoll %LOCALAPPDATA%\VICA\vica.log.
pub fn log(msg: &str) {
    static L: OnceLock<Mutex<()>> = OnceLock::new();
    let _g = L.get_or_init(|| Mutex::new(())).lock();
    let t = unsafe { GetLocalTime() };
    let line = format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}  {msg}\n", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(app_dir().join("vica.log")) {
        let _ = f.write_all(line.as_bytes());
    }
}

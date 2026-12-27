//! Tonaufnahme (Alt+3): Systemton (Loopback) und Mikrofon laufen mit. Alle 200 ms werden die neuen
//! Pakete an ihre Zeitstempel gelegt (Luecken = Stille, wie beim Video), auf 48 kHz gebracht, gemischt
//! und als AAC in eine M4A geschrieben. So braucht auch eine lange Aufnahme kaum Speicher.
//! Stopp: Rest schreiben, faststart, ins Postfach.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

use super::audio::{self, Level, Packet, Source, RATE};
use super::util::{log, now_100ns, tmp_dir};
use super::video::{enc, mp4};

pub const RUN: u8 = 0;
pub const STOP: u8 = 1;
pub const DISCARD: u8 = 2;

/// Bis „jetzt minus Vorhalt“ gelten fehlende Pakete als Stille (Loopback liefert bei Stille nichts).
const HOLD_100NS: i64 = 10_000_000;
const TICK: Duration = Duration::from_millis(200);
/// AAC-LC 128 kbit/s wie beim Video.
const AAC_BYTES_PER_S: u32 = 16_000;

pub type Levels = Arc<Mutex<Vec<(&'static str, Level)>>>;

pub struct AudioRecorder {
    flag: Arc<AtomicU8>,
    /// Name und Pegel je offener Quelle; der Aufnahme-Thread fuellt die Liste nach dem Oeffnen.
    pub levels: Levels,
    ended: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<Result<Option<PathBuf>, String>>>,
}

impl AudioRecorder {
    /// Startet sofort. `target`: fertige Datei im Postfach. `done` meldet das Ende (auch bei Fehlern).
    pub fn start(target: PathBuf, done: Box<dyn Fn() + Send>) -> Self {
        let flag = Arc::new(AtomicU8::new(RUN));
        let levels: Levels = Arc::new(Mutex::new(Vec::new()));
        let ended = Arc::new(AtomicBool::new(false));
        let (f2, l2, e2) = (flag.clone(), levels.clone(), ended.clone());
        let thread = std::thread::Builder::new()
            .name("vica-ton".into())
            .spawn(move || {
                let r = run(&f2, &l2, &target);
                if let Err(e) = &r {
                    log(&format!("Tonaufnahme-Fehler: {e}"));
                }
                e2.store(true, Ordering::SeqCst);
                done();
                r
            })
            .expect("Ton-Thread");
        AudioRecorder { flag, levels, ended, thread: Some(thread) }
    }

    pub fn stop(&self, discard: bool) {
        self.flag.store(if discard { DISCARD } else { STOP }, Ordering::SeqCst);
    }

    /// Ist der Aufnahme-Thread durch (gestoppt oder mit Fehler)?
    pub fn ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }

    pub fn join(&mut self) -> Result<Option<PathBuf>, String> {
        match self.thread.take() {
            Some(t) => t.join().unwrap_or_else(|_| Err("Ton-Thread abgestuerzt".into())),
            None => Err("schon abgeholt".into()),
        }
    }
}

/// Eine Quelle auf der gemeinsamen Zeitachse (Frames ab Aufnahmebeginn in ihrer eigenen Rate),
/// fortlaufend linear auf 48 kHz umgerechnet. Rechnung wie `audio::place`, nur in Stuecken.
struct Lane {
    name: &'static str,
    rate: u32,
    /// Stereo in Quellrate, beginnend bei Frame `base`
    placed: Vec<f32>,
    base: i64,
    /// naechster Ausgabe-Frame (48 kHz)
    next_out: u64,
    /// fertig in 48 kHz, noch nicht gemischt
    out: Vec<f32>,
    packets: usize,
    gaps: usize,
}

impl Lane {
    fn new(name: &'static str, rate: u32) -> Self {
        Lane { name, rate, placed: Vec::new(), base: 0, next_out: 0, out: Vec::new(), packets: 0, gaps: 0 }
    }

    fn frame_at(&self, t100: i64, start: i64) -> i64 {
        ((t100 - start) as i128 * self.rate as i128 / 10_000_000) as i64
    }

    fn written(&self) -> i64 {
        self.base + (self.placed.len() / 2) as i64
    }

    fn feed(&mut self, p: Packet, start: i64) {
        self.packets += 1;
        let tol = self.rate as i64 / 500; // 2 ms
        let frames = (p.data.len() / 2) as i64;
        let pos = self.frame_at(p.t100, start);
        if pos + frames <= 0 {
            return;
        }
        let skip = if pos < 0 { (-pos) as usize } else { 0 };
        let data = &p.data[skip * 2..];
        let pos = pos.max(0);
        let written = self.written();
        if pos > written + tol {
            self.gaps += 1;
            self.placed.resize(self.placed.len() + (pos - written) as usize * 2, 0.0);
            self.placed.extend_from_slice(data);
        } else if pos < written - tol {
            // zu spaet oder doppelt: nur den Teil hinter dem Geschriebenen nehmen
            let over = (written - pos) as usize;
            if over * 2 < data.len() {
                self.placed.extend_from_slice(&data[over * 2..]);
            }
        } else {
            self.placed.extend_from_slice(data);
        }
    }

    /// Bis Frame `frame` mit Stille auffuellen, falls dort noch nichts liegt.
    fn fill_to(&mut self, frame: i64) {
        let w = self.written();
        if frame > w {
            self.placed.resize(self.placed.len() + (frame - w) as usize * 2, 0.0);
        }
    }

    /// So viel wie moeglich auf 48 kHz umrechnen. `total` (Frames in Quellrate) beim Abschluss:
    /// dann genau bis dorthin, sonst nur so weit, wie der naechste Frame schon da ist.
    fn resample(&mut self, total: Option<i64>) {
        let (rate, out_rate) = (self.rate as u128, RATE as u128);
        let written = self.written();
        let n_end = total.map(|t| (t.max(0) as u128 * out_rate / rate) as u64).unwrap_or(u64::MAX);
        let last = total.map(|t| t.min(written)).unwrap_or(written) - 1;
        while self.next_out < n_end {
            let num = self.next_out as u128 * rate;
            let i0 = (num / out_rate) as i64;
            if total.is_none() && i0 + 1 >= written {
                break;
            }
            if i0 > last {
                break;
            }
            let i1 = (i0 + 1).min(last);
            let f = (num % out_rate) as f32 / out_rate as f32;
            let (a, b) = ((i0 - self.base) as usize * 2, (i1 - self.base) as usize * 2);
            for c in 0..2 {
                let (x, y) = (self.placed[a + c], self.placed[b + c]);
                self.out.push(x + (y - x) * f);
            }
            self.next_out += 1;
        }
        // Verbrauchtes vorn abschneiden (ab dem ersten Frame, den der naechste Ausgabe-Frame braucht)
        let keep = ((self.next_out as u128 * rate / out_rate) as i64 - self.base).clamp(0, (self.placed.len() / 2) as i64) as usize;
        self.placed.drain(..keep * 2);
        self.base += keep as i64;
    }
}

/// Spuren mischen. `exact`: genau so viele Frames (Rest mit Stille), sonst so viele, wie alle haben.
fn mix(lanes: &mut [Lane], exact: Option<u64>) -> Vec<i16> {
    let n = match exact {
        Some(n) => {
            for l in lanes.iter_mut() {
                l.out.resize(n as usize * 2, 0.0);
            }
            n as usize
        }
        None => lanes.iter().map(|l| l.out.len() / 2).min().unwrap_or(0),
    };
    let mut pcm = Vec::with_capacity(n * 2);
    for i in 0..n * 2 {
        pcm.push(audio::soft_i16(lanes.iter().map(|l| l.out[i]).sum()));
    }
    for l in lanes.iter_mut() {
        l.out.drain(..n * 2);
    }
    pcm
}

fn run(flag: &AtomicU8, levels: &Levels, target: &Path) -> Result<Option<PathBuf>, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    enc::startup().map_err(|e| format!("Media Foundation: {e}"))?;
    let mut srcs: Vec<Source> = Vec::new();
    match audio::start_loopback() {
        Ok(s) => srcs.push(s),
        Err(e) => log(&format!("Systemton nicht verfuegbar: {e}")),
    }
    match audio::start_mic() {
        Ok(s) => srcs.push(s),
        Err(e) => log(&format!("Mikrofon nicht verfuegbar: {e}")),
    }
    if srcs.is_empty() {
        return Err("kein Tongerät gefunden".into());
    }
    *levels.lock().unwrap() = srcs.iter().map(|s| (s.name(), s.level())).collect();
    let start = now_100ns();
    let tmp = tmp_dir().join(format!("ton-{start}.m4a"));
    let mut w = enc::M4aWriter::create(&tmp, RATE, 2, AAC_BYTES_PER_S).map_err(|e| format!("M4A: {e}"))?;
    let mut lanes: Vec<Lane> = srcs.iter().map(|s| Lane::new(s.name(), s.rate())).collect();
    log(&format!("Tonaufnahme laeuft: {}", lanes.iter().map(|l| format!("{} {} Hz", l.name, l.rate)).collect::<Vec<_>>().join(", ")));

    let how = loop {
        std::thread::sleep(TICK);
        let f = flag.load(Ordering::SeqCst);
        if f != RUN {
            break f;
        }
        let horizon = now_100ns() - HOLD_100NS;
        for (l, s) in lanes.iter_mut().zip(&srcs) {
            for p in s.drain() {
                l.feed(p, start);
            }
            let h = l.frame_at(horizon, start);
            l.fill_to(h);
            l.resample(None);
        }
        let pcm = mix(&mut lanes, None);
        w.write(&pcm).map_err(|e| format!("AAC: {e}"))?;
    };
    let end = now_100ns();
    let tracks: Vec<_> = srcs.into_iter().map(|s| s.stop()).collect();
    if how == DISCARD {
        drop(w);
        let _ = std::fs::remove_file(&tmp);
        log(&format!("Tonaufnahme verworfen ({} s)", (end - start) / 10_000_000));
        return Ok(None);
    }
    for (l, t) in lanes.iter_mut().zip(tracks) {
        for p in t.packets {
            l.feed(p, start);
        }
        let total = l.frame_at(end, start);
        l.fill_to(total);
        l.resample(Some(total));
        log(&format!("Ton {}: {} Pakete, {} Luecken gefuellt", l.name, l.packets, l.gaps));
    }
    let total48 = ((end - start) as i128 * RATE as i128 / 10_000_000) as u64;
    let pcm = mix(&mut lanes, Some(total48.saturating_sub(w.frames())));
    w.write(&pcm).map_err(|e| format!("AAC: {e}"))?;
    let frames = w.frames();
    w.finish().map_err(|e| format!("M4A abschliessen: {e}"))?;

    let part = target.with_extension("m4a.tmp");
    match mp4::faststart(&tmp, &part) {
        Ok(_) => {
            let _ = std::fs::remove_file(&tmp);
        }
        Err(e) => {
            log(&format!("faststart fuer Ton nicht moeglich ({e}), Datei bleibt wie geschrieben"));
            std::fs::rename(&tmp, &part).or_else(|_| std::fs::copy(&tmp, &part).map(|_| ())).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(&tmp);
        }
    }
    std::fs::rename(&part, target).map_err(|e| e.to_string())?;
    let size = std::fs::metadata(target).map(|m| m.len()).unwrap_or(0);
    log(&format!("Ton fertig: {} ({:.1} s, {} kB)", target.display(), frames as f64 / RATE as f64, size / 1024));
    Ok(Some(target.to_path_buf()))
}

/// Selbsttest ohne Oberflaeche: `secs` Sekunden aufnehmen, Pegel ins Protokoll, Datei nach `target`.
/// Aufruf ueber VICA_TONTEST=<Datei> (und VICA_TONTEST_S=<Sekunden>).
pub fn selftest(target: &Path, secs: u64) {
    log(&format!("Ton-Selbsttest: {secs} s nach {}", target.display()));
    let mut rec = AudioRecorder::start(target.to_path_buf(), Box::new(|| {}));
    for i in 0..secs * 4 {
        std::thread::sleep(Duration::from_millis(250));
        if i % 4 == 3 {
            let l: Vec<String> = rec.levels.lock().unwrap().iter().map(|(n, l)| format!("{n} {:.1} dB", 20.0 * audio::take_level(l).max(1e-5).log10())).collect();
            log(&format!("Ton-Selbsttest Pegel: {}", l.join(", ")));
        }
    }
    rec.stop(false);
    let r = rec.join();
    log(&format!("Ton-Selbsttest Ergebnis: {r:?}"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use audio::Track;

    /// Stueckweise Rechnung muss dasselbe liefern wie `audio::place` am Stueck (das beim Video bewaehrt ist):
    /// 44,1 kHz, 10-ms-Pakete mit Zittern, eine Pause von 300 ms ohne Pakete, ein doppeltes Paket.
    #[test]
    fn lane_matches_place() {
        let rate = 44_100u32;
        let start = 50_000_000i64;
        let frames = 441usize;
        let mut packets = Vec::new();
        let mut k = 0usize;
        let mut t = start - 200_000; // erstes Paket beginnt vor dem Start
        while t < start + 40_000_000 {
            if t > start + 10_000_000 && t < start + 13_000_000 {
                t += 100_000;
                continue; // Pause: Loopback liefert bei Stille nichts
            }
            let data: Vec<f32> = (0..frames * 2).map(|i| ((k * frames + i / 2) as f32 * 0.01).sin() * 0.5).collect();
            let jitter = if k % 7 == 0 { 3_000 } else { 0 };
            packets.push(Packet { t100: t + jitter, data: data.clone() });
            if k == 50 {
                packets.push(Packet { t100: t + jitter, data }); // doppelt
            }
            k += 1;
            t += 100_000;
        }
        let end = start + 38_000_000;
        let batch_track = Track { name: "System", rate, packets: packets.iter().map(|p| Packet { t100: p.t100, data: p.data.clone() }).collect() };
        let (batch, _) = audio::place(&batch_track, start, end);

        let mut lane = Lane::new("System", rate);
        let mut got: Vec<f32> = Vec::new();
        let mut it = packets.into_iter().peekable();
        let mut now = start;
        while now < end {
            now += 2_000_000; // 200 ms
            while let Some(p) = it.peek() {
                if p.t100 + 100_000 > now.min(end) {
                    break;
                }
                lane.feed(it.next().unwrap(), start);
            }
            let h = lane.frame_at(now - HOLD_100NS, start);
            lane.fill_to(h);
            lane.resample(None);
            got.append(&mut lane.out);
        }
        for p in it {
            lane.feed(p, start);
        }
        let total = lane.frame_at(end, start);
        lane.fill_to(total);
        lane.resample(Some(total));
        got.append(&mut lane.out);

        assert_eq!(got.len(), batch.len(), "Laenge");
        let max = got.iter().zip(&batch).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(max < 1e-3, "groesste Abweichung {max}");
    }

    #[test]
    fn mix_exact_pads_and_limits() {
        let mut a = Lane::new("System", RATE);
        let mut b = Lane::new("Mikrofon", RATE);
        a.out = vec![0.25; 20];
        b.out = vec![0.5; 12];
        assert_eq!(mix(&mut [a, b], None).len(), 12);
        let mut a = Lane::new("System", RATE);
        a.out = vec![0.25; 4];
        let pcm = mix(&mut [a], Some(5));
        assert_eq!(pcm.len(), 10);
        assert_eq!(pcm[9], 0);
    }
}

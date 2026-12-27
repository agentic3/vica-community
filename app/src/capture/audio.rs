//! Ton: Systemton (WASAPI-Loopback) und Mikrofon ueber cpal 0.16. Jedes Paket wird mit seinem
//! Zeitstempel gespeichert und spaeter an seine Position gelegt. Luecken (Stille ohne Daten) und das Ende
//! werden mit Stille gefuellt. Danach: auf 48 kHz Stereo bringen und mischen.
//! Der Systemton wird unabhaengig vom Lautstaerke-Regler von Windows aufgenommen (`watch_volume`).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};

use super::util::log;

pub const RATE: u32 = 48_000;

pub struct Packet {
    /// Zeitstempel des ersten Frames (QPC, 100 ns)
    pub t100: i64,
    /// Stereo, verschraenkt
    pub data: Vec<f32>,
}

pub struct Track {
    pub name: &'static str,
    pub rate: u32,
    pub packets: Vec<Packet>,
}

pub struct Source {
    name: &'static str,
    stream: cpal::Stream,
    rate: u32,
    packets: Arc<Mutex<Vec<Packet>>>,
    level: Arc<AtomicU32>,
    watch: Option<VolumeWatch>,
}

/// Spitzenpegel seit dem letzten Abholen (0..=10000), fuer die Pegelanzeige.
pub type Level = Arc<AtomicU32>;

pub fn take_level(l: &Level) -> f32 {
    l.swap(0, Ordering::Relaxed) as f32 / 10_000.0
}

fn peak(d: &[f32]) -> u32 {
    (d.iter().fold(0.0f32, |m, &v| m.max(v.abs())).min(1.0) * 10_000.0) as u32
}

// Der Stream lebt nur im Aufnahme-Thread; Source wird nicht zwischen Threads geteilt.
fn to_stereo(data: &[f32], ch: usize) -> Vec<f32> {
    let ch = ch.max(1);
    let mut out = Vec::with_capacity(data.len() / ch * 2);
    for f in data.chunks(ch) {
        out.push(f[0]);
        out.push(if ch > 1 { f[1] } else { f[0] });
    }
    out
}

/// ENDPOINT_HARDWARE_SUPPORT_VOLUME
const HW_VOLUME: u32 = 1;
const MAX_GAIN_DB: f32 = 60.0;

/// Gleicht den Lautstaerke-Regler von Windows aus. Hat das Ausgabegeraet keinen Hardware-Regler (etwa ein
/// Digitalausgang), rechnet Windows den Regler in den Ton, und der Loopback bekommt ihn schon abgeschwaecht:
/// bei 10 % rund 35 dB leiser, im Video fast nichts zu hoeren. Laeuft nur waehrend der Aufnahme und liest
/// den Regler zehnmal je Sekunde, damit Verstellen waehrend der Aufnahme nichts ausmacht.
struct VolumeWatch {
    gain: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
}

impl Drop for VolumeWatch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn gain_from_db(db: f32) -> f32 {
    10f32.powf((-db).clamp(0.0, MAX_GAIN_DB) / 20.0)
}

fn endpoint_volume() -> windows::core::Result<(IAudioEndpointVolume, u32)> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let vol: IAudioEndpointVolume = en.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
        let hw = vol.QueryHardwareSupport()?;
        Ok((vol, hw))
    }
}

/// Startet den Waechter und kommt zurueck, sobald der erste Wert da ist (die ersten Pakete stimmen also schon).
fn watch_volume() -> VolumeWatch {
    let gain = Arc::new(AtomicU32::new(1f32.to_bits()));
    let stop = Arc::new(AtomicBool::new(false));
    let (g2, s2) = (gain.clone(), stop.clone());
    let (ready, wait) = std::sync::mpsc::channel::<()>();
    let _ = std::thread::Builder::new().name("vica-regler".into()).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        match endpoint_volume() {
            Err(e) => log(&format!("Systemton: Windows-Regler nicht lesbar ({e}), kein Ausgleich")),
            Ok((_, hw)) if hw & HW_VOLUME != 0 => log("Systemton: Geraet mit Hardware-Regler, kein Ausgleich noetig"),
            Ok((vol, _)) => {
                let mut first = true;
                while !s2.load(Ordering::Relaxed) {
                    if let Ok(db) = unsafe { vol.GetMasterVolumeLevel() } {
                        g2.store(gain_from_db(db).to_bits(), Ordering::Relaxed);
                        if first {
                            first = false;
                            log(&format!("Systemton: Windows-Regler {db:.1} dB, wird ausgeglichen"));
                            let _ = ready.send(());
                        }
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
        let _ = ready.send(());
    });
    let _ = wait.recv_timeout(Duration::from_millis(500));
    VolumeWatch { gain, stop }
}

fn apply_gain(data: &mut [f32], gain: &Option<Arc<AtomicU32>>) {
    if let Some(g) = gain {
        let g = f32::from_bits(g.load(Ordering::Relaxed));
        if g != 1.0 {
            for v in data.iter_mut() {
                *v *= g;
            }
        }
    }
}

fn build(name: &'static str, dev: cpal::Device, cfg: cpal::SupportedStreamConfig, gain: Option<Arc<AtomicU32>>) -> Result<Source, String> {
    let rate = cfg.sample_rate().0;
    let ch = cfg.channels() as usize;
    let packets: Arc<Mutex<Vec<Packet>>> = Arc::new(Mutex::new(Vec::new()));
    let p2 = packets.clone();
    let level: Level = Arc::new(AtomicU32::new(0));
    let l2 = level.clone();
    let zero = cpal::StreamInstant::new(0, 0);
    let ts = move |info: &cpal::InputCallbackInfo| info.timestamp().capture.duration_since(&zero).map(|d| (d.as_nanos() / 100) as i64).unwrap_or(0);
    let err = move |e| log(&format!("Ton {name}: {e}"));
    let stream = match cfg.sample_format() {
        cpal::SampleFormat::F32 => dev.build_input_stream(
            &cfg.clone().into(),
            move |d: &[f32], i: &cpal::InputCallbackInfo| {
                let mut data = to_stereo(d, ch);
                apply_gain(&mut data, &gain);
                l2.fetch_max(peak(&data), Ordering::Relaxed);
                p2.lock().unwrap().push(Packet { t100: ts(i), data })
            },
            err,
            None,
        ),
        cpal::SampleFormat::I16 => dev.build_input_stream(
            &cfg.clone().into(),
            move |d: &[i16], i: &cpal::InputCallbackInfo| {
                let f: Vec<f32> = d.iter().map(|&s| s as f32 / 32768.0).collect();
                let mut data = to_stereo(&f, ch);
                apply_gain(&mut data, &gain);
                l2.fetch_max(peak(&data), Ordering::Relaxed);
                p2.lock().unwrap().push(Packet { t100: ts(i), data })
            },
            err,
            None,
        ),
        other => return Err(format!("Format {other:?} nicht unterstuetzt")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    log(&format!("Ton {name}: {} {} Hz, {} Kanaele, {:?}", dev.name().unwrap_or_default(), rate, ch, cfg.sample_format()));
    Ok(Source { name, stream, rate, packets, level, watch: None })
}

/// Systemton des Standard-Ausgabegeraets (Loopback).
pub fn start_loopback() -> Result<Source, String> {
    let host = cpal::default_host();
    let dev = host.default_output_device().ok_or("kein Ausgabegeraet")?;
    let cfg = dev.default_output_config().map_err(|e| e.to_string())?;
    let watch = watch_volume();
    let mut s = build("System", dev, cfg, Some(watch.gain.clone()))?;
    s.watch = Some(watch);
    Ok(s)
}

/// Standard-Mikrofon.
pub fn start_mic() -> Result<Source, String> {
    let host = cpal::default_host();
    let dev = host.default_input_device().ok_or("kein Mikrofon")?;
    let cfg = dev.default_input_config().map_err(|e| e.to_string())?;
    build("Mikrofon", dev, cfg, None)
}

impl Source {
    pub fn level(&self) -> Level {
        self.level.clone()
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Bisher gesammelte Pakete abholen (fuer die fortlaufende Tonaufnahme).
    pub fn drain(&self) -> Vec<Packet> {
        std::mem::take(&mut *self.packets.lock().unwrap())
    }

    pub fn stop(self) -> Track {
        drop(self.stream);
        let packets = std::mem::take(&mut *self.packets.lock().unwrap());
        Track { name: self.name, rate: self.rate, packets }
    }
}

/// Spur von `start` bis `end` (QPC, 100 ns) bauen: Pakete an ihre Zeitstempel, Luecken mit Stille,
/// danach linear auf 48 kHz umrechnen. Ergebnis: Stereo f32 bei 48 kHz.
pub fn place(t: &Track, start: i64, end: i64) -> (Vec<f32>, usize) {
    let rate = t.rate as i64;
    let tol = rate / 500; // 2 ms
    let to_frames = |x: i64| ((x - start) as i128 * rate as i128 / 10_000_000) as i64;
    let total = to_frames(end).max(0) as usize;
    let mut out: Vec<f32> = Vec::with_capacity(total * 2);
    let mut gaps = 0;
    for p in &t.packets {
        let frames = (p.data.len() / 2) as i64;
        let pos = to_frames(p.t100);
        if pos + frames <= 0 {
            continue;
        }
        let skip = if pos < 0 { (-pos) as usize } else { 0 };
        let data = &p.data[skip * 2..];
        let pos = pos.max(0);
        let written = (out.len() / 2) as i64;
        if pos > written + tol {
            gaps += 1;
            out.resize(pos as usize * 2, 0.0);
            out.extend_from_slice(data);
        } else if pos < written - tol {
            let over = (written - pos) as usize;
            if over * 2 < data.len() {
                out.extend_from_slice(&data[over * 2..]);
            }
        } else {
            out.extend_from_slice(data);
        }
    }
    out.resize(total * 2, 0.0);
    if t.rate == RATE {
        return (out, gaps);
    }
    // lineare Umrechnung auf 48 kHz
    let n_out = (total as u64 * RATE as u64 / t.rate as u64) as usize;
    let mut res = Vec::with_capacity(n_out * 2);
    let step = t.rate as f64 / RATE as f64;
    for i in 0..n_out {
        let s = i as f64 * step;
        let i0 = s.floor() as usize;
        let f = (s - i0 as f64) as f32;
        let i1 = (i0 + 1).min(total.saturating_sub(1));
        for c in 0..2 {
            let a = out.get(i0 * 2 + c).copied().unwrap_or(0.0);
            let b = out.get(i1 * 2 + c).copied().unwrap_or(0.0);
            res.push(a + (b - a) * f);
        }
    }
    (res, gaps)
}

/// Spuren mischen und in 16 Bit wandeln (weich begrenzt, damit Summen nicht hart clippen).
pub fn mix_to_i16(tracks: &[Vec<f32>], len_frames: usize) -> Vec<i16> {
    let n = len_frames * 2;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let s: f32 = tracks.iter().map(|t| t.get(i).copied().unwrap_or(0.0)).sum();
        out.push(soft_i16(s));
    }
    out
}

/// Summe weich begrenzen (ab 0,9 sanft gegen 1) und in 16 Bit wandeln.
pub fn soft_i16(s: f32) -> i16 {
    let s = if s.abs() <= 0.9 { s } else { s.signum() * (0.9 + 0.1 * ((s.abs() - 0.9) / 0.1).tanh()) };
    (s.clamp(-1.0, 1.0) * 32767.0) as i16
}

#[cfg(test)]
mod tests {
    use super::gain_from_db;

    #[test]
    fn gain_compensates_windows_slider() {
        assert!((gain_from_db(-34.8) - 54.95).abs() < 0.1); // Regler bei 10 %
        assert_eq!(gain_from_db(0.0), 1.0);
        assert_eq!(gain_from_db(3.0), 1.0); // nie leiser machen
        assert!((gain_from_db(-96.0) - 1000.0).abs() < 1.0); // gedeckelt bei 60 dB
    }
}

//! Aufnahme-Thread: WGC auf dem Monitor des Bereichs -> GPU-Zuschnitt -> NV12 (Groesse nach Videoqualitaet)
//! -> H.264 per Hardware-Encoder der Karte, die den Monitor treibt (Wahl per Adapter-LUID)
//! -> MP4 nur mit Bild (Zwischendatei). Ton laeuft parallel mit und wird nur gesammelt.
//! Feste 30 fps: kommt kein neues Bild, wird das letzte wiederholt.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::D3D11_BOX;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

use super::super::audio::{self, Track};
use super::super::config::{self, Videoqualitaet};
use super::super::util::{log, now_100ns};
use super::{convert, d3d, enc, wgc};

pub const RUN: u8 = 0;
pub const STOP: u8 = 1;
pub const DISCARD: u8 = 2;

pub struct RecResult {
    pub video_tmp: PathBuf,
    pub start: i64,
    pub end: i64,
    pub tracks: Vec<Track>,
    pub frames: i64,
    pub size: (u32, u32),
    pub encoder: String,
}

pub struct Recorder {
    pub flag: Arc<AtomicU8>,
    pub thread: Option<std::thread::JoinHandle<Result<Option<RecResult>, String>>>,
}

impl Recorder {
    /// `region` in virtuellen Bildschirmkoordinaten, gerade Masse. Startet sofort mit der Vorbereitung
    /// und beginnt die Aufnahme genau bei `start_at` (QPC, 100 ns). `done` meldet das Ende.
    pub fn start(monitor: HMONITOR, mon_rect: RECT, region: RECT, start_at: i64, done: Box<dyn Fn() + Send>) -> Self {
        let flag = Arc::new(AtomicU8::new(RUN));
        let f2 = flag.clone();
        let mon = monitor.0 as isize;
        let thread = std::thread::spawn(move || {
            let r = run(HMONITOR(mon as _), mon_rect, region, start_at, &f2);
            if let Err(e) = &r {
                log(&format!("Aufnahme-Fehler: {e}"));
            }
            done();
            r
        });
        Recorder { flag, thread: Some(thread) }
    }

    pub fn stop(&self, discard: bool) {
        self.flag.store(if discard { DISCARD } else { STOP }, Ordering::SeqCst);
    }

    pub fn join(&mut self) -> Result<Option<RecResult>, String> {
        match self.thread.take() {
            Some(t) => t.join().unwrap_or_else(|_| Err("Aufnahme-Thread abgestuerzt".into())),
            None => Err("schon abgeholt".into()),
        }
    }
}

/// Untergrenze des QP (wie fein ruhiges Bild hoechstens kodiert wird) und Abstand der
/// Schluesselbilder (10 s). Gemessen am 08.11. an zwei 4K-Bildschirmszenen (Protokoll Nachtrag 0.1.5).
const MIN_QP_ORIGINAL: u32 = 26;
const MIN_QP_VERKLEINERT: u32 = 24;
const GOP: u32 = 300;
/// Deckel bei 3840 x 2160: 8 MBit/s im Mittel, also hoechstens rund 60 MB je Minute
const DECKEL_4K: f64 = 8_000_000.0;

/// Mittlere Bitrate als Deckel fuer starke Bewegung, nach Bildflaeche:
/// 4K 8, 1080p 3,5, 720p 2,1 MBit/s, mindestens 1,5 MBit/s.
pub fn deckel_bps(w: u32, h: u32) -> u32 {
    let anteil = (w as f64 * h as f64) / (3840.0 * 2160.0);
    (DECKEL_4K * anteil.powf(0.6)).max(1_500_000.0) as u32
}

/// Encoder-Einstellungen fuer ein Video der Groesse `ow` x `oh`. Verkleinerte Videos bekommen eine
/// feinere Untergrenze, weil dort jedes Pixel mehr Bildinhalt traegt.
pub fn settings_for(ow: u32, oh: u32, scaled: bool) -> enc::Settings {
    let min_qp = if scaled { MIN_QP_VERKLEINERT } else { MIN_QP_ORIGINAL };
    let mean = deckel_bps(ow, oh);
    let mut s = enc::Settings { w: ow, h: oh, fps: 30, mean_bps: mean, peak_bps: mean * 2, min_qp: Some(min_qp), gop: GOP, bframes: 0, cabac: true, high: true };
    // Nur fuer Messungen (Dateitest): Werte per Umgebung ueberschreiben
    let env = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<u32>().ok());
    if std::env::var_os("VICA_DATEITEST").is_some() {
        if let Some(v) = env("VICA_DATEITEST_MINQP") {
            s.min_qp = if v == 0 { None } else { Some(v) };
        }
        if let Some(v) = env("VICA_DATEITEST_MEAN") {
            s.mean_bps = v;
            s.peak_bps = v * 2;
        }
        if let Some(v) = env("VICA_DATEITEST_GOP") {
            s.gop = v;
        }
        if std::env::var("VICA_DATEITEST_MAIN").is_ok() {
            s.high = false;
        }
    }
    s
}

/// Karte mit Hardware-H.264-Encoder: bevorzugt die, die `monitor` treibt, sonst irgendeine.
fn pick_encoder(monitor: Option<HMONITOR>) -> Result<(d3d::Adapter, enc::EncInfo), String> {
    let ads = d3d::adapters().map_err(|e| e.to_string())?;
    let mon_ad = monitor.and_then(|m| ads.iter().position(|a| a.outputs.iter().any(|o| o.monitor == m)));
    let mut order: Vec<usize> = mon_ad.into_iter().collect();
    order.extend((0..ads.len()).filter(|i| Some(*i) != mon_ad && ads[*i].vendor != 0x1414));
    for i in order {
        if let Ok(list) = enc::enum_h264(Some(ads[i].luid)) {
            if let Some(e) = list.into_iter().next() {
                return Ok((ads.into_iter().nth(i).unwrap(), e));
            }
        }
    }
    Err("kein Hardware-H.264-Encoder gefunden".into())
}

fn log_encoder(e: &enc::Encoder, s: &enc::Settings) {
    let detail: Vec<&str> = e.log.iter().filter(|l| l.contains("gelesen") || l.contains("FEHLER")).map(|l| l.as_str()).collect();
    log(&format!("Encoder: {}x{}, Steuerung {} (MinQP {:?}, Deckel {} kBit/s), GOP {}, {} | {}", s.w, s.h, e.rc, s.min_qp, s.mean_bps / 1000, s.gop, if s.high { "High" } else { "Main" }, detail.join(" | ")));
}

fn run(monitor: HMONITOR, mon_rect: RECT, region: RECT, start_at: i64, flag: &AtomicU8) -> Result<Option<RecResult>, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    enc::startup().map_err(|e| format!("Media Foundation: {e}"))?;

    // Karte, die den Monitor treibt; ihr Encoder zuerst, sonst irgendeine Karte mit Hardware-Encoder.
    let (ad, encinfo) = pick_encoder(Some(monitor))?;
    let ad = &ad;
    log(&format!("Aufnahme: Karte {}, Encoder {}", ad.name, encinfo.name));

    let (dev, ctx) = d3d::create_device(&ad.adapter).map_err(|e| format!("D3D: {e}"))?;
    let mut token = 0u32;
    let mut mgr: Option<IMFDXGIDeviceManager> = None;
    unsafe {
        MFCreateDXGIDeviceManager(&mut token, &mut mgr).map_err(|e| e.to_string())?;
        mgr.as_ref().unwrap().ResetDevice(&dev, token).map_err(|e| e.to_string())?;
    }
    let mgr = mgr.unwrap();
    let wdev = d3d::winrt_device(&dev).map_err(|e| e.to_string())?;

    let rx = (region.left - mon_rect.left) as u32;
    let ry = (region.top - mon_rect.top) as u32;
    let rw = (region.right - region.left) as u32;
    let rh = (region.bottom - region.top) as u32;
    let quality = config::get().videoqualitaet;
    let (ow, oh) = convert::target_size(rw, rh, quality.max_box());

    let cap = wgc::Capture::start_monitor(&wdev, monitor, &wgc::Options { border: Some(false), cursor: true, min_interval: Some(333_333) }).map_err(|e| format!("WGC: {e}"))?;
    let conv = convert::Converter::new(&dev, &ctx, rw, rh, ow, oh).map_err(|e| format!("Wandler: {e}"))?;
    let crop = conv.input.clone();
    let settings = settings_for(ow, oh, (ow, oh) != (rw, rh));
    let mut encoder = enc::Encoder::new(&encinfo.act, &mgr, &settings).map_err(|e| format!("Encoder: {e}"))?;
    log(&format!("Videoqualitaet: {}, {}x{} -> {}x{}, Mip-Ebene {}", quality.key(), rw, rh, ow, oh, conv.mip));
    log_encoder(&encoder, &settings);

    // Ton vorwaermen (Pakete vor dem Start werden spaeter abgeschnitten)
    let loopback = audio::start_loopback().map_err(|e| log(&format!("Systemton nicht verfuegbar: {e}"))).ok();
    let mic = audio::start_mic().map_err(|e| log(&format!("Mikrofon nicht verfuegbar: {e}"))).ok();

    let video_tmp = super::super::util::tmp_dir().join(format!("aufnahme-{}.mp4", now_100ns()));
    let mut writer: Option<enc::Mp4Writer> = None;
    let mut sink = |mft: &IMFTransform, s: IMFSample| -> windows::core::Result<()> {
        if writer.is_none() {
            let t = unsafe { mft.GetOutputCurrentType(0)? };
            writer = Some(enc::Mp4Writer::create(&video_tmp, &t, None, false, false)?);
        }
        writer.as_ref().unwrap().write_video(&s)
    };

    let bx = D3D11_BOX { left: rx, top: ry, front: 0, right: rx + rw, bottom: ry + rh, back: 1 };
    // Vorlauf bis zum Start: Bilder abholen, damit beim ersten Takt eines da ist
    let mut have = false;
    while now_100ns() < start_at {
        if flag.load(Ordering::SeqCst) == DISCARD {
            break;
        }
        if let Some(f) = cap.latest() {
            unsafe { ctx.CopySubresourceRegion(&crop, 0, 0, 0, 0, &f.tex, 0, Some(&bx)) };
            have = true;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    let mut i: i64 = 0;
    if flag.load(Ordering::SeqCst) != DISCARD {
        if !have {
            log("Aufnahme: im Vorlauf kein Bild, warte auf das erste");
        }
        loop {
            let t_tick = start_at + i * 10_000_000 / 30;
            loop {
                encoder.pump(false, &mut sink).map_err(|e| format!("Encoder: {e}"))?;
                let rem = t_tick - now_100ns();
                if rem <= 0 || flag.load(Ordering::SeqCst) != RUN {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_micros((rem / 10).min(4000) as u64));
            }
            if flag.load(Ordering::SeqCst) != RUN {
                break;
            }
            if let Some(f) = cap.latest() {
                unsafe { ctx.CopySubresourceRegion(&crop, 0, 0, 0, 0, &f.tex, 0, Some(&bx)) };
                have = true;
            }
            if have {
                let nv12 = conv.convert().map_err(|e| format!("Wandler: {e}"))?;
                encoder.push(enc::sample_from_texture(&nv12, i * 10_000_000 / 30, 333_333).map_err(|e| e.to_string())?);
            }
            encoder.pump(false, &mut sink).map_err(|e| format!("Encoder: {e}"))?;
            i += 1;
        }
    }
    let end = start_at + i * 10_000_000 / 30;
    let discard = flag.load(Ordering::SeqCst) == DISCARD;
    if !discard {
        encoder.finish(&mut sink).map_err(|e| format!("Encoder-Ende: {e}"))?;
    }
    drop(sink);
    cap.stop();
    let mut tracks = Vec::new();
    if let Some(s) = loopback {
        tracks.push(s.stop());
    }
    if let Some(s) = mic {
        tracks.push(s.stop());
    }
    if let Some(w) = writer.take() {
        w.finish().map_err(|e| format!("MP4: {e}"))?;
    }
    if discard || i == 0 {
        let _ = std::fs::remove_file(&video_tmp);
        log(&format!("Aufnahme verworfen ({} Bilder)", i));
        return Ok(None);
    }
    log(&format!("Aufnahme fertig: {} Bilder, {}x{} -> {}x{}", i, rw, rh, ow, oh));
    Ok(Some(RecResult { video_tmp, start: start_at, end, tracks, frames: i, size: (ow, oh), encoder: encinfo.name.clone() }))
}

/// Selbsttest ohne Oberflaeche: ein Stueck vom Hauptmonitor als Video mit Ton, ueber denselben Weg wie Alt+2.
/// Aufruf ueber VICA_VIDEOTEST=<Datei> (und VICA_VIDEOTEST_S=<Sekunden>, VICA_VIDEOTEST_WH=<B>x<H>,
/// Standard 640x360 oben links; die Videoqualitaet kommt aus den Einstellungen).
pub fn selftest(target: &Path, secs: u64) {
    let m = super::super::monitors::primary();
    let (w, h) = std::env::var("VICA_VIDEOTEST_WH")
        .ok()
        .and_then(|v| v.split_once('x').and_then(|(a, b)| Some((a.parse::<i32>().ok()?, b.parse::<i32>().ok()?))))
        .unwrap_or((640, 360));
    let (w, h) = (w.min(m.rect.right - m.rect.left) / 2 * 2, h.min(m.rect.bottom - m.rect.top) / 2 * 2);
    let region = RECT { left: m.rect.left, top: m.rect.top, right: m.rect.left + w, bottom: m.rect.top + h };
    let mut rec = Recorder::start(m.handle, m.rect, region, now_100ns() + 5_000_000, Box::new(|| {}));
    std::thread::sleep(std::time::Duration::from_millis(secs * 1000 + 500));
    rec.stop(false);
    let r = match rec.join() {
        Ok(Some(res)) => finalize(res, true, target.to_path_buf()).map(Some),
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    };
    log(&format!("Video-Selbsttest Ergebnis: {r:?}"));
}

/// Messung ohne Bildschirm: BGRA-Bilder (`w` x `h`, 30 fps) von stdin durch dieselbe Kette wie Alt+2
/// (GPU-Verkleinerung nach Videoqualitaet, NV12, Hardware-H.264, MP4 mit faststart), ohne Ton.
/// Aufruf ueber VICA_DATEITEST=<Ziel.mp4>, VICA_DATEITEST_WH=<B>x<H>, VICA_DATEITEST_Q=original|fullhd|kompakt,
/// Beispiel: ffmpeg -i szene.mkv -f rawvideo -pix_fmt bgra - | vica.exe
/// Werte zum Vergleichen: VICA_DATEITEST_MINQP (0 = ohne), _MEAN (Deckel in Bit/s), _GOP, _MAIN.
pub fn filetest(target: &Path, w: u32, h: u32, quality: Videoqualitaet) -> Result<String, String> {
    use std::io::Read;
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    enc::startup().map_err(|e| e.to_string())?;
    let (ad, encinfo) = pick_encoder(None)?;
    let (dev, ctx) = d3d::create_device(&ad.adapter).map_err(|e| format!("D3D: {e}"))?;
    let mut token = 0u32;
    let mut mgr: Option<IMFDXGIDeviceManager> = None;
    unsafe {
        MFCreateDXGIDeviceManager(&mut token, &mut mgr).map_err(|e| e.to_string())?;
        mgr.as_ref().unwrap().ResetDevice(&dev, token).map_err(|e| e.to_string())?;
    }
    let mgr = mgr.unwrap();
    let (ow, oh) = convert::target_size(w, h, quality.max_box());
    let conv = convert::Converter::new(&dev, &ctx, w, h, ow, oh).map_err(|e| format!("Wandler: {e}"))?;
    let crop = conv.input.clone();
    let settings = settings_for(ow, oh, (ow, oh) != (w, h));
    let mut encoder = enc::Encoder::new(&encinfo.act, &mgr, &settings).map_err(|e| format!("Encoder: {e}"))?;
    log(&format!("Dateitest: Karte {}, Encoder {}, Videoqualitaet {}, {}x{} -> {}x{}, Mip-Ebene {}", ad.name, encinfo.name, quality.key(), w, h, ow, oh, conv.mip));
    log_encoder(&encoder, &settings);

    let video_tmp = super::super::util::tmp_dir().join(format!("dateitest-{}.mp4", now_100ns()));
    let mut writer: Option<enc::Mp4Writer> = None;
    let mut sink = |mft: &IMFTransform, s: IMFSample| -> windows::core::Result<()> {
        if writer.is_none() {
            let t = unsafe { mft.GetOutputCurrentType(0)? };
            writer = Some(enc::Mp4Writer::create(&video_tmp, &t, None, false, false)?);
        }
        writer.as_ref().unwrap().write_video(&s)
    };
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let mut stdin = std::io::stdin().lock();
    let t0 = now_100ns();
    let mut i: i64 = 0;
    while stdin.read_exact(&mut buf).is_ok() {
        unsafe { ctx.UpdateSubresource(&crop, 0, None, buf.as_ptr() as _, w * 4, 0) };
        let nv12 = conv.convert().map_err(|e| format!("Wandler: {e}"))?;
        encoder.push(enc::sample_from_texture(&nv12, i * 10_000_000 / 30, 333_333).map_err(|e| e.to_string())?);
        encoder.pump(false, &mut sink).map_err(|e| format!("Encoder: {e}"))?;
        while encoder.pending() > 4 {
            encoder.pump(true, &mut sink).map_err(|e| format!("Encoder: {e}"))?;
        }
        i += 1;
    }
    if i == 0 {
        return Err("keine Bilder auf stdin".into());
    }
    encoder.finish(&mut sink).map_err(|e| format!("Encoder-Ende: {e}"))?;
    drop(sink);
    writer.take().ok_or("keine Ausgabe vom Encoder")?.finish().map_err(|e| format!("MP4: {e}"))?;
    super::mp4::faststart(&video_tmp, target).map_err(|e| format!("faststart: {e}"))?;
    let _ = std::fs::remove_file(&video_tmp);
    let bytes = std::fs::metadata(target).map(|m| m.len()).unwrap_or(0);
    let r = format!("{} Bilder, {}x{}, Steuerung {}, {} Bytes, {:.1} MB/min, {} ms", i, ow, oh, encoder.rc, bytes, bytes as f64 * 30.0 * 60.0 / i as f64 / 1_048_576.0, (now_100ns() - t0) / 10_000);
    log(&format!("Dateitest Ergebnis: {r}"));
    Ok(r)
}

/// Fertigbau im Hintergrund: Ton mischen und dazulegen (Bild wird nicht neu kodiert), faststart.
pub fn finalize(res: RecResult, with_audio: bool, target: PathBuf) -> Result<PathBuf, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    enc::startup().map_err(|e| e.to_string())?;
    let t0 = now_100ns();
    let tmp = target.with_extension("mp4.tmp");
    let has_audio = with_audio && !res.tracks.is_empty();
    if has_audio {
        let mut placed = Vec::new();
        let mut frames = 0usize;
        for t in &res.tracks {
            let (pcm, gaps) = audio::place(t, res.start, res.end);
            log(&format!("Ton {}: {} Pakete, {} Luecken gefuellt", t.name, t.packets.len(), gaps));
            frames = frames.max(pcm.len() / 2);
            placed.push(pcm);
        }
        let pcm = audio::mix_to_i16(&placed, frames);
        enc::mux_with_pcm(&res.video_tmp, &pcm, audio::RATE, 2, &tmp, false, false).map_err(|e| format!("Zusammenlegen: {e}"))?;
    } else {
        std::fs::copy(&res.video_tmp, &tmp).map_err(|e| e.to_string())?;
    }
    super::mp4::faststart(&tmp, &tmp).map_err(|e| format!("faststart: {e}"))?;
    std::fs::rename(&tmp, &target).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&res.video_tmp);
    log(&format!("Video fertig: {} ({} ms, Ton {})", target.display(), (now_100ns() - t0) / 10_000, if has_audio { "ja" } else { "nein" }));
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deckel_nach_bildflaeche() {
        assert_eq!(deckel_bps(3840, 2160), 8_000_000);
        let fhd = deckel_bps(1920, 1080);
        assert!((3_400_000..3_600_000).contains(&fhd), "{fhd}");
        let hd = deckel_bps(1280, 720);
        assert!((2_000_000..2_200_000).contains(&hd), "{hd}");
        assert_eq!(deckel_bps(320, 240), 1_500_000);
    }

    #[test]
    fn untergrenze_je_verkleinerung() {
        let s = settings_for(3840, 2160, false);
        assert_eq!((s.min_qp, s.peak_bps, s.gop, s.high), (Some(26), 16_000_000, 300, true));
        assert_eq!(settings_for(1920, 1080, true).min_qp, Some(24));
    }
}

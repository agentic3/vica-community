//! H.264 per Hardware-MFT (gezielt per Adapter-LUID gewaehlt) und MP4 per Sink Writer.
//! Der Encoder wird selbst gefahren (asynchrones MFT), der Sink Writer nur als Muxer.
//! So bestimmen wir den Encoder und seine Einstellungen selbst.

use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use std::path::Path;

use windows::core::{Interface, Result, GUID, HSTRING, PWSTR};
use windows::Win32::Foundation::{LUID, VARIANT_BOOL};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Variant::{VARIANT, VT_BOOL, VT_I4, VT_UI4, VT_UI8};

pub fn startup() -> Result<()> {
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }
}

pub struct EncInfo {
    pub name: String,
    pub vendor: String,
    pub act: IMFActivate,
}

fn attr_string(a: &IMFAttributes, key: &GUID) -> String {
    unsafe {
        let mut p = PWSTR::null();
        let mut n = 0u32;
        if a.GetAllocatedString(key, &mut p, &mut n).is_err() {
            return String::new();
        }
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

/// Hardware-H.264-Encoder in der Reihenfolge, in der Media Foundation sie anbietet.
/// Mit `luid` nur die Encoder dieser Grafikkarte (MFT_ENUM_ADAPTER_LUID).
pub fn enum_h264(luid: Option<LUID>) -> Result<Vec<EncInfo>> {
    let input = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_NV12 };
    let output = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_H264 };
    let mut out = Vec::new();
    unsafe {
        let mut attrs: Option<IMFAttributes> = None;
        if let Some(l) = luid {
            MFCreateAttributes(&mut attrs, 1)?;
            let bytes: [u8; 8] = std::mem::transmute(l);
            attrs.as_ref().unwrap().SetBlob(&MFT_ENUM_ADAPTER_LUID, &bytes)?;
        }
        let mut pp: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut n = 0u32;
        MFTEnum2(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
            Some(&input),
            Some(&output),
            attrs.as_ref(),
            &mut pp,
            &mut n,
        )?;
        if !pp.is_null() {
            for a in std::slice::from_raw_parts_mut(pp, n as usize) {
                if let Some(act) = a.take() {
                    let name = attr_string(&act.cast()?, &MFT_FRIENDLY_NAME_Attribute);
                    let vendor = attr_string(&act.cast()?, &MFT_ENUM_HARDWARE_VENDOR_ID_Attribute);
                    out.push(EncInfo { name, vendor, act });
                }
            }
            CoTaskMemFree(Some(pp as _));
        }
    }
    Ok(out)
}

pub struct Settings {
    pub w: u32,
    pub h: u32,
    pub fps: u32,
    /// Deckel: mittlere und hoechste Bitrate (PeakConstrainedVBR)
    pub mean_bps: u32,
    pub peak_bps: u32,
    /// Untergrenze des QP (0-51, kleiner = schaerfer): so fein wird ruhiges Bild hoechstens kodiert
    pub min_qp: Option<u32>,
    pub gop: u32,
    pub bframes: u32,
    pub cabac: bool,
    /// H.264 High statt Main (8x8-Transformation, schaerfere Schrift bei gleicher Groesse)
    pub high: bool,
}

fn var_u32(v: u32) -> VARIANT {
    let mut x = VARIANT::default();
    unsafe {
        let inner = &mut *x.Anonymous.Anonymous;
        inner.vt = VT_UI4;
        inner.Anonymous.ulVal = v;
    }
    x
}

fn var_bool(b: bool) -> VARIANT {
    let mut x = VARIANT::default();
    unsafe {
        let inner = &mut *x.Anonymous.Anonymous;
        inner.vt = VT_BOOL;
        inner.Anonymous.boolVal = VARIANT_BOOL(if b { -1 } else { 0 });
    }
    x
}

fn var_show(v: &VARIANT) -> String {
    unsafe {
        let inner = &*v.Anonymous.Anonymous;
        match inner.vt {
            VT_UI4 => format!("{}", inner.Anonymous.ulVal),
            VT_UI8 => format!("{}", inner.Anonymous.ullVal),
            VT_I4 => format!("{}", inner.Anonymous.lVal),
            VT_BOOL => format!("{}", inner.Anonymous.boolVal.0 != 0),
            other => format!("vt={}", other.0),
        }
    }
}

pub fn video_type(subtype: &GUID, s: &Settings, with_codec: bool) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, ((s.w as u64) << 32) | s.h as u64)?;
        t.SetUINT64(&MF_MT_FRAME_RATE, ((s.fps as u64) << 32) | 1)?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1u64 << 32) | 1)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        if with_codec {
            t.SetUINT32(&MF_MT_AVG_BITRATE, s.mean_bps)?;
            let profile = if s.high { eAVEncH264VProfile_High } else { eAVEncH264VProfile_Main };
            t.SetUINT32(&MF_MT_MPEG2_PROFILE, profile.0 as u32)?;
        }
        Ok(t)
    }
}

fn step<T>(r: Result<T>, what: &str) -> Result<T> {
    r.inspect_err(|e| eprintln!("Encoder {what}: {e:?}"))
}

pub struct Encoder {
    pub mft: IMFTransform,
    events: IMFMediaEventGenerator,
    need: u32,
    pending: VecDeque<IMFSample>,
    provides_samples: bool,
    out_size: u32,
    pub log: Vec<String>,
    /// Gewaehlte Steuerung: "VBR+MinQP" oder "VBR" (Encoder ohne MinQP)
    pub rc: &'static str,
    pub inputs: u32,
    pub outputs: u32,
}

impl Encoder {
    pub fn new(act: &IMFActivate, mgr: &IMFDXGIDeviceManager, s: &Settings) -> Result<Self> {
        let mut log = Vec::new();
        unsafe {
            let mft: IMFTransform = step(act.ActivateObject(), "ActivateObject")?;
            let attrs = step(mft.GetAttributes(), "GetAttributes")?;
            let is_async = attrs.GetUINT32(&MF_TRANSFORM_ASYNC).unwrap_or(0);
            log.push(format!("MFT asynchron={is_async}, D3D11-faehig={}", attrs.GetUINT32(&MF_SA_D3D11_AWARE).unwrap_or(0)));
            if is_async != 0 {
                step(attrs.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1), "ASYNC_UNLOCK")?;
            }
            step(mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, mgr.as_raw() as usize), "SET_D3D_MANAGER")?;

            // Codec-Einstellungen vor den Medientypen setzen (manche Encoder lesen sie nur dort).
            let api: ICodecAPI = step(mft.cast(), "ICodecAPI")?;
            let set = |name: &str, key: &GUID, val: VARIANT, log: &mut Vec<String>| -> bool {
                let supported = api.IsSupported(key).is_ok();
                let r = api.SetValue(key, &val);
                log.push(format!("ICodecAPI {name}: unterstuetzt={supported}, setzen={}", match &r { Ok(()) => "OK".to_string(), Err(e) => format!("FEHLER {:?}", e.code()) }));
                r.is_ok()
            };
            // Bitrate mit Deckel (PeakConstrainedVBR) und Untergrenze des QP: Ruhiges Bild bleibt bei
            // fester Qualitaet und kostet kaum etwas, starke Bewegung wird bei mean_bps gedeckelt.
            // Ohne MinQP verfeinert der Encoder ruhiges Bild, bis der Rahmen voll ist (Messung 08.11.).
            set("RateControlMode=PeakConstrainedVBR", &CODECAPI_AVEncCommonRateControlMode, var_u32(eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32), &mut log);
            set("MeanBitRate", &CODECAPI_AVEncCommonMeanBitRate, var_u32(s.mean_bps), &mut log);
            set("MaxBitRate", &CODECAPI_AVEncCommonMaxBitRate, var_u32(s.peak_bps), &mut log);
            let mut rc = "VBR";
            let mut readback: Vec<(&str, GUID)> = vec![
                ("RateControlMode", CODECAPI_AVEncCommonRateControlMode),
                ("MeanBitRate", CODECAPI_AVEncCommonMeanBitRate),
                ("MaxBitRate", CODECAPI_AVEncCommonMaxBitRate),
            ];
            if let Some(v) = s.min_qp {
                if set("MinQP", &CODECAPI_AVEncVideoMinQP, var_u32(v), &mut log) {
                    rc = "VBR+MinQP";
                    readback.push(("MinQP", CODECAPI_AVEncVideoMinQP));
                }
            }
            set("GOPSize", &CODECAPI_AVEncMPVGOPSize, var_u32(s.gop), &mut log);
            set("DefaultBPictureCount", &CODECAPI_AVEncMPVDefaultBPictureCount, var_u32(s.bframes), &mut log);
            set("H264CABACEnable", &CODECAPI_AVEncH264CABACEnable, var_bool(s.cabac), &mut log);
            readback.push(("GOPSize", CODECAPI_AVEncMPVGOPSize));
            readback.push(("H264CABACEnable", CODECAPI_AVEncH264CABACEnable));

            let out = video_type(&MFVideoFormat_H264, s, true)?;
            step(mft.SetOutputType(0, &out, 0), "SetOutputType")?;
            let inp = video_type(&MFVideoFormat_NV12, s, false)?;
            step(mft.SetInputType(0, &inp, 0), "SetInputType")?;

            for (name, key) in readback.iter() {
                match api.GetValue(key) {
                    Ok(v) => log.push(format!("ICodecAPI {name}: gelesen={}", var_show(&v))),
                    Err(e) => log.push(format!("ICodecAPI {name}: lesen FEHLER {:?}", e.code())),
                }
            }

            let info = step(mft.GetOutputStreamInfo(0), "GetOutputStreamInfo")?;
            let provides_samples = info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0 as u32) != 0;
            step(mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0), "BEGIN_STREAMING")?;
            step(mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0), "START_OF_STREAM")?;
            let events: IMFMediaEventGenerator = step(mft.cast(), "IMFMediaEventGenerator")?;
            Ok(Encoder { mft, events, need: 0, pending: VecDeque::new(), provides_samples, out_size: info.cbSize, log, rc, inputs: 0, outputs: 0 })
        }
    }

    pub fn push(&mut self, s: IMFSample) {
        self.pending.push_back(s);
    }

    pub fn pending(&self) -> usize {
        self.pending.len()
    }

    fn feed(&mut self) -> Result<()> {
        while self.need > 0 {
            let Some(s) = self.pending.pop_front() else { break };
            unsafe { self.mft.ProcessInput(0, &s, 0).inspect_err(|e| eprintln!("ProcessInput: {e:?}"))? };
            self.need -= 1;
            self.inputs += 1;
        }
        Ok(())
    }

    fn pull<F: FnMut(&IMFTransform, IMFSample) -> Result<()>>(&mut self, sink: &mut F) -> Result<()> {
        unsafe {
            let mut alloc = None;
            if !self.provides_samples {
                let s = MFCreateSample()?;
                s.AddBuffer(&MFCreateMemoryBuffer(self.out_size.max(1 << 20))?)?;
                alloc = Some(s);
            }
            let mut buf = [MFT_OUTPUT_DATA_BUFFER { dwStreamID: 0, pSample: ManuallyDrop::new(alloc), dwStatus: 0, pEvents: ManuallyDrop::new(None) }];
            let mut status = 0u32;
            let r = self.mft.ProcessOutput(0, &mut buf, &mut status);
            let sample = ManuallyDrop::into_inner(std::mem::replace(&mut buf[0].pSample, ManuallyDrop::new(None)));
            drop(ManuallyDrop::into_inner(std::mem::replace(&mut buf[0].pEvents, ManuallyDrop::new(None))));
            match r {
                Ok(()) => {
                    if let Some(s) = sample {
                        self.outputs += 1;
                        sink(&self.mft, s)?;
                    }
                    Ok(())
                }
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    let t = self.mft.GetOutputAvailableType(0, 0)?;
                    self.mft.SetOutputType(0, &t, 0)?;
                    self.log.push("Stream-Change vom Encoder, Ausgabetyp neu gesetzt".into());
                    self.pull(sink)
                }
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => Ok(()),
                Err(e) => {
                    eprintln!("ProcessOutput: {e:?}");
                    Err(e)
                }
            }
        }
    }

    /// Ereignisse abarbeiten. Ohne `block` nur, was gerade anliegt. Gibt true bei DrainComplete.
    pub fn pump<F: FnMut(&IMFTransform, IMFSample) -> Result<()>>(&mut self, block: bool, sink: &mut F) -> Result<bool> {
        loop {
            let flags = if block { MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0) } else { MF_EVENT_FLAG_NO_WAIT };
            let ev = match unsafe { self.events.GetEvent(flags) } {
                Ok(e) => e,
                Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => break,
                Err(e) => return Err(e),
            };
            let t = unsafe { ev.GetType()? } as i32;
            if t == METransformNeedInput.0 {
                self.need += 1;
            } else if t == METransformHaveOutput.0 {
                self.pull(sink)?;
            } else if t == METransformDrainComplete.0 {
                return Ok(true);
            }
            self.feed()?;
            if block {
                break;
            }
        }
        self.feed()?;
        Ok(false)
    }

    pub fn finish<F: FnMut(&IMFTransform, IMFSample) -> Result<()>>(&mut self, sink: &mut F) -> Result<()> {
        while !self.pending.is_empty() {
            self.pump(true, sink)?;
        }
        unsafe {
            self.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)?;
            self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)?;
        }
        while !self.pump(true, sink)? {}
        unsafe {
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
        }
        Ok(())
    }
}

/// Probe aus einer D3D11-Textur (NV12) fuer den Encoder.
pub fn sample_from_texture(tex: &windows::Win32::Graphics::Direct3D11::ID3D11Texture2D, time: i64, dur: i64) -> Result<IMFSample> {
    unsafe {
        let buf = MFCreateDXGISurfaceBuffer(&windows::Win32::Graphics::Direct3D11::ID3D11Texture2D::IID, tex, 0, false)?;
        let b2: IMF2DBuffer = buf.cast()?;
        buf.SetCurrentLength(b2.GetContiguousLength()?)?;
        let s = MFCreateSample()?;
        s.AddBuffer(&buf)?;
        s.SetSampleTime(time)?;
        s.SetSampleDuration(dur)?;
        Ok(s)
    }
}

pub fn pcm_type(rate: u32, ch: u32) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, ch)?;
        t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, ch * 2)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, rate * ch * 2)?;
        t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        Ok(t)
    }
}

pub fn aac_type(rate: u32, ch: u32, bytes_per_s: u32) -> Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, rate)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, ch)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_per_s)?;
        t.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29)?;
        Ok(t)
    }
}

pub struct Mp4Writer {
    pub sw: IMFSinkWriter,
    bs: Option<IMFByteStream>,
    pub video: u32,
    pub audio: Option<u32>,
}

impl Mp4Writer {
    /// `audio` = (Rate, Kanaele): PCM rein, AAC-LC 128 kbit/s raus.
    /// `own_stream`: Dateistrom selbst mit Lese- und Schreibrecht oeffnen. Der Sink Writer oeffnet die Datei
    /// sonst nur zum Schreiben, und das Umsortieren fuer faststart scheitert beim Finalize mit E_ACCESSDENIED.
    pub fn create(path: &Path, video: &IMFMediaType, audio: Option<(u32, u32)>, faststart: bool, own_stream: bool) -> Result<Self> {
        unsafe {
            let _ = std::fs::remove_file(path);
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 4)?;
            let attrs = attrs.unwrap();
            attrs.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
            attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            if faststart {
                attrs.SetUINT32(&MF_MPEG4SINK_MOOV_BEFORE_MDAT, 1)?;
            }
            let bs = if own_stream {
                Some(MFCreateFile(MF_ACCESSMODE_READWRITE, MF_OPENMODE_DELETE_IF_EXIST, MF_FILEFLAGS_NONE, &HSTRING::from(path.as_os_str()))?)
            } else {
                None
            };
            let sw = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), bs.as_ref(), &attrs)?;
            let v = sw.AddStream(video)?;
            sw.SetInputMediaType(v, video, None)?;
            let a = match audio {
                Some((rate, ch)) => {
                    let idx = sw.AddStream(&aac_type(rate, ch, 16_000)?)?;
                    sw.SetInputMediaType(idx, &pcm_type(rate, ch)?, None)?;
                    Some(idx)
                }
                None => None,
            };
            sw.BeginWriting()?;
            Ok(Mp4Writer { sw, bs, video: v, audio: a })
        }
    }

    pub fn write_video(&self, s: &IMFSample) -> Result<()> {
        unsafe { self.sw.WriteSample(self.video, s) }
    }

    /// 16-Bit-PCM (verschraenkt) ab Position `pos_frames` schreiben.
    pub fn write_pcm(&self, pcm: &[i16], ch: u32, rate: u32, pos_frames: u64) -> Result<()> {
        unsafe { self.sw.WriteSample(self.audio.unwrap(), &pcm_sample(pcm, ch, rate, pos_frames)?) }
    }

    pub fn finish(self) -> Result<()> {
        unsafe {
            let r = self.sw.Finalize();
            drop(self.sw);
            if let Some(bs) = self.bs {
                let _ = bs.Close();
            }
            r
        }
    }
}

/// Probe aus 16-Bit-PCM (verschraenkt), Zeit aus der Position in Frames.
fn pcm_sample(pcm: &[i16], ch: u32, rate: u32, pos_frames: u64) -> Result<IMFSample> {
    unsafe {
        let bytes = pcm.len() * 2;
        let buf = MFCreateMemoryBuffer(bytes as u32)?;
        let mut p = std::ptr::null_mut();
        buf.Lock(&mut p, None, None)?;
        std::ptr::copy_nonoverlapping(pcm.as_ptr() as *const u8, p, bytes);
        buf.Unlock()?;
        buf.SetCurrentLength(bytes as u32)?;
        let s = MFCreateSample()?;
        s.AddBuffer(&buf)?;
        let frames = (pcm.len() / ch as usize) as u64;
        s.SetSampleTime((pos_frames as i128 * 10_000_000 / rate as i128) as i64)?;
        s.SetSampleDuration((frames as i128 * 10_000_000 / rate as i128) as i64)?;
        Ok(s)
    }
}

/// Nur Ton: PCM rein, AAC-LC raus, MP4-Behaelter (.m4a). Wird waehrend der Aufnahme fortlaufend
/// beschrieben, damit auch lange Aufnahmen kaum Speicher brauchen.
pub struct M4aWriter {
    sw: IMFSinkWriter,
    idx: u32,
    rate: u32,
    ch: u32,
    pos: u64,
}

impl M4aWriter {
    pub fn create(path: &Path, rate: u32, ch: u32, bytes_per_s: u32) -> Result<Self> {
        unsafe {
            let _ = std::fs::remove_file(path);
            let mut attrs: Option<IMFAttributes> = None;
            MFCreateAttributes(&mut attrs, 2)?;
            let attrs = attrs.unwrap();
            attrs.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
            attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
            let sw = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None, &attrs)?;
            let idx = sw.AddStream(&aac_type(rate, ch, bytes_per_s)?)?;
            sw.SetInputMediaType(idx, &pcm_type(rate, ch)?, None)?;
            sw.BeginWriting()?;
            Ok(M4aWriter { sw, idx, rate, ch, pos: 0 })
        }
    }

    /// Naechstes Stueck anhaengen (lueckenlos hinter das vorige).
    pub fn write(&mut self, pcm: &[i16]) -> Result<()> {
        let chunk = (self.rate / 10) as usize * self.ch as usize; // 100 ms
        for part in pcm.chunks(chunk.max(2)) {
            unsafe { self.sw.WriteSample(self.idx, &pcm_sample(part, self.ch, self.rate, self.pos)?)? };
            self.pos += (part.len() / self.ch as usize) as u64;
        }
        Ok(())
    }

    pub fn frames(&self) -> u64 {
        self.pos
    }

    pub fn finish(self) -> Result<()> {
        unsafe { self.sw.Finalize() }
    }
}

/// Fertiges Video (nur Bild) mit einer PCM-Spur zusammenlegen. Das Bild wird nicht neu
/// kodiert (Source Reader liefert die H.264-Proben, Sink Writer reicht sie durch).
pub fn mux_with_pcm(video_mp4: &Path, pcm: &[i16], rate: u32, ch: u32, out: &Path, fs_attr: bool, own_stream: bool) -> Result<(u32, u64)> {
    const FIRST_VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    const ALL: u32 = MF_SOURCE_READER_ALL_STREAMS.0 as u32;
    unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(video_mp4.as_os_str()), None)?;
        reader.SetStreamSelection(ALL, false)?;
        reader.SetStreamSelection(FIRST_VIDEO, true)?;
        let vt = reader.GetNativeMediaType(FIRST_VIDEO, 0)?;
        reader.SetCurrentMediaType(FIRST_VIDEO, None, &vt)?;
        let w = Mp4Writer::create(out, &vt, if pcm.is_empty() { None } else { Some((rate, ch)) }, fs_attr, own_stream)?;
        let chunk = (rate / 10) as usize * ch as usize; // 100 ms
        let total_frames = (pcm.len() / ch as usize) as u64;
        let mut apos: u64 = 0;
        let mut nvideo = 0u32;
        let write_audio_until = |apos: &mut u64, until_100ns: i64| -> Result<()> {
            let until = ((until_100ns.max(0) as i128 * rate as i128) / 10_000_000) as u64;
            while *apos < until.min(total_frames) {
                let start = (*apos as usize) * ch as usize;
                let end = (start + chunk).min(pcm.len());
                w.write_pcm(&pcm[start..end], ch, rate, *apos)?;
                *apos += ((end - start) / ch as usize) as u64;
            }
            Ok(())
        };
        loop {
            let mut flags = 0u32;
            let mut ts = 0i64;
            let mut sample: Option<IMFSample> = None;
            reader.ReadSample(FIRST_VIDEO, 0, None, Some(&mut flags), Some(&mut ts), Some(&mut sample))?;
            if let Some(s) = sample {
                if !pcm.is_empty() {
                    write_audio_until(&mut apos, ts + 5_000_000)?;
                }
                w.write_video(&s)?;
                nvideo += 1;
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
        }
        if !pcm.is_empty() {
            write_audio_until(&mut apos, i64::MAX / 2)?;
        }
        w.finish()?;
        Ok((nvideo, apos))
    }
}

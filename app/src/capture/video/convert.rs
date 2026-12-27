//! BGRA (Bildschirm) -> NV12 (Encoder) auf der GPU, mit Verkleinerung, per ID3D11VideoProcessor.
//! Farbraum: Eingang sRGB voll (0-255), Ausgang BT.709 eingeschraenkt (16-235).
//! Verkleinern um den Faktor 2 oder mehr: erst per Mipmaps sauber halbieren (gemittelt), dann den
//! Rest (< 2) per Video Processor. Der Video Processor allein tastet dort nur an; das flimmert und
//! verdoppelt die Datei (Messung 08.11.: 3840 -> 1280 mit 12,9 statt 6,5 MB/min).

use windows::core::{Interface, Result};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;

pub struct Converter {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    vdev: ID3D11VideoDevice,
    vctx: ID3D11VideoContext,
    en: ID3D11VideoProcessorEnumerator,
    vp: ID3D11VideoProcessor,
    input_view: ID3D11VideoProcessorInputView,
    /// Zuschnitt-Textur (in_w x in_h, BGRA), in Ebene 0 wird das Bild kopiert
    pub input: ID3D11Texture2D,
    /// Gesetzt, wenn ueber Mipmaps verkleinert wird
    mips: Option<ID3D11ShaderResourceView>,
    /// Mip-Ebene, von der der Video Processor liest (0 = volle Groesse)
    pub mip: u32,
    pub out_w: u32,
    pub out_h: u32,
    pub colorspace_note: String,
}

/// Groesste Mip-Ebene, die noch mindestens so gross ist wie das Ziel.
fn mip_level(in_w: u32, in_h: u32, out_w: u32, out_h: u32) -> u32 {
    let mut k = 0;
    while (in_w >> (k + 1)) >= out_w && (in_h >> (k + 1)) >= out_h && k < 8 {
        k += 1;
    }
    k
}

fn new_input(dev: &ID3D11Device, w: u32, h: u32, levels: u32) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: levels,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: if levels > 1 { D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32 } else { 0 },
    };
    let mut t = None;
    unsafe { dev.CreateTexture2D(&desc, None, Some(&mut t))? };
    Ok(t.unwrap())
}

impl Converter {
    /// Legt die Zuschnitt-Textur (`input`, Groesse in_w x in_h) selbst an.
    pub fn new(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, in_w: u32, in_h: u32, out_w: u32, out_h: u32) -> Result<Self> {
        let k = mip_level(in_w, in_h, out_w, out_h);
        match Self::build(dev, ctx, in_w, in_h, out_w, out_h, k) {
            Ok(c) => Ok(c),
            // Kann der Video Processor nicht aus einer Mip-Ebene lesen: ohne Mipmaps wie bisher
            Err(e) if k > 0 => {
                super::super::util::log(&format!("Wandler: Mip-Ebene {k} nicht nutzbar ({e}), verkleinere direkt"));
                Self::build(dev, ctx, in_w, in_h, out_w, out_h, 0)
            }
            Err(e) => Err(e),
        }
    }

    fn build(dev: &ID3D11Device, ctx: &ID3D11DeviceContext, in_w: u32, in_h: u32, out_w: u32, out_h: u32, k: u32) -> Result<Self> {
        unsafe {
            let input = new_input(dev, in_w, in_h, k + 1)?;
            let mips = if k > 0 {
                let mut srv = None;
                dev.CreateShaderResourceView(&input, None, Some(&mut srv))?;
                srv
            } else {
                None
            };
            let (src_w, src_h) = ((in_w >> k).max(1), (in_h >> k).max(1));
            let vdev: ID3D11VideoDevice = dev.cast()?;
            let vctx: ID3D11VideoContext = ctx.cast()?;
            let desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: DXGI_RATIONAL { Numerator: 30, Denominator: 1 },
                InputWidth: src_w,
                InputHeight: src_h,
                OutputFrameRate: DXGI_RATIONAL { Numerator: 30, Denominator: 1 },
                OutputWidth: out_w,
                OutputHeight: out_h,
                Usage: D3D11_VIDEO_USAGE_OPTIMAL_QUALITY,
            };
            let en = vdev.CreateVideoProcessorEnumerator(&desc)?;
            let vp = vdev.CreateVideoProcessor(&en, 0)?;

            let ivd = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPIV { MipSlice: k, ArraySlice: 0 } },
            };
            let mut input_view = None;
            vdev.CreateVideoProcessorInputView(&input, &en, &ivd, Some(&mut input_view))?;

            vctx.VideoProcessorSetStreamFrameFormat(&vp, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            vctx.VideoProcessorSetStreamAutoProcessingMode(&vp, 0, false);
            let src = RECT { left: 0, top: 0, right: src_w as i32, bottom: src_h as i32 };
            let dst = RECT { left: 0, top: 0, right: out_w as i32, bottom: out_h as i32 };
            vctx.VideoProcessorSetStreamSourceRect(&vp, 0, true, Some(&src));
            vctx.VideoProcessorSetStreamDestRect(&vp, 0, true, Some(&dst));
            vctx.VideoProcessorSetOutputTargetRect(&vp, true, Some(&dst));

            let colorspace_note = match vctx.cast::<ID3D11VideoContext1>() {
                Ok(v1) => {
                    v1.VideoProcessorSetStreamColorSpace1(&vp, 0, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709);
                    v1.VideoProcessorSetOutputColorSpace1(&vp, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709);
                    "VideoContext1: RGB voll -> YCbCr BT.709 studio".to_string()
                }
                Err(_) => "VideoContext1 fehlt, Farbraum Standard".to_string(),
            };

            Ok(Converter { dev: dev.clone(), ctx: ctx.clone(), vdev, vctx, en, vp, input_view: input_view.unwrap(), input, mips, mip: k, out_w, out_h, colorspace_note })
        }
    }

    /// Wandelt den aktuellen Inhalt der Zuschnitt-Textur in eine neue NV12-Textur.
    pub fn convert(&self) -> Result<ID3D11Texture2D> {
        unsafe {
            if let Some(srv) = &self.mips {
                self.ctx.GenerateMips(srv);
            }
            let desc = D3D11_TEXTURE2D_DESC {
                Width: self.out_w,
                Height: self.out_h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
                CPUAccessFlags: 0,
                MiscFlags: 0,
            };
            let mut tex = None;
            self.dev.CreateTexture2D(&desc, None, Some(&mut tex))?;
            let tex = tex.unwrap();
            let ovd = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 } },
            };
            let mut ov = None;
            self.vdev.CreateVideoProcessorOutputView(&tex, &self.en, &ovd, Some(&mut ov))?;
            let stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: std::mem::ManuallyDrop::new(Some(self.input_view.clone())),
                ..Default::default()
            };
            let streams = [stream];
            let r = self.vctx.VideoProcessorBlt(&self.vp, ov.as_ref().unwrap(), 0, &streams);
            let [mut s] = streams;
            std::mem::ManuallyDrop::drop(&mut s.pInputSurface);
            r?;
            Ok(tex)
        }
    }
}

/// Zielgroesse: 1:1, wenn der Bereich in den Rahmen `max` (quer; hochkant getauscht) passt, sonst
/// einmal proportional verkleinert. Immer gerade Masse.
pub fn target_size(w: u32, h: u32, max: (u32, u32)) -> (u32, u32) {
    let (a, b) = (max.0.max(max.1) as f64, max.0.min(max.1) as f64);
    let (maxw, maxh) = if w >= h { (a, b) } else { (b, a) };
    let s = (maxw / w as f64).min(maxh / h as f64).min(1.0);
    let even = |v: f64| ((v.round() as u32) / 2 * 2).max(2);
    (even(w as f64 * s), even(h as f64 * s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_size_per_stufe() {
        // Testbereich: fast der ganze 4K-Monitor
        assert_eq!(target_size(3838, 1902, (3840, 2160)), (3838, 1902));
        assert_eq!(target_size(3838, 1902, (1920, 1080)), (1920, 950));
        assert_eq!(target_size(3838, 1902, (1280, 720)), (1280, 634));
        // hochkant: Rahmen wird getauscht
        assert_eq!(target_size(1000, 2000, (1920, 1080)), (960, 1920));
        // kleiner Bereich bleibt 1:1, ungerade Masse werden gerade
        assert_eq!(target_size(641, 361, (1280, 720)), (640, 360));
    }

    #[test]
    fn mip_ebene_nur_ab_faktor_zwei() {
        assert_eq!(mip_level(3838, 1902, 3838, 1902), 0);
        assert_eq!(mip_level(3838, 1902, 1920, 952), 0); // Faktor knapp unter 2
        assert_eq!(mip_level(3840, 1904, 1920, 952), 1); // genau 2
        assert_eq!(mip_level(3838, 1902, 1280, 634), 1); // Faktor 3: halbieren, Rest 1,5
        assert_eq!(mip_level(3840, 2160, 640, 360), 2); // Faktor 6: zweimal halbieren, Rest 1,5
    }
}

//! Screenshot: Standbild aller Monitore per GDI, Ausschnitt als PNG (WIC), Zwischenablage (PNG + DIB).

use std::path::Path;

use windows::core::{w, Result};
use windows::Win32::Foundation::{HANDLE, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER, STREAM_SEEK_END, STREAM_SEEK_SET};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_DIB;
use windows::Win32::UI::Shell::SHCreateMemStream;

/// Standbild: BGRA-Pixel (0x00RRGGBB als u32) des Rechtecks `r` in virtuellen Bildschirmkoordinaten.
pub struct Frozen {
    pub rect: RECT,
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

pub fn freeze(r: RECT) -> Frozen {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let mut px = vec![0u32; (w * h) as usize];
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let _ = BitBlt(mem, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY | CAPTUREBLT);
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB.0;
        GetDIBits(mem, bmp, 0, h as u32, Some(px.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
    }
    Frozen { rect: r, w, h, px }
}

impl Frozen {
    /// Ausschnitt in virtuellen Koordinaten als dichte Zeilen.
    pub fn crop(&self, r: RECT) -> (u32, u32, Vec<u32>) {
        let (x0, y0) = (r.left - self.rect.left, r.top - self.rect.top);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let mut out = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            let s = ((y0 + y) * self.w + x0) as usize;
            out.extend_from_slice(&self.px[s..s + w as usize]);
        }
        (w as u32, h as u32, out)
    }
}

/// PNG im Speicher (24 Bit, ohne Alpha).
pub fn png(w: u32, h: u32, px: &[u32]) -> Result<Vec<u8>> {
    let stride = ((w * 3 + 3) / 4) * 4;
    let mut rows = vec![0u8; (stride * h) as usize];
    for y in 0..h as usize {
        for x in 0..w as usize {
            let p = px[y * w as usize + x];
            let i = y * stride as usize + x * 3;
            rows[i] = p as u8;
            rows[i + 1] = (p >> 8) as u8;
            rows[i + 2] = (p >> 16) as u8;
        }
    }
    png_schreiben(w, h, GUID_WICPixelFormat24bppBGR, stride, &rows)
}

/// PNG im Speicher mit Transparenz (32 Bit). `px` als 0xAARRGGBB, Farbe nicht mit der Deckung
/// vormultipliziert. Nur fuer die Freisteller (VICA_FREISTELLER).
pub fn png_rgba(w: u32, h: u32, px: &[u32]) -> Result<Vec<u8>> {
    let rows: Vec<u8> = px.iter().flat_map(|p| p.to_le_bytes()).collect();
    png_schreiben(w, h, GUID_WICPixelFormat32bppBGRA, w * 4, &rows)
}

fn png_schreiben(w: u32, h: u32, format: windows::core::GUID, stride: u32, rows: &[u8]) -> Result<Vec<u8>> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = SHCreateMemStream(None).ok_or_else(|| windows::core::Error::from_win32())?;
        let enc = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        let mut props = None;
        enc.CreateNewFrame(&mut frame, &mut props)?;
        let frame = frame.unwrap();
        frame.Initialize(props.as_ref())?;
        frame.SetSize(w, h)?;
        let mut fmt = format;
        frame.SetPixelFormat(&mut fmt)?;
        frame.WritePixels(h, stride, rows)?;
        frame.Commit()?;
        enc.Commit()?;
        let mut end = 0u64;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut end))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut out = vec![0u8; end as usize];
        let mut read = 0u32;
        stream.Read(out.as_mut_ptr() as _, end as u32, Some(&mut read)).ok()?;
        out.truncate(read as usize);
        Ok(out)
    }
}

fn global_with(bytes: &[u8]) -> Result<HANDLE> {
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        let p = GlobalLock(h) as *mut u8;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        let _ = GlobalUnlock(h);
        Ok(HANDLE(h.0))
    }
}

/// Bild in die Zwischenablage: Format "PNG" (fuer Browser, Office, WhatsApp) und CF_DIB.
pub fn to_clipboard(w: u32, h: u32, px: &[u32], png_bytes: &[u8]) -> Result<()> {
    let mut dib = Vec::with_capacity(40 + px.len() * 4);
    let hdr = BITMAPINFOHEADER {
        biSize: 40,
        biWidth: w as i32,
        biHeight: h as i32, // von unten nach oben
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: w * h * 4,
        ..Default::default()
    };
    dib.extend_from_slice(unsafe { std::slice::from_raw_parts(&hdr as *const _ as *const u8, 40) });
    for y in (0..h as usize).rev() {
        for x in 0..w as usize {
            dib.extend_from_slice(&(px[y * w as usize + x] | 0xFF00_0000).to_le_bytes());
        }
    }
    unsafe {
        let mut opened = false;
        for _ in 0..10 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        if !opened {
            return Err(windows::core::Error::from_win32());
        }
        let r = (|| -> Result<()> {
            EmptyClipboard()?;
            let fmt_png = RegisterClipboardFormatW(w!("PNG"));
            SetClipboardData(fmt_png, Some(global_with(png_bytes)?))?;
            SetClipboardData(CF_DIB.0 as u32, Some(global_with(&dib)?))?;
            Ok(())
        })();
        let _ = CloseClipboard();
        r
    }
}

pub fn save(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("png.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

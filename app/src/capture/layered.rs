//! Native Overlay-Fenster: geschichtetes Fenster mit eigenem 32-Bit-Puffer (vormultipliziertes Alpha),
//! gezeigt per UpdateLayeredWindowIndirect, nur der geaenderte Ausschnitt. Alle Fenster sind per
//! WDA_EXCLUDEFROMCAPTURE aus jeder Aufnahme ausgeschlossen.
//! Dazu einfache Zeichenhilfen: Flaechen, Rahmen, abgerundete Pillen, Text (GDI, Graustufen-Kantenglaettung).

use std::sync::OnceLock;

use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, POINT, RECT, SIZE, WPARAM, LPARAM, LRESULT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("VicaOverlay");

/// Farbe als (R, G, B, A) -> vormultipliziertes 0xAARRGGBB.
pub const fn pm(r: u8, g: u8, b: u8, a: u8) -> u32 {
    let a32 = a as u32;
    let r = r as u32 * a32 / 255;
    let g = g as u32 * a32 / 255;
    let b = b as u32 * a32 / 255;
    (a32 << 24) | (r << 16) | (g << 8) | b
}

// Farben aus dem Overlay-Master (packages/tokens/overlay.css)
pub const CORE: (u8, u8, u8) = (0x17, 0x1d, 0x27);
pub const TEXT: (u8, u8, u8) = (0xf1, 0xf4, 0xf8);
pub const MUTED: (u8, u8, u8) = (0xa0, 0xaa, 0xb9);
pub const SELECTION: (u8, u8, u8) = (0xcd, 0xd9, 0xe9);
pub const SIGNAL: (u8, u8, u8) = (0xfe, 0x31, 0x04);
// Abdunkelung: Farbe aus dem Overlay-Master, dunkler als dort (.38 -> .55)
pub const DIM: u32 = pm(13, 20, 30, 140); // rgba(13,20,30,.55)

pub fn hinstance() -> HINSTANCE {
    unsafe { HINSTANCE(GetModuleHandleW(None).unwrap().0) }
}

pub fn register_class(proc_: WNDPROC) {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: proc_,
            hInstance: hinstance(),
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&wc);
    });
}

pub struct Layered {
    pub hwnd: HWND,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
}

impl Layered {
    /// `click_through`: Mausklicks gehen durch. `activatable`: darf Tastatur-Fokus bekommen.
    pub fn new(r: RECT, click_through: bool, activatable: bool, cursor_cross: bool) -> Result<Self> {
        let (w, h) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
        unsafe {
            let mut ex = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
            if !activatable {
                ex |= WS_EX_NOACTIVATE;
            }
            if click_through {
                ex |= WS_EX_TRANSPARENT;
            }
            let hwnd = CreateWindowExW(ex, CLASS, w!("VICA"), WS_POPUP, r.left, r.top, w, h, None, None, Some(hinstance()), None)?;
            // Nur fuer Bildschirmfotos der Optik im Test: VICA_SICHTBAR=1 laesst die Overlays aufnehmbar.
            if std::env::var_os("VICA_SICHTBAR").is_none() {
                let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            }
            let _ = cursor_cross; // Fadenkreuz setzt die Steuerung ueber WM_SETCURSOR
            let dc = CreateCompatibleDC(None);
            let mut bi = BITMAPINFO::default();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB.0;
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let old = SelectObject(dc, bmp.into());
            Ok(Layered { hwnd, x: r.left, y: r.top, w, h, dc, bmp, old, bits: bits as *mut u32 })
        }
    }

    pub fn px(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize) }
    }

    pub fn full(&self) -> RECT {
        RECT { left: 0, top: 0, right: self.w, bottom: self.h }
    }

    fn clip(&self, r: RECT) -> RECT {
        RECT { left: r.left.clamp(0, self.w), top: r.top.clamp(0, self.h), right: r.right.clamp(0, self.w), bottom: r.bottom.clamp(0, self.h) }
    }

    pub fn fill(&mut self, r: RECT, c: u32) {
        let r = self.clip(r);
        let w = self.w as usize;
        let px = self.px();
        for y in r.top..r.bottom {
            px[y as usize * w + r.left as usize..y as usize * w + r.right as usize].fill(c);
        }
    }

    /// Rahmen der Dicke `t` innerhalb von `r`.
    pub fn frame(&mut self, r: RECT, t: i32, c: u32) {
        self.fill(RECT { left: r.left, top: r.top, right: r.right, bottom: r.top + t }, c);
        self.fill(RECT { left: r.left, top: r.bottom - t, right: r.right, bottom: r.bottom }, c);
        self.fill(RECT { left: r.left, top: r.top + t, right: r.left + t, bottom: r.bottom - t }, c);
        self.fill(RECT { left: r.right - t, top: r.top + t, right: r.right, bottom: r.bottom - t }, c);
    }

    /// Deckende Pixel aus `src` (Zeilenbreite `stride`, Ausschnitt `sr`) nach (dx, dy) kopieren.
    pub fn blit(&mut self, src: &[u32], stride: usize, sr: RECT, dx: i32, dy: i32) {
        let w = self.w;
        let h = self.h;
        let px = self.px();
        for sy in sr.top..sr.bottom {
            let ty = dy + (sy - sr.top);
            if ty < 0 || ty >= h {
                continue;
            }
            for sx in sr.left..sr.right {
                let tx = dx + (sx - sr.left);
                if tx < 0 || tx >= w {
                    continue;
                }
                px[(ty * w + tx) as usize] = src[sy as usize * stride + sx as usize] | 0xFF00_0000;
            }
        }
    }

    /// Farbe `c` (vormultipliziert) mit Deckung `k` (0..=255) ueber das Pixel legen.
    #[inline]
    fn blend(dst: &mut u32, c: u32, k: u32) {
        if k == 0 {
            return;
        }
        let ca = (c >> 24) * k / 255;
        let inv = 255 - ca;
        let ch = |s: u32, sh: u32| ((((c >> sh) & 0xFF) * k / 255) + (((s >> sh) & 0xFF) * inv / 255)).min(255);
        let d = *dst;
        *dst = (ch(d, 24).max(ca) << 24) | (ch(d, 16) << 16) | (ch(d, 8) << 8) | ch(d, 0);
    }

    /// Abgerundetes Rechteck (Pille), weich gezeichnete Ecken.
    pub fn round_rect(&mut self, r: RECT, radius: f32, c: u32) {
        let cr = self.clip(r);
        let w = self.w as usize;
        let (l, t, rr, b) = (r.left as f32, r.top as f32, r.right as f32, r.bottom as f32);
        let rad = radius.min((rr - l) / 2.0).min((b - t) / 2.0);
        let px = self.px();
        for y in cr.top..cr.bottom {
            for x in cr.left..cr.right {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let cx = fx.clamp(l + rad, rr - rad);
                let cy = fy.clamp(t + rad, b - rad);
                let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
                let cov = (rad + 0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let i = y as usize * w + x as usize;
                    if cov >= 1.0 && (c >> 24) == 255 {
                        px[i] = c;
                    } else {
                        Self::blend(&mut px[i], c, (cov * 255.0) as u32);
                    }
                }
            }
        }
    }

    /// Text zeichnen, obere linke Ecke (x, y). Gibt die Breite zurueck.
    pub fn text(&mut self, x: i32, y: i32, s: &str, px_h: i32, bold: bool, rgb: (u8, u8, u8)) -> i32 {
        let (tw, th, mask) = text_mask(s, px_h, bold);
        let c = pm(rgb.0, rgb.1, rgb.2, 255);
        let (w, h) = (self.w, self.h);
        let px = self.px();
        for my in 0..th {
            let ty = y + my;
            if ty < 0 || ty >= h {
                continue;
            }
            for mx in 0..tw {
                let tx = x + mx;
                if tx < 0 || tx >= w {
                    continue;
                }
                let k = mask[(my * tw + mx) as usize] as u32;
                Self::blend(&mut px[(ty * w + tx) as usize], c, k);
            }
        }
        tw
    }

    /// Zeigt den Puffer (ganz oder nur `dirty`).
    pub fn present(&self, dirty: Option<RECT>) {
        unsafe {
            let pt_dst = POINT { x: self.x, y: self.y };
            let size = SIZE { cx: self.w, cy: self.h };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let d = dirty.map(|r| self.clip(r));
            let info = UPDATELAYEREDWINDOWINFO {
                cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                hdcDst: HDC::default(),
                pptDst: &pt_dst,
                psize: &size,
                hdcSrc: self.dc,
                pptSrc: &pt_src,
                crKey: COLORREF(0),
                pblend: &blend,
                dwFlags: ULW_ALPHA,
                prcDirty: d.as_ref().map(|r| r as *const RECT).unwrap_or(std::ptr::null()),
            };
            let _ = UpdateLayeredWindowIndirect(self.hwnd, &info);
        }
    }

    pub fn show(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

impl Drop for Layered {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

fn font(px_h: i32, bold: bool) -> HFONT {
    unsafe {
        CreateFontW(-px_h, 0, 0, 0, if bold { 600 } else { 400 }, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Segoe UI"))
    }
}

/// Textgroesse in Pixeln.
pub fn measure(s: &str, px_h: i32, bold: bool) -> (i32, i32) {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let f = font(px_h, bold);
        let old = SelectObject(dc, f.into());
        let v: Vec<u16> = s.encode_utf16().collect();
        let mut sz = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &v, &mut sz);
        SelectObject(dc, old);
        let _ = DeleteObject(f.into());
        let _ = DeleteDC(dc);
        (sz.cx.max(1), sz.cy.max(1))
    }
}

/// Graustufen-Maske eines Texts (Deckung 0..=255).
pub fn text_mask(s: &str, px_h: i32, bold: bool) -> (i32, i32, Vec<u8>) {
    let (w, h) = measure(s, px_h, bold);
    unsafe {
        let dc = CreateCompatibleDC(None);
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB.0;
        let mut bits = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return (1, 1, vec![0]);
        };
        let old = SelectObject(dc, bmp.into());
        let f = font(px_h, bold);
        let oldf = SelectObject(dc, f.into());
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00FF_FFFF));
        let v: Vec<u16> = s.encode_utf16().collect();
        let _ = TextOutW(dc, 0, 0, &v);
        let _ = GdiFlush();
        let src = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
        let mask = src.iter().map(|p| ((p >> 8) & 0xFF) as u8).collect();
        SelectObject(dc, oldf);
        let _ = DeleteObject(f.into());
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        (w, h, mask)
    }
}

pub fn def_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

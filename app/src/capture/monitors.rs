//! Monitore in physischen Pixeln (der Prozess ist Per-Monitor-V2-DPI-faehig).

use windows::core::BOOL;
use windows::Win32::Foundation::{LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, HDC, HMONITOR, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

#[derive(Clone, Copy, Debug)]
pub struct Monitor {
    pub handle: HMONITOR,
    pub rect: RECT,
    pub work: RECT,
    pub scale: f32,
}

impl Monitor {
    pub fn px(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }
}

pub fn all() -> Vec<Monitor> {
    unsafe extern "system" fn cb(h: HMONITOR, _dc: HDC, _r: *mut RECT, l: LPARAM) -> BOOL {
        let v = &mut *(l.0 as *mut Vec<HMONITOR>);
        v.push(h);
        true.into()
    }
    let mut hs: Vec<HMONITOR> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut hs as *mut _ as isize));
    }
    hs.into_iter().map(info).collect()
}

pub fn info(h: HMONITOR) -> Monitor {
    unsafe {
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(h, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        Monitor { handle: h, rect: mi.rcMonitor, work: mi.rcWork, scale: dx as f32 / 96.0 }
    }
}

pub fn primary() -> Monitor {
    unsafe { info(MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)) }
}

/// Umfassendes Rechteck aller Monitore (virtueller Bildschirm).
pub fn virtual_rect(ms: &[Monitor]) -> RECT {
    let mut r = ms[0].rect;
    for m in ms {
        r.left = r.left.min(m.rect.left);
        r.top = r.top.min(m.rect.top);
        r.right = r.right.max(m.rect.right);
        r.bottom = r.bottom.max(m.rect.bottom);
    }
    r
}

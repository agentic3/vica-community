//! Glas-Optik der Overlays (dist/overlay.css, .ov-glass und .ov-card)
//! ein Glasrahmen (6 px, unscharfer und entsaettigter Hintergrund, heller Rand, Lichtkante oben)
//! mit einer dunklen Karte darin. Dazu der rote Lichtschweif, der aussen herumlaeuft.
//! Alles in Software gezeichnet; der Hintergrund kommt per GDI von hinter dem eigenen Fenster
//! (eigene Fenster sind aus jeder Aufnahme ausgeschlossen, GDI sieht also, was dahinter liegt).

use windows::Win32::Foundation::RECT;

use super::layered::{self, pm, Layered};

// Farben aus overlay.css
pub const CORE: (u8, u8, u8) = (0x17, 0x1d, 0x27);
pub const CORE_TOP: (u8, u8, u8) = (0x1b, 0x23, 0x2f);
pub const TEXT: (u8, u8, u8) = (0xf1, 0xf4, 0xf8);
pub const MUTED: (u8, u8, u8) = (0xa0, 0xaa, 0xb9);
pub const SIGNAL: (u8, u8, u8) = (0xfe, 0x31, 0x04);
pub const SUCCESS: (u8, u8, u8) = (0xb8, 0xd5, 0xc6);
pub const RECORD: (u8, u8, u8) = (0xee, 0xb2, 0x9f);
pub const WARN: (u8, u8, u8) = (0xe2, 0xc9, 0xa4);
pub const BUTTON: (u8, u8, u8) = (0xdc, 0xe5, 0xf2);
pub const BUTTON_TEXT: (u8, u8, u8) = (0x20, 0x2b, 0x3c);
pub const BUTTON_HOVER: (u8, u8, u8) = (0xf2, 0xf6, 0xfd);
pub const TINT: (u8, u8, u8, f32) = (203, 217, 238, 0.04);
pub const CONTROL: (u8, u8, u8, f32) = (203, 217, 238, 0.13);
/// Rand eines gewaehlten Knopfs (--ov-focus) und Trennlinie (--ov-line)
pub const FOCUS: (u8, u8, u8, f32) = (183, 201, 230, 0.55);
pub const LINE: (u8, u8, u8, f32) = (223, 234, 247, 0.10);
pub const ORBIT_S: f64 = 5.2;
pub const PULSE_S: f64 = 2.6;

/// Rand um den Glasrahmen fuer Lichtschweif und Halo.
pub fn margin(s: f32) -> i32 {
    (12.0 * s).ceil() as i32
}

pub fn inflate(r: RECT, d: i32) -> RECT {
    RECT { left: r.left - d, top: r.top - d, right: r.right + d, bottom: r.bottom + d }
}

/// Abstand zum Rand eines abgerundeten Rechtecks (negativ = innen), Pixelmitte.
#[inline]
fn sdf(r: &RECT, rad: f32, x: i32, y: i32) -> f32 {
    let (cx, cy) = ((r.left + r.right) as f32 / 2.0, (r.top + r.bottom) as f32 / 2.0);
    let (hx, hy) = ((r.right - r.left) as f32 / 2.0, (r.bottom - r.top) as f32 / 2.0);
    let rad = rad.min(hx).min(hy);
    let qx = (x as f32 + 0.5 - cx).abs() - (hx - rad);
    let qy = (y as f32 + 0.5 - cy).abs() - (hy - rad);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - rad
}

#[inline]
fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

#[inline]
fn rgb(p: u32) -> [f32; 3] {
    [((p >> 16) & 0xFF) as f32, ((p >> 8) & 0xFF) as f32, (p & 0xFF) as f32]
}

#[inline]
fn pack(c: [f32; 3], a: f32) -> u32 {
    let a = a.clamp(0.0, 1.0);
    let ch = |v: f32| (v.clamp(0.0, 255.0) * a) as u32;
    ((a * 255.0) as u32) << 24 | ch(c[0]) << 16 | ch(c[1]) << 8 | ch(c[2])
}

/// Position auf einem CSS-Verlauf mit Winkel `deg` (0 = nach oben, im Uhrzeigersinn).
fn grad_t(r: &RECT, deg: f32, x: i32, y: i32) -> f32 {
    let a = deg.to_radians();
    let (dx, dy) = (a.sin(), -a.cos());
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    let len = (w * dx).abs() + (h * dy).abs();
    let (cx, cy) = ((r.left + r.right) as f32 / 2.0, (r.top + r.bottom) as f32 / 2.0);
    (((x as f32 + 0.5 - cx) * dx + (y as f32 + 0.5 - cy) * dy) / len + 0.5).clamp(0.0, 1.0)
}

/// Verlauf mit Stopps (Position, RGB, Alpha) auswerten.
fn stops(t: f32, s: &[(f32, [f32; 3], f32)]) -> ([f32; 3], f32) {
    if t <= s[0].0 {
        return (s[0].1, s[0].2);
    }
    for w in s.windows(2) {
        if t <= w[1].0 {
            let k = (t - w[0].0) / (w[1].0 - w[0].0).max(1e-6);
            return (mix(w[0].1, w[1].1, k), w[0].2 + (w[1].2 - w[0].2) * k);
        }
    }
    let l = s[s.len() - 1];
    (l.1, l.2)
}

/// Hintergrund hinter `r` (Bildschirmkoordinaten): holen, optional abdunkeln (Alpha 0..255 wie das
/// Auswahl-Overlay darunter), weichzeichnen wie blur(22px) und entsaettigen wie saturate(.65).
pub fn backdrop(r: RECT, dim_a: Option<u32>, s: f32) -> Vec<u32> {
    let fz = super::shot::freeze(r);
    let mut px = fz.px;
    let (w, h) = (fz.w as usize, fz.h as usize);
    if let Some(a) = dim_a {
        let inv = 255 - a;
        for p in px.iter_mut() {
            let ch = |v: u32, c: u32| (v * inv + c * a) / 255;
            *p = (ch((*p >> 16) & 0xFF, 13) << 16) | (ch((*p >> 8) & 0xFF, 20) << 8) | ch(*p & 0xFF, 30);
        }
    }
    let rad = ((22.0 * s) as usize).max(1);
    for _ in 0..3 {
        box_blur(&mut px, w, h, rad);
    }
    for p in px.iter_mut() {
        let c = rgb(*p);
        let g = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        let c = [g + (c[0] - g) * 0.65, g + (c[1] - g) * 0.65, g + (c[2] - g) * 0.65];
        *p = pack(c, 1.0);
    }
    px
}

/// Box-Weichzeichner, waagerecht und senkrecht, Raender gestreckt.
fn box_blur(px: &mut [u32], w: usize, h: usize, rad: usize) {
    if w == 0 || h == 0 {
        return;
    }
    let mut tmp = vec![0u32; px.len()];
    let pass = |src: &[u32], dst: &mut [u32], n: usize, lines: usize, at: &dyn Fn(usize, usize) -> usize| {
        let win = (2 * rad + 1) as u32;
        for l in 0..lines {
            let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
            let get = |i: isize| src[at(l, i.clamp(0, n as isize - 1) as usize)];
            for i in -(rad as isize)..=(rad as isize) {
                let p = get(i);
                r += (p >> 16) & 0xFF;
                g += (p >> 8) & 0xFF;
                b += p & 0xFF;
            }
            for i in 0..n {
                dst[at(l, i)] = ((r / win) << 16) | ((g / win) << 8) | (b / win);
                let add = get(i as isize + rad as isize + 1);
                let sub = get(i as isize - rad as isize);
                r = r + ((add >> 16) & 0xFF) - ((sub >> 16) & 0xFF);
                g = g + ((add >> 8) & 0xFF) - ((sub >> 8) & 0xFF);
                b = b + (add & 0xFF) - (sub & 0xFF);
            }
        }
    };
    pass(px, &mut tmp, w, h, &|l, i| l * w + i);
    pass(&tmp, px, h, w, &|l, i| i * w + l);
}

/// Glasrahmen und Karte zeichnen (Fensterkoordinaten). `back` ist der Hintergrund in Fenstergroesse.
/// Gibt das Rechteck der Karte zurueck.
pub fn panel(win: &mut Layered, outer: RECT, s: f32, back: &[u32]) -> RECT {
    let frame_r = 17.0 * s;
    let card_r = 10.0 * s;
    let bw = s.round().max(1.0);
    let pad = (6.0 * s).round() as i32 + bw as i32;
    let card = inflate(outer, -pad);
    let frame_stops = [
        (0.0, [245.0, 250.0, 255.0], 0.28),
        (0.38, [214.0, 228.0, 245.0], 0.10),
        (0.70, [18.0, 26.0, 38.0], 0.11),
        (1.0, [223.0, 236.0, 255.0], 0.19),
    ];
    let c_top = [CORE_TOP.0 as f32, CORE_TOP.1 as f32, CORE_TOP.2 as f32];
    let c_core = [CORE.0 as f32, CORE.1 as f32, CORE.2 as f32];
    let card_stops = [(0.0, c_top, 1.0), (0.6, c_core, 1.0), (1.0, c_core, 1.0)];
    let white = [255.0, 255.0, 255.0];
    let w = win.w;
    let wh = win.h;
    let px = win.px();
    for y in outer.top.max(0)..outer.bottom.min(wh) {
        for x in outer.left.max(0)..outer.right.min(w) {
            let d = sdf(&outer, frame_r, x, y);
            if d >= 0.5 {
                continue;
            }
            let i = (y * w + x) as usize;
            // Glas: Hintergrund, Rahmenverlauf darueber
            let (gc, ga) = stops(grad_t(&outer, 132.0, x, y), &frame_stops);
            let mut c = mix(rgb(back[i]), gc, ga);
            // Lichtkante oben, Schatten unten (inset box-shadow)
            if y - outer.top < bw as i32 * 2 && y - outer.top >= bw as i32 && d < -bw {
                c = mix(c, white, 0.48);
            }
            if outer.bottom - y <= bw as i32 * 2 && outer.bottom - y > bw as i32 && d < -bw {
                c = mix(c, white, 0.06);
            }
            // Rand 1 px rgba(255,255,255,.29)
            if d > -bw {
                c = mix(c, white, 0.29 * (d + bw).clamp(0.0, 1.0));
            }
            // Karte
            let dc = sdf(&card, card_r, x, y);
            if dc < 0.5 {
                let (kc, _) = stops(grad_t(&card, 135.0, x, y), &card_stops);
                let mut k = kc;
                if y - card.top < bw as i32 * 2 && y - card.top >= bw as i32 && dc < -bw {
                    k = mix(k, white, 0.045);
                }
                if dc > -bw {
                    k = mix(k, [5.0, 12.0, 22.0], 0.75 * (dc + bw).clamp(0.0, 1.0));
                }
                c = mix(c, k, (0.5 - dc).clamp(0.0, 1.0));
            }
            px[i] = pack(c, (0.5 - d).clamp(0.0, 1.0));
        }
    }
    card
}

/// Roter Lichtschweif aussen um den Glasrahmen (wie .ov-glass::before und ::after), Phase `t` in Sekunden.
pub fn trail(win: &mut Layered, outer: RECT, s: f32, t: f64) {
    let frame_r = 17.0 * s;
    let rot = (t / ORBIT_S * 360.0) % 360.0;
    let wave = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * t / PULSE_S).cos();
    let pulse = (0.48 + 0.52 * wave) as f32;
    let halo = (0.14 + 0.38 * wave) as f32;
    let sig = [SIGNAL.0 as f32, SIGNAL.1 as f32, SIGNAL.2 as f32];
    let hot = mix(sig, [255.0, 255.0, 255.0], 0.12);
    // Stopps des Kegelverlaufs (Grad, Farbe, Deckung)
    let cs: [(f32, [f32; 3], f32); 8] = [
        (0.0, sig, 0.0),
        (200.0, sig, 0.0),
        (230.0, sig, 0.08),
        (270.0, sig, 0.45),
        (300.0, sig, 1.0),
        (312.0, hot, 1.0),
        (328.0, sig, 0.35),
        (344.0, sig, 0.0),
    ];
    let (cx, cy) = ((outer.left + outer.right) as f32 / 2.0, (outer.top + outer.bottom) as f32 / 2.0);
    let (a0, a1) = (1.0 * s, 3.0 * s); // Ring ::after
    let (b0, b1, blur) = (1.0 * s, 7.0 * s, 4.0 * s); // Ring ::before, weich
    let reach = (b1 + blur).ceil() as i32;
    let area = inflate(outer, reach);
    let w = win.w;
    let h = win.h;
    let px = win.px();
    for y in area.top.max(0)..area.bottom.min(h) {
        for x in area.left.max(0)..area.right.min(w) {
            let d = sdf(&outer, frame_r, x, y);
            if d < 0.5 || d > b1 + blur {
                continue;
            }
            // Ring ::after: scharf, Deckung .85 * Puls
            let ka = if d >= a0 && d <= a1 { 1.0 } else { (1.0 - (d - a1).max(a0 - d)).clamp(0.0, 1.0) } * 0.85 * pulse;
            // Ring ::before: weich, Deckung .32 * Halo
            let out = if d < b0 { b0 - d } else if d > b1 { d - b1 } else { 0.0 };
            let kb = (-(out / blur).powi(2) * 2.0).exp() * 0.32 * halo;
            let k = ka.max(kb);
            if k <= 0.003 {
                continue;
            }
            let ang = ((x as f32 + 0.5 - cx).atan2(-(y as f32 + 0.5 - cy)).to_degrees() + 360.0) % 360.0;
            let phi = ((ang as f64 - rot + 720.0) % 360.0) as f32;
            let (c, a) = stops(phi, &cs);
            let alpha = a * k;
            if alpha <= 0.003 {
                continue;
            }
            let i = (y * w + x) as usize;
            let src = pack(c, alpha);
            let inv = 1.0 - alpha;
            let d0 = px[i];
            let ch = |sh: u32| ((((src >> sh) & 0xFF) as f32) + (((d0 >> sh) & 0xFF) as f32) * inv).min(255.0) as u32;
            px[i] = (ch(24) << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0);
        }
    }
}

/// Halbtransparente Flaeche oder Rand auf der Karte (Farbe mit Deckung).
pub fn tint_round(win: &mut Layered, r: RECT, rad: f32, c: (u8, u8, u8, f32), border: Option<(u8, u8, u8, f32)>, s: f32) {
    let bw = s.round().max(1.0);
    let w = win.w;
    let h = win.h;
    let px = win.px();
    for y in r.top.max(0)..r.bottom.min(h) {
        for x in r.left.max(0)..r.right.min(w) {
            let d = sdf(&r, rad, x, y);
            if d >= 0.5 {
                continue;
            }
            let i = (y * w + x) as usize;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            let mut base = rgb(px[i]);
            base = mix(base, [c.0 as f32, c.1 as f32, c.2 as f32], c.3 * cov);
            if let Some(b) = border {
                if d > -bw {
                    base = mix(base, [b.0 as f32, b.1 as f32, b.2 as f32], b.3 * cov);
                }
            }
            px[i] = pack(base, ((px[i] >> 24) & 0xFF) as f32 / 255.0);
        }
    }
}

pub enum Btn {
    Primary,
    Action,
    Quiet,
}

/// Knopf wie .ov-action / .ov-primary / .ov-quiet. Gibt die Breite zurueck.
pub fn button_width(label: &str, icon: bool, s: f32) -> i32 {
    let (tw, _) = layered::measure(label, (11.5 * s) as i32, false);
    tw + (20.0 * s) as i32 + if icon { (21.0 * s) as i32 } else { 0 }
}

pub fn button(win: &mut Layered, r: RECT, kind: Btn, label: &str, icon: Option<Icon>, s: f32) {
    let rad = 6.0 * s;
    let fg = match kind {
        Btn::Primary => {
            win.round_rect(r, rad, pm(BUTTON.0, BUTTON.1, BUTTON.2, 255));
            BUTTON_TEXT
        }
        Btn::Action => {
            tint_round(win, r, rad, TINT, Some(CONTROL), s);
            BUTTON
        }
        Btn::Quiet => MUTED,
    };
    let fs = (11.5 * s) as i32;
    let (tw, th) = layered::measure(label, fs, false);
    let iw = if icon.is_some() { (21.0 * s) as i32 } else { 0 };
    let x0 = (r.left + r.right - tw - iw) / 2;
    if let Some(ic) = icon {
        let sz = 14.0 * s;
        draw_icon(win, x0 as f32 + sz / 2.0, (r.top + r.bottom) as f32 / 2.0, sz, ic, fg, s);
    }
    win.text(x0 + iw, (r.top + r.bottom - th) / 2, label, fs, false, fg);
}

#[derive(Clone, Copy)]
pub enum Icon {
    Stop,
    Close,
    Scan,
    Video,
    Check,
    // Markieren (Pfade aus dem Klick-Dummy, 24er Raster)
    Pencil,
    Pen,
    Line,
    Rect,
    Arrow,
    Text,
    Redact,
    Undo,
}

/// Linie mit weichen Kanten.
pub fn line(win: &mut Layered, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: (u8, u8, u8)) {
    let col = pm(c.0, c.1, c.2, 255);
    let (minx, maxx) = ((x0.min(x1) - width).floor() as i32, (x0.max(x1) + width).ceil() as i32);
    let (miny, maxy) = ((y0.min(y1) - width).floor() as i32, (y0.max(y1) + width).ceil() as i32);
    let (dx, dy) = (x1 - x0, y1 - y0);
    let len2 = (dx * dx + dy * dy).max(1e-6);
    let w = win.w;
    let h = win.h;
    let px = win.px();
    for y in miny.max(0)..maxy.min(h) {
        for x in minx.max(0)..maxx.min(w) {
            let (pxf, pyf) = (x as f32 + 0.5, y as f32 + 0.5);
            let t = (((pxf - x0) * dx + (pyf - y0) * dy) / len2).clamp(0.0, 1.0);
            let (qx, qy) = (x0 + t * dx - pxf, y0 + t * dy - pyf);
            let d = (qx * qx + qy * qy).sqrt();
            let cov = (width / 2.0 + 0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                let i = (y * w + x) as usize;
                let k = (cov * 255.0) as u32;
                let ca = (col >> 24) * k / 255;
                let inv = 255 - ca;
                let d0 = px[i];
                let ch = |sh: u32| ((((col >> sh) & 0xFF) * k / 255) + (((d0 >> sh) & 0xFF) * inv / 255)).min(255);
                px[i] = (ch(24) << 24) | (ch(16) << 16) | (ch(8) << 8) | ch(0);
            }
        }
    }
}

/// Symbole nach den SVG-Pfaden in overlay.js (24er Raster), Strich 1,5.
pub fn draw_icon(win: &mut Layered, cx: f32, cy: f32, size: f32, icon: Icon, c: (u8, u8, u8), s: f32) {
    let u = size / 24.0;
    let p = |x: f32, y: f32| (cx + (x - 12.0) * u, cy + (y - 12.0) * u);
    let sw = (1.5 * u).max(1.2 * s.min(1.5));
    let seg = |a: (f32, f32), b: (f32, f32), win: &mut Layered| line(win, a.0, a.1, b.0, b.1, sw, c);
    let poly = |pts: &[(f32, f32)], win: &mut Layered| {
        for w in pts.windows(2) {
            seg(p(w[0].0, w[0].1), p(w[1].0, w[1].1), win);
        }
    };
    match icon {
        Icon::Stop => {
            let (x0, y0) = p(6.0, 6.0);
            let (x1, y1) = p(18.0, 18.0);
            win.round_rect(RECT { left: x0 as i32, top: y0 as i32, right: x1.ceil() as i32, bottom: y1.ceil() as i32 }, 2.0 * u, pm(c.0, c.1, c.2, 255));
        }
        Icon::Close => {
            seg(p(6.0, 6.0), p(18.0, 18.0), win);
            seg(p(18.0, 6.0), p(6.0, 18.0), win);
        }
        Icon::Check => {
            seg(p(5.0, 12.5), p(10.0, 17.5), win);
            seg(p(10.0, 17.5), p(19.0, 7.0), win);
        }
        Icon::Scan => {
            for (a, b, cc) in [((8.0, 3.0), (3.0, 3.0), (3.0, 8.0)), ((16.0, 3.0), (21.0, 3.0), (21.0, 8.0)), ((3.0, 16.0), (3.0, 21.0), (8.0, 21.0)), ((21.0, 16.0), (21.0, 21.0), (16.0, 21.0))] {
                seg(p(a.0, a.1), p(b.0, b.1), win);
                seg(p(b.0, b.1), p(cc.0, cc.1), win);
            }
            for (a, b) in [((7.0, 7.0), (17.0, 7.0)), ((17.0, 7.0), (17.0, 17.0)), ((17.0, 17.0), (7.0, 17.0)), ((7.0, 17.0), (7.0, 7.0))] {
                seg(p(a.0, a.1), p(b.0, b.1), win);
            }
        }
        Icon::Video => {
            for (a, b) in [((3.0, 6.0), (16.0, 6.0)), ((16.0, 6.0), (16.0, 18.0)), ((16.0, 18.0), (3.0, 18.0)), ((3.0, 18.0), (3.0, 6.0)), ((16.0, 10.0), (21.0, 7.0)), ((21.0, 7.0), (21.0, 17.0)), ((21.0, 17.0), (16.0, 14.0))] {
                seg(p(a.0, a.1), p(b.0, b.1), win);
            }
        }
        Icon::Pencil => {
            // M4 20l4.2-1 10.4-10.4 a2 2 0 0 0-2.8-2.8 L5.4 16.2 4 20z, M14.2 7.4l2.8 2.8
            let mut pts = vec![(4.0, 20.0), (8.2, 19.0), (18.6, 8.6)];
            for k in 1..=8 {
                let a = (45.0 - 180.0 * k as f32 / 8.0).to_radians();
                pts.push((17.2 + 1.98 * a.cos(), 7.2 + 1.98 * a.sin()));
            }
            pts.extend([(5.4, 16.2), (4.0, 20.0)]);
            poly(&pts, win);
            seg(p(14.2, 7.4), p(17.0, 10.2), win);
        }
        Icon::Pen => {
            // M3.5 16.5 c2.2-4.6 4.4-5.8 5.6-4.2 1.3 1.7-.3 4.4 1.6 4.9 2.2.6 3.4-6.7 6.4-7.4 1.6-.4 2.5.8 3.4 2.2
            let curves = [
                [(3.5, 16.5), (5.7, 11.9), (7.9, 10.7), (9.1, 12.3)],
                [(9.1, 12.3), (10.4, 14.0), (8.8, 16.7), (10.7, 17.2)],
                [(10.7, 17.2), (12.9, 17.8), (14.1, 10.5), (17.1, 9.8)],
                [(17.1, 9.8), (18.7, 9.4), (19.6, 10.6), (20.5, 12.0)],
            ];
            let mut pts = Vec::new();
            for c in curves {
                for k in 0..=8 {
                    let t = k as f32 / 8.0;
                    let m = 1.0 - t;
                    let x = m * m * m * c[0].0 + 3.0 * m * m * t * c[1].0 + 3.0 * m * t * t * c[2].0 + t * t * t * c[3].0;
                    let y = m * m * m * c[0].1 + 3.0 * m * m * t * c[1].1 + 3.0 * m * t * t * c[2].1 + t * t * t * c[3].1;
                    pts.push((x, y));
                }
            }
            poly(&pts, win);
        }
        Icon::Line => seg(p(5.0, 19.0), p(19.0, 5.0), win),
        Icon::Rect => poly(&[(4.0, 6.0), (20.0, 6.0), (20.0, 18.0), (4.0, 18.0), (4.0, 6.0)], win),
        Icon::Arrow => {
            seg(p(5.0, 19.0), p(18.0, 6.0), win);
            poly(&[(10.0, 5.5), (18.5, 5.5), (18.5, 14.0)], win);
        }
        Icon::Text => {
            poly(&[(5.0, 7.0), (5.0, 5.0), (19.0, 5.0), (19.0, 7.0)], win);
            seg(p(12.0, 5.0), p(12.0, 19.0), win);
            seg(p(9.0, 19.0), p(15.0, 19.0), win);
        }
        Icon::Redact => {
            let (x0, y0) = p(3.5, 7.0);
            let (x1, y1) = p(20.5, 17.0);
            win.round_rect(RECT { left: x0.round() as i32, top: y0.round() as i32, right: x1.round() as i32, bottom: y1.round() as i32 }, 1.5 * u, pm(c.0, c.1, c.2, 255));
        }
        Icon::Undo => {
            // M9 14L4 9l5-5, M4 9h10.5a5.5 5.5 0 0 1 0 11H11
            poly(&[(9.0, 14.0), (4.0, 9.0), (9.0, 4.0)], win);
            let mut pts = vec![(4.0, 9.0), (14.5, 9.0)];
            for k in 1..=10 {
                let a = (-90.0 + 180.0 * k as f32 / 10.0).to_radians();
                pts.push((14.5 + 5.5 * a.cos(), 14.5 + 5.5 * a.sin()));
            }
            pts.push((11.0, 20.0));
            poly(&pts, win);
        }
    }
}

/// Kleines Werkzeug-Symbol wie .ov-tool-icon (30 px, Rand, leichte Toenung).
pub fn tool_icon(win: &mut Layered, x: i32, y: i32, icon: Icon, s: f32) {
    let sz = (30.0 * s) as i32;
    tint_round(win, RECT { left: x, top: y, right: x + sz, bottom: y + sz }, 7.0 * s, TINT, Some(CONTROL), s);
    draw_icon(win, x as f32 + sz as f32 / 2.0, y as f32 + sz as f32 / 2.0, 18.0 * s, icon, BUTTON, s);
}

/// Punkt wie .ov-status:before.
pub fn dot(win: &mut Layered, cx: i32, cy: i32, d: i32, c: (u8, u8, u8)) {
    win.round_rect(RECT { left: cx - d / 2, top: cy - d / 2, right: cx - d / 2 + d, bottom: cy - d / 2 + d }, d as f32 / 2.0, pm(c.0, c.1, c.2, 255));
}

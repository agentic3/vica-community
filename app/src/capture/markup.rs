//! Markieren (Alt+Q): Formen auf dem Standbild der Auswahl, ganz in Software.
//! Koordinaten in physischen Pixeln relativ zur Auswahl. Ein Raster fuer Vorschau und Datei:
//! Abstandsfelder je Zeile (weiche Kanten), Schatten analytisch statt per Weichzeichner.
//! Gezeichnet wird nur in Zeilen-Spannen (`Spans`), damit ein Zeichenschritt auch bei 4K klein bleibt:
//! Die Steuerung stellt eine Spanne aus dem Grundbild wieder her und zeichnet darin neu, jedes Pixel
//! genau einmal.

use windows::Win32::Foundation::RECT;

use super::layered;

/// Farben der Markierung (Inhalt des Bildes, keine Oberflaechenfarben). Rot ist das Signal aus dem Master.
/// Sechste Farbe Schwarz, als Ink #121213 aus dem Hausstil statt reinem Schwarz.
pub const COLORS: [(u8, u8, u8); 6] = [(0xfe, 0x31, 0x04), (0xff, 0xc2, 0x1a), (0x1f, 0xbf, 0x5f), (0x2f, 0x80, 0xff), (0xff, 0xff, 0xff), (0x12, 0x12, 0x13)];
pub const COLOR_NAMES: [&str; 6] = ["Rot", "Gelb", "Grün", "Blau", "Weiß", "Schwarz"];
/// Strichstaerke je Stufe (logische Pixel) und Schriftgroesse je Stufe.
pub const STROKE: [f32; 3] = [3.0, 5.0, 9.0];
pub const FONT_PX: [f32; 3] = [16.0, 22.0, 32.0];
pub const SIZE_NAMES: [&str; 3] = ["Dünn", "Mittel", "Dick"];
const SHADOW: (u8, u8, u8) = (5, 12, 22);
const SHADOW_A: f32 = 0.38;
/// Schwaerzen: deckend in der Kartenfarbe (nicht verpixelt, das laesst sich zurueckrechnen).
const REDACT: (u8, u8, u8) = (0x17, 0x1d, 0x27);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pen,
    Line,
    Rect,
    Arrow,
    Text,
    Redact,
}

impl Tool {
    pub const ALL: [Tool; 6] = [Tool::Pen, Tool::Line, Tool::Rect, Tool::Arrow, Tool::Text, Tool::Redact];

    pub fn key(self) -> &'static str {
        match self {
            Tool::Pen => "pinsel",
            Tool::Line => "linie",
            Tool::Rect => "rechteck",
            Tool::Arrow => "pfeil",
            Tool::Text => "text",
            Tool::Redact => "schwaerzen",
        }
    }

    pub fn from_key(s: &str) -> Option<Tool> {
        Self::ALL.into_iter().find(|t| t.key() == s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct P {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug)]
pub struct TextShape {
    /// obere linke Ecke der ersten Zeile
    pub x: f32,
    pub y: f32,
    pub lines: Vec<String>,
    pub color: u8,
    pub size: u8,
}

impl TextShape {
    pub fn is_blank(&self) -> bool {
        self.lines.iter().all(|l| l.trim().is_empty())
    }
}

#[derive(Clone, Debug)]
pub enum Shape {
    /// Pinsel (viele Punkte) und Linie (zwei Punkte)
    Stroke { pts: Vec<P>, color: u8, size: u8 },
    Rect { a: P, b: P, color: u8, size: u8 },
    Arrow { a: P, b: P, color: u8, size: u8 },
    Redact { a: P, b: P },
    Text(TextShape),
}

/// Pufferziel: Formkoordinate + (ox, oy) = Pufferkoordinate. `w`, `h`: Groesse der Auswahl.
pub struct Canvas<'a> {
    pub px: &'a mut [u32],
    pub stride: i32,
    pub ox: i32,
    pub oy: i32,
    pub w: i32,
    pub h: i32,
}

// ---------- Zeilen-Spannen ----------

/// Je Zeile x-Bereiche (x1 exklusiv), nach `finish` zusammengefasst und auf die Auswahl begrenzt.
#[derive(Clone, Default, Debug)]
pub struct Spans {
    y0: i32,
    rows: Vec<Vec<(i32, i32)>>,
}

impl Spans {
    pub fn add(&mut self, y: i32, x0: i32, x1: i32) {
        if x1 <= x0 {
            return;
        }
        if self.rows.is_empty() {
            self.y0 = y;
            self.rows.push(Vec::new());
        } else if y < self.y0 {
            let n = (self.y0 - y) as usize;
            self.rows.splice(0..0, std::iter::repeat_with(Vec::new).take(n));
            self.y0 = y;
        } else if y >= self.y0 + self.rows.len() as i32 {
            self.rows.resize_with((y - self.y0 + 1) as usize, Vec::new);
        }
        self.rows[(y - self.y0) as usize].push((x0, x1));
    }

    /// Auf 0..w, 0..h begrenzen, je Zeile sortieren und zusammenfassen.
    pub fn finish(mut self, w: i32, h: i32) -> Spans {
        let mut out = Spans::default();
        for (i, row) in self.rows.iter_mut().enumerate() {
            let y = self.y0 + i as i32;
            if y < 0 || y >= h || row.is_empty() {
                continue;
            }
            row.sort_unstable();
            let mut cur: Option<(i32, i32)> = None;
            for &(a, b) in row.iter() {
                let (a, b) = (a.max(0), b.min(w));
                if b <= a {
                    continue;
                }
                cur = match cur {
                    Some((ca, cb)) if a <= cb => Some((ca, cb.max(b))),
                    Some(c) => {
                        out.add(y, c.0, c.1);
                        Some((a, b))
                    }
                    None => Some((a, b)),
                };
            }
            if let Some(c) = cur {
                out.add(y, c.0, c.1);
            }
        }
        out
    }

    pub fn union(&self, other: &Spans, w: i32, h: i32) -> Spans {
        let mut u = Spans::default();
        for (y, a, b) in self.iter().chain(other.iter()) {
            u.add(y, a, b);
        }
        u.finish(w, h)
    }

    pub fn iter(&self) -> impl Iterator<Item = (i32, i32, i32)> + '_ {
        self.rows.iter().enumerate().flat_map(move |(i, r)| r.iter().map(move |&(a, b)| (self.y0 + i as i32, a, b)))
    }

    pub fn is_empty(&self) -> bool {
        self.rows.iter().all(|r| r.is_empty())
    }

    pub fn bounds(&self) -> Option<RECT> {
        let mut b: Option<RECT> = None;
        for (y, x0, x1) in self.iter() {
            b = Some(match b {
                None => RECT { left: x0, top: y, right: x1, bottom: y + 1 },
                Some(r) => RECT { left: r.left.min(x0), top: r.top.min(y), right: r.right.max(x1), bottom: r.bottom.max(y + 1) },
            });
        }
        b
    }

    /// Ganze Zeilen eines Rechtecks (Formkoordinaten).
    pub fn rect(r: RECT) -> Spans {
        let mut s = Spans::default();
        for y in r.top..r.bottom {
            s.add(y, r.left, r.right);
        }
        s
    }
}

/// Pixel der Spannen von `src` (Zeilenbreite = Auswahlbreite) ins Ziel kopieren.
pub fn copy_spans(src: &[u32], src_w: i32, sp: &Spans, cv: &mut Canvas) {
    for (y, x0, x1) in sp.iter() {
        let s = (y * src_w + x0) as usize;
        let d = ((y + cv.oy) * cv.stride + cv.ox + x0) as usize;
        let n = (x1 - x0) as usize;
        cv.px[d..d + n].copy_from_slice(&src[s..s + n]);
    }
}

// ---------- Mathematik ----------

#[inline]
fn seg_dist(px: f32, py: f32, a: P, b: P) -> f32 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 1e-6 { (((px - a.x) * dx + (py - a.y) * dy) / l2).clamp(0.0, 1.0) } else { 0.0 };
    let (qx, qy) = (a.x + t * dx - px, a.y + t * dy - py);
    (qx * qx + qy * qy).sqrt()
}

/// x-Bereich (Pixelmitten) der Zeile `yc`, in dem ein Punkt hoechstens `r` von der Strecke a-b entfernt ist.
fn seg_span(a: P, b: P, r: f32, yc: f32) -> Option<(f32, f32)> {
    let mut lo = f32::INFINITY;
    let mut hi = f32::NEG_INFINITY;
    for c in [a, b] {
        let dy = yc - c.y;
        if dy.abs() <= r {
            let dx = (r * r - dy * dy).sqrt();
            lo = lo.min(c.x - dx);
            hi = hi.max(c.x + dx);
        }
    }
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let l = (dx * dx + dy * dy).sqrt();
    if l > 1e-3 {
        let (ux, uy) = (dx / l, dy / l);
        let (nx, ny) = (-uy, ux);
        let mut a0 = f32::NEG_INFINITY;
        let mut a1 = f32::INFINITY;
        let mut ok = true;
        // Projektion auf die Strecke in [0, l], Abstand zur Geraden in [-r, r]; beides linear in x
        for (c, d, vlo, vhi) in [(ux, -ux * a.x + uy * (yc - a.y), 0.0, l), (nx, -nx * a.x + ny * (yc - a.y), -r, r)] {
            if c.abs() < 1e-6 {
                if d < vlo || d > vhi {
                    ok = false;
                }
            } else {
                let (p, q) = ((vlo - d) / c, (vhi - d) / c);
                a0 = a0.max(p.min(q));
                a1 = a1.min(p.max(q));
            }
        }
        if ok && a0 <= a1 {
            lo = lo.min(a0);
            hi = hi.max(a1);
        }
    }
    (lo <= hi).then_some((lo, hi))
}

/// Pixelbereich aus einem Bereich von Pixelmitten (grosszuegig um ein Pixel).
#[inline]
fn px_range(lo: f32, hi: f32) -> (i32, i32) {
    ((lo - 0.5).floor() as i32, (hi - 0.5).ceil() as i32 + 1)
}

/// Abstand zu einem achsparallelen Rechteck (Mitte c, halbe Groesse h), negativ innen.
#[inline]
fn sd_box(px: f32, py: f32, c: P, h: P) -> f32 {
    let qx = (px - c.x).abs() - h.x;
    let qy = (py - c.y).abs() - h.y;
    let (ox, oy) = (qx.max(0.0), qy.max(0.0));
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0)
}

/// Abstand zu einem Polygon (auch nicht konvex), negativ innen.
fn sd_poly(v: &[P], px: f32, py: f32) -> f32 {
    let n = v.len();
    let mut d = (px - v[0].x).powi(2) + (py - v[0].y).powi(2);
    let mut s = 1.0f32;
    let mut j = n - 1;
    for i in 0..n {
        let (ex, ey) = (v[j].x - v[i].x, v[j].y - v[i].y);
        let (wx, wy) = (px - v[i].x, py - v[i].y);
        let t = ((wx * ex + wy * ey) / (ex * ex + ey * ey).max(1e-9)).clamp(0.0, 1.0);
        let (bx, by) = (wx - ex * t, wy - ey * t);
        d = d.min(bx * bx + by * by);
        let c1 = py >= v[i].y;
        let c2 = py < v[j].y;
        let c3 = ex * wy > ey * wx;
        if (c1 && c2 && c3) || (!c1 && !c2 && !c3) {
            s = -s;
        }
        j = i;
    }
    s * d.sqrt()
}

/// Verteilungsfunktion der Normalverteilung (Naeherung ueber tanh).
#[inline]
fn phi(x: f32) -> f32 {
    0.5 * (1.0 + (0.797_884_6 * (x + 0.044_715 * x * x * x)).tanh())
}

/// Deckende Farbe mit Deckung `a` ueber ein deckendes Pixel legen.
#[inline]
fn over(dst: &mut u32, c: (u8, u8, u8), a: f32) {
    if a <= 0.002 {
        return;
    }
    if a >= 0.998 {
        *dst = 0xFF00_0000 | (c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32;
        return;
    }
    let k = (a * 256.0) as u32;
    let inv = 256 - k;
    let d = *dst;
    let ch = |sh: u32, v: u8| ((((d >> sh) & 0xFF) * inv + v as u32 * k) >> 8).min(255);
    *dst = 0xFF00_0000 | ch(16, c.0) << 16 | ch(8, c.1) << 8 | ch(0, c.2);
}

fn lum(c: (u8, u8, u8)) -> f32 {
    (0.2126 * c.0 as f32 + 0.7152 * c.1 as f32 + 0.0722 * c.2 as f32) / 255.0
}

// ---------- Geometrie der Formen ----------

enum Geo {
    /// Pinsel, Linie: Abstand zur Polylinie minus halbe Staerke
    Capsules { segs: Vec<(P, P)>, hw: f32 },
    /// Rechteck-Rahmen
    Frame { c: P, h: P, hw: f32 },
    /// Pfeil: Schaft (Kapsel bis zum Hals), Spitze als Polygon, gemeinsam um `rr` gerundet
    Arrow { a: P, neck: P, sw: f32, head: [P; 5], rr: f32, hb: (f32, f32, f32, f32) },
    /// Schwaerzen
    Fill { c: P, h: P },
}

struct Look {
    geo: Geo,
    color: (u8, u8, u8),
    shadow: bool,
}

fn box_of(a: P, b: P) -> (P, P) {
    let (l, r) = (a.x.min(b.x), a.x.max(b.x));
    let (t, bt) = (a.y.min(b.y), a.y.max(b.y));
    (P { x: (l + r) / 2.0, y: (t + bt) / 2.0 }, P { x: (r - l) / 2.0, y: (bt - t) / 2.0 })
}

fn look(shape: &Shape, s: f32) -> Option<Look> {
    let stroke = |size: u8| STROKE[(size as usize).min(2)] * s;
    let col = |c: u8| COLORS[(c as usize).min(COLORS.len() - 1)];
    Some(match shape {
        Shape::Stroke { pts, color, size } => {
            let segs = if pts.len() == 1 { vec![(pts[0], pts[0])] } else { pts.windows(2).map(|w| (w[0], w[1])).collect() };
            if segs.is_empty() {
                return None;
            }
            Look { geo: Geo::Capsules { segs, hw: stroke(*size) / 2.0 }, color: col(*color), shadow: true }
        }
        Shape::Rect { a, b, color, size } => {
            let (c, h) = box_of(*a, *b);
            Look { geo: Geo::Frame { c, h, hw: stroke(*size) / 2.0 }, color: col(*color), shadow: true }
        }
        Shape::Redact { a, b } => {
            let (c, h) = box_of(*a, *b);
            Look { geo: Geo::Fill { c, h }, color: REDACT, shadow: false }
        }
        Shape::Arrow { a, b, color, size } => {
            let w = stroke(*size);
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let l = (dx * dx + dy * dy).sqrt();
            if l < 0.5 {
                return None;
            }
            let (ux, uy) = (dx / l, dy / l);
            let (nx, ny) = (-uy, ux);
            let hl = (w * 2.6 + 11.0 * s).min(l * 0.7);
            let hw = hl * 0.56;
            let sw = w / 2.0;
            let neck = P { x: b.x - ux * hl * 0.82, y: b.y - uy * hl * 0.82 };
            let back = P { x: b.x - ux * hl, y: b.y - uy * hl };
            let head = [
                P { x: neck.x + nx * sw, y: neck.y + ny * sw },
                P { x: back.x + nx * hw, y: back.y + ny * hw },
                *b,
                P { x: back.x - nx * hw, y: back.y - ny * hw },
                P { x: neck.x - nx * sw, y: neck.y - ny * sw },
            ];
            let hb = head.iter().fold((f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY), |m, p| (m.0.min(p.x), m.1.min(p.y), m.2.max(p.x), m.3.max(p.y)));
            let rr = (1.5 * s).max(w * 0.35) / 2.0;
            Look { geo: Geo::Arrow { a: *a, neck, sw, head, rr, hb }, color: col(*color), shadow: true }
        }
        Shape::Text(_) => return None,
    })
}

/// Wie weit ueber die Kante hinaus noch etwas zu sehen ist: weiche Kante plus Schatten.
fn extra(shadow: bool, s: f32) -> f32 {
    1.5 + if shadow { 3.0 * 1.5 * s + 1.0 * s } else { 0.0 }
}

impl Geo {
    fn spans(&self, ex: f32, sp: &mut Spans) {
        let caps = |a: P, b: P, r: f32, sp: &mut Spans| {
            let (y0, y1) = ((a.y.min(b.y) - r - 0.5).floor() as i32, (a.y.max(b.y) + r).ceil() as i32);
            for y in y0..=y1 {
                if let Some((lo, hi)) = seg_span(a, b, r, y as f32 + 0.5) {
                    let (x0, x1) = px_range(lo, hi);
                    sp.add(y, x0, x1);
                }
            }
        };
        match self {
            Geo::Capsules { segs, hw } => {
                for &(a, b) in segs {
                    caps(a, b, hw + ex, sp);
                }
            }
            Geo::Frame { c, h, hw } => {
                let r = hw + ex;
                let (l, t, rt, b) = (c.x - h.x, c.y - h.y, c.x + h.x, c.y + h.y);
                for y in (t - r - 0.5).floor() as i32..=(b + r).ceil() as i32 {
                    let yc = y as f32 + 0.5;
                    if yc < t + r || yc > b - r {
                        let (x0, x1) = px_range(l - r, rt + r);
                        sp.add(y, x0, x1);
                    } else {
                        let (x0, x1) = px_range(l - r, l + r);
                        sp.add(y, x0, x1);
                        let (x0, x1) = px_range(rt - r, rt + r);
                        sp.add(y, x0, x1);
                    }
                }
            }
            Geo::Fill { c, h } => {
                let (x0, x1) = px_range(c.x - h.x - 1.0, c.x + h.x + 1.0);
                for y in (c.y - h.y - 1.5).floor() as i32..=(c.y + h.y + 1.0).ceil() as i32 {
                    sp.add(y, x0, x1);
                }
            }
            Geo::Arrow { a, neck, sw, rr, hb, .. } => {
                caps(*a, *neck, sw + rr + ex, sp);
                let r = rr + ex;
                let (x0, x1) = px_range(hb.0 - r, hb.2 + r);
                for y in (hb.1 - r - 0.5).floor() as i32..=(hb.3 + r).ceil() as i32 {
                    sp.add(y, x0, x1);
                }
            }
        }
    }

    /// Abstand je Pixelmitte der Zeile `yc` fuer x0..x1 (unendlich = weit weg).
    fn row_sd(&self, yc: f32, x0: i32, x1: i32, ex: f32, out: &mut [f32]) {
        out.fill(f32::INFINITY);
        // Kapseln: je Strecke nur ihre Spanne in dieser Zeile, Minimum der Abstaende
        let caps = |a: P, b: P, r: f32, out: &mut [f32]| {
            if yc < a.y.min(b.y) - r || yc > a.y.max(b.y) + r {
                return;
            }
            let Some((lo, hi)) = seg_span(a, b, r, yc) else { return };
            let (s0, s1) = px_range(lo, hi);
            for x in s0.max(x0)..s1.min(x1) {
                let d = seg_dist(x as f32 + 0.5, yc, a, b);
                let o = &mut out[(x - x0) as usize];
                if d < *o {
                    *o = d;
                }
            }
        };
        match self {
            Geo::Capsules { segs, hw } => {
                for &(a, b) in segs {
                    caps(a, b, hw + ex, out);
                }
                for o in out.iter_mut() {
                    *o -= hw;
                }
            }
            Geo::Frame { c, h, hw } => {
                for (i, o) in out.iter_mut().enumerate() {
                    *o = sd_box((x0 + i as i32) as f32 + 0.5, yc, *c, *h).abs() - hw;
                }
            }
            Geo::Fill { c, h } => {
                for (i, o) in out.iter_mut().enumerate() {
                    *o = sd_box((x0 + i as i32) as f32 + 0.5, yc, *c, *h);
                }
            }
            Geo::Arrow { a, neck, sw, head, rr, hb } => {
                caps(*a, *neck, sw + rr + ex, out);
                for o in out.iter_mut() {
                    *o -= sw;
                }
                let r = rr + ex;
                if yc >= hb.1 - r && yc <= hb.3 + r {
                    let (h0, h1) = px_range(hb.0 - r, hb.2 + r);
                    for x in h0.max(x0)..h1.min(x1) {
                        let d = sd_poly(head, x as f32 + 0.5, yc);
                        let o = &mut out[(x - x0) as usize];
                        if d < *o {
                            *o = d;
                        }
                    }
                }
                for o in out.iter_mut() {
                    *o -= rr;
                }
            }
        }
    }
}

// ---------- Text ----------

struct TextLine {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    mask: Vec<u8>,
}

struct TextLook {
    lines: Vec<TextLine>,
    r: f32,
    ri: i32,
}

fn font_px(size: u8, s: f32) -> i32 {
    (FONT_PX[(size as usize).min(2)] * s).round() as i32
}

/// Zeilenhoehe des Texts (Abstand der Zeilen).
pub fn line_height(size: u8, s: f32) -> f32 {
    font_px(size, s) as f32 * 1.25
}

fn text_look(t: &TextShape, s: f32) -> TextLook {
    let fs = font_px(t.size, s);
    let lh = fs as f32 * 1.25;
    let r = (fs as f32 * 0.085).max(1.0);
    let ri = r.ceil() as i32 + 1;
    let lines = t
        .lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let (w, h, mask) = if l.is_empty() { (0, layered::measure("Ag", fs, true).1, Vec::new()) } else { layered::text_mask(l, fs, true) };
            TextLine { x: t.x.round() as i32, y: (t.y + i as f32 * lh).round() as i32, w, h, mask }
        })
        .collect();
    TextLook { lines, r, ri }
}

/// Schreibmarke hinter dem letzten Zeichen (Formkoordinaten).
pub fn caret_rect(t: &TextShape, s: f32) -> RECT {
    let fs = font_px(t.size, s);
    let lh = fs as f32 * 1.25;
    let last = t.lines.last().map(|l| l.as_str()).unwrap_or("");
    let w = if last.is_empty() { 0 } else { layered::measure(last, fs, true).0 };
    let x = t.x.round() as i32 + w + (2.0 * s).round() as i32;
    let y = (t.y + (t.lines.len().max(1) - 1) as f32 * lh - fs as f32 * 0.05).round() as i32;
    let cw = ((fs as f32 / 14.0).max(2.0)).round() as i32;
    RECT { left: x, top: y, right: x + cw, bottom: y + (fs as f32 * 1.15).round() as i32 }
}

fn text_spans(t: &TextShape, s: f32, caret: bool, sp: &mut Spans) {
    let tl = text_look(t, s);
    for l in &tl.lines {
        for y in l.y - tl.ri..l.y + l.h + tl.ri {
            sp.add(y, l.x - tl.ri, l.x + l.w + tl.ri);
        }
    }
    if caret {
        let c = caret_rect(t, s);
        for y in c.top..c.bottom {
            sp.add(y, c.left, c.right);
        }
    }
}

fn render_text(t: &TextShape, cv: &mut Canvas, s: f32) {
    let col = COLORS[(t.color as usize).min(COLORS.len() - 1)];
    let (oc, oa) = if lum(col) > 0.6 { ((10, 14, 20), 0.8) } else { ((255, 255, 255), 0.92) };
    let tl = text_look(t, s);
    // Kontur: Maske um r erweitert (Scheibe, weiche Kante)
    let mut offs = Vec::new();
    for dy in -tl.ri..=tl.ri {
        for dx in -tl.ri..=tl.ri {
            let wgt = (tl.r + 0.5 - ((dx * dx + dy * dy) as f32).sqrt()).clamp(0.0, 1.0);
            if wgt > 0.0 {
                offs.push((dx, dy, wgt));
            }
        }
    }
    for l in &tl.lines {
        if l.mask.is_empty() {
            continue;
        }
        let m = |x: i32, y: i32| if x >= 0 && y >= 0 && x < l.w && y < l.h { l.mask[(y * l.w + x) as usize] as f32 / 255.0 } else { 0.0 };
        for my in -tl.ri..l.h + tl.ri {
            let y = l.y + my;
            if y < 0 || y >= cv.h {
                continue;
            }
            for mx in -tl.ri..l.w + tl.ri {
                let x = l.x + mx;
                if x < 0 || x >= cv.w {
                    continue;
                }
                let mut o = 0.0f32;
                for &(dx, dy, wgt) in &offs {
                    let v = m(mx + dx, my + dy) * wgt;
                    if v > o {
                        o = v;
                        if o >= 1.0 {
                            break;
                        }
                    }
                }
                let fill = m(mx, my);
                if o <= 0.0 && fill <= 0.0 {
                    continue;
                }
                let p = &mut cv.px[((y + cv.oy) * cv.stride + cv.ox + x) as usize];
                over(p, oc, o * oa);
                over(p, col, fill);
            }
        }
    }
}

/// Schreibmarke zeichnen (nur Vorschau).
pub fn render_caret(t: &TextShape, cv: &mut Canvas, s: f32) {
    let c = caret_rect(t, s);
    let col = COLORS[(t.color as usize).min(COLORS.len() - 1)];
    for y in c.top.max(0)..c.bottom.min(cv.h) {
        for x in c.left.max(0)..c.right.min(cv.w) {
            over(&mut cv.px[((y + cv.oy) * cv.stride + cv.ox + x) as usize], col, 1.0);
        }
    }
}

// ---------- Oeffentlich: Spannen und Zeichnen ----------

/// Spannen einer Form (auf die Auswahl w x h begrenzt). `caret`: Platz fuer die Schreibmarke.
pub fn spans(shape: &Shape, s: f32, w: i32, h: i32, caret: bool) -> Spans {
    let mut sp = Spans::default();
    match shape {
        Shape::Text(t) => text_spans(t, s, caret, &mut sp),
        _ => {
            if let Some(lk) = look(shape, s) {
                lk.geo.spans(extra(lk.shadow, s), &mut sp);
            }
        }
    }
    sp.finish(w, h)
}

/// Spannen nur der letzten Strecke eines Pinselstrichs (fuer den naechsten Zeichenschritt).
pub fn last_segment_spans(shape: &Shape, s: f32, w: i32, h: i32) -> Spans {
    let mut sp = Spans::default();
    if let Shape::Stroke { pts, size, .. } = shape {
        let n = pts.len();
        if n >= 1 {
            let (a, b) = if n >= 2 { (pts[n - 2], pts[n - 1]) } else { (pts[0], pts[0]) };
            let hw = STROKE[(*size as usize).min(2)] * s / 2.0;
            Geo::Capsules { segs: vec![(a, b)], hw }.spans(extra(true, s), &mut sp);
        }
    }
    sp.finish(w, h)
}

/// Form in den Spannen `sp` zeichnen (Text zeichnet seinen ganzen Kasten).
pub fn render(shape: &Shape, sp: &Spans, cv: &mut Canvas, s: f32) {
    if let Shape::Text(t) = shape {
        render_text(t, cv, s);
        return;
    }
    let Some(lk) = look(shape, s) else { return };
    let ex = extra(lk.shadow, s);
    let (sig, off) = (1.5 * s, 1.0 * s);
    let mut b0: Vec<f32> = Vec::new();
    let mut b1: Vec<f32> = Vec::new();
    for (y, x0, x1) in sp.iter() {
        let n = (x1 - x0) as usize;
        b0.resize(n, 0.0);
        lk.geo.row_sd(y as f32 + 0.5, x0, x1, ex, &mut b0);
        if lk.shadow {
            b1.resize(n, 0.0);
            lk.geo.row_sd(y as f32 + 0.5 - off, x0, x1, ex, &mut b1);
        }
        let row = ((y + cv.oy) * cv.stride + cv.ox + x0) as usize;
        let px = &mut cv.px[row..row + n];
        for i in 0..n {
            if lk.shadow {
                let d = b1[i];
                if d < 3.0 * sig {
                    over(&mut px[i], SHADOW, SHADOW_A * phi(-d / sig));
                }
            }
            let cov = (0.5 - b0[i]).clamp(0.0, 1.0);
            if cov > 0.0 {
                over(&mut px[i], lk.color, cov);
            }
        }
    }
}

/// Alle Formen ueber das Standbild zeichnen (Grundbild nach Rueckgaengig, Datei).
pub fn compose(crop: &[u32], w: i32, h: i32, shapes: &[Shape], s: f32) -> Vec<u32> {
    let mut out = crop.to_vec();
    for sh in shapes {
        let sp = spans(sh, s, w, h, false);
        let mut cv = Canvas { px: &mut out, stride: w, ox: 0, oy: 0, w, h };
        render(sh, &sp, &mut cv, s);
    }
    out
}

/// Umschalt: Linie und Pfeil auf 45 Grad, Rechteck und Schwaerzen als Quadrat.
pub fn snap(tool: Tool, a: P, b: P, on: bool) -> P {
    if !on {
        return b;
    }
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    match tool {
        Tool::Rect | Tool::Redact => {
            let d = dx.abs().max(dy.abs());
            P { x: a.x + if dx < 0.0 { -d } else { d }, y: a.y + if dy < 0.0 { -d } else { d } }
        }
        Tool::Line | Tool::Arrow => {
            let l = (dx * dx + dy * dy).sqrt();
            let step = std::f32::consts::FRAC_PI_4;
            let ang = (dy.atan2(dx) / step).round() * step;
            P { x: a.x + ang.cos() * l, y: a.y + ang.sin() * l }
        }
        _ => b,
    }
}

/// Ausgedachter Ausschnitt mit allen Formen (fuer die Sichtpruefung, VICA_VORSCHAU).
pub fn demo(s: f32) -> (i32, i32, Vec<u32>, Vec<Shape>) {
    let px = |v: f32| (v * s).round() as i32;
    let (w, h) = (px(900.0), px(520.0));
    let mut bg = vec![0xFFF4_F6F9u32; (w * h) as usize];
    let mut fill = |l: f32, t: f32, r: f32, b: f32, c: u32| {
        for y in px(t)..px(b).min(h) {
            for x in px(l)..px(r).min(w) {
                bg[(y * w + x) as usize] = c;
            }
        }
    };
    // Kopfzeile, Textbalken, Tabelle, dunkle Leiste unten
    fill(0.0, 0.0, 900.0, 44.0, 0xFFE3_E7ED);
    fill(24.0, 70.0, 420.0, 92.0, 0xFF1D_2025);
    for i in 0..6 {
        let y = 120.0 + i as f32 * 26.0;
        fill(24.0, y, 24.0 + [380.0, 340.0, 360.0, 300.0, 350.0, 220.0][i], y + 10.0, 0xFFB9_BEC6);
    }
    for i in 0..4 {
        let y = 300.0 + i as f32 * 30.0;
        fill(480.0, y, 860.0, y + 1.0, 0xFFD5_D9E0);
        fill(500.0, y + 10.0, 640.0, y + 20.0, 0xFF5A_6069);
        fill(760.0, y + 10.0, 840.0, y + 20.0, 0xFF1D_2025);
    }
    fill(0.0, 440.0, 900.0, 520.0, 0xFF1D_232C);
    let p = |x: f32, y: f32| P { x: x * s, y: y * s };
    let mut pen = Vec::new();
    for i in 0..60 {
        let t = i as f32 / 59.0;
        pen.push(p(470.0 + t * 380.0, 150.0 + (t * 9.0).sin() * 22.0 - t * 30.0));
    }
    let shapes = vec![
        Shape::Rect { a: p(16.0, 62.0), b: p(430.0, 100.0), color: 0, size: 1 },
        Shape::Arrow { a: p(300.0, 250.0), b: p(436.0, 112.0), color: 0, size: 1 },
        Shape::Stroke { pts: pen, color: 1, size: 2 },
        Shape::Stroke { pts: vec![p(480.0, 240.0), p(860.0, 240.0)], color: 2, size: 0 },
        Shape::Redact { a: p(750.0, 336.0), b: p(850.0, 352.0) },
        Shape::Arrow { a: p(560.0, 470.0), b: p(740.0, 420.0), color: 3, size: 2 },
        Shape::Text(TextShape { x: 24.0 * s, y: 270.0 * s, lines: vec!["Hier klicken".into(), "zweite Zeile: info@beispiel.de".into()], color: 0, size: 1 }),
        Shape::Text(TextShape { x: 24.0 * s, y: 456.0 * s, lines: vec!["Weiß auf dunkel".into()], color: 4, size: 2 }),
        Shape::Text(TextShape { x: 470.0 * s, y: 60.0 * s, lines: vec!["Gelb · Größe dünn".into()], color: 1, size: 0 }),
        Shape::Text(TextShape { x: 480.0 * s, y: 262.0 * s, lines: vec!["Schwarz, dünn".into()], color: 5, size: 0 }),
        Shape::Stroke { pts: vec![p(640.0, 276.0), p(850.0, 276.0)], color: 5, size: 0 },
    ];
    (w, h, bg, shapes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spannen_zusammenfassen() {
        let mut s = Spans::default();
        s.add(5, 10, 20);
        s.add(5, 15, 30);
        s.add(5, 40, 50);
        s.add(3, -5, 4);
        s.add(9, 0, 10); // ausserhalb von h = 8
        let f = s.finish(45, 8);
        let v: Vec<_> = f.iter().collect();
        assert_eq!(v, vec![(3, 0, 4), (5, 10, 30), (5, 40, 45)]);
    }

    #[test]
    fn strecke_spanne_deckt_abstand() {
        let (a, b) = (P { x: 10.0, y: 10.0 }, P { x: 60.0, y: 35.0 });
        for y in 0..50 {
            let yc = y as f32 + 0.5;
            let sp = seg_span(a, b, 6.0, yc);
            for x in 0..80 {
                let d = seg_dist(x as f32 + 0.5, yc, a, b);
                if d <= 6.0 {
                    let (lo, hi) = sp.expect("Spanne fehlt");
                    assert!(x as f32 + 0.5 >= lo - 1e-3 && x as f32 + 0.5 <= hi + 1e-3, "x {x} y {y}");
                }
            }
        }
    }

    #[test]
    fn jedes_pixel_einmal() {
        // Rechteck-Rahmen: zweimal in dieselben Spannen gezeichnet muss dasselbe ergeben wie einmal auf frischem Grund
        let (w, h) = (120, 80);
        let shape = Shape::Rect { a: P { x: 20.5, y: 15.5 }, b: P { x: 90.5, y: 60.5 }, color: 0, size: 1 };
        let sp = spans(&shape, 1.0, w, h, false);
        let mut a = vec![0xFF80_8080u32; (w * h) as usize];
        render(&shape, &sp, &mut Canvas { px: &mut a, stride: w, ox: 0, oy: 0, w, h }, 1.0);
        let mut b = vec![0xFF80_8080u32; (w * h) as usize];
        render(&shape, &sp, &mut Canvas { px: &mut b, stride: w, ox: 0, oy: 0, w, h }, 1.0);
        assert_eq!(a, b);
        // auf der Kante deckend rot, in der Mitte unberuehrt
        assert_eq!(a[(15 * w + 50) as usize] & 0xFFFFFF, 0xfe3104);
        assert_eq!(a[(40 * w + 55) as usize], 0xFF80_8080);
    }

    #[test]
    fn pfeil_und_schwaerzen() {
        let (w, h) = (200, 100);
        let base = vec![0xFFFF_FFFFu32; (w * h) as usize];
        let shapes = [
            Shape::Arrow { a: P { x: 20.5, y: 50.5 }, b: P { x: 150.5, y: 50.5 }, color: 3, size: 1 },
            Shape::Redact { a: P { x: 160.0, y: 10.0 }, b: P { x: 190.0, y: 30.0 } },
        ];
        let out = compose(&base, w, h, &shapes, 1.0);
        // Spitze und Schaft blau, Schwaerzen deckend in Kartenfarbe
        assert_eq!(out[(50 * w + 148) as usize] & 0xFFFFFF, 0x2f80ff);
        assert_eq!(out[(50 * w + 60) as usize] & 0xFFFFFF, 0x2f80ff);
        assert_eq!(out[(20 * w + 175) as usize] & 0xFFFFFF, 0x171d27);
        // weit weg unberuehrt
        assert_eq!(out[(90 * w + 10) as usize], 0xFFFF_FFFF);
    }

    #[test]
    fn umschalt_rastet() {
        let a = P { x: 0.0, y: 0.0 };
        let b = snap(Tool::Line, a, P { x: 10.0, y: 1.0 }, true);
        assert!((b.y).abs() < 1e-4);
        let q = snap(Tool::Rect, a, P { x: 10.0, y: -4.0 }, true);
        assert_eq!((q.x, q.y), (10.0, -10.0));
    }
}

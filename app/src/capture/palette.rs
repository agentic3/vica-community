//! Palette fuer das Markieren (Alt+Q): Werkzeuge, Farben, Staerken, Rueckgaengig, Abbrechen, Fertig.
//! Glas-Karte wie die anderen VICA-Karten; Masse aus dem Klick-Dummy (logische Pixel, mal Skalierung).

use windows::Win32::Foundation::RECT;

use super::glass::{self, Icon};
use super::layered::{self, pm, Layered};
use super::markup::{Tool, COLORS};
use super::sprache::t;

/// Hoehe der Karte (logisch).
pub const CARD_H: f32 = 46.0;
const GAP: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Tool(Tool),
    Color(u8),
    Size(u8),
    Undo,
    Cancel,
    Done,
}

pub struct State {
    pub tool: Tool,
    pub color: u8,
    pub size: u8,
    pub can_undo: bool,
    pub hover: Option<Item>,
}

#[derive(Clone, Copy)]
enum Part {
    Item(Item, f32, f32, f32), // x, Breite, Hoehe (logisch)
    Sep(f32),
}

fn icon_of(t: Tool) -> Icon {
    match t {
        Tool::Pen => Icon::Pen,
        Tool::Line => Icon::Line,
        Tool::Rect => Icon::Rect,
        Tool::Arrow => Icon::Arrow,
        Tool::Text => Icon::Text,
        Tool::Redact => Icon::Redact,
    }
}

fn text_w(t: &str, f: f32, s: f32) -> f32 {
    layered::measure(t, (f * s).round() as i32, false).0 as f32 / s
}

fn kbd_w(s: f32) -> f32 {
    text_w("Enter", 10.0, s) + 10.0 + 2.0
}

/// Knopf, der das Markieren abschliesst. "Esc" und "Enter" stehen in beiden Sprachen so auf der Taste.
fn fertig() -> &'static str {
    t("Fertig", "Done")
}

fn done_w(s: f32) -> f32 {
    11.0 + 14.0 + 7.0 + text_w(fertig(), 11.5, s) + 7.0 + kbd_w(s) + 10.0
}

/// Teile von links nach rechts (logisch, ab der Kartenkante) und Kartenbreite.
fn parts(s: f32) -> (Vec<Part>, f32) {
    let mut v = Vec::new();
    let mut x = 8.0f32;
    let add = |v: &mut Vec<Part>, x: &mut f32, it: Item, w: f32, h: f32| {
        v.push(Part::Item(it, *x, w, h));
        *x += w + GAP;
    };
    let sep = |v: &mut Vec<Part>, x: &mut f32| {
        *x += 7.0;
        v.push(Part::Sep(*x));
        *x += 1.0 + 7.0 + GAP;
    };
    for t in Tool::ALL {
        add(&mut v, &mut x, Item::Tool(t), 32.0, 32.0);
    }
    sep(&mut v, &mut x);
    for i in 0..COLORS.len() as u8 {
        add(&mut v, &mut x, Item::Color(i), 26.0, 26.0);
    }
    sep(&mut v, &mut x);
    for i in 0..3u8 {
        add(&mut v, &mut x, Item::Size(i), 28.0, 32.0);
    }
    sep(&mut v, &mut x);
    add(&mut v, &mut x, Item::Undo, 32.0, 32.0);
    sep(&mut v, &mut x);
    add(&mut v, &mut x, Item::Cancel, text_w("Esc", 11.5, s) + 20.0, 32.0);
    x += 4.0;
    add(&mut v, &mut x, Item::Done, done_w(s), 32.0);
    (v, x - GAP + 8.0)
}

/// Breite der Karte (logisch).
pub fn card_width(s: f32) -> f32 {
    parts(s).1
}

fn px(v: f32, s: f32) -> i32 {
    (v * s).round() as i32
}

fn mixc(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// Kreis als Rand (1 px) mit Farbe und Deckung.
fn ring(win: &mut Layered, r: RECT, c: (u8, u8, u8, f32), s: f32) {
    let d = (r.right - r.left) as f32;
    glass::tint_round(win, r, d / 2.0, (0, 0, 0, 0.0), Some(c), s);
}

/// Karte fuellen; gibt die Knoepfe mit ihren Rechtecken (Fensterkoordinaten) zurueck.
pub fn paint(win: &mut Layered, card: RECT, st: &State, s: f32) -> Vec<(Item, RECT)> {
    let cy = (card.top + card.bottom) / 2;
    let x0 = card.left;
    let rect = |x: f32, w: f32, h: f32| {
        let hh = px(h, s);
        RECT { left: x0 + px(x, s), top: cy - hh / 2, right: x0 + px(x + w, s), bottom: cy - hh / 2 + hh }
    };
    let (ps, _) = parts(s);
    let mut hits = Vec::new();
    for p in ps {
        match p {
            Part::Sep(x) => {
                let r = rect(x, 1.0, 22.0);
                glass::tint_round(win, RECT { left: r.left, top: r.top, right: r.left + px(1.0, s).max(1), bottom: r.bottom }, 0.0, glass::LINE, None, s);
            }
            Part::Item(it, x, w, h) => {
                let r = rect(x, w, h);
                let hover = st.hover == Some(it);
                let (cxf, cyf) = ((r.left + r.right) as f32 / 2.0, (r.top + r.bottom) as f32 / 2.0);
                match it {
                    Item::Tool(t) => {
                        let on = st.tool == t;
                        if on {
                            glass::tint_round(win, r, 6.0 * s, glass::CONTROL, Some(glass::FOCUS), s);
                        } else if hover {
                            glass::tint_round(win, r, 6.0 * s, glass::TINT, Some(glass::CONTROL), s);
                        }
                        let c = if on || hover { glass::TEXT } else { glass::MUTED };
                        glass::draw_icon(win, cxf, cyf, 18.0 * s, icon_of(t), c, s);
                    }
                    Item::Undo => {
                        let c = if !st.can_undo {
                            mixc(glass::MUTED, glass::CORE, 0.65)
                        } else if hover {
                            glass::tint_round(win, r, 6.0 * s, glass::TINT, Some(glass::CONTROL), s);
                            glass::TEXT
                        } else {
                            glass::MUTED
                        };
                        glass::draw_icon(win, cxf, cyf, 18.0 * s, Icon::Undo, c, s);
                    }
                    Item::Color(i) => {
                        if st.color == i {
                            ring(win, r, (glass::TEXT.0, glass::TEXT.1, glass::TEXT.2, 1.0), s);
                        } else if hover {
                            ring(win, r, glass::CONTROL, s);
                        }
                        let d = px(14.0, s);
                        let (cx, cy2) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                        let dr = RECT { left: cx - d / 2, top: cy2 - d / 2, right: cx - d / 2 + d, bottom: cy2 - d / 2 + d };
                        let c = COLORS[i as usize];
                        win.round_rect(dr, d as f32 / 2.0, pm(c.0, c.1, c.2, 255));
                        // Dunkle Farben (Schwarz) bekommen einen hellen Rand, sonst verschwinden sie auf der dunklen Karte
                        let dark = (0.2126 * c.0 as f32 + 0.7152 * c.1 as f32 + 0.0722 * (c.2 as f32)) < 60.0;
                        ring(win, dr, if dark { (223, 234, 247, 0.55) } else { (5, 12, 22, 0.35) }, s);
                    }
                    Item::Size(i) => {
                        let on = st.size == i;
                        if on {
                            glass::tint_round(win, r, 6.0 * s, glass::CONTROL, Some(glass::FOCUS), s);
                        } else if hover {
                            glass::tint_round(win, r, 6.0 * s, glass::TINT, Some(glass::CONTROL), s);
                        }
                        let d = px([5.0, 8.0, 12.0][i as usize], s).max(2);
                        let (cx, cy2) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                        let c = if on { glass::TEXT } else { glass::MUTED };
                        win.round_rect(RECT { left: cx - d / 2, top: cy2 - d / 2, right: cx - d / 2 + d, bottom: cy2 - d / 2 + d }, d as f32 / 2.0, pm(c.0, c.1, c.2, 255));
                    }
                    Item::Cancel => {
                        if hover {
                            glass::tint_round(win, r, 6.0 * s, glass::TINT, Some(glass::CONTROL), s);
                        }
                        let fs = (11.5 * s).round() as i32;
                        let (tw, th) = layered::measure("Esc", fs, false);
                        win.text((r.left + r.right - tw) / 2, (r.top + r.bottom - th) / 2, "Esc", fs, false, if hover { glass::TEXT } else { glass::MUTED });
                    }
                    Item::Done => {
                        let bg = if hover { glass::BUTTON_HOVER } else { glass::BUTTON };
                        win.round_rect(r, 6.0 * s, pm(bg.0, bg.1, bg.2, 255));
                        let fg = glass::BUTTON_TEXT;
                        let ix = r.left as f32 + 11.0 * s + 7.0 * s;
                        glass::draw_icon(win, ix, cyf, 14.0 * s, Icon::Check, fg, s);
                        let fs = (11.5 * s).round() as i32;
                        let (tw, th) = layered::measure(fertig(), fs, false);
                        let tx = r.left + px(11.0 + 14.0 + 7.0, s);
                        win.text(tx, (r.top + r.bottom - th) / 2, fertig(), fs, false, fg);
                        // Tasten-Chip „Enter“
                        let ks = (10.0 * s).round() as i32;
                        let (kw, kh) = layered::measure("Enter", ks, false);
                        let kx = tx + tw + px(7.0, s);
                        let kr = RECT { left: kx, top: cy - (kh + px(4.0, s)) / 2, right: kx + kw + px(12.0, s), bottom: cy - (kh + px(4.0, s)) / 2 + kh + px(4.0, s) };
                        let edge = mixc(bg, fg, 0.28);
                        glass::tint_round(win, kr, 4.0 * s, (0, 0, 0, 0.0), Some((edge.0, edge.1, edge.2, 1.0)), s);
                        win.text(kx + px(6.0, s), (kr.top + kr.bottom - kh) / 2, "Enter", ks, false, mixc(bg, fg, 0.75));
                    }
                }
                hits.push((it, r));
            }
        }
    }
    hits
}

/// Knopf unter (x, y), Fensterkoordinaten.
pub fn hit(items: &[(Item, RECT)], x: i32, y: i32) -> Option<Item> {
    items.iter().find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map(|(i, _)| *i)
}

//! Steuerung: ein eigener Thread mit Nachrichtenschleife besitzt alle Overlay-Fenster.
//! Ablaeufe: Screenshot (Standbild-Auswahl), Markieren (Screenshot mit Palette, Alt+Q), Video (Live-Auswahl, Countdown, Aufnahme, Ton-Frage),
//! Tonaufnahme (laeuft neben allem anderen her), Postfach. Arbeiten wie PNG und Fertigbau laufen in eigenen Threads und melden sich per Ereignis.
//! Hinweise, Countdown, Aufnahme-Pille, Ton-Frage und Meldungen sind Glas-Karten.
//! Der rote Lichtschweif laeuft nur, solange etwas aktiv ist.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, RegisterHotKey, ReleaseCapture, SetCapture, UnregisterHotKey, HOT_KEY_MODIFIERS, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_MENU, VK_RETURN, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::audio;
use super::audiorec::AudioRecorder;
use super::config;
use super::glass::{self, Btn, Icon};
use super::korrektur;
use super::layered::{self, pm, Layered, SELECTION, SIGNAL};
use super::markup::{self, Canvas, Shape, Spans, TextShape, Tool, P};
use super::monitors::{self, Monitor};
use super::palette::{self, Item};
use super::postfach::{self, Stamp};
use super::sprache::{self, t, Sprache, PRODUKT};
use super::shot::{self, Frozen};
use super::util::{log, now_100ns};
use super::video::recorder::{self, Recorder};

#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    Shot = 1,
    Video = 2,
    Postfach = 3,
    Audio = 4,
    Quit = 5,
    Markup = 6,
    /// Markierten Text per KI korrigieren (ab 0.1.9)
    Korrektur = 7,
}

pub enum Out {
    Recording { video: bool, audio: bool },
}

const WM_CMD: u32 = WM_APP + 1;
const WM_EVENT: u32 = WM_APP + 2;
const HK_ESC: i32 = 0xCA01;
const COUNTDOWN_S: i64 = 3;
const ASK_S: i64 = 6;

#[derive(Clone, Copy)]
struct Place {
    work: RECT,
    scale: f32,
}

impl From<&Monitor> for Place {
    fn from(m: &Monitor) -> Self {
        Place { work: m.work, scale: m.scale }
    }
}

enum Ev {
    ShotSaved(Result<PathBuf, String>, Place),
    RecEnded,
    Finalized(Result<PathBuf, String>),
    AudioEnded,
    AudioSaved(Result<Option<PathBuf>, String>),
    /// Stand der Korrektur (arbeitet, fertig, Hinweis, Fehler)
    Korrektur(korrektur::Meldung),
}

static UI_TID: AtomicU32 = AtomicU32::new(0);
static EVENTS: OnceLock<Mutex<Sender<Ev>>> = OnceLock::new();
static QUIT_ACK: OnceLock<Mutex<Option<Sender<()>>>> = OnceLock::new();

fn post(ev: Ev) {
    if let Some(tx) = EVENTS.get() {
        let _ = tx.lock().unwrap().send(ev);
    }
    unsafe {
        let _ = PostThreadMessageW(UI_TID.load(Ordering::SeqCst), WM_EVENT, WPARAM(0), LPARAM(0));
    }
}

pub struct Handle {
    tid: u32,
}

impl Handle {
    pub fn send(&self, c: Cmd) {
        unsafe {
            let _ = PostThreadMessageW(self.tid, WM_CMD, WPARAM(c as usize), LPARAM(0));
        }
    }

    /// Vor dem Beenden: eine laufende Tonaufnahme noch sichern. Wartet hoechstens `wait`.
    pub fn shutdown(&self, wait: Duration) {
        let (tx, rx) = channel();
        *QUIT_ACK.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some(tx);
        self.send(Cmd::Quit);
        let _ = rx.recv_timeout(wait);
    }
}

/// Startet den Steuer-Thread. `out` meldet Zustaende nach aussen (Tray-Symbol).
pub fn start(out: Box<dyn Fn(Out) + Send>) -> Handle {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("vica-ui".into())
        .spawn(move || unsafe {
            let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE); // Warteschlange anlegen
            let tid = GetCurrentThreadId();
            UI_TID.store(tid, Ordering::SeqCst);
            let (etx, erx) = channel();
            let _ = EVENTS.set(Mutex::new(etx));
            layered::register_class(Some(wndproc));
            UI.with(|u| *u.borrow_mut() = Some(Ui::new(out)));
            tx.send(tid).unwrap();
            run_loop(erx);
        })
        .expect("Steuer-Thread");
    Handle { tid: rx.recv().unwrap() }
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

fn with_ui<R>(f: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    UI.with(|u| u.try_borrow_mut().ok().and_then(|mut b| b.as_mut().map(f)))
}

unsafe fn run_loop(events: Receiver<Ev>) {
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        if msg.hwnd.0.is_null() {
            match msg.message {
                WM_CMD => {
                    let c = match msg.wParam.0 {
                        1 => Cmd::Shot,
                        2 => Cmd::Video,
                        3 => Cmd::Postfach,
                        4 => Cmd::Audio,
                        5 => Cmd::Quit,
                        6 => Cmd::Markup,
                        7 => Cmd::Korrektur,
                        _ => continue,
                    };
                    with_ui(|ui| ui.on_cmd(c));
                }
                WM_EVENT => {
                    while let Ok(ev) = events.try_recv() {
                        with_ui(|ui| ui.on_event(ev));
                    }
                }
                WM_HOTKEY if msg.wParam.0 as i32 == HK_ESC => {
                    with_ui(|ui| ui.on_escape());
                }
                WM_TIMER => {
                    with_ui(|ui| ui.on_timer());
                }
                _ => {}
            }
            continue;
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_KEYDOWN | WM_CHAR | WM_MOUSEWHEEL => {
            let x = (l.0 & 0xFFFF) as i16 as i32;
            let y = ((l.0 >> 16) & 0xFFFF) as i16 as i32;
            if with_ui(|ui| ui.on_input(h, m, w.0, x, y)).is_some() {
                return LRESULT(0);
            }
        }
        WM_SETCURSOR => {
            if let Some(id) = with_ui(|ui| ui.cursor(h)).flatten() {
                if let Ok(c) = LoadCursorW(None, id) {
                    SetCursor(Some(c));
                }
                return LRESULT(1);
            }
        }
        _ => {}
    }
    layered::def_proc(h, m, w, l)
}

/// Bewegung erlaubt? (Windows-Einstellung „Animationen anzeigen“)
fn motion_ok() -> bool {
    let mut on = windows::core::BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    on.as_bool()
}

// ---------------------------------------------------------------------------------------------

fn inflate(r: RECT, d: i32) -> RECT {
    RECT { left: r.left - d, top: r.top - d, right: r.right + d, bottom: r.bottom + d }
}

fn union(a: RECT, b: RECT) -> RECT {
    RECT { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) }
}

fn offset(r: RECT, dx: i32, dy: i32) -> RECT {
    RECT { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy }
}

fn contains(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn px(v: f32, s: f32) -> i32 {
    (v * s).round() as i32
}

/// Rechteck aus zwei Punkten, auf `bound` begrenzt; bei `even` gerade Breite und Hoehe.
fn rect_from(a: POINT, b: POINT, bound: RECT, even: bool) -> RECT {
    let cx = |v: i32| v.clamp(bound.left, bound.right);
    let cy = |v: i32| v.clamp(bound.top, bound.bottom);
    let (l, r) = (cx(a.x.min(b.x)), cx(a.x.max(b.x)));
    let (t, bt) = (cy(a.y.min(b.y)), cy(a.y.max(b.y)));
    let (mut w, mut h) = (r - l, bt - t);
    if even {
        w &= !1;
        h &= !1;
    }
    RECT { left: l, top: t, right: l + w, bottom: t + h }
}

// ---------- Auswahl-Deko: Linie, Eckwinkel, Groessenanzeige ----------

fn label_rect(sel: RECT, text: &str, s: f32, win_w: i32, win_h: i32) -> RECT {
    let fs = px(12.5, s);
    let (tw, th) = layered::measure(text, fs, true);
    let (pw, ph) = (tw + px(16.0, s), th + px(8.0, s));
    let gap = px(8.0, s);
    let mut x = sel.left;
    let mut y = sel.top - gap - ph;
    if y < 0 {
        y = sel.bottom + gap;
    }
    if y + ph > win_h {
        y = sel.top + gap;
        x = sel.left + gap;
    }
    x = x.clamp(0, (win_w - pw).max(0));
    RECT { left: x, top: y, right: x + pw, bottom: y + ph }
}

fn line_w(s: f32) -> i32 {
    s.round().max(1.0) as i32
}

fn corner_th(s: f32) -> i32 {
    (3.0 * s).round().max(2.0) as i32
}

fn size_text(sel: RECT) -> String {
    format!("{} × {}", sel.right - sel.left, sel.bottom - sel.top)
}

fn decor_bounds(sel: RECT, s: f32, win_w: i32, win_h: i32) -> RECT {
    let d = line_w(s) + corner_th(s) + 1;
    union(inflate(sel, d), label_rect(sel, &size_text(sel), s, win_w, win_h))
}

/// Ausdehnung von Rahmen und Ecken (ohne Groessenkarte).
fn frame_bounds(sel: RECT, s: f32) -> RECT {
    inflate(sel, line_w(s) + corner_th(s) + 1)
}

fn draw_decor(win: &mut Layered, sel: RECT, s: f32) {
    draw_frame(win, sel, s);
    // Groesse in einer kleinen Karte (Farben der Overlay-Karte)
    let text = size_text(sel);
    let lr = label_rect(sel, &text, s, win.w, win.h);
    win.round_rect(lr, 6.0 * s, pm(0xdf, 0xea, 0xf7, 60));
    win.round_rect(inflate(lr, -line_w(s)), 5.0 * s, pm(glass::CORE.0, glass::CORE.1, glass::CORE.2, 245));
    let fs = px(12.5, s);
    let (_, th2) = layered::measure(&text, fs, true);
    win.text(lr.left + px(8.0, s), lr.top + (lr.bottom - lr.top - th2) / 2, &text, fs, true, glass::TEXT);
}

/// Auswahl-Linie und Eckwinkel.
fn draw_frame(win: &mut Layered, sel: RECT, s: f32) {
    let line = pm(SELECTION.0, SELECTION.1, SELECTION.2, 255);
    let t = line_w(s);
    win.frame(inflate(sel, t), t, line);
    let th = corner_th(s);
    let len = px(14.0, s);
    let o = inflate(sel, t + th);
    for r in [
        RECT { left: o.left, top: o.top, right: o.left + len, bottom: o.top + th },
        RECT { left: o.left, top: o.top, right: o.left + th, bottom: o.top + len },
        RECT { left: o.right - len, top: o.top, right: o.right, bottom: o.top + th },
        RECT { left: o.right - th, top: o.top, right: o.right, bottom: o.top + len },
        RECT { left: o.left, top: o.bottom - th, right: o.left + len, bottom: o.bottom },
        RECT { left: o.left, top: o.bottom - len, right: o.left + th, bottom: o.bottom },
        RECT { left: o.right - len, top: o.bottom - th, right: o.right, bottom: o.bottom },
        RECT { left: o.right - th, top: o.bottom - len, right: o.right, bottom: o.bottom },
    ] {
        win.fill(r, line);
    }
}

// ---------- Glas-Karte als eigenes Fenster ----------

thread_local! {
    /// Nur fuer die Freisteller (VICA_FREISTELLER): einfarbiger Hintergrund statt des Bildschirms.
    static FREI_GRUND: Cell<Option<u32>> = const { Cell::new(None) };
    /// Nur fuer die Freisteller: feste Zeit fuer Lichtschweif und Pegelzittern statt der Uhr.
    static FREI_T: Cell<Option<f64>> = const { Cell::new(None) };
}

/// Hintergrund hinter einer Glas-Karte: der Bildschirm, fuer die Freisteller eine Farbe.
fn grund(wr: RECT, dim: Option<u32>, s: f32) -> Vec<u32> {
    match FREI_GRUND.get() {
        Some(c) => vec![c; ((wr.right - wr.left).max(1) * (wr.bottom - wr.top).max(1)) as usize],
        None => glass::backdrop(wr, dim, s),
    }
}

/// Zeit des Lichtschweifs seit `born` in Sekunden.
fn schweif_t(born: i64) -> f64 {
    match FREI_T.get() {
        Some(t) => t,
        None if motion_ok() => (now_100ns() - born) as f64 / 1e7,
        None => 1.3,
    }
}

/// Ein Fenster mit Glasrahmen und Karte. Der Inhalt wird in `base` gemerkt, damit der Lichtschweif
/// pro Bild nur darueber gelegt werden muss.
struct GlassWin {
    win: Layered,
    outer: RECT, // Glas im Fenster
    card: RECT,  // Karte im Fenster
    s: f32,
    back: Vec<u32>,
    base: Vec<u32>,
    trail: bool,
    dim: Option<u32>,
    born: i64,
    back_at: i64,
}

impl GlassWin {
    /// `outer`: Glasrechteck in Bildschirmkoordinaten.
    fn new(outer: RECT, s: f32, click_through: bool, activatable: bool, trail: bool, dim: Option<u32>) -> Option<Self> {
        let m = glass::margin(s);
        let wr = inflate(outer, m);
        let win = match Layered::new(wr, click_through, activatable, false) {
            Ok(w) => w,
            Err(e) => {
                log(&format!("Glasfenster nicht angelegt: {e}"));
                return None;
            }
        };
        let back = grund(wr, dim, s);
        let o = offset(outer, -wr.left, -wr.top);
        let now = now_100ns();
        Some(GlassWin { win, outer: o, card: RECT::default(), s, back, base: Vec::new(), trail, dim, born: now, back_at: now })
    }

    /// Rahmen und Karte neu zeichnen, dann den Inhalt.
    fn draw(&mut self, content: impl FnOnce(&mut Layered, RECT, f32)) {
        self.draw_base(content);
        self.frame();
    }

    /// Wie `draw`, aber noch nicht zeigen (danach `frame_with`).
    fn draw_base(&mut self, content: impl FnOnce(&mut Layered, RECT, f32)) {
        let full = self.win.full();
        self.win.fill(full, 0);
        self.card = glass::panel(&mut self.win, self.outer, self.s, &self.back);
        content(&mut self.win, self.card, self.s);
        self.base = self.win.px().to_vec();
    }

    /// Grundbild, darauf Bewegtes (z. B. Pegel), dann Lichtschweif, zeigen.
    fn frame_with(&mut self, extra: impl FnOnce(&mut Layered)) {
        let n = self.base.len();
        self.win.px()[..n].copy_from_slice(&self.base);
        extra(&mut self.win);
        if self.trail {
            glass::trail(&mut self.win, self.outer, self.s, schweif_t(self.born));
        }
        self.win.present(None);
    }

    /// Lichtschweif fuer den aktuellen Zeitpunkt drauflegen und zeigen.
    fn frame(&mut self) {
        if self.trail {
            let n = self.base.len();
            self.win.px()[..n].copy_from_slice(&self.base);
            glass::trail(&mut self.win, self.outer, self.s, schweif_t(self.born));
        }
        self.win.present(None);
    }

    /// Hintergrund neu holen (fuer Karten ueber bewegtem Inhalt).
    fn refresh_back(&mut self) {
        let wr = RECT { left: self.win.x, top: self.win.y, right: self.win.x + self.win.w, bottom: self.win.y + self.win.h };
        self.back = grund(wr, self.dim, self.s);
        self.back_at = now_100ns();
    }

    fn hwnd(&self) -> HWND {
        self.win.hwnd
    }

    fn screen_outer(&self) -> RECT {
        offset(self.outer, self.win.x, self.win.y)
    }
}

/// Unten mittig bzw. unten rechts im Arbeitsbereich, 48 px Abstand (wie --ov-bottom-gap).
fn place_bottom(place: Place, w: i32, h: i32, right: bool) -> RECT {
    let s = place.scale;
    let gap = px(48.0, s);
    let x = if right { place.work.right - w - px(24.0, s) } else { (place.work.left + place.work.right - w) / 2 };
    let y = place.work.bottom - gap - h;
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

/// Aussenmass einer Glaskarte fuer eine Kartengroesse.
fn glass_size(card_w: f32, card_h: f32, s: f32) -> (i32, i32) {
    let pad = 2.0 * ((6.0 * s).round() + s.round().max(1.0));
    ((card_w * s + pad).round() as i32, (card_h * s + pad).round() as i32)
}

#[derive(Clone, Copy)]
enum Tone {
    Success,
    Busy,
    Warn,
    Neutral,
}

impl Tone {
    fn color(self) -> (u8, u8, u8) {
        match self {
            Tone::Success => glass::SUCCESS,
            Tone::Busy => glass::RECORD,
            Tone::Warn => glass::WARN,
            Tone::Neutral => glass::MUTED,
        }
    }
}

// ---------------------------------------------------------------------------------------------

struct Overlay {
    mon: Monitor,
    win: Layered,
    dim_a: u32,
    bounds: Option<RECT>, // zuletzt gezeichnete Deko (Fensterkoordinaten)
}

struct Drag {
    ov: usize,
    a: POINT,
    b: POINT,
}

struct ShotSel {
    frozen: Frozen,
    ovs: Vec<Overlay>,
    drag: Option<Drag>,
    /// Alt+Q: nach dem Aufziehen markieren statt sofort speichern
    markup: bool,
}

/// Art der Hinweiskarte zu Beginn einer Auswahl.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hint {
    Shot,
    Markup,
    Video,
}

struct VidSel {
    ovs: Vec<Overlay>,
    drag: Option<Drag>,
}

struct Countdown {
    ovs: Vec<Overlay>,
    ov: usize,
    sel: RECT, // virtuell
    start_at: i64,
    shown: i64,
    card: Option<GlassWin>,
    recorder: Recorder,
    stamp: Stamp,
}

struct Rec {
    mon: Monitor,
    border: Layered,
    pill: GlassWin,
    stop_btn: RECT,
    trash_btn: RECT,
    start_at: i64,
    shown_s: i64,
    recorder: Recorder,
    stamp: Stamp,
}

struct Ask {
    pill: GlassWin,
    yes: RECT,
    no: RECT,
    until: i64,
    shown: i64,
    answer: Sender<bool>,
    place: Place,
}

/// Laufende Tonaufnahme mit ihrer Glas-Karte (unten mittig).
struct AudioCard {
    rec: AudioRecorder,
    g: GlassWin,
    place: Place,
    stop_btn: RECT,
    trash_btn: RECT,
    meters: [RECT; 2],
    shown: [f32; 2],
    start_at: i64,
    shown_s: i64,
    /// Sprache beim Start: Die Breite der Karte ist aus diesen Texten gemessen und bleibt bis zum Stopp.
    sp: Sprache,
}

/// Laufender Text (noch nicht im Grundbild).
struct TextEdit {
    t: TextShape,
    /// zuletzt gezeichnete Spannen (mit Schreibmarke)
    sp: Spans,
    caret_on: bool,
    caret_at: i64,
    /// erste Haelfte eines Ersatzzeichenpaars aus WM_CHAR
    high: Option<u16>,
}

/// Markieren (Alt+Q): Standbild der Auswahl, fertige Formen im Grundbild, laufende Form und Text darueber.
struct Markup {
    /// Palette, Besitzer ist das Overlay. Steht vorn, damit sie vor den Overlays zerstoert wird.
    pal: Option<GlassWin>,
    ovs: Vec<Overlay>,
    ov: usize,
    /// Auswahl im Overlay-Fenster
    sw: RECT,
    w: i32,
    h: i32,
    s: f32,
    place: Place,
    /// Standbild der Auswahl (deckend)
    crop: Vec<u32>,
    /// Standbild plus fertige Formen; daraus wird beim Zeichnen wiederhergestellt
    base: Vec<u32>,
    shapes: Vec<Shape>,
    redo: Vec<Shape>,
    cur: Option<Shape>,
    cur_pen: bool,
    cur_sp: Spans,
    text: Option<TextEdit>,
    tool: Tool,
    color: u8,
    size: u8,
    items: Vec<(Item, RECT)>,
    hover: Option<Item>,
    painted: Option<(Tool, u8, u8, bool, Option<Item>)>,
    wheel: i32,
    steps: u32,
    step_sum: i64,
    step_max: i64,
}

enum Mode {
    Idle,
    Shot(ShotSel),
    Markup(Markup),
    Select(VidSel),
    Countdown(Countdown),
    Recording(Rec),
    Ask(Ask),
}

enum Act {
    None,
    Cancel,
    Shot(usize, RECT),
    Video(usize, RECT),
    Stop(bool),
    Answer(bool),
}

struct Toast {
    g: GlassWin,
    until: Option<i64>,
    file: Option<PathBuf>,
    progress: bool,
    hint: bool,
    /// Meldung der Korrektur: Es steht immer nur eine, die naechste ersetzt sie.
    korr: bool,
}

struct Ui {
    out: Box<dyn Fn(Out) + Send>,
    mode: Mode,
    toasts: Vec<Toast>,
    timer: usize,
    esc: bool,
    finishing: usize,
    audio: Option<AudioCard>,
}

impl Ui {
    fn new(out: Box<dyn Fn(Out) + Send>) -> Self {
        Ui { out, mode: Mode::Idle, toasts: Vec::new(), timer: 0, esc: false, finishing: 0, audio: None }
    }

    /// Zustand nach aussen melden (Tray-Symbol und -Hinweis).
    fn report(&self) {
        (self.out)(Out::Recording { video: matches!(self.mode, Mode::Recording(_)), audio: self.audio.is_some() });
    }

    /// Meldungen und Hinweise unten mittig ueber die Ton-Karte schieben, wenn sie auf demselben Monitor liegt.
    fn above_audio(&self, place: Place) -> Place {
        match &self.audio {
            Some(a) if a.place.work == place.work => {
                let mut p = place;
                p.work.bottom = a.g.screen_outer().top - px(12.0, place.scale) + px(48.0, place.scale);
                p
            }
            _ => place,
        }
    }

    // ---------- Hilfen ----------

    fn set_esc(&mut self, on: bool) {
        unsafe {
            if on && !self.esc {
                self.esc = RegisterHotKey(None, HK_ESC, HOT_KEY_MODIFIERS(0), VK_ESCAPE.0 as u32).is_ok();
            } else if !on && self.esc {
                let _ = UnregisterHotKey(None, HK_ESC);
                self.esc = false;
            }
        }
    }

    fn update_timer(&mut self) {
        let mode_need = match &self.mode {
            Mode::Idle | Mode::Shot(_) | Mode::Select(_) => false,
            Mode::Markup(m) => m.text.is_some(),
            _ => true,
        };
        let need = mode_need || self.audio.is_some() || self.toasts.iter().any(|t| t.until.is_some());
        unsafe {
            if need && self.timer == 0 {
                self.timer = SetTimer(None, 0, 33, None);
            } else if !need && self.timer != 0 {
                let _ = KillTimer(None, self.timer);
                self.timer = 0;
            }
        }
    }

    /// Mauszeiger ueber den eigenen Fenstern: Fadenkreuz beim Auswaehlen, beim Markieren je nach Werkzeug.
    fn cursor(&self, h: HWND) -> Option<windows::core::PCWSTR> {
        match &self.mode {
            Mode::Shot(s) if s.ovs.iter().any(|o| o.win.hwnd == h) => Some(IDC_CROSS),
            Mode::Select(s) if s.ovs.iter().any(|o| o.win.hwnd == h) => Some(IDC_CROSS),
            Mode::Markup(m) => {
                if h == m.hwnd() {
                    let mut p = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut p);
                    }
                    let o = &m.ovs[m.ov];
                    if m.cur.is_some() || contains(&m.sw, p.x - o.win.x, p.y - o.win.y) {
                        return Some(if m.tool == Tool::Text && m.cur.is_none() { IDC_IBEAM } else { IDC_CROSS });
                    }
                    Some(IDC_ARROW)
                } else if m.ovs.iter().any(|o| o.win.hwnd == h) {
                    Some(IDC_ARROW)
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    /// Meldung als Glaskarte: farbiger Punkt und Text, optional mit Zusatz rechts.
    fn make_toast(&mut self, place: Place, right: bool, text: &str, tone: Tone, secs: Option<f64>, file: Option<PathBuf>, progress: bool) {
        let place = if right { place } else { self.above_audio(place) };
        let Some(g) = build_toast(place, right, text, tone, file.is_some()) else { return };
        g.win.show();
        let until = secs.map(|v| now_100ns() + (v * 1e7) as i64);
        if progress {
            self.toasts.retain(|t| !t.progress);
        }
        self.toasts.push(Toast { g, until, file, progress, hint: false, korr: false });
        self.update_timer();
    }

    /// Meldung der Korrektur unten mittig auf dem Monitor mit dem Mauszeiger. `secs` None: bleibt, bis die
    /// naechste Meldung der Korrektur sie ersetzt (hoechstens zwei Minuten, falls keine mehr kommt).
    fn korrektur_toast(&mut self, text: &str, tone: Tone, secs: Option<f64>) {
        self.toasts.retain(|t| !t.korr);
        let place = self.above_audio(cursor_place());
        let Some(g) = build_toast(place, false, text, tone, false) else { return };
        g.win.show();
        let until = Some(now_100ns() + (secs.unwrap_or(120.0) * 1e7) as i64);
        self.toasts.push(Toast { g, until, file: None, progress: false, hint: false, korr: true });
        self.update_timer();
    }

    /// Hinweiskarte wie in VICA: Kopf mit Werkzeug-Symbol, darunter Anleitung. Bleibt bis zum Ziehen.
    fn make_hint(&mut self, place: Place, kind: Hint, dim_a: u32) {
        let Some(g) = build_hint(self.above_audio(place), kind, dim_a) else { return };
        g.win.show();
        self.toasts.push(Toast { g, until: None, file: None, progress: false, hint: true, korr: false });
    }

    fn overlays(&self, frozen: Option<&Frozen>) -> Vec<Overlay> {
        let dim_a = config::dim_alpha();
        let mut ovs = Vec::new();
        for mon in monitors::all() {
            let Ok(mut win) = Layered::new(mon.rect, false, true, true) else { continue };
            let full = win.full();
            match frozen {
                Some(fz) => {
                    let (ox, oy) = (mon.rect.left - fz.rect.left, mon.rect.top - fz.rect.top);
                    let w = win.w;
                    let px = win.px();
                    for y in 0..full.bottom {
                        for x in 0..full.right {
                            let p = fz.px[((oy + y) * fz.w + ox + x) as usize];
                            px[(y * w + x) as usize] = dimmed(p, dim_a);
                        }
                    }
                }
                None => win.fill(full, pm(13, 20, 30, dim_a as u8)),
            }
            win.present(None);
            win.show();
            ovs.push(Overlay { mon, win, dim_a, bounds: None });
        }
        if let Some(o) = ovs.first() {
            unsafe {
                let _ = SetForegroundWindow(o.win.hwnd);
            }
        }
        ovs
    }

    fn drop_hints(&mut self) {
        self.toasts.retain(|t| !t.hint);
    }

    // ---------- Befehle ----------

    fn on_cmd(&mut self, c: Cmd) {
        log(&format!("Befehl {c:?}"));
        match c {
            Cmd::Postfach => postfach::open_today(),
            Cmd::Shot | Cmd::Markup => {
                if matches!(self.mode, Mode::Idle) {
                    self.start_shot(matches!(c, Cmd::Markup));
                }
            }
            Cmd::Video => match &self.mode {
                Mode::Idle => self.start_select(),
                Mode::Select(_) | Mode::Countdown(_) => self.cancel(),
                Mode::Recording(_) => self.stop_recording(false),
                _ => {}
            },
            Cmd::Audio => {
                if self.audio.is_some() {
                    self.stop_audio(false);
                } else {
                    self.start_audio();
                }
            }
            Cmd::Korrektur => korrektur::starten(|m| post(Ev::Korrektur(m))),
            Cmd::Quit => self.quit(),
        }
    }

    // ---------- Tonaufnahme ----------

    fn start_audio(&mut self) {
        let place = cursor_place();
        let stamp = postfach::stamp_now();
        let target = match postfach::new_file(&stamp, "audio", "m4a") {
            Ok(p) => p,
            Err(e) => {
                self.make_toast(place, false, &format!("{}: {e}", ton_fehler()), Tone::Warn, Some(5.0), None, false);
                return;
            }
        };
        let rec = AudioRecorder::start(target, Box::new(|| post(Ev::AudioEnded)));
        let s = place.scale;
        let sp = sprache::aktuell();
        let (w, h) = glass_size(audio_card_w(s, sp), 56.0, s);
        let outer = place_bottom(place, w, h, false);
        let Some(g) = GlassWin::new(outer, s, false, false, true, None) else {
            rec.stop(true);
            let mut rec = rec;
            std::thread::spawn(move || {
                let _ = rec.join();
            });
            return;
        };
        let mut a = AudioCard { rec, g, place, stop_btn: RECT::default(), trash_btn: RECT::default(), meters: [RECT::default(); 2], shown: [0.0; 2], start_at: now_100ns(), shown_s: -1, sp };
        audio_frame(&mut a);
        a.g.win.show();
        self.audio = Some(a);
        self.report();
        log("Tonaufnahme gestartet");
        self.update_timer();
    }

    fn stop_audio(&mut self, discard: bool) {
        let Some(a) = self.audio.take() else { return };
        a.rec.stop(discard);
        let place = a.place;
        let mut rec = a.rec;
        drop(a.g);
        self.report();
        log(&format!("Tonaufnahme {}", if discard { "verworfen" } else { "gestoppt" }));
        if discard {
            std::thread::spawn(move || {
                let _ = rec.join();
            });
            self.make_toast(place, false, t("Tonaufnahme verworfen", "Sound recording discarded"), Tone::Neutral, Some(1.5), None, false);
        } else {
            std::thread::spawn(move || post(Ev::AudioSaved(rec.join())));
            self.make_toast(monitor_place_primary(place), true, t("Ton wird gespeichert …", "Saving sound …"), Tone::Busy, None, None, true);
        }
        self.update_timer();
    }

    /// Beenden: laufende Tonaufnahme noch sichern (Video wird wie bisher verworfen).
    fn quit(&mut self) {
        if let Some(a) = self.audio.take() {
            log("Beenden: Tonaufnahme wird gesichert");
            a.rec.stop(false);
            let mut rec = a.rec;
            drop(a.g);
            log(&format!("Tonaufnahme beim Beenden: {:?}", rec.join()));
        }
        if let Some(tx) = QUIT_ACK.get().and_then(|m| m.lock().unwrap().take()) {
            let _ = tx.send(());
        }
    }

    fn start_shot(&mut self, markup: bool) {
        let t0 = now_100ns();
        let ms = monitors::all();
        if ms.is_empty() {
            return;
        }
        let vr = monitors::virtual_rect(&ms);
        let frozen = shot::freeze(vr);
        let ovs = self.overlays(Some(&frozen));
        log(&format!("{}-Overlay nach {} ms", if markup { "Markieren" } else { "Screenshot" }, (now_100ns() - t0) / 10_000));
        let hint: Vec<(Place, u32)> = ovs.iter().map(|o| (Place::from(&o.mon), o.dim_a)).collect();
        self.mode = Mode::Shot(ShotSel { frozen, ovs, drag: None, markup });
        self.set_esc(true);
        for (p, a) in hint {
            self.make_hint(p, if markup { Hint::Markup } else { Hint::Shot }, a);
        }
    }

    fn start_select(&mut self) {
        let ovs = self.overlays(None);
        let hint: Vec<(Place, u32)> = ovs.iter().map(|o| (Place::from(&o.mon), o.dim_a)).collect();
        self.mode = Mode::Select(VidSel { ovs, drag: None });
        self.set_esc(true);
        for (p, a) in hint {
            self.make_hint(p, Hint::Video, a);
        }
    }

    fn cancel(&mut self) {
        match std::mem::replace(&mut self.mode, Mode::Idle) {
            Mode::Countdown(c) => {
                c.recorder.stop(true);
                let mut r = c.recorder;
                std::thread::spawn(move || {
                    let _ = r.join();
                });
            }
            Mode::Ask(a) => {
                let _ = a.answer.send(false);
            }
            Mode::Markup(m) => {
                m.remember();
                log(&format!("Markieren abgebrochen ({} Formen verworfen){}", m.shapes.len(), m.stats()));
            }
            _ => {}
        }
        unsafe {
            let _ = ReleaseCapture();
        }
        self.toasts.retain(|t| t.file.is_some() || t.progress);
        self.set_esc(false);
        self.update_timer();
    }

    fn on_escape(&mut self) {
        // Markieren: Esc beendet zuerst den Text bzw. verwirft die gerade gezogene Form
        if let Mode::Markup(m) = &mut self.mode {
            if m.text.is_some() {
                m.commit_text();
                m.sync_palette();
                self.update_timer();
                return;
            }
            if m.cur.is_some() {
                unsafe {
                    let _ = ReleaseCapture();
                }
                m.discard_cur();
                return;
            }
        }
        match &self.mode {
            Mode::Ask(_) => self.answer(false),
            Mode::Markup(_) => self.cancel(),
            Mode::Shot(_) | Mode::Select(_) | Mode::Countdown(_) => self.cancel(),
            _ => {}
        }
    }

    // ---------- Eingaben ----------

    fn on_input(&mut self, h: HWND, m: u32, wparam: usize, x: i32, y: i32) {
        if matches!(self.mode, Mode::Markup(_)) {
            match m {
                WM_KEYDOWN if wparam == VK_ESCAPE.0 as usize => self.on_escape(),
                WM_KEYDOWN => self.markup_key(wparam),
                WM_CHAR => {
                    if let Mode::Markup(mk) = &mut self.mode {
                        mk.type_char(wparam as u16);
                    }
                }
                WM_MOUSEWHEEL => {
                    if let Mode::Markup(mk) = &mut self.mode {
                        mk.wheel(((wparam >> 16) & 0xFFFF) as i16 as i32);
                    }
                }
                _ => {
                    // Ton-Karte und Fertig-Karten bleiben bedienbar
                    if !self.card_click(h, m, x, y) {
                        self.markup_mouse(h, m, wparam, x, y);
                    }
                }
            }
            self.update_timer();
            return;
        }
        if m == WM_CHAR || m == WM_MOUSEWHEEL {
            return;
        }
        if m == WM_KEYDOWN {
            if wparam == VK_ESCAPE.0 as usize {
                self.on_escape();
            } else if wparam == VK_RETURN.0 as usize && matches!(self.mode, Mode::Ask(_)) {
                self.answer(true);
            }
            return;
        }
        if self.card_click(h, m, x, y) {
            return;
        }
        let act = match &self.mode {
            Mode::Shot(_) | Mode::Select(_) => self.select_input(h, m, x, y),
            Mode::Recording(r) if m == WM_LBUTTONDOWN && r.pill.hwnd() == h => {
                if contains(&r.stop_btn, x, y) {
                    Act::Stop(false)
                } else if contains(&r.trash_btn, x, y) {
                    Act::Stop(true)
                } else {
                    Act::None
                }
            }
            Mode::Ask(a) if m == WM_LBUTTONDOWN && a.pill.hwnd() == h => {
                if contains(&a.yes, x, y) {
                    Act::Answer(true)
                } else if contains(&a.no, x, y) {
                    Act::Answer(false)
                } else {
                    Act::None
                }
            }
            _ => Act::None,
        };
        match act {
            Act::None => {}
            Act::Cancel => self.cancel(),
            Act::Shot(ov, sel) => {
                if matches!(&self.mode, Mode::Shot(s) if s.markup) {
                    self.begin_markup(ov, sel);
                } else {
                    self.finish_shot(ov, sel);
                }
            }
            Act::Video(ov, sel) => self.begin_countdown(ov, sel),
            Act::Stop(d) => self.stop_recording(d),
            Act::Answer(v) => self.answer(v),
        }
    }

    /// Klick auf die Ton-Karte (Stopp, Verwerfen) oder eine Fertig-Karte (Datei zeigen). true = erledigt.
    fn card_click(&mut self, h: HWND, m: u32, x: i32, y: i32) -> bool {
        if m != WM_LBUTTONDOWN {
            return false;
        }
        if let Some(a) = &self.audio {
            if a.g.hwnd() == h {
                if contains(&a.stop_btn, x, y) {
                    self.stop_audio(false);
                } else if contains(&a.trash_btn, x, y) {
                    self.stop_audio(true);
                }
                return true;
            }
        }
        if let Some(i) = self.toasts.iter().position(|t| t.g.hwnd() == h && t.file.is_some()) {
            let t = self.toasts.remove(i);
            postfach::show_file(t.file.as_ref().unwrap());
            self.update_timer();
            return true;
        }
        false
    }

    fn select_input(&mut self, h: HWND, m: u32, x: i32, y: i32) -> Act {
        let video = matches!(self.mode, Mode::Select(_));
        if m == WM_LBUTTONDOWN {
            self.drop_hints();
        }
        let (ovs, drag, frozen) = match &mut self.mode {
            Mode::Shot(s) => (&mut s.ovs, &mut s.drag, Some(&s.frozen)),
            Mode::Select(s) => (&mut s.ovs, &mut s.drag, None),
            _ => return Act::None,
        };
        let Some(oi) = ovs.iter().position(|o| o.win.hwnd == h) else { return Act::None };
        let p = POINT { x: ovs[oi].mon.rect.left + x, y: ovs[oi].mon.rect.top + y };
        match m {
            WM_RBUTTONDOWN => Act::Cancel,
            WM_LBUTTONDOWN => {
                *drag = Some(Drag { ov: oi, a: p, b: p });
                unsafe {
                    SetCapture(h);
                }
                Act::None
            }
            WM_MOUSEMOVE => {
                if let Some(d) = drag {
                    if d.ov == oi {
                        d.b = p;
                        let sel = rect_from(d.a, d.b, ovs[oi].mon.rect, video);
                        redraw_sel(&mut ovs[oi], sel, frozen);
                    }
                }
                Act::None
            }
            WM_LBUTTONUP => {
                let Some(d) = drag.take() else { return Act::None };
                unsafe {
                    let _ = ReleaseCapture();
                }
                let o = &mut ovs[d.ov];
                let sel = rect_from(d.a, p, o.mon.rect, video);
                let (w, h2) = (sel.right - sel.left, sel.bottom - sel.top);
                let min = if video { 64 } else { 4 };
                if w < min || h2 < min {
                    // zu klein: Auswahl verwerfen, weiter auswaehlen
                    if let Some(bd) = o.bounds.take() {
                        restore(o, bd, frozen);
                        o.win.present(Some(bd));
                    }
                    return Act::None;
                }
                if video {
                    Act::Video(d.ov, sel)
                } else {
                    Act::Shot(d.ov, sel)
                }
            }
            _ => Act::None,
        }
    }

    // ---------- Screenshot ----------

    fn finish_shot(&mut self, ov: usize, sel: RECT) {
        let Mode::Shot(s) = std::mem::replace(&mut self.mode, Mode::Idle) else { return };
        let place = Place::from(&s.ovs[ov].mon);
        let (w, h, px) = s.frozen.crop(sel);
        drop(s); // Overlays schliessen
        self.toasts.retain(|t| t.file.is_some() || t.progress);
        self.set_esc(false);
        self.update_timer();
        save_shot(w, h, px, place, "screenshot");
    }

    // ---------- Markieren ----------

    /// Bereich steht: Overlay bleibt stehen, Groessenanzeige weg, Palette dazu.
    fn begin_markup(&mut self, ov: usize, sel: RECT) {
        let t0 = now_100ns();
        let Mode::Shot(sh) = std::mem::replace(&mut self.mode, Mode::Idle) else { return };
        let ShotSel { frozen, mut ovs, .. } = sh;
        let mon = ovs[ov].mon;
        let s = mon.scale;
        let sw = offset(sel, -mon.rect.left, -mon.rect.top);
        {
            let o = &mut ovs[ov];
            let old = o.bounds.take();
            if let Some(bd) = old {
                restore(o, bd, Some(&frozen));
            }
            let (ox, oy) = (mon.rect.left - frozen.rect.left, mon.rect.top - frozen.rect.top);
            o.win.blit(&frozen.px, frozen.w as usize, offset(sw, ox, oy), sw.left, sw.top);
            draw_frame(&mut o.win, sw, s);
            let nb = frame_bounds(sw, s);
            o.bounds = Some(nb);
            o.win.present(Some(match old {
                Some(b) => union(b, nb),
                None => nb,
            }));
        }
        let (w, h, mut crop) = frozen.crop(sel);
        drop(frozen);
        for p in crop.iter_mut() {
            *p |= 0xFF00_0000;
        }
        let cfg = config::get().markieren;
        let dim_a = ovs[ov].dim_a;
        let mut m = Markup {
            ovs,
            ov,
            sw,
            w: w as i32,
            h: h as i32,
            s,
            place: Place::from(&mon),
            base: crop.clone(),
            crop,
            shapes: Vec::new(),
            redo: Vec::new(),
            cur: None,
            cur_pen: false,
            cur_sp: Spans::default(),
            text: None,
            tool: Tool::from_key(&cfg.werkzeug).unwrap_or(Tool::Arrow),
            color: cfg.farbe.min(markup::COLORS.len() as u8 - 1),
            size: cfg.staerke.min(2),
            pal: build_palette(&mon, sel, dim_a),
            items: Vec::new(),
            hover: None,
            painted: None,
            wheel: 0,
            steps: 0,
            step_sum: 0,
            step_max: 0,
        };
        m.sync_palette();
        if let Some(g) = &m.pal {
            // Die Palette gehoert dem Overlay: Windows haelt ein Fenster immer ueber seinem Besitzer.
            // Ohne das holte ein Klick ins Bild das Overlay vor die Palette.
            unsafe {
                SetWindowLongPtrW(g.hwnd(), GWLP_HWNDPARENT, m.hwnd().0 as isize);
            }
            g.win.show();
        }
        log(&format!("Markieren: Bereich {}x{}, Palette nach {} ms", w, h, (now_100ns() - t0) / 10_000));
        self.mode = Mode::Markup(m);
        self.update_timer();
    }

    fn markup_key(&mut self, vk: usize) {
        let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
        let (ctrl, alt, shift) = (down(VK_CONTROL), down(VK_MENU), down(VK_SHIFT));
        let Mode::Markup(m) = &mut self.mode else { return };
        let mut finish = false;
        match vk {
            // Enter: fertig; Umschalt+Enter im Text: neue Zeile
            0x0D => {
                if m.text.is_some() && shift {
                    m.newline();
                } else {
                    finish = true;
                }
            }
            0x08 => m.backspace(),
            // Strg+Z, Strg+Umschalt+Z, Strg+Y (AltGr meldet sich als Strg+Alt und zaehlt nicht)
            0x5A if ctrl && !alt => {
                if shift {
                    m.redo()
                } else {
                    m.undo()
                }
            }
            0x59 if ctrl && !alt => m.redo(),
            // 1 bis 6, auch auf dem Ziffernblock: Werkzeug
            0x31..=0x36 | 0x61..=0x66 if !ctrl && !alt && m.text.is_none() && m.cur.is_none() => m.set_tool(Tool::ALL[(vk & 0x0F) - 1]),
            _ => {}
        }
        if finish {
            self.finish_markup();
        } else if let Mode::Markup(m) = &mut self.mode {
            m.sync_palette();
        }
    }

    fn markup_mouse(&mut self, h: HWND, msg: u32, wparam: usize, x: i32, y: i32) {
        let mut click = None;
        {
            let Mode::Markup(m) = &mut self.mode else { return };
            let on_pal = m.pal.as_ref().map(|g| g.hwnd() == h).unwrap_or(false);
            if on_pal {
                let it = palette::hit(&m.items, x, y);
                match msg {
                    WM_MOUSEMOVE if m.hover != it => {
                        m.hover = it;
                        m.sync_palette();
                    }
                    WM_LBUTTONDOWN => click = it,
                    _ => {}
                }
            } else {
                if msg == WM_MOUSEMOVE && m.hover.is_some() {
                    m.hover = None;
                    m.sync_palette();
                }
                if h == m.hwnd() {
                    m.pointer(msg, wparam, x, y);
                } else if msg == WM_LBUTTONDOWN {
                    m.commit_text();
                    m.sync_palette();
                }
            }
        }
        if let Some(it) = click {
            self.palette_click(it);
        }
    }

    fn palette_click(&mut self, it: Item) {
        match it {
            Item::Cancel => self.cancel(),
            Item::Done => self.finish_markup(),
            _ => {
                if let Mode::Markup(m) = &mut self.mode {
                    match it {
                        Item::Tool(t) => m.set_tool(t),
                        Item::Color(c) => m.set_color(c),
                        Item::Size(z) => m.set_size(z),
                        Item::Undo => m.undo(),
                        _ => {}
                    }
                    m.sync_palette();
                }
            }
        }
    }

    /// Enter oder „Fertig“: Text und laufende Form uebernehmen, Overlay zu, Bild speichern.
    fn finish_markup(&mut self) {
        let Mode::Markup(mut m) = std::mem::replace(&mut self.mode, Mode::Idle) else { return };
        unsafe {
            let _ = ReleaseCapture();
        }
        m.commit_cur();
        m.commit_text();
        m.remember();
        log(&format!("Markieren fertig: {} Formen{}", m.shapes.len(), m.stats()));
        let place = m.place;
        let (w, h) = (m.w as u32, m.h as u32);
        let px = std::mem::take(&mut m.base);
        drop(m); // Overlays und Palette schliessen
        self.toasts.retain(|t| t.file.is_some() || t.progress);
        self.set_esc(false);
        self.update_timer();
        save_shot(w, h, px, place, "markiert");
    }

    // ---------- Video ----------

    fn begin_countdown(&mut self, ov: usize, sel: RECT) {
        let Mode::Select(s) = std::mem::replace(&mut self.mode, Mode::Idle) else { return };
        let mon = s.ovs[ov].mon;
        let start_at = now_100ns() + COUNTDOWN_S * 10_000_000;
        let recorder = Recorder::start(mon.handle, mon.rect, sel, start_at, Box::new(|| post(Ev::RecEnded)));
        log(&format!("Countdown, Bereich {:?}", (sel.left, sel.top, sel.right - sel.left, sel.bottom - sel.top)));
        self.toasts.retain(|t| t.file.is_some() || t.progress);
        // Countdown-Karte mittig im Bereich (ueber dem offenen Loch, also ohne Abdunkelung)
        let sc = mon.scale;
        let (w, h) = glass_size(132.0, 132.0, sc);
        let (cx, cy) = ((sel.left + sel.right) / 2, (sel.top + sel.bottom) / 2);
        let card = GlassWin::new(RECT { left: cx - w / 2, top: cy - h / 2, right: cx - w / 2 + w, bottom: cy - h / 2 + h }, sc, true, false, true, None);
        let mut c = Countdown { ovs: s.ovs, ov, sel, start_at, shown: -1, card, recorder, stamp: postfach::stamp_now() };
        draw_countdown(&mut c);
        if let Some(g) = &c.card {
            g.win.show();
        }
        self.mode = Mode::Countdown(c);
        self.update_timer();
    }

    fn begin_recording(&mut self) {
        let Mode::Countdown(c) = std::mem::replace(&mut self.mode, Mode::Idle) else { return };
        let mon = c.ovs[c.ov].mon;
        let sel = c.sel;
        drop(c.ovs);
        drop(c.card);
        self.set_esc(false);
        let s = mon.scale;
        let t = (2.0 * s).round().max(2.0) as i32;
        let Ok(mut border) = Layered::new(inflate(sel, t), true, false, false) else {
            c.recorder.stop(true);
            return;
        };
        let full = border.full();
        border.fill(full, 0);
        border.frame(full, t, pm(SIGNAL.0, SIGNAL.1, SIGNAL.2, 255));
        border.present(None);
        border.show();
        // Aufnahme-Karte unter dem Bereich, sonst darueber, sonst innen unten
        let (pw, ph) = glass_size(372.0, 56.0, s);
        let gap = px(10.0, s);
        let x = ((sel.left + sel.right) / 2 - pw / 2).clamp(mon.rect.left, mon.rect.right - pw);
        let mut y = sel.bottom + t + gap;
        if y + ph > mon.work.bottom {
            y = sel.top - t - gap - ph;
            if y < mon.rect.top {
                y = sel.bottom - gap - ph;
            }
        }
        let Some(pill) = GlassWin::new(RECT { left: x, top: y, right: x + pw, bottom: y + ph }, s, false, false, true, None) else {
            c.recorder.stop(true);
            return;
        };
        let mut r = Rec { mon, border, pill, stop_btn: RECT::default(), trash_btn: RECT::default(), start_at: c.start_at, shown_s: -1, recorder: c.recorder, stamp: c.stamp };
        draw_rec_pill(&mut r);
        r.pill.win.show();
        self.mode = Mode::Recording(r);
        self.report();
        log("Aufnahme laeuft");
        self.update_timer();
    }

    fn stop_recording(&mut self, discard: bool) {
        let Mode::Recording(r) = std::mem::replace(&mut self.mode, Mode::Idle) else { return };
        self.report();
        r.recorder.stop(discard);
        let place = Place::from(&r.mon);
        let near = r.pill.screen_outer();
        let mut recorder = r.recorder;
        let stamp = r.stamp;
        drop(r.border);
        drop(r.pill);
        if discard {
            std::thread::spawn(move || {
                let _ = recorder.join();
            });
            self.make_toast(place, false, t("Aufnahme verworfen", "Recording discarded"), Tone::Neutral, Some(1.5), None, false);
            self.update_timer();
            return;
        }
        let (tx, rx) = channel::<bool>();
        std::thread::spawn(move || finisher(recorder, rx, stamp));
        self.finishing += 1;
        self.show_ask(place, near, tx);
    }

    fn show_ask(&mut self, place: Place, near: RECT, answer: Sender<bool>) {
        let s = place.scale;
        let (pw, ph) = glass_size(392.0, 56.0, s);
        let x = (near.left + near.right) / 2 - pw / 2;
        let y = near.top;
        let Some(pill) = GlassWin::new(RECT { left: x, top: y, right: x + pw, bottom: y + ph }, s, false, true, false, None) else {
            let _ = answer.send(true);
            return;
        };
        let mut a = Ask { pill, yes: RECT::default(), no: RECT::default(), until: now_100ns() + ASK_S * 10_000_000, shown: -1, answer, place };
        draw_ask(&mut a);
        a.pill.win.show();
        unsafe {
            let _ = SetForegroundWindow(a.pill.hwnd());
        }
        self.mode = Mode::Ask(a);
        self.set_esc(true);
        self.update_timer();
    }

    fn answer(&mut self, with_audio: bool) {
        let Mode::Ask(a) = std::mem::replace(&mut self.mode, Mode::Idle) else { return };
        log(&format!("Ton-Frage: {}", if with_audio { "mit Ton" } else { "ohne Ton" }));
        let _ = a.answer.send(with_audio);
        self.set_esc(false);
        let place = a.place;
        drop(a.pill);
        self.make_toast(monitor_place_primary(place), true, t("Video wird erstellt …", "Creating video …"), Tone::Busy, None, None, true);
    }

    // ---------- Ereignisse und Takt ----------

    fn on_event(&mut self, ev: Ev) {
        match ev {
            Ev::ShotSaved(r, place) => match r {
                Ok(_) => self.make_toast(place, false, t("Kopiert · gespeichert", "Copied · saved"), Tone::Success, Some(1.5), None, false),
                Err(e) => self.make_toast(place, false, &format!("{}: {e}", t("Fehler", "Error")), Tone::Warn, Some(5.0), None, false),
            },
            Ev::RecEnded => {
                // Endet der Aufnahme-Thread waehrend Countdown oder Aufnahme, ist etwas schiefgegangen.
                if matches!(self.mode, Mode::Countdown(_) | Mode::Recording(_)) {
                    let place = Place::from(&monitors::primary());
                    let mut rec = match std::mem::replace(&mut self.mode, Mode::Idle) {
                        Mode::Countdown(c) => c.recorder,
                        Mode::Recording(r) => r.recorder,
                        _ => unreachable!(),
                    };
                    self.report();
                    self.set_esc(false);
                    let msg = match rec.join() {
                        Err(e) => e,
                        Ok(_) => t("Aufnahme unerwartet beendet", "Recording ended unexpectedly").into(),
                    };
                    self.make_toast(place, false, &format!("{}: {msg}", video_fehler()), Tone::Warn, Some(6.0), None, false);
                }
            }
            Ev::Finalized(r) => {
                self.finishing = self.finishing.saturating_sub(1);
                self.toasts.retain(|t| !t.progress);
                let place = Place::from(&monitors::primary());
                match r {
                    Ok(p) => self.make_toast(place, true, fertig(), Tone::Success, Some(4.0), Some(p), false),
                    Err(e) => self.make_toast(place, true, &format!("{}: {e}", video_fehler()), Tone::Warn, Some(6.0), None, false),
                }
            }
            Ev::AudioEnded => {
                // Endet die laufende Tonaufnahme von selbst, ist etwas schiefgegangen.
                if self.audio.as_ref().map(|a| a.rec.ended()).unwrap_or(false) {
                    let mut a = self.audio.take().unwrap();
                    let place = a.place;
                    let msg = match a.rec.join() {
                        Err(e) => e,
                        Ok(_) => t("Tonaufnahme unerwartet beendet", "Sound recording ended unexpectedly").into(),
                    };
                    drop(a.g);
                    self.report();
                    self.make_toast(place, false, &format!("{}: {msg}", ton_fehler()), Tone::Warn, Some(6.0), None, false);
                }
            }
            Ev::Korrektur(m) => {
                use korrektur::Meldung;
                match m {
                    Meldung::Arbeitet(text) => self.korrektur_toast(&text, Tone::Busy, None),
                    Meldung::Fertig(text) => self.korrektur_toast(&text, Tone::Success, Some(1.6)),
                    Meldung::Unveraendert(text) => self.korrektur_toast(&text, Tone::Neutral, Some(2.2)),
                    Meldung::Hinweis(text) => self.korrektur_toast(&text, Tone::Warn, Some(5.0)),
                }
            }
            Ev::AudioSaved(r) => {
                self.toasts.retain(|t| !t.progress);
                let place = Place::from(&monitors::primary());
                match r {
                    Ok(Some(p)) => self.make_toast(place, true, fertig(), Tone::Success, Some(4.0), Some(p), false),
                    Ok(None) => {}
                    Err(e) => self.make_toast(place, true, &format!("{}: {e}", ton_fehler()), Tone::Warn, Some(6.0), None, false),
                }
            }
        }
        self.update_timer();
    }

    fn on_timer(&mut self) {
        let now = now_100ns();
        self.toasts.retain(|t| t.until.map(|u| now < u).unwrap_or(true));
        let mut go = false;
        let mut timeout = false;
        match &mut self.mode {
            Mode::Countdown(c) => {
                if now >= c.start_at {
                    go = true;
                } else {
                    draw_countdown(c);
                    if let Some(g) = &mut c.card {
                        g.frame();
                    }
                }
            }
            Mode::Recording(r) => {
                // Hintergrund der Glaskarte alle 0,5 s neu holen, darunter laeuft ja das Video
                if now - r.pill.back_at > 5_000_000 {
                    r.pill.refresh_back();
                    r.shown_s = -1;
                }
                draw_rec_pill(r);
                r.pill.frame();
            }
            Mode::Ask(a) => {
                if now >= a.until {
                    timeout = true;
                } else {
                    draw_ask(a);
                }
            }
            Mode::Markup(m) => m.blink(now),
            _ => {}
        }
        if let Some(a) = &mut self.audio {
            if now - a.g.back_at > 5_000_000 {
                a.g.refresh_back();
                a.shown_s = -1;
            }
            audio_frame(a);
        }
        if go {
            self.begin_recording();
        }
        if timeout {
            self.answer(true);
        }
        self.update_timer();
    }
}

// Texte, die an mehreren Stellen stehen. Den Rest einer Fehlermeldung liefert die Aufnahme (technisch, deutsch).
fn fertig() -> &'static str {
    t("Fertig · im Postfach", "Done · in the inbox")
}

fn video_fehler() -> &'static str {
    t("Video-Fehler", "Video error")
}

fn ton_fehler() -> &'static str {
    t("Ton-Fehler", "Sound error")
}

/// Meldungskarte bauen (noch nicht gezeigt).
fn build_toast(place: Place, right: bool, text: &str, tone: Tone, with_file: bool) -> Option<GlassWin> {
    let s = place.scale;
    let fs = px(13.0, s);
    let (tw, th) = layered::measure(text, fs, false);
    let extra = if with_file { t("Anzeigen", "Show") } else { "" };
    let (ew, _) = if extra.is_empty() { (0, 0) } else { layered::measure(extra, px(11.5, s), false) };
    let max_w = ((place.work.right - place.work.left) as f32 * 0.8) as i32;
    let card_w = ((18.0 * s + 12.0 * s + tw as f32 + if ew > 0 { 16.0 * s + ew as f32 } else { 0.0 } + 18.0 * s) / s).min(max_w as f32 / s);
    let (w, h) = glass_size(card_w, 46.0, s);
    let outer = place_bottom(place, w, h, right);
    let mut g = GlassWin::new(outer, s, !with_file, false, false, None)?;
    g.draw(|win, card, s| {
        let cy = (card.top + card.bottom) / 2;
        glass::dot(win, card.left + px(18.0, s) + px(3.0, s), cy, px(6.0, s), tone.color());
        win.text(card.left + px(18.0, s) + px(12.0, s), cy - th / 2, text, fs, false, glass::TEXT);
        if ew > 0 {
            let (_, eh) = layered::measure(extra, px(11.5, s), false);
            win.text(card.right - px(18.0, s) - ew, cy - eh / 2, extra, px(11.5, s), false, glass::MUTED);
        }
    });
    Some(g)
}

/// Hinweiskarte bauen (noch nicht gezeigt).
fn build_hint(place: Place, kind: Hint, dim_a: u32) -> Option<GlassWin> {
    let s = place.scale;
    let (w, h) = glass_size(430.0, 104.0, s);
    let outer = place_bottom(place, w, h, false);
    let mut g = GlassWin::new(outer, s, true, false, false, Some(dim_a))?;
    g.draw(|win, card, s| {
        let (ix, iy) = (card.left + px(20.0, s), card.top + px(17.0, s));
        glass::tool_icon(win, ix, iy, match kind { Hint::Video => Icon::Video, Hint::Markup => Icon::Pencil, Hint::Shot => Icon::Scan }, s);
        let tx = ix + px(30.0, s) + px(11.0, s);
        let (tw, th) = layered::measure(PRODUKT, px(12.5, s), true);
        let ty = iy + px(15.0, s) - th / 2;
        win.text(tx, ty, PRODUKT, px(12.5, s), true, glass::TEXT);
        let what = match kind { Hint::Video => "Video", Hint::Markup => t("Markieren", "Annotate"), Hint::Shot => "Screenshot" };
        win.text(tx + tw + px(9.0, s), ty + px(1.0, s), what, px(11.5, s), false, glass::MUTED);
        let by = card.top + px(63.0, s);
        let main = match kind {
            Hint::Video => t("Bereich für das Video markieren", "Select an area for the video"),
            Hint::Markup => t("Bereich aufziehen, dann zeichnen", "Select an area, then draw"),
            Hint::Shot => t("Bereich markieren", "Select an area"),
        };
        win.text(card.left + px(20.0, s), by, main, px(13.5, s), false, glass::TEXT);
        let help = t("Maus ziehen · Esc zum Abbrechen", "Drag · Esc to cancel");
        let (hw, _) = layered::measure(help, px(11.0, s), false);
        win.text(card.right - px(20.0, s) - hw, by + px(2.0, s), help, px(11.0, s), false, glass::MUTED);
    });
    Some(g)
}

fn monitor_place_primary(fallback: Place) -> Place {
    let m = monitors::primary();
    if m.work.right > m.work.left {
        Place::from(&m)
    } else {
        fallback
    }
}

/// Abdunkeln: rgba(13,20,30,a) ueber das Pixel, deckend.
#[inline]
fn dimmed(p: u32, a: u32) -> u32 {
    let inv = 255 - a;
    let ch = |v: u32, c: u32| (v * inv + c * a) / 255;
    let r = ch((p >> 16) & 0xFF, 13);
    let g = ch((p >> 8) & 0xFF, 20);
    let b = ch(p & 0xFF, 30);
    0xFF00_0000 | (r << 16) | (g << 8) | b
}

/// Grundflaeche im Ausschnitt `r` (Fensterkoordinaten) wiederherstellen.
fn restore(o: &mut Overlay, r: RECT, frozen: Option<&Frozen>) {
    let r = RECT { left: r.left.max(0), top: r.top.max(0), right: r.right.min(o.win.w), bottom: r.bottom.min(o.win.h) };
    let a = o.dim_a;
    match frozen {
        Some(fz) => {
            let (ox, oy) = (o.mon.rect.left - fz.rect.left, o.mon.rect.top - fz.rect.top);
            let w = o.win.w;
            let px = o.win.px();
            for y in r.top..r.bottom {
                for x in r.left..r.right {
                    px[(y * w + x) as usize] = dimmed(fz.px[((oy + y) * fz.w + ox + x) as usize], a);
                }
            }
        }
        None => o.win.fill(r, pm(13, 20, 30, a as u8)),
    }
}

/// Auswahl neu zeichnen: alte Deko weg, Auswahl hell bzw. offen, neue Deko, nur den Ausschnitt zeigen.
fn redraw_sel(o: &mut Overlay, sel_virtual: RECT, frozen: Option<&Frozen>) {
    let s = o.mon.scale;
    let sel = offset(sel_virtual, -o.mon.rect.left, -o.mon.rect.top);
    let nb = decor_bounds(sel, s, o.win.w, o.win.h);
    let dirty = match o.bounds {
        Some(b) => union(b, nb),
        None => nb,
    };
    restore(o, dirty, frozen);
    // Auswahl: im Screenshot das Original, im Video ein (fast) durchsichtiges Loch
    match frozen {
        Some(fz) => {
            let (ox, oy) = (o.mon.rect.left - fz.rect.left, o.mon.rect.top - fz.rect.top);
            o.win.blit(&fz.px, fz.w as usize, offset(sel, ox, oy), sel.left, sel.top);
        }
        None => o.win.fill(sel, 0x0100_0000),
    }
    draw_decor(&mut o.win, sel, s);
    o.bounds = Some(nb);
    o.win.present(Some(dirty));
}

fn draw_countdown(c: &mut Countdown) {
    let left = ((c.start_at - now_100ns()) as f64 / 1e7).ceil().max(1.0) as i64;
    if left == c.shown {
        return;
    }
    c.shown = left;
    if let Some(g) = &mut c.card {
        paint_countdown(g, left);
    }
}

fn paint_countdown(g: &mut GlassWin, left: i64) {
    g.draw(|win, card, s| {
        let text = left.to_string();
        let fs = px(54.0, s);
        let (tw, th) = layered::measure(&text, fs, true);
        let cx = (card.left + card.right) / 2;
        let cy = (card.top + card.bottom) / 2 - px(8.0, s);
        win.text(cx - tw / 2, cy - th / 2, &text, fs, true, glass::TEXT);
        let sub = t("Aufnahme beginnt", "Recording starts");
        let (sw, _) = layered::measure(sub, px(11.0, s), false);
        win.text(cx - sw / 2, card.bottom - px(28.0, s), sub, px(11.0, s), false, glass::MUTED);
    });
}

fn draw_rec_pill(r: &mut Rec) {
    let secs = ((now_100ns() - r.start_at).max(0) / 10_000_000) as i64;
    if secs == r.shown_s {
        return;
    }
    r.shown_s = secs;
    let (stop, trash) = paint_rec(&mut r.pill, secs);
    r.stop_btn = stop;
    r.trash_btn = trash;
}

fn paint_rec(g: &mut GlassWin, secs: i64) -> (RECT, RECT) {
    let mut stop = RECT::default();
    let mut trash = RECT::default();
    g.draw(|win, card, s| {
        let cy = (card.top + card.bottom) / 2;
        let x0 = card.left + px(20.0, s);
        glass::dot(win, x0 + px(4.0, s), cy, px(8.0, s), glass::SIGNAL);
        let fs = px(13.5, s);
        let titel = t("Aufnahme", "Recording");
        let (lw, lh) = layered::measure(titel, fs, false);
        win.text(x0 + px(16.0, s), cy - lh / 2, titel, fs, false, glass::TEXT);
        let time = format!("{:02}:{:02}", secs / 60, secs % 60);
        let (_, th) = layered::measure(&time, px(12.5, s), false);
        win.text(x0 + px(16.0, s) + lw + px(10.0, s), cy - th / 2, &time, px(12.5, s), false, glass::MUTED);
        // Knoepfe rechts: Verwerfen (leise), Stopp (hell, mit Symbol)
        let bh = px(32.0, s);
        let (stopp, verwerfen) = knopf_texte(sprache::aktuell());
        let sw = glass::button_width(stopp, true, s);
        stop = RECT { left: card.right - px(12.0, s) - sw, top: cy - bh / 2, right: card.right - px(12.0, s), bottom: cy - bh / 2 + bh };
        glass::button(win, stop, Btn::Primary, stopp, Some(Icon::Stop), s);
        let vw = glass::button_width(verwerfen, false, s);
        trash = RECT { left: stop.left - px(6.0, s) - vw, top: stop.top, right: stop.left - px(6.0, s), bottom: stop.bottom };
        glass::button(win, trash, Btn::Quiet, verwerfen, None, s);
    });
    (stop, trash)
}

/// Beschriftung der Knoepfe Stopp und Verwerfen (Video- und Ton-Karte).
fn knopf_texte(sp: Sprache) -> (&'static str, &'static str) {
    (sp.waehle("Stopp", "Stop"), sp.waehle("Verwerfen", "Discard"))
}

fn ton_titel(sp: Sprache) -> &'static str {
    sp.waehle("Tonaufnahme", "Sound recording")
}

/// Pegelzeilen der Ton-Karte: Quellenname aus `audio` (bleibt, wie er ist), Beschriftung deutsch und englisch.
const AUDIO_ROWS: [(&str, &str, &str); 2] = [("System", "System", "System"), ("Mikrofon", "Mikro", "Mic")];
const METER_BARS: usize = 12;

fn meter_w() -> f32 {
    METER_BARS as f32 * 3.0 + (METER_BARS - 1) as f32 * 2.0
}

fn clock(secs: i64) -> String {
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
    } else {
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}

/// Kartenbreite (dp) aus den Texten: Punkt, Titel, Zeit, zwei Pegel, Verwerfen, Stopp.
fn audio_card_w(s: f32, sp: Sprache) -> f32 {
    let m = |text: &str, f: f32| layered::measure(text, px(f, s), false).0 as f32 / s;
    let rows: f32 = AUDIO_ROWS.iter().map(|r| m(sp.waehle(r.1, r.2), 11.0) + 6.0 + meter_w()).sum::<f32>() + 14.0;
    let (stopp, verwerfen) = knopf_texte(sp);
    let buttons = (glass::button_width(verwerfen, false, s) + glass::button_width(stopp, true, s)) as f32 / s + 6.0 + 12.0;
    20.0 + 16.0 + m(ton_titel(sp), 13.5) + 10.0 + m("00:00", 12.5) + 24.0 + rows + 18.0 + buttons
}

/// Pegel als Lautheit: -50 dB = leer, 0 dB = voll.
fn level_db(peak: f32) -> f32 {
    if peak <= 0.0 {
        return 0.0;
    }
    ((20.0 * peak.log10() + 50.0) / 50.0).clamp(0.0, 1.0)
}

fn paint_audio(g: &mut GlassWin, secs: i64, sp: Sprache) -> (RECT, RECT, [RECT; 2]) {
    let mut stop = RECT::default();
    let mut trash = RECT::default();
    let mut meters = [RECT::default(); 2];
    g.draw_base(|win, card, s| {
        let cy = (card.top + card.bottom) / 2;
        let x0 = card.left + px(20.0, s);
        glass::dot(win, x0 + px(4.0, s), cy, px(8.0, s), glass::SIGNAL);
        let fs = px(13.5, s);
        let (lw, lh) = layered::measure(ton_titel(sp), fs, false);
        win.text(x0 + px(16.0, s), cy - lh / 2, ton_titel(sp), fs, false, glass::TEXT);
        let time = clock(secs);
        let (_, th) = layered::measure(&time, px(12.5, s), false);
        win.text(x0 + px(16.0, s) + lw + px(10.0, s), cy - th / 2, &time, px(12.5, s), false, glass::MUTED);
        // Knoepfe rechts wie bei der Video-Aufnahme
        let bh = px(32.0, s);
        let (stopp, verwerfen) = knopf_texte(sp);
        let sw = glass::button_width(stopp, true, s);
        stop = RECT { left: card.right - px(12.0, s) - sw, top: cy - bh / 2, right: card.right - px(12.0, s), bottom: cy - bh / 2 + bh };
        glass::button(win, stop, Btn::Primary, stopp, Some(Icon::Stop), s);
        let vw = glass::button_width(verwerfen, false, s);
        trash = RECT { left: stop.left - px(6.0, s) - vw, top: stop.top, right: stop.left - px(6.0, s), bottom: stop.bottom };
        glass::button(win, trash, Btn::Quiet, verwerfen, None, s);
        // Pegel links davon: je Quelle Beschriftung und Balken
        let mut x = trash.left - px(18.0, s);
        for i in (0..AUDIO_ROWS.len()).rev() {
            let label = sp.waehle(AUDIO_ROWS[i].1, AUDIO_ROWS[i].2);
            let mw = px(meter_w(), s);
            let r = RECT { left: x - mw, top: cy - px(11.0, s), right: x, bottom: cy + px(11.0, s) };
            meters[i] = r;
            let (llw, llh) = layered::measure(label, px(11.0, s), false);
            win.text(r.left - px(6.0, s) - llw, cy - llh / 2, label, px(11.0, s), false, glass::MUTED);
            x = r.left - px(6.0, s) - llw - px(14.0, s);
        }
    });
    (stop, trash, meters)
}

/// Balken der Pegelanzeige: mittig hoeher, leichtes Zittern, Farbe der Auswahl.
fn draw_meter(win: &mut Layered, r: RECT, level: f32, live: bool, s: f32) {
    let bw = px(3.0, s).max(2);
    let gap = px(2.0, s).max(1);
    let h = (r.bottom - r.top) as f32;
    let c = if live { pm(SELECTION.0, SELECTION.1, SELECTION.2, 255) } else { pm(SELECTION.0, SELECTION.1, SELECTION.2, 70) };
    let fest = FREI_T.get();
    let t = fest.unwrap_or_else(|| now_100ns() as f64 / 1e7);
    let moving = live && (fest.is_some() || motion_ok());
    for i in 0..METER_BARS {
        let mid = ((i + 1) as f32 / (METER_BARS + 1) as f32 * std::f32::consts::PI).sin();
        let jitter = if moving { 0.75 + 0.25 * (t / 0.09 + i as f64 * 1.7).sin() as f32 } else { 1.0 };
        let bh = (h * level.min(1.0) * mid * jitter).max(3.0 * s).round() as i32;
        let x = r.left + i as i32 * (bw + gap);
        let y = r.top + (r.bottom - r.top - bh) / 2;
        win.round_rect(RECT { left: x, top: y, right: x + bw, bottom: y + bh }, bw as f32 / 2.0, c);
    }
}

/// Ton-Karte fuer den aktuellen Zeitpunkt: Zeit (neu zeichnen nur jede Sekunde), Pegel jedes Bild.
fn audio_frame(a: &mut AudioCard) {
    let secs = (now_100ns() - a.start_at).max(0) / 10_000_000;
    if secs != a.shown_s {
        a.shown_s = secs;
        let (stop, trash, meters) = paint_audio(&mut a.g, secs, a.sp);
        a.stop_btn = stop;
        a.trash_btn = trash;
        a.meters = meters;
    }
    let levels = a.rec.levels.lock().unwrap().clone();
    let mut live = [false; 2];
    for (i, row) in AUDIO_ROWS.iter().enumerate() {
        let v = levels.iter().find(|(n, _)| *n == row.0).map(|(_, l)| level_db(audio::take_level(l)));
        live[i] = v.is_some();
        a.shown[i] = v.unwrap_or(0.0).max(a.shown[i] * 0.8);
    }
    let (meters, shown, s) = (a.meters, a.shown, a.g.s);
    a.g.frame_with(|win| {
        for i in 0..2 {
            draw_meter(win, meters[i], shown[i], live[i], s);
        }
    });
}

/// Monitor unter dem Mauszeiger.
fn cursor_place() -> Place {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
        Place::from(&monitors::info(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST)))
    }
}

fn draw_ask(a: &mut Ask) {
    let left = ((a.until - now_100ns()) as f64 / 1e7).ceil().max(0.0) as i64;
    if left == a.shown {
        return;
    }
    a.shown = left;
    let (yes, no) = paint_ask(&mut a.pill, left);
    a.yes = yes;
    a.no = no;
}

fn paint_ask(g: &mut GlassWin, left: i64) -> (RECT, RECT) {
    let mut yes = RECT::default();
    let mut no = RECT::default();
    g.draw(|win, card, s| {
        let cy = (card.top + card.bottom) / 2;
        let fs = px(13.5, s);
        let q = t("Ton dazunehmen?", "Add sound?");
        let (_, qh) = layered::measure(q, fs, false);
        win.text(card.left + px(20.0, s), cy - qh / 2, q, fs, false, glass::TEXT);
        let bh = px(32.0, s);
        let label_yes = format!("{} · {left}", t("Mit Ton", "With sound"));
        let yw = glass::button_width(&label_yes, true, s);
        yes = RECT { left: card.right - px(12.0, s) - yw, top: cy - bh / 2, right: card.right - px(12.0, s), bottom: cy - bh / 2 + bh };
        glass::button(win, yes, Btn::Primary, &label_yes, Some(Icon::Check), s);
        let ohne = t("Ohne Ton", "Without sound");
        let nw = glass::button_width(ohne, false, s);
        no = RECT { left: yes.left - px(6.0, s) - nw, top: yes.top, right: yes.left - px(6.0, s), bottom: yes.bottom };
        glass::button(win, no, Btn::Action, ohne, None, s);
    });
    (yes, no)
}

/// Vorschau fuer die Sichtpruefung ohne Eingaben: zeichnet alle Glas-Karten unsichtbar und speichert sie
/// als PNG (ueber ihrem echten, weichgezeichneten Hintergrund). Aufruf ueber VICA_VORSCHAU=<Ordner>.
pub fn preview(dir: &std::path::Path) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    layered::register_class(Some(wndproc));
    let _ = std::fs::create_dir_all(dir);
    let m = monitors::primary();
    let place = Place::from(&m);
    let s = m.scale;
    let save = |name: &str, g: &mut GlassWin| {
        let (w, h) = (g.win.w as u32, g.win.h as u32);
        let back = g.back.clone();
        let out: Vec<u32> = g
            .win
            .px()
            .iter()
            .zip(back.iter())
            .map(|(&src, &dst)| {
                let a = (src >> 24) & 0xFF;
                let ch = |sh: u32| (((src >> sh) & 0xFF) + ((dst >> sh) & 0xFF) * (255 - a) / 255).min(255);
                (ch(16) << 16) | (ch(8) << 8) | ch(0)
            })
            .collect();
        match shot::png(w, h, &out) {
            Ok(bytes) => {
                let r = std::fs::write(dir.join(format!("{name}.png")), bytes);
                log(&format!("Vorschau {name}: {w}x{h} {r:?}"));
            }
            Err(e) => log(&format!("Vorschau {name}: PNG-Fehler {e}")),
        }
    };
    let dim = config::dim_alpha();
    if let Some(mut g) = build_hint(place, Hint::Shot, dim) {
        save("1-hinweis-screenshot", &mut g);
    }
    let (cw, ch) = glass_size(132.0, 132.0, s);
    let c = RECT { left: (m.rect.left + m.rect.right - cw) / 2, top: (m.rect.top + m.rect.bottom - ch) / 2, right: 0, bottom: 0 };
    if let Some(mut g) = GlassWin::new(RECT { left: c.left, top: c.top, right: c.left + cw, bottom: c.top + ch }, s, true, false, true, None) {
        paint_countdown(&mut g, 3);
        save("2-countdown", &mut g);
    }
    let (pw, ph) = glass_size(372.0, 56.0, s);
    let r = RECT { left: (m.rect.left + m.rect.right - pw) / 2, top: m.rect.top + px(200.0, s), right: 0, bottom: 0 };
    if let Some(mut g) = GlassWin::new(RECT { left: r.left, top: r.top, right: r.left + pw, bottom: r.top + ph }, s, false, false, true, None) {
        paint_rec(&mut g, 12);
        save("3-aufnahme", &mut g);
    }
    let (aw, ah) = glass_size(392.0, 56.0, s);
    if let Some(mut g) = GlassWin::new(RECT { left: r.left, top: r.top, right: r.left + aw, bottom: r.top + ah }, s, false, true, false, None) {
        paint_ask(&mut g, 6);
        save("4-ton-frage", &mut g);
    }
    if let Some(mut g) = build_toast(place, false, t("Kopiert · gespeichert", "Copied · saved"), Tone::Success, false) {
        save("5-kopiert", &mut g);
    }
    if let Some(mut g) = build_toast(place, true, t("Video wird erstellt …", "Creating video …"), Tone::Busy, false) {
        save("6-wird-erstellt", &mut g);
    }
    if let Some(mut g) = build_toast(place, true, fertig(), Tone::Success, true) {
        save("7-fertig", &mut g);
    }
    let sp = sprache::aktuell();
    let (tw, th) = glass_size(audio_card_w(s, sp), 56.0, s);
    if let Some(mut g) = GlassWin::new(RECT { left: r.left, top: r.top, right: r.left + tw, bottom: r.top + th }, s, false, false, true, None) {
        let (_, _, meters) = paint_audio(&mut g, 754, sp);
        g.frame_with(|win| {
            draw_meter(win, meters[0], 0.55, true, s);
            draw_meter(win, meters[1], 0.85, true, s);
        });
        save("8-tonaufnahme", &mut g);
    }
    if let Some(mut g) = build_toast(place, true, t("Ton wird gespeichert …", "Saving sound …"), Tone::Busy, false) {
        save("9-ton-speichern", &mut g);
    }
    if let Some(mut g) = build_hint(place, Hint::Markup, dim) {
        save("10-hinweis-markieren", &mut g);
    }
    let (pw2, ph2) = glass_size(palette::card_width(s), palette::CARD_H, s);
    if let Some(mut g) = GlassWin::new(RECT { left: r.left, top: r.top, right: r.left + pw2, bottom: r.top + ph2 }, s, false, false, false, Some(dim)) {
        let st = palette::State { tool: Tool::Arrow, color: 0, size: 1, can_undo: true, hover: Some(Item::Tool(Tool::Pen)) };
        g.draw(|win, card, s| {
            palette::paint(win, card, &st, s);
        });
        save("11-palette", &mut g);
    }
    // Alle Formen auf einem ausgedachten Ausschnitt, so wie sie in der Datei landen
    let (fw, fh, bg, shapes) = markup::demo(s);
    let t0 = now_100ns();
    let out = markup::compose(&bg, fw, fh, &shapes, s);
    let ms = (now_100ns() - t0) as f64 / 1e4;
    match shot::png(fw as u32, fh as u32, &out) {
        Ok(bytes) => {
            let r = std::fs::write(dir.join("12-formen.png"), bytes);
            log(&format!("Vorschau 12-formen: {fw}x{fh}, {} Formen in {ms:.1} ms {r:?}", shapes.len()));
        }
        Err(e) => log(&format!("Vorschau 12-formen: PNG-Fehler {e}")),
    }
}

/// Zeichnet eine Karte zweimal (Hintergrund schwarz, dann weiss) und rechnet daraus je Pixel Farbe und
/// Deckung: Der Glasrahmen bleibt durchscheinend, alles ausserhalb der Form ist durchsichtig.
/// Ergebnis: Breite, Hoehe, Pixel als 0xAARRGGBB (nicht vormultipliziert).
fn frei(make: &dyn Fn() -> Option<GlassWin>) -> Option<(i32, i32, Vec<u32>)> {
    let mut shots: Vec<Vec<u32>> = Vec::new();
    let mut size = (0, 0);
    for fill in [0x0000_0000u32, 0x00FF_FFFF] {
        FREI_GRUND.set(Some(fill));
        let g = make();
        FREI_GRUND.set(None);
        let mut g = g?;
        size = (g.win.w, g.win.h);
        shots.push(g.win.px().to_vec());
    }
    let px = shots[0]
        .iter()
        .zip(shots[1].iter())
        .map(|(&b, &w)| {
            let aw = w >> 24;
            let mut diff = 0u32;
            let mut c = [0u32; 3];
            for (k, sh) in [16u32, 8, 0].into_iter().enumerate() {
                let kb = (b >> sh) & 0xFF; // ueber Schwarz
                let kw = (((w >> sh) & 0xFF) + (255 - aw)).min(255); // ueber Weiss
                diff += kw.saturating_sub(kb);
                c[k] = kb;
            }
            let a = 255 - ((diff + 1) / 3).min(255);
            if a == 0 {
                return 0;
            }
            let un = |v: u32| (v * 255 / a).min(255);
            (a << 24) | (un(c[0]) << 16) | (un(c[1]) << 8) | un(c[2])
        })
        .collect();
    Some((size.0, size.1, px))
}

/// Pegel wie bei Sprache: Saetze mit Pausen, darin Silben (rund 4,6 je Sekunde) und Betonung. 0..1.
fn rede(t: f64, saetze: &[(f64, f64)], phase: f64) -> f32 {
    let mut env = 0.0f64;
    for &(a, b) in saetze {
        if t > a && t < b {
            env = ((t - a) / 0.10).min((b - t) / 0.16).min(1.0);
        }
    }
    let silbe = (std::f64::consts::PI * 4.6 * t + phase + 0.9 * (2.1 * t).sin()).sin().abs();
    let betonung = 0.72 + 0.28 * (1.3 * t + phase).sin();
    (env * (0.30 + 0.70 * silbe) * betonung) as f32
}

/// Bildfolge als Raster-Bilder (`<name>-<k>.png`, hoechstens rund 14 Megapixel je Datei) und `<name>.json`.
fn frei_folge(dir: &std::path::Path, name: &str, fps: u32, s: f32, w: i32, h: i32, frames: &[Vec<u32>]) {
    let (w, h) = (w as usize, h as usize);
    let cols = (7600 / w).max(1);
    let per = (14_000_000 / (w * h) / cols).max(1) * cols;
    let mut files = Vec::new();
    for (k, chunk) in frames.chunks(per).enumerate() {
        let rows = chunk.len().div_ceil(cols);
        let (sw, sh) = (cols * w, rows * h);
        let mut px = vec![0u32; sw * sh];
        for (i, f) in chunk.iter().enumerate() {
            let (cx, cy) = (i % cols * w, i / cols * h);
            for y in 0..h {
                px[(cy + y) * sw + cx..][..w].copy_from_slice(&f[y * w..][..w]);
            }
        }
        let file = format!("{name}-{k}.png");
        match shot::png_rgba(sw as u32, sh as u32, &px) {
            Ok(bytes) => {
                let r = std::fs::write(dir.join(&file), bytes);
                log(&format!("Freisteller {file}: {sw}x{sh}, {} Bilder {r:?}", chunk.len()));
            }
            Err(e) => log(&format!("Freisteller {file}: PNG-Fehler {e}")),
        }
        files.push(format!(r#"{{"file":"{file}","frames":{}}}"#, chunk.len()));
    }
    let json = format!(
        r#"{{"w":{w},"h":{h},"cols":{cols},"per":{per},"fps":{fps},"frames":{},"scale":{s},"sheets":[{}]}}"#,
        frames.len(),
        files.join(",")
    );
    let _ = std::fs::write(dir.join(format!("{name}.json")), json);
}

/// Vorschau der App-Karten: dieselben Glas-Karten wie im Programm, mit denselben
/// Zeichenroutinen, aber mit Transparenz statt ueber dem Bildschirm. Einzelbilder als PNG, dazu Bildfolgen
/// (Countdown, Aufnahme, Tonaufnahme mit Pegeln wie bei Sprache) mit laufendem Lichtschweif.
/// Aufruf: VICA_FREISTELLER=<Ordner>, Massstab VICA_FREISTELLER_S (Standard 2),
/// Sprache VICA_FREISTELLER_SPRACHE=de|en (Standard: wie eingestellt).
pub fn freisteller(dir: &std::path::Path) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    if let Some(sp) = std::env::var("VICA_FREISTELLER_SPRACHE").ok().and_then(|v| Sprache::from_key(&v)) {
        sprache::erzwingen(sp);
    }
    layered::register_class(Some(wndproc));
    let _ = std::fs::create_dir_all(dir);
    let s: f32 = std::env::var("VICA_FREISTELLER_S").ok().and_then(|v| v.parse().ok()).unwrap_or(2.0);
    let m = monitors::primary();
    let place = Place { work: m.work, scale: s };
    let dim = config::dim_alpha();
    let sp = sprache::aktuell();
    let (x0, y0) = (m.rect.left + 40, m.rect.top + 40);
    let at = |cw: f32, ch: f32| {
        let (w, h) = glass_size(cw, ch, s);
        RECT { left: x0, top: y0, right: x0 + w, bottom: y0 + h }
    };
    let bild = |name: &str, make: &dyn Fn() -> Option<GlassWin>| match frei(make) {
        Some((w, h, px)) => match shot::png_rgba(w as u32, h as u32, &px) {
            Ok(bytes) => {
                let r = std::fs::write(dir.join(format!("{name}.png")), bytes);
                log(&format!("Freisteller {name}: {w}x{h} {r:?}"));
            }
            Err(e) => log(&format!("Freisteller {name}: PNG-Fehler {e}")),
        },
        None => log(&format!("Freisteller {name}: Karte nicht angelegt")),
    };
    let folge = |name: &str, fps: u32, n: u32, make: &dyn Fn(u32) -> Option<GlassWin>| {
        let mut frames = Vec::new();
        let mut size = (0, 0);
        for i in 0..n {
            FREI_T.set(Some(i as f64 / fps as f64));
            if let Some((w, h, px)) = frei(&|| make(i)) {
                size = (w, h);
                frames.push(px);
            }
        }
        FREI_T.set(None);
        if !frames.is_empty() {
            frei_folge(dir, name, fps, s, size.0, size.1, &frames);
        }
    };

    // Karten ohne Lichtschweif
    bild("hinweis-screenshot", &|| build_hint(place, Hint::Shot, dim));
    bild("hinweis-markieren", &|| build_hint(place, Hint::Markup, dim));
    bild("hinweis-video", &|| build_hint(place, Hint::Video, dim));
    bild("meldung-kopiert", &|| build_toast(place, false, t("Kopiert · gespeichert", "Copied · saved"), Tone::Success, false));
    bild("meldung-video-wird-erstellt", &|| build_toast(place, true, t("Video wird erstellt …", "Creating video …"), Tone::Busy, false));
    bild("meldung-fertig", &|| build_toast(place, true, fertig(), Tone::Success, true));
    bild("meldung-ton-speichern", &|| build_toast(place, true, t("Ton wird gespeichert …", "Saving sound …"), Tone::Busy, false));
    // Meldungen der Korrektur, Farben wie in on_event
    bild("meldung-korrigiere", &|| build_toast(place, false, korrektur::text_arbeitet(false, sp), Tone::Busy, false));
    bild("meldung-korrigiert", &|| build_toast(place, false, korrektur::text_fertig(false, sp), Tone::Success, false));
    bild("meldung-keine-fehler", &|| build_toast(place, false, korrektur::text_unveraendert(false, sp), Tone::Neutral, false));
    bild("meldung-schreibe-um", &|| build_toast(place, false, korrektur::text_arbeitet(true, sp), Tone::Busy, false));
    bild("meldung-umgeschrieben", &|| build_toast(place, false, korrektur::text_fertig(true, sp), Tone::Success, false));
    bild("meldung-nicht-eingesetzt", &|| build_toast(place, false, korrektur::text_liegt_bereit(sp), Tone::Warn, false));
    bild("meldung-kein-text", &|| build_toast(place, false, &korrektur::Fehler::KeineMarkierung.text(sp), Tone::Warn, false));
    bild("ton-frage", &|| {
        let mut g = GlassWin::new(at(392.0, 56.0), s, false, true, false, None)?;
        paint_ask(&mut g, 6);
        Some(g)
    });
    bild("palette", &|| {
        let mut g = GlassWin::new(at(palette::card_width(s), palette::CARD_H), s, false, false, false, Some(dim))?;
        let st = palette::State { tool: Tool::Arrow, color: 0, size: 1, can_undo: true, hover: None };
        g.draw(|win, card, s| {
            palette::paint(win, card, &st, s);
        });
        Some(g)
    });

    // Karten mit Lichtschweif: je ein Standbild und eine Bildfolge
    let fps = 30u32;
    let countdown = |left: i64| {
        let mut g = GlassWin::new(at(132.0, 132.0), s, true, false, true, None)?;
        paint_countdown(&mut g, left);
        Some(g)
    };
    let aufnahme = |secs: i64| {
        let mut g = GlassWin::new(at(372.0, 56.0), s, false, false, true, None)?;
        paint_rec(&mut g, secs);
        Some(g)
    };
    let ton = |secs: i64, system: f32, mikro: f32| {
        let mut g = GlassWin::new(at(audio_card_w(s, sp), 56.0), s, false, false, true, None)?;
        let (_, _, meters) = paint_audio(&mut g, secs, sp);
        g.frame_with(|win| {
            draw_meter(win, meters[0], system, true, s);
            draw_meter(win, meters[1], mikro, true, s);
        });
        Some(g)
    };
    // Gespraech: am Mikrofon wird gesprochen, die Gegenseite (Systemton) antwortet in der Pause.
    let ton_s = 6u32;
    let mikro_saetze = [(0.35, 1.95), (2.35, 3.30), (4.60, 5.90)];
    let system_saetze = [(3.45, 4.45)];
    let mut pegel = Vec::new();
    let mut shown = [0.0f32; 2];
    for i in 0..ton_s * fps {
        let t = i as f64 / fps as f64;
        let v = [rede(t, &system_saetze, 2.0) * 0.85, rede(t, &mikro_saetze, 0.0)];
        for k in 0..2 {
            shown[k] = v[k].max(shown[k] * 0.8);
        }
        pegel.push(shown);
    }

    FREI_T.set(Some(1.3));
    bild("countdown", &|| countdown(3));
    bild("aufnahme", &|| aufnahme(12));
    bild("tonaufnahme", &|| ton(34, pegel[36][0], pegel[36][1]));
    FREI_T.set(None);

    folge("countdown", fps, 3 * fps, &|i| countdown(3 - (i / fps) as i64));
    folge("aufnahme", fps, 4 * fps, &|i| aufnahme((i / fps) as i64));
    folge("tonaufnahme", fps, ton_s * fps, &|i| ton((i / fps) as i64, pegel[i as usize][0], pegel[i as usize][1]));
    log(&format!("Freisteller fertig: {}", dir.display()));
}

/// Selbsttest der Tonaufnahme ueber die echte Steuerung, ohne Tasten und ohne Tauri:
/// starten, `secs` laufen lassen, stoppen (speichern), dann noch einmal starten und beenden (muss sichern).
pub fn selftest_audio(secs: u64) {
    let h = start(Box::new(|o| match o {
        Out::Recording { video, audio } => log(&format!("Ablauf-Test Zustand: Video {video}, Ton {audio}")),
    }));
    h.send(Cmd::Audio);
    std::thread::sleep(Duration::from_secs(secs));
    h.send(Cmd::Audio);
    std::thread::sleep(Duration::from_secs(3));
    h.send(Cmd::Audio);
    std::thread::sleep(Duration::from_secs(2));
    let t0 = now_100ns();
    h.shutdown(Duration::from_secs(10));
    log(&format!("Ablauf-Test: Beenden nach {} ms bestaetigt", (now_100ns() - t0) / 10_000));
}

/// Wartet auf das Ende der Aufnahme und die Ton-Antwort, baut dann das Video fertig.
fn finisher(mut rec: Recorder, answer: Receiver<bool>, stamp: Stamp) {
    let r = match rec.join() {
        Err(e) => Err(e),
        Ok(None) => return,
        Ok(Some(res)) => {
            let with_audio = answer.recv_timeout(std::time::Duration::from_secs(30)).unwrap_or(true);
            match postfach::new_file(&stamp, "video", "mp4") {
                Ok(target) => recorder::finalize(res, with_audio, target),
                Err(e) => Err(e.to_string()),
            }
        }
    };
    post(Ev::Finalized(r));
}

/// PNG bauen, ins Postfach legen und in die Zwischenablage; meldet sich mit Ev::ShotSaved.
fn save_shot(w: u32, h: u32, px: Vec<u32>, place: Place, kind: &'static str) {
    let st = postfach::stamp_now();
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let t0 = now_100ns();
        let r = (|| -> Result<PathBuf, String> {
            let bytes = shot::png(w, h, &px).map_err(|e| format!("PNG: {e}"))?;
            let path = postfach::new_file(&st, kind, "png").map_err(|e| e.to_string())?;
            shot::save(&path, &bytes).map_err(|e| e.to_string())?;
            shot::to_clipboard(w, h, &px, &bytes).map_err(|e| format!("Zwischenablage: {e}"))?;
            let what = if kind == "screenshot" { "Screenshot" } else { "Markiert" };
            log(&format!("{what} {}x{} -> {} ({} Byte, {} ms)", w, h, path.display(), bytes.len(), (now_100ns() - t0) / 10_000));
            Ok(path)
        })();
        post(Ev::ShotSaved(r, place));
    });
}

/// Palette unter dem Bereich; ohne Platz darueber, sonst innen am unteren Rand.
fn build_palette(mon: &Monitor, sel: RECT, dim_a: u32) -> Option<GlassWin> {
    let s = mon.scale;
    let (w, h) = glass_size(palette::card_width(s), palette::CARD_H, s);
    let work = mon.work;
    let edge = px(12.0, s);
    let gap = px(10.0, s) + line_w(s) + corner_th(s);
    let x = ((sel.left + sel.right) / 2 - w / 2).clamp(work.left + edge, (work.right - edge - w).max(work.left + edge));
    let mut y = sel.bottom + gap;
    let mut inside = false;
    if y + h > work.bottom - edge {
        y = sel.top - gap - h;
        if y < work.top + edge {
            y = sel.bottom - px(14.0, s) - h;
            inside = true;
        }
    }
    // Ueber dem abgedunkelten Overlay mit Abdunkelung, innen ueber dem hellen Bereich ohne
    GlassWin::new(RECT { left: x, top: y, right: x + w, bottom: y + h }, s, false, false, false, if inside { None } else { Some(dim_a) })
}

fn dist(a: P, b: P) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

impl Markup {
    fn hwnd(&self) -> HWND {
        self.ovs[self.ov].win.hwnd
    }

    /// Ziel im Overlay-Fenster und das Grundbild, getrennt ausgeliehen.
    fn split(&mut self) -> (Canvas<'_>, &mut Vec<u32>) {
        let win = &mut self.ovs[self.ov].win;
        let stride = win.w;
        (Canvas { px: win.px(), stride, ox: self.sw.left, oy: self.sw.top, w: self.w, h: self.h }, &mut self.base)
    }

    fn present(&self, sp: &Spans) {
        if let Some(b) = sp.bounds() {
            self.ovs[self.ov].win.present(Some(offset(b, self.sw.left, self.sw.top)));
        }
    }

    fn can_undo(&self) -> bool {
        !self.shapes.is_empty() || self.text.as_ref().map(|t| t.t.lines.iter().any(|l| !l.is_empty())).unwrap_or(false)
    }

    /// Palette neu zeichnen, wenn sich etwas Sichtbares geaendert hat.
    fn sync_palette(&mut self) {
        let key = (self.tool, self.color, self.size, self.can_undo(), self.hover);
        if self.painted == Some(key) {
            return;
        }
        self.painted = Some(key);
        let st = palette::State { tool: key.0, color: key.1, size: key.2, can_undo: key.3, hover: key.4 };
        if let Some(g) = &mut self.pal {
            let mut items = Vec::new();
            g.draw(|win, card, s| items = palette::paint(win, card, &st, s));
            self.items = items;
        }
    }

    /// Letzte Wahl merken (nur schreiben, wenn sie sich geaendert hat).
    fn remember(&self) {
        let neu = config::Markieren { werkzeug: self.tool.key().into(), farbe: self.color, staerke: self.size };
        if config::get().markieren != neu {
            config::update(|c| c.markieren = neu);
        }
    }

    fn stats(&self) -> String {
        if self.steps == 0 {
            return String::new();
        }
        format!(", {} Zeichenschritte, Mittel {:.2} ms, laengster {:.2} ms", self.steps, self.step_sum as f64 / self.steps as f64 / 1e4, self.step_max as f64 / 1e4)
    }

    fn set_tool(&mut self, t: Tool) {
        if self.cur.is_some() {
            return;
        }
        self.commit_text();
        self.tool = t;
    }

    fn set_color(&mut self, c: u8) {
        self.color = c.min(markup::COLORS.len() as u8 - 1);
        if let Some(te) = &mut self.text {
            te.t.color = self.color;
            self.show_text();
        }
    }

    fn set_size(&mut self, z: u8) {
        self.size = z.min(2);
        if let Some(te) = &mut self.text {
            te.t.size = self.size;
            self.show_text();
        }
    }

    fn wheel(&mut self, delta: i32) {
        self.wheel += delta;
        if self.wheel.abs() < 120 {
            return;
        }
        let up = self.wheel > 0;
        self.wheel = 0;
        let z = if up { (self.size + 1).min(2) } else { self.size.saturating_sub(1) };
        if z != self.size {
            self.set_size(z);
            self.sync_palette();
        }
    }

    // ---------- Maus ----------

    fn pointer(&mut self, msg: u32, wparam: usize, x: i32, y: i32) {
        let p = P { x: (x - self.sw.left) as f32 + 0.5, y: (y - self.sw.top) as f32 + 0.5 };
        let shift = wparam & 0x0004 != 0; // MK_SHIFT
        match msg {
            WM_LBUTTONDOWN => {
                self.commit_text();
                if contains(&self.sw, x, y) {
                    if self.tool == Tool::Text {
                        self.begin_text(p);
                    } else {
                        let (color, size) = (self.color, self.size);
                        self.cur_pen = self.tool == Tool::Pen;
                        self.cur = Some(match self.tool {
                            Tool::Pen => Shape::Stroke { pts: vec![p], color, size },
                            Tool::Line => Shape::Stroke { pts: vec![p, p], color, size },
                            Tool::Rect => Shape::Rect { a: p, b: p, color, size },
                            Tool::Arrow => Shape::Arrow { a: p, b: p, color, size },
                            Tool::Redact | Tool::Text => Shape::Redact { a: p, b: p },
                        });
                        self.cur_sp = Spans::default();
                        unsafe {
                            SetCapture(self.hwnd());
                        }
                        self.show_cur();
                    }
                }
                self.sync_palette();
            }
            WM_MOUSEMOVE => {
                let (pen, step) = (self.cur_pen, self.s.max(1.0));
                let Some(cur) = self.cur.as_mut() else { return };
                let changed = match cur {
                    Shape::Stroke { pts, .. } if pen => {
                        let l = *pts.last().unwrap();
                        let go = dist(l, p) >= step;
                        if go {
                            pts.push(p);
                        }
                        go
                    }
                    Shape::Stroke { pts, .. } => {
                        let b = markup::snap(Tool::Line, pts[0], p, shift);
                        let go = pts[1] != b;
                        pts[1] = b;
                        go
                    }
                    Shape::Arrow { a, b, .. } => {
                        let nb = markup::snap(Tool::Arrow, *a, p, shift);
                        let go = *b != nb;
                        *b = nb;
                        go
                    }
                    Shape::Rect { a, b, .. } | Shape::Redact { a, b } => {
                        let nb = markup::snap(Tool::Rect, *a, p, shift);
                        let go = *b != nb;
                        *b = nb;
                        go
                    }
                    Shape::Text(_) => false,
                };
                if changed {
                    self.show_cur();
                }
            }
            WM_LBUTTONUP => {
                if self.cur.is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    self.commit_cur();
                    self.sync_palette();
                }
            }
            _ => {}
        }
    }

    /// Laufende Form zeigen: alte Spannen aus dem Grundbild zurueck, neue Form zeichnen.
    /// Beim Pinsel nur die Spannen der letzten Strecke (darin aber alle Strecken, damit Gelenke stimmen).
    fn show_cur(&mut self) {
        let t0 = now_100ns();
        let Some(cur) = self.cur.take() else { return };
        let (s, w, h) = (self.s, self.w, self.h);
        let (draw, dirty) = if self.cur_pen {
            let sp = markup::last_segment_spans(&cur, s, w, h);
            (sp.clone(), sp)
        } else {
            let sp = markup::spans(&cur, s, w, h, false);
            let dirty = self.cur_sp.union(&sp, w, h);
            self.cur_sp = sp.clone();
            (sp, dirty)
        };
        {
            let (mut cv, base) = self.split();
            markup::copy_spans(base, w, &dirty, &mut cv);
            markup::render(&cur, &draw, &mut cv, s);
        }
        self.present(&dirty);
        self.cur = Some(cur);
        let dt = now_100ns() - t0;
        self.steps += 1;
        self.step_sum += dt;
        self.step_max = self.step_max.max(dt);
    }

    /// Laufende Form ins Grundbild uebernehmen (zu kleine Formen fallen weg).
    fn commit_cur(&mut self) {
        let Some(cur) = self.cur.take() else { return };
        let (s, w, h) = (self.s, self.w, self.h);
        let keep = match &cur {
            Shape::Stroke { pts, .. } => self.cur_pen || (pts.len() >= 2 && dist(pts[0], pts[1]) >= 3.0 * s),
            Shape::Rect { a, b, .. } | Shape::Arrow { a, b, .. } | Shape::Redact { a, b } => dist(*a, *b) >= 3.0 * s,
            Shape::Text(_) => true,
        };
        let full = markup::spans(&cur, s, w, h, false);
        let dirty = full.union(&self.cur_sp, w, h);
        {
            let (mut cv, base) = self.split();
            if keep {
                let mut bc = Canvas { px: base.as_mut_slice(), stride: w, ox: 0, oy: 0, w, h };
                markup::render(&cur, &full, &mut bc, s);
            }
            markup::copy_spans(base, w, &dirty, &mut cv);
        }
        self.present(&dirty);
        self.cur_sp = Spans::default();
        if keep {
            self.shapes.push(cur);
            self.redo.clear();
        }
    }

    fn discard_cur(&mut self) {
        let Some(cur) = self.cur.take() else { return };
        let (s, w, h) = (self.s, self.w, self.h);
        let dirty = markup::spans(&cur, s, w, h, false).union(&self.cur_sp, w, h);
        {
            let (mut cv, base) = self.split();
            markup::copy_spans(base, w, &dirty, &mut cv);
        }
        self.present(&dirty);
        self.cur_sp = Spans::default();
    }

    // ---------- Text ----------

    fn begin_text(&mut self, p: P) {
        let fs = markup::FONT_PX[self.size as usize] * self.s;
        self.text = Some(TextEdit {
            t: TextShape { x: p.x, y: p.y - fs * 0.6, lines: vec![String::new()], color: self.color, size: self.size },
            sp: Spans::default(),
            caret_on: true,
            caret_at: now_100ns(),
            high: None,
        });
        self.show_text();
    }

    /// Text samt Schreibmarke neu zeigen.
    fn show_text(&mut self) {
        let Some(te) = self.text.as_ref() else { return };
        let (s, w, h) = (self.s, self.w, self.h);
        let (t, old, caret) = (te.t.clone(), te.sp.clone(), te.caret_on);
        let shape = Shape::Text(t.clone());
        let sp = markup::spans(&shape, s, w, h, true);
        let dirty = old.union(&sp, w, h);
        {
            let (mut cv, base) = self.split();
            markup::copy_spans(base, w, &dirty, &mut cv);
            markup::render(&shape, &sp, &mut cv, s);
            if caret {
                markup::render_caret(&t, &mut cv, s);
            }
        }
        self.present(&dirty);
        if let Some(te) = self.text.as_mut() {
            te.sp = sp;
        }
    }

    fn touched(&mut self) {
        if let Some(te) = self.text.as_mut() {
            te.caret_on = true;
            te.caret_at = now_100ns();
        }
        self.show_text();
    }

    fn type_char(&mut self, u: u16) {
        let Some(te) = self.text.as_mut() else { return };
        let ch = if (0xD800..0xDC00).contains(&u) {
            te.high = Some(u);
            return;
        } else if (0xDC00..0xE000).contains(&u) {
            te.high.take().and_then(|hi| char::decode_utf16([hi, u]).next()).and_then(|r| r.ok())
        } else if u < 0x20 || u == 0x7F {
            None
        } else {
            char::from_u32(u as u32)
        };
        let Some(ch) = ch else { return };
        if te.t.lines.is_empty() {
            te.t.lines.push(String::new());
        }
        te.t.lines.last_mut().unwrap().push(ch);
        self.touched();
    }

    fn backspace(&mut self) {
        let Some(te) = self.text.as_mut() else { return };
        let n = te.t.lines.len();
        if n > 1 && te.t.lines[n - 1].is_empty() {
            te.t.lines.pop();
        } else if let Some(l) = te.t.lines.last_mut() {
            l.pop();
        }
        self.touched();
    }

    fn newline(&mut self) {
        let Some(te) = self.text.as_mut() else { return };
        te.t.lines.push(String::new());
        self.touched();
    }

    /// Text ins Grundbild uebernehmen (leerer Text faellt weg); Schreibmarke verschwindet.
    fn commit_text(&mut self) {
        let Some(te) = self.text.take() else { return };
        let (s, w, h) = (self.s, self.w, self.h);
        let keep = !te.t.is_blank();
        let shape = Shape::Text(te.t);
        {
            let (mut cv, base) = self.split();
            if keep {
                let sp = markup::spans(&shape, s, w, h, false);
                let mut bc = Canvas { px: base.as_mut_slice(), stride: w, ox: 0, oy: 0, w, h };
                markup::render(&shape, &sp, &mut bc, s);
            }
            markup::copy_spans(base, w, &te.sp, &mut cv);
        }
        self.present(&te.sp);
        if keep {
            self.shapes.push(shape);
            self.redo.clear();
        }
    }

    fn blink(&mut self, now: i64) {
        let Some(te) = self.text.as_mut() else { return };
        if now - te.caret_at >= 5_300_000 {
            te.caret_on = !te.caret_on;
            te.caret_at = now;
            self.show_text();
        }
    }

    // ---------- Rueckgaengig ----------

    /// Grundbild aus Standbild und allen Formen neu aufbauen und zeigen.
    fn rebuild(&mut self) {
        self.base = markup::compose(&self.crop, self.w, self.h, &self.shapes, self.s);
        let all = Spans::rect(RECT { left: 0, top: 0, right: self.w, bottom: self.h });
        {
            let w = self.w;
            let (mut cv, base) = self.split();
            markup::copy_spans(base, w, &all, &mut cv);
        }
        self.present(&all);
        if self.text.is_some() {
            if let Some(te) = self.text.as_mut() {
                te.sp = Spans::default();
            }
            self.show_text();
        }
    }

    fn undo(&mut self) {
        if self.cur.is_some() {
            return;
        }
        if let Some(te) = self.text.as_mut() {
            // Erst den laufenden Text leeren, dann ihn beenden
            if te.t.lines.iter().any(|l| !l.is_empty()) {
                te.t.lines = vec![String::new()];
                self.touched();
            } else {
                let sp = te.sp.clone();
                self.text = None;
                {
                    let w = self.w;
                    let (mut cv, base) = self.split();
                    markup::copy_spans(base, w, &sp, &mut cv);
                }
                self.present(&sp);
            }
            return;
        }
        if let Some(sh) = self.shapes.pop() {
            self.redo.push(sh);
            self.rebuild();
        }
    }

    fn redo(&mut self) {
        if self.text.is_some() || self.cur.is_some() {
            return;
        }
        let Some(sh) = self.redo.pop() else { return };
        let (s, w, h) = (self.s, self.w, self.h);
        let sp = markup::spans(&sh, s, w, h, false);
        {
            let (mut cv, base) = self.split();
            {
                let mut bc = Canvas { px: base.as_mut_slice(), stride: w, ox: 0, oy: 0, w, h };
                markup::render(&sh, &sp, &mut bc, s);
            }
            markup::copy_spans(base, w, &sp, &mut cv);
        }
        self.present(&sp);
        self.shapes.push(sh);
    }
}

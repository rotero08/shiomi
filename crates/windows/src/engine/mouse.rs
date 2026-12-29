//! The mouse over our picture. The real pointer stays in the game's own window, always at the dot that belongs to the
//! place in the big picture. So every click is a real click, for every kind of program. Windows does not show that
//! pointer, and we show one where the player believes it to be.
//!
//! A hook hears each movement before Windows does it. It has a thread of its own, because Windows waits for it: for as
//! long as it thinks, the mouse stands still. If this program ends, Windows takes the hook away and shows its pointer
//! again by itself.
use std::{
    cell::{OnceCell, RefCell},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use shiocore::{Pointer as Wanted, PointerSize, Rect};
use shiocore_engine::{answers::Answers, chatty, frame, say};
use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        Input::KeyboardAndMouse::*,
        Magnification::{MagInitialize, MagShowSystemCursor},
        WindowsAndMessaging::*,
    },
};

use super::{
    grown::Grown,
    layout::Cover,
    listener::Listener,
    pointer::{self, Pointer},
    post::{News, Post},
    seen::{self, Id, Point},
    steps::Steps,
    turning::Turning,
};

/// The main thread changed something, so everything has to be looked at again.
const LOOK: u32 = WM_APP + 1;
/// Our picture was brought to the top, and the pointer has to lie above it.
const RISE: u32 = WM_APP + 2;
/// A 3D game shows its pointer again for so long until we believe it. Some let it blink for one picture.
const SHOWN: Duration = Duration::from_millis(100);
/// If a game needs longer to come to the front, the player does not think of that press any more.
const FRONT: Duration = Duration::from_millis(1000);
/// The mouse stands still while we think. Longer than this is worth a line in the log.
const LONG: Duration = Duration::from_millis(5);
/// The mouse has stopped if it does not move for so many milliseconds.
const STOPS: u32 = 30;
/// The left button, see `button_of`.
const LEFT: u32 = 1;
/// So far the pointer goes until a covered place is told again.
const NEXT: i32 = 16;
/// Our own mark on what we send.
const OURS: usize = 0x5348_494F;
/// The same for a click that is meant for a window of ours.
const KNOCK: usize = OURS + 1;

/// How everything stands, in dots of the desktop. The main thread writes a new one after each change.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Map {
    /// Our window. None: nothing of us is on the screen.
    pub ours: Option<Rect>,
    /// The bar and the edges that are ours. None: full screen.
    pub frame: Option<frame::Frame>,
    /// The game, or one of its boxes, has the keyboard.
    pub active: bool,
    /// One of the game's windows is on its way to another place.
    pub moving: bool,
    /// The game's windows, the top one first. The last one is its picture.
    pub parts: Vec<Part>,
    /// Windows of other programs that lie over our picture.
    pub covers: Vec<Cover>,
    /// Where a pointer can be, and the scale of the desktop there.
    pub screens: Vec<(Rect, f64)>,
    /// Where people look for a bar, see `Event::Edge`.
    pub edge: Rect,
    /// How many times bigger the picture is.
    pub times: f64,
    pub pointer: Wanted,
    pub mouse: shiocore::Mouse,
}

/// One window of the game.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Part {
    pub id: Id,
    /// Where the player sees it.
    pub big: Rect,
    /// Where it really is.
    pub real: Rect,
    /// Windows itself makes it bigger, across and down.
    pub grown: Option<[Grown; 2]>,
}

/// What the player did with the mouse that the main thread has to know.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Did {
    /// The pointer is at the upper edge of the picture, or not any more.
    Edge(bool),
    /// A button was pressed on our own bar or edge, here.
    Pressed(frame::Part, Point),
    Dragged(Point),
    LetGo(Point),
    /// A press on our picture while another program is in front.
    WantsFront,
    /// The player points at our picture, but the window of another program covers this real place, or it is not on the screen.
    Blocked(Point),
    /// This button has to go down, or up, once more: `mouse::send`. If the thread of the hook did it, Windows would
    /// wait for that same thread.
    Again(u32, bool),
}

impl Part {
    /// The dot of the real window that belongs to this place. `free`: also beside the window, for a movement that began
    /// in it.
    pub fn to_game(&self, at: Point, free: bool) -> Point {
        let one = |at: i32, big: i32, long: i32, real: i32, own: i32, grown: Option<Grown>| {
            let dot = (f64::from(at - big) + 0.5) * f64::from(own) / f64::from(long.max(1));
            let dot = if free { dot } else { dot.clamp(0.0, (f64::from(own) - 0.001).max(0.0)) };
            grown.map_or(real + dot.floor() as i32, |grown| grown.aim(f64::from(real) + dot))
        };
        let (big, real, [across, down]) = self.all();
        (one(at.0, big.x, big.w, real.x, real.w, across), one(at.1, big.y, big.h, real.y, real.h, down))
    }
    /// The way back: the middle of the place that belongs to this dot.
    pub fn to_player(&self, at: Point) -> Point {
        let one = |at: i32, big: i32, long: i32, real: i32, own: i32, grown: Option<Grown>| {
            let middle = grown.map_or(f64::from(at) + 0.5, |grown| grown.middle(at));
            big + ((middle - f64::from(real)) * f64::from(long) / f64::from(own.max(1))) as i32
        };
        let (big, real, [across, down]) = self.all();
        (one(at.0, big.x, big.w, real.x, real.w, across), one(at.1, big.y, big.h, real.y, real.h, down))
    }
    fn all(&self) -> (&Rect, &Rect, [Option<Grown>; 2]) {
        (&self.big, &self.real, self.grown.map_or([None; 2], |both| both.map(Some)))
    }
}

fn holds(place: &Rect, at: Point) -> bool {
    place.contains(at.0.into(), at.1.into())
}

/// Does the mouse belong to one of these other windows there?
fn take<'a>(covers: impl Iterator<Item = &'a Cover>, at: Point) -> bool {
    // Windows needs two or three millionths of a second for the answer.
    let there = OnceCell::new();
    let asked = |cover: &Cover| *there.get_or_init(|| seen::at(at)) == cover.id;
    covers.filter(|cover| holds(&cover.place, at)).any(|cover| cover.whole || asked(cover))
}

impl Map {
    /// This place of the desktop belongs to us.
    fn is_ours(&self, at: Point) -> bool {
        let reach = self.frame.map(|frame| frame.reach()).or(self.ours);
        let there = reach.is_some_and(|ours| holds(&ours, at)) || self.box_at(at);
        there && !take(self.covers.iter(), at)
    }
    /// The player's pointer is ours there. Over the picture only while the game is in front, because otherwise the window
    /// of another program can lie over the game's own one.
    fn wants(&self, at: Point) -> bool {
        self.is_ours(at) && (self.active || self.frame_at(at).is_some())
    }
    /// A box or menu of the game is shown there.
    fn box_at(&self, at: Point) -> bool {
        self.parts.split_last().is_some_and(|(_, boxes)| boxes.iter().any(|part| holds(&part.big, at)))
    }
    /// What of our own bar and edges is there.
    fn frame_at(&self, at: Point) -> Option<frame::Part> {
        let part = self.frame?.part((f64::from(at.0) + 0.5, f64::from(at.1) + 0.5));
        part.filter(|_| !self.box_at(at))
    }
    /// Windows itself makes a window of the game bigger.
    fn has_grown(&self) -> bool {
        self.parts.iter().any(|part| part.grown.is_some())
    }
    /// The real place of the game's picture.
    fn game(&self) -> Option<&Rect> {
        self.parts.last().map(|game| &game.real)
    }
    /// The window of the game that the player sees there. Beside the picture it is the picture.
    fn part_at(&self, at: Point) -> Option<&Part> {
        self.parts.iter().find(|part| holds(&part.big, at)).or(self.parts.last())
    }
    /// The real place for the pointer.
    fn target(&self, at: Point) -> Point {
        let Some(part) = self.part_at(at) else { return at };
        let to = part.to_game(at, false);
        // Another window of the game can really lie there, although the player sees it somewhere else. Then the pointer
        // goes beside it.
        let before = self.parts.iter().take_while(|other| other.id != part.id);
        let over: Vec<&Rect> = before.map(|other| &other.real).filter(|real| holds(real, to)).collect();
        let Some(over) = over.first() else { return to };
        let beside = [(over.x - 1, to.1), (over.right(), to.1), (to.0, over.y - 1), (to.0, over.bottom())];
        let far = |at: &Point| (at.0 - to.0).abs() + (at.1 - to.1).abs();
        beside.into_iter().filter(|at| holds(&part.real, *at)).min_by_key(far).unwrap_or(to)
    }
    /// Can the real pointer go to the dot that the player sees there? In full screen a game can be a bit bigger than the
    /// screen. In our window everything that can be seen can be reached too, see `below.rs`.
    fn reaches(&self, at: Point) -> bool {
        let to = self.target(at);
        self.frame.is_some() || self.on_screen(to) == to
    }
    /// The first and the last dot of the part of our picture that belongs to `clip`. None: that holds no pointer in the
    /// game's window.
    fn held_in(&self, clip: &Rect) -> Option<(Point, Point)> {
        let game = self.parts.last()?;
        if self.screens.iter().all(|(screen, _)| screen.common(clip) == Some(*screen)) {
            return None;
        }
        let part = clip.common(&game.real)?;
        Some((game.to_player((part.x, part.y)), game.to_player((part.right() - 1, part.bottom() - 1))))
    }
    /// The nearest place where a pointer can be.
    fn on_screen(&self, at: Point) -> Point {
        let far = |to: &Point| i64::from(to.0 - at.0).pow(2) + i64::from(to.1 - at.1).pow(2);
        self.screens.iter().map(|(screen, _)| screen.nearest(at)).min_by_key(far).unwrap_or(at)
    }
    fn scale_at(&self, at: Point) -> f64 {
        self.screens.iter().find(|(screen, _)| holds(screen, at)).map_or(1.0, |(_, scale)| *scale)
    }
}

/// What both threads know.
#[derive(Default)]
struct Shared {
    map: Mutex<Arc<Map>>,
    /// Where the player's pointer is: two numbers in one. `NOWHERE`: it is the real one.
    at: AtomicU64,
}

const NOWHERE: u64 = u64::MAX;

/// The other end of the thread. When this is dropped, the mouse is as before.
pub struct Mouse {
    thread: Listener,
    shared: Arc<Shared>,
}

impl Mouse {
    pub fn new(post: Post) -> Result<Self> {
        let shared = Arc::new(Shared { at: NOWHERE.into(), ..Shared::default() });
        let theirs = shared.clone();
        let thread = Listener::new("mouse", move || Hooks::new(theirs, post), listen);
        Ok(Self { thread: thread.context("the mouse cannot be heard")?, shared })
    }

    pub fn set(&self, map: Map) {
        let mut place = self.shared.map.lock().unwrap_or_else(PoisonError::into_inner);
        if **place != map {
            *place = Arc::new(map);
            drop(place);
            self.thread.say(LOOK);
        }
    }
    /// Where the player sees the pointer over our picture. For the report.
    pub fn at(&self) -> Option<Point> {
        let at = self.shared.at.load(Ordering::Relaxed);
        (at != NOWHERE).then_some(((at >> 32) as i32, at as i32))
    }
    /// The game drew something. Then it may have moved its pointer by itself too.
    pub fn look(&self) {
        self.thread.say(LOOK);
    }
    pub fn rise(&self) {
        self.thread.say(RISE);
    }
}

thread_local! {
    /// What the hook works with. Windows gives it nothing of ours when it calls.
    static HAND: RefCell<Option<Hand>> = const { RefCell::new(None) };
}

/// While this lives, the mouse is heard.
struct Hooks {
    mouse: HHOOK,
    pointer: Vec<HWINEVENTHOOK>,
}

impl Hooks {
    fn new(shared: Arc<Shared>, post: Post) -> Result<Self> {
        let hand = Hand::new(shared, post)?;
        HAND.set(Some(hand));
        unsafe {
            // Only for hiding the pointer.
            _ = MagInitialize();
            _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            let program = GetModuleHandleW(None)?;
            let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(heard), Some(program.into()), 0)?;
            let how = WINEVENT_OUTOFCONTEXT;
            let hook = |what| SetWinEventHook(what, what, None, Some(changed), 0, 0, how);
            let pointer = [EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE, EVENT_OBJECT_NAMECHANGE].map(hook).into();
            Ok(Self { mouse, pointer })
        }
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        unsafe {
            _ = UnhookWindowsHookEx(self.mouse);
            for hook in self.pointer.drain(..) {
                _ = UnhookWinEvent(hook);
            }
        }
        if let Some(mut hand) = HAND.take() {
            hand.let_go();
        }
    }
}

fn listen() {
    let mut message = MSG::default();
    // SAFETY: the plain way of every program with windows.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            match message.message {
                LOOK => with_hand(Hand::look),
                RISE => with_hand(|hand| hand.pointer.rise()),
                WM_TIMER if message.hwnd.is_invalid() => with_hand(|hand| hand.woke(message.wParam.0)),
                WM_INPUT => {
                    with_hand(|hand| hand.steps.told(&message));
                    DispatchMessageW(&message);
                }
                _ => _ = DispatchMessageW(&message),
            }
        }
    }
}

fn with_hand(work: impl FnOnce(&mut Hand)) {
    let since = Instant::now();
    HAND.with(|hand| {
        // Windows can call us from inside of its own functions. Then the first call goes on afterwards.
        if let Ok(mut hand) = hand.try_borrow_mut()
            && let Some(hand) = hand.as_mut()
        {
            work(hand);
        }
    });
    if chatty() && since.elapsed() > LONG {
        say!("the mouse had to wait {:?} for us", since.elapsed());
    }
}

/// Windows does not go on before this has answered.
unsafe extern "system" fn heard(code: i32, what: WPARAM, about: LPARAM) -> LRESULT {
    let mut eaten = false;
    if code >= 0 {
        // SAFETY: that is what Windows promises for this kind of hook.
        let about = unsafe { &*(about.0 as *const MSLLHOOKSTRUCT) };
        let what = what.0 as u32;
        match about.dwExtraInfo {
            KNOCK => {}
            OURS => {
                if let Some((button, down)) = button_of(what, about) {
                    with_hand(|hand| eaten = !hand.comes_again(button, down));
                }
            }
            _ => with_hand(|hand| eaten = hand.hears(what, about)),
        }
    }
    if eaten { LRESULT(1) } else { unsafe { CallNextHookEx(None, code, what, about) } }
}

/// The pointer looks different, or was hidden or shown.
unsafe extern "system" fn changed(_: HWINEVENTHOOK, _: u32, _: HWND, part: i32, _: i32, _: u32, _: u32) {
    if part == OBJID_CURSOR.0 {
        with_hand(Hand::dress);
    }
}

struct Hand {
    shared: Arc<Shared>,
    map: Arc<Map>,
    post: Post,
    pointer: Pointer,
    /// Where the player's pointer is. None: it is the real one, and we have nothing to do with it.
    at: Option<Point>,
    /// Where we put the real one.
    put: Point,
    /// A button was pressed over this window. Until it is let go, everything goes there.
    held: Option<Held>,
    /// It holds our window at a corner.
    corner: Option<frame::Hold>,
    late: Option<Late>,
    /// Where the real place of the pointer was covered by another program, and the main thread knows it.
    blocked: Option<Point>,
    /// The buttons that are pressed, one bit for each.
    pressed: u32,
    /// What the movements mean: steps, or places.
    steps: Steps,
    /// The pointer of Windows is hidden by us.
    hides: bool,
    answers: Answers,
    turning: Turning,
    /// The game turns its view with the mouse, so it gets every movement as it is.
    through: bool,
    /// That stands in the log.
    said: bool,
    /// Since when the game shows its pointer again meanwhile.
    shows: Option<Instant>,
    /// The part of our own bar and edges where the pointer is.
    on: Option<frame::Part>,
    at_edge: bool,
    /// The clock that looks again.
    again: usize,
    /// What is left of a step after the whole dots. See `Hand::stepped`.
    rest: (f64, f64),
    /// The clock that hides a resting pointer.
    sleeps: usize,
    /// The clock that looks whether the mouse has stopped.
    stops: usize,
    sleeping: bool,
}

/// Who moves the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum From {
    Mouse,
    Pen,
    Program,
}

/// A press on our picture that would not have reached the right dot of the game, for example because another program was in
/// front. The game hears it as soon as it can, and at the place where it was. Until then the real pointer waits there.
#[derive(Clone, Copy, Debug)]
struct Late {
    since: Instant,
    button: u32,
    at: Point,
    step: Step,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// The game is not in front yet, or not at its place.
    Waits,
    /// The main thread presses the button once more.
    Sent,
    /// The game has heard it. Now the pointer may go on.
    Heard,
}

/// What a pressed button belongs to.
#[derive(Clone, Debug, PartialEq)]
enum Held {
    /// A window of the game, as it stood when the button was pressed. When the player moves a box, both move together.
    Game(Part),
    /// This part of our own bar and edges.
    Ours(frame::Part),
    /// Nobody: the game is not in front.
    Nothing,
}

/// Windows only lets a program bring a window to the front if it gave the last input. An empty movement is enough. The
/// answer: Windows did it. While a part of Windows itself is in front it says no, and then only a `Door` helps.
pub fn bring_to_front(window: HWND) -> bool {
    send_input(&[MOUSEEVENTF_MOVE], 0, OURS);
    let done = unsafe { SetForegroundWindow(window) }.as_bool();
    let front = seen::front();
    // From one window to the next nobody is in front for a moment.
    done && (front == 0 || seen::process_of(front) == seen::process_of(seen::id(window)))
}

/// A click for a window of ours, where the pointer really is.
pub fn knock() {
    send_input(&[MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP], 0, KNOCK);
}

/// One bit for each button, and whether it goes down.
fn button_of(what: u32, about: &MSLLHOOKSTRUCT) -> Option<(u32, bool)> {
    // The upper half says which of the two at the side.
    let side = 8 << (about.mouseData >> 17);
    Some(match what {
        WM_LBUTTONDOWN => (1, true),
        WM_LBUTTONUP => (1, false),
        WM_RBUTTONDOWN => (2, true),
        WM_RBUTTONUP => (2, false),
        WM_MBUTTONDOWN => (4, true),
        WM_MBUTTONUP => (4, false),
        WM_XBUTTONDOWN => (side, true),
        WM_XBUTTONUP => (side, false),
        _ => return None,
    })
}

/// Presses a button, or lets it go. `button`: one bit, as in `button_of`. Never from the thread of the hook.
pub fn send(button: u32, down: bool) {
    // For left-handed people Windows turns the two around once more.
    let turned = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    let button = if turned && button < 4 { button ^ 3 } else { button };
    let (pressed, let_go, which) = match button {
        1 => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, 0),
        2 => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, 0),
        4 => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, 0),
        side => (MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, side >> 3),
    };
    send_input(&[if down { pressed } else { let_go }], which, OURS);
}

/// All of it together, so that nothing else comes between.
fn send_input(all: &[MOUSE_EVENT_FLAGS], data: u32, mark: usize) {
    let input = |what: &MOUSE_EVENT_FLAGS| {
        let mi = MOUSEINPUT { dwFlags: *what, mouseData: data, dwExtraInfo: mark, ..Default::default() };
        INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } }
    };
    let all: Vec<_> = all.iter().map(input).collect();
    unsafe { SendInput(&all, size_of::<INPUT>() as i32) };
}

/// A step of the mouse, so many times as long. `rest`: what was left of the last ones after the whole dots.
fn scaled(step: Point, times: f64, rest: &mut (f64, f64)) -> Point {
    let one = |step: i32, rest: &mut f64| {
        let all = f64::from(step) * times + *rest;
        *rest = all - all.round();
        all.round() as i32
    };
    (one(step.0, &mut rest.0), one(step.1, &mut rest.1))
}

/// Windows writes this into the movements that come from a pen or a finger.
const PEN: usize = 0xFF51_5700;
const PEN_MASK: usize = 0xFFFF_FF00;

/// Where the real pointer is.
pub fn position() -> Point {
    let mut at = POINT::default();
    _ = unsafe { GetCursorPos(&mut at) };
    (at.x, at.y)
}

impl Hand {
    fn new(shared: Arc<Shared>, post: Post) -> Result<Self> {
        Ok(Self {
            map: Arc::default(),
            shared,
            post,
            pointer: Pointer::new()?,
            at: None,
            put: (0, 0),
            held: None,
            corner: None,
            late: None,
            blocked: None,
            pressed: 0,
            steps: Steps::new(),
            hides: false,
            answers: Answers::default(),
            turning: Turning::default(),
            through: false,
            said: false,
            shows: None,
            on: None,
            at_edge: false,
            again: 0,
            rest: (0.0, 0.0),
            sleeps: 0,
            stops: 0,
            sleeping: false,
        })
    }

    fn tell(&self, did: Did) {
        self.post.send(News::Mouse(did));
    }

    // ---- what Windows says ----

    /// The answer: nobody else hears of it.
    fn hears(&mut self, what: u32, about: &MSLLHOOKSTRUCT) -> bool {
        match (what, button_of(what, about)) {
            (WM_MOUSEMOVE, _) => {
                let from = if about.dwExtraInfo & PEN_MASK == PEN {
                    From::Pen
                } else if about.flags & LLMHF_INJECTED != 0 {
                    From::Program
                } else {
                    From::Mouse
                };
                self.moved((about.pt.x, about.pt.y), from)
            }
            (_, Some((button, true))) => self.button_pressed(button),
            (_, Some((button, false))) => self.button_let_go(button),
            (WM_MOUSEWHEEL | WM_MOUSEHWHEEL, _) => self.wheel_is_lost(),
            _ => false,
        }
    }

    /// `to`: where Windows would put its pointer.
    fn moved(&mut self, to: Point, from: From) -> bool {
        let now = Instant::now();
        let last = std::mem::replace(&mut self.steps.last, to);
        self.look_for_lost_button();
        let real = position();
        let pen = from == From::Pen;
        if to == real && !pen && !self.steps.places {
            // Nothing moves. A program that wants to come to the front sends that, and then Windows has to see it. From a
            // mouse it is a step of less than one dot. Windows counts that by itself, and the game must not hear of it.
            return self.at.is_some() && from == From::Mouse;
        }
        let Some(at) = self.at else {
            let to = self.map.on_screen(to);
            let takes = self.pressed == 0 && self.map.wants(to);
            if takes {
                self.take(to);
            }
            return takes;
        };
        self.answers.player_moved(now);
        let game_moved = real != self.put;
        if game_moved {
            self.answers.game_moved(now, real);
        }
        let was_through = self.through;
        if self.goes_through(now) {
            // A very quick movement must not end on the window of another program, because the next click would go there.
            self.put = self.map.on_screen(self.map.game().map_or(to, |game| game.nearest(to)));
            if self.put != to {
                _ = unsafe { SetCursorPos(self.put.0, self.put.1) };
            }
            return self.put != to;
        }
        let at = if game_moved || was_through { self.seen_at(real) } else { at };
        if pen {
            self.steps.places = true;
        }
        let places = pen || self.steps.are_places(now, to, last, real, at);
        let new = if places { to } else { self.stepped(at, real, to) };
        let new = match &mut self.corner {
            Some(hold) => hold.moved((new.0 - at.0, new.1 - at.1)),
            None => new,
        };
        let new = self.kept(self.map.on_screen(new));
        self.woken();
        if self.held.is_none() && self.late.is_none() && !self.map.wants(new) {
            self.at = Some(new);
            self.let_go();
            return true;
        }
        self.go(new);
        if self.map.has_grown() {
            self.stops = unsafe { SetTimer(None, self.stops, STOPS, None) };
        }
        true
    }

    /// Where the player's pointer goes when the real one wants to go from `real` to `to`. Windows makes each step as long as
    /// the screen of the real one needs it, and the player can see theirs on a screen with another scale.
    fn stepped(&mut self, at: Point, real: Point, to: Point) -> Point {
        let times = self.map.scale_at(at) / self.map.scale_at(real);
        if times == 1.0 {
            self.rest = (0.0, 0.0);
        }
        let step = scaled((to.0 - real.0, to.1 - real.1), times, &mut self.rest);
        (at.0 + step.0, at.1 + step.1)
    }

    /// On a desktop with 125 % each step of a mouse is 1.25 dots long. Windows remembers the rest, and as soon as the hook
    /// has ended, it adds that to the place we chose. So an old program can hear the dot beside while the pointer moves.
    /// With a button comes no new rest: if the pointer is put there once more just before, the program hears our place.
    /// If the game itself has moved the pointer meanwhile, it stays there.
    fn put_exactly(&self) {
        if self.is_grown() {
            _ = unsafe { SetCursorPos(self.put.0, self.put.1) };
        }
    }
    /// The mouse has stopped, and the game shall know exactly where. Windows only tells it something if the place changes.
    fn has_stopped(&self) {
        if self.is_grown() && self.pressed == 0 {
            let middle = self.map.game().map_or(self.put, Rect::middle);
            let aside = (self.put.0 + (middle.0 - self.put.0).signum(), self.put.1 + (middle.1 - self.put.1).signum());
            for to in [aside, self.put] {
                _ = unsafe { SetCursorPos(to.0, to.1) };
            }
        }
    }
    /// We have put the pointer over a game that Windows makes bigger.
    fn is_grown(&self) -> bool {
        self.at.is_some() && !self.through && self.map.has_grown() && position() == self.put
    }

    /// Some games hold the pointer in their window, and Windows does that with the real one. Then the player's one stays in
    /// that part of our picture too.
    fn kept(&self, at: Point) -> Point {
        let mut clip = RECT::default();
        let free = !self.map.active || matches!(self.held, Some(Held::Ours(_)));
        if free || unsafe { GetClipCursor(&mut clip) }.is_err() {
            return at;
        }
        let part = self.map.held_in(&seen::rect(&clip));
        part.map_or(at, |(from, to)| (at.0.min(to.0).max(from.0), at.1.min(to.1).max(from.1)))
    }

    /// While Windows asks whether a program may be an administrator, nobody else hears anything. So a button that is let
    /// go there would stay pressed for us.
    fn look_for_lost_button(&mut self) {
        // A press that we have eaten is unknown to Windows. That one ends with the next press.
        if self.pressed == 0 || !matches!(self.held, Some(Held::Game(_)) | None) {
            return;
        }
        let buttons = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2];
        if !buttons.iter().any(|button| unsafe { GetAsyncKeyState(button.0.into()) } < 0) {
            (self.pressed, self.held) = (0, None);
        }
    }

    fn button_pressed(&mut self, button: u32) -> bool {
        self.read_map();
        if self.pressed & button != 0 {
            // Nobody told us when it was let go.
            (self.pressed, self.held) = (0, None);
        }
        self.pressed |= button;
        let at = self.at.unwrap_or_else(position);
        if self.held.is_some() || !self.map.is_ours(at) {
            return matches!(self.held, Some(Held::Ours(_)));
        }
        if let Some(part) = self.map.frame_at(at) {
            if self.at.is_none() {
                self.take(at);
            }
            self.held = Some(Held::Ours(part));
            self.corner = match (part, self.map.frame) {
                (frame::Part::Edge(across, down), Some(frame)) if button == LEFT => {
                    frame.diagonal((across, down)).map(|way| frame::Hold::new(at, way))
                }
                _ => None,
            };
            if !self.map.active {
                self.tell(Did::WantsFront);
            }
            // The other buttons do nothing there.
            if button == LEFT {
                self.tell(Did::Pressed(part, at));
            }
            return true;
        }
        if self.at.is_some() && self.is_on_top() && !self.map.moving {
            self.put_exactly();
            self.held = self.map.part_at(at).cloned().map(Held::Game);
            return false;
        }
        // The player sees our picture there, but the window of another program really lies over the game's one, or the
        // game's one is not at its place yet. This press would hit something else.
        self.held = Some(Held::Nothing);
        self.late = Some(Late { since: Instant::now(), button, at, step: Step::Waits });
        self.tell(Did::WantsFront);
        self.look_soon();
        true
    }

    fn button_let_go(&mut self, button: u32) -> bool {
        self.pressed &= !button;
        let ours = matches!(self.held, Some(Held::Ours(_) | Held::Nothing));
        if !ours {
            self.put_exactly();
        }
        if !self.turning.is_known(self.pressed) {
            // It turned its view as long as this button was held. The next movement is one of a pointer again.
            self.answers.stopped();
        }
        if self.pressed & LEFT == 0 {
            self.corner = None;
        }
        if self.pressed == 0 {
            if let (Some(Held::Ours(_)), Some(at)) = (&self.held, self.at) {
                self.tell(Did::LetGo(at));
            }
            self.held = None;
            self.look_afterwards();
        }
        ours
    }

    /// A turn of the wheel that would go to the wrong window: over our bar, and while another program is in front also
    /// over our picture.
    fn wheel_is_lost(&self) -> bool {
        match self.at {
            Some(at) => self.map.frame_at(at).is_some(),
            None => self.map.is_ours(position()) && !self.is_over_game(position()),
        }
    }

    // ---- the pointer ----

    fn is_at(&mut self, at: Option<Point>) {
        self.at = at;
        let both = at.map_or(NOWHERE, |(x, y)| u64::from(x as u32) << 32 | u64::from(y as u32));
        self.shared.at.store(both, Ordering::Relaxed);
    }

    /// From now on the pointer over our picture is ours.
    fn take(&mut self, at: Point) {
        self.is_at(Some(at));
        if !std::mem::replace(&mut self.hides, true) {
            _ = unsafe { MagShowSystemCursor(false) };
        }
        self.go(at);
        self.dress();
        self.woken();
        if chatty() {
            say!("the mouse is ours at {at:?}, in the game at {:?}", self.put);
        }
    }

    /// It belongs to Windows again, and stays where the player sees it.
    fn let_go(&mut self) {
        let Some(at) = self.at else { return };
        self.is_at(None);
        _ = unsafe { SetCursorPos(at.0, at.1) };
        self.pointer.show(false);
        self.show_real_one();
        (self.held, self.on, self.through, self.answers) = (None, None, false, Answers::default());
        self.look_for_edge(None);
        if chatty() {
            say!("the mouse belongs to Windows again, at {at:?}");
        }
    }
    fn show_real_one(&mut self) {
        if std::mem::take(&mut self.hides) {
            _ = unsafe { MagShowSystemCursor(true) };
        }
    }

    /// The player's pointer goes there, and the real one to the dot that belongs to it.
    fn go(&mut self, at: Point) {
        self.is_at(Some(at));
        self.pointer.stand(at);
        let to = match &self.held {
            _ if let Some(late) = self.late => self.map.target(late.at),
            Some(Held::Game(part)) => self.map.on_screen(part.to_game(at, true)),
            Some(Held::Ours(_)) => {
                self.tell(Did::Dragged(at));
                self.put
            }
            // The game does not have to know what happens on our bar. For it the pointer rests where it left the picture.
            None if self.map.frame_at(at).is_some() && self.map.game().is_some_and(|game| holds(game, self.put)) => {
                self.put
            }
            // When our window hangs out of the screen, the dot that is nearest to our bar can be outside of it. Then the
            // pointer stays where the player sees it.
            Some(Held::Nothing) | None => {
                let to = self.map.target(at);
                let near = self.map.on_screen(to);
                if near == to || self.map.frame.is_none() { near } else { at }
            }
        };
        if to != position() {
            _ = unsafe { SetCursorPos(to.0, to.1) };
        }
        self.put = to;
        self.look_for_cover(at);
        self.look_for_edge(Some(at));
        let on = self.map.frame_at(at);
        if std::mem::replace(&mut self.on, on) != on {
            self.dress();
        }
    }

    /// Where the player sees this dot of the game.
    fn seen_at(&self, real: Point) -> Point {
        let part = match &self.held {
            Some(Held::Game(part)) => Some(part),
            _ => self.map.parts.iter().find(|part| holds(&part.real, real)).or(self.map.parts.last()),
        };
        part.map_or(real, |part| self.map.on_screen(part.to_player(real)))
    }

    /// Does the game need the movements as they are?
    fn goes_through(&mut self, now: Instant) -> bool {
        // Over our own bar the player needs a pointer.
        let on_bar = !self.through && self.at.is_some_and(|at| self.map.frame_at(at).is_some());
        let hidden = pointer::now().hidden && !on_bar;
        self.through = hidden
            && match self.map.mouse {
                shiocore::Mouse::Auto => self.turning.turns(now, self.pressed, self.answers.turns(now)),
                shiocore::Mouse::Pointer => false,
                shiocore::Mouse::View => true,
            };
        if hidden {
            self.shows = None;
        } else if now - *self.shows.get_or_insert(now) > SHOWN {
            // Some games let their pointer blink for one picture. This one really stopped.
            self.answers.stopped();
            self.say_through(false);
        }
        if self.through {
            self.say_through(true);
        }
        self.through
    }
    fn say_through(&mut self, now: bool) {
        if std::mem::replace(&mut self.said, now) != now {
            say!("the mouse goes straight into the game: {now}");
        }
    }

    /// Gives our pointer the look that the game's one has.
    fn dress(&mut self) {
        if self.at.is_none() {
            return;
        }
        let now = pointer::now();
        if self.through && !now.hidden {
            // The game shows its pointer again, and the player's one is at the same dot from now on.
            (self.through, self.put) = (false, position());
            let at = self.seen_at(self.put);
            self.is_at(Some(at));
            self.pointer.stand(at);
        }
        if let Some(own) = self.own_shape() {
            let plain = Wanted { size: PointerSize::Desktop, ..self.map.pointer };
            self.pointer.wear(own, &plain, 1.0);
            return self.pointer.show(!self.sleeping);
        }
        if !now.hidden && now.number != 0 {
            self.pointer.wear(now.number, &self.map.pointer, self.map.times);
        }
        self.pointer.show(!now.hidden && now.number != 0 && !self.sleeping);
    }

    /// Over our bar and edges the pointer looks as over every window.
    fn own_shape(&self) -> Option<isize> {
        let part = match &self.held {
            Some(Held::Ours(part)) => *part,
            None => self.map.frame_at(self.at?)?,
            _ => return None,
        };
        let shape = match part {
            frame::Part::Edge(0, _) => IDC_SIZENS,
            frame::Part::Edge(_, 0) => IDC_SIZEWE,
            frame::Part::Edge(across, down) if across == down => IDC_SIZENWSE,
            frame::Part::Edge(..) => IDC_SIZENESW,
            _ => IDC_ARROW,
        };
        Some(unsafe { LoadCursorW(None, shape) }.ok()?.0 as isize)
    }

    /// Would the game hear a click now? Windows says a little too early that a window is in front, and in full screen the
    /// player cannot see what lies over the game's own window.
    fn is_on_top(&self) -> bool {
        let there = if self.at.is_some() { self.put } else { self.map.target(position()) };
        self.map.active && self.is_over_game(there) && self.at.is_none_or(|at| self.map.reaches(at))
    }
    fn is_over_game(&self, at: Point) -> bool {
        let there = seen::at(at);
        self.map.parts.iter().any(|part| part.id == there)
    }

    /// The press that brought the game to the front comes a second time, and this one is for the game. Every other
    /// window hears such a click too. The answer: the game may have it.
    fn comes_again(&mut self, button: u32, down: bool) -> bool {
        let Some(late) = self.late.filter(|late| late.button == button) else { return false };
        let still_held = self.pressed & button != 0;
        // The main thread needed a moment to send it. What was in front may still be on its way out, for example the Start
        // menu, and came between once more. This press would be for that one.
        if down && !self.is_over_game(position()) {
            if chatty() {
                say!("window {} came between, so the press waits again", seen::at(position()));
            }
            self.late = Some(Late { step: Step::Waits, ..late });
            return false;
        }
        if down && chatty() {
            say!("the game gets the press that brought it to the front, still held: {still_held}");
        }
        if down && !still_held {
            // The player has let it go already.
            self.tell(Did::Again(button, false));
            return true;
        }
        self.late = Some(Late { step: Step::Heard, ..late });
        self.put_exactly();
        if down {
            self.held = self.map.part_at(late.at).cloned().map(Held::Game);
        }
        self.look_afterwards();
        true
    }

    /// The answer: it is still too early for everything else.
    fn look_at_late(&mut self) -> bool {
        let Some(late) = self.late else { return false };
        let to = self.map.target(late.at);
        if late.step == Step::Heard || late.since.elapsed() > FRONT {
            self.late = None;
            if let Some(at) = self.at.filter(|_| late.step == Step::Heard) {
                self.go(at);
            }
            return false;
        }
        let ready = self.map.active && !self.map.moving && self.map.is_ours(late.at) && self.is_over_game(to);
        if late.step == Step::Waits && ready {
            self.late = Some(Late { step: Step::Sent, ..late });
            self.take(self.at.unwrap_or_else(position));
            self.tell(Did::Again(late.button, true));
        }
        self.look_soon();
        true
    }

    fn read_map(&mut self) {
        self.map = self.shared.map.lock().unwrap_or_else(PoisonError::into_inner).clone();
    }

    /// Something is different: our picture, the game's windows, or what the game did with its pointer.
    fn look(&mut self) {
        self.read_map();
        if self.look_at_late() || self.held.is_some() || self.pressed > 0 {
            return;
        }
        let real = position();
        match self.at {
            None if self.map.wants(real) => self.take(real),
            None => {}
            Some(at) if !self.map.wants(at) => self.let_go(),
            Some(_) if self.through => {}
            Some(at) => {
                // The game may have put its pointer somewhere, for example on a button.
                let at = if real == self.put { at } else { self.seen_at(real) };
                self.go(at);
                self.dress();
            }
        }
    }

    fn look_soon(&mut self) {
        self.again = unsafe { SetTimer(None, self.again, USER_TIMER_MINIMUM, None) };
    }
    /// Only when Windows has done what it does with this press, the pointer may go somewhere else.
    fn look_afterwards(&self) {
        _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), LOOK, WPARAM(0), LPARAM(0)) };
    }

    /// A window that always lies on top is seen at its own place of the screen, but it can cover the real place of another
    /// dot. Or that place is not on the screen. Then the game's own window has to go somewhere else.
    fn look_for_cover(&mut self, at: Point) {
        let stays = self.map.covers.iter().filter(|cover| cover.stays);
        let covered = self.held.is_none() && (take(stays, self.put) || !self.map.reaches(at));
        let told = self.blocked.is_some_and(|last| (last.0 - at.0).abs().max((last.1 - at.1).abs()) < NEXT);
        if !covered {
            self.blocked = None;
        } else if !told {
            self.blocked = Some(at);
            self.tell(Did::Blocked(if self.map.reaches(at) { self.put } else { self.map.target(at) }));
        }
    }

    fn look_for_edge(&mut self, at: Option<Point>) {
        let now = at.is_some_and(|at| self.held.is_none() && holds(&self.map.edge, at));
        if std::mem::replace(&mut self.at_edge, now) != now {
            self.tell(Did::Edge(now));
        }
    }

    // ---- a resting pointer ----

    fn woken(&mut self) {
        let Some(after) = self.map.pointer.hide_after else { return };
        if std::mem::take(&mut self.sleeping) {
            self.dress();
        }
        let after = (after.clamp(0.1, 3600.0) * 1000.0) as u32;
        self.sleeps = unsafe { SetTimer(None, self.sleeps, after, None) };
    }
    fn woke(&mut self, clock: usize) {
        _ = unsafe { KillTimer(None, clock) };
        if clock == self.again {
            self.again = 0;
            self.look();
        } else if clock == self.stops {
            self.stops = 0;
            self.has_stopped();
        } else if clock == self.sleeps {
            (self.sleeps, self.sleeping) = (0, self.map.pointer.hide_after.is_some());
            self.dress();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{
        grown::{grown, old},
        screens::Screen,
        seen::Seen,
    };

    const GAME: Part =
        Part { id: 1, big: Rect::new(26, 0, 1868, 1080), real: Rect::new(108, 91, 1280, 740), grown: None };

    fn map(parts: &[Part]) -> Map {
        let screen = Rect::new(0, 0, 1920, 1080);
        Map { ours: Some(screen), screens: vec![(screen, 1.0)], parts: parts.to_vec(), active: true, ..Map::default() }
    }

    #[test]
    fn every_dot_of_the_game_can_be_reached_and_comes_back() {
        for x in 0..1280 {
            let real = (108 + x, 91 + x * 739 / 1279);
            assert_eq!(GAME.to_game(GAME.to_player(real), false), real);
        }
        assert_eq!(GAME.to_game((26, 0), false), (108, 91));
        assert_eq!(GAME.to_game((1893, 1079), false), (1387, 830));
        assert_eq!(GAME.to_game((0, 500), false).0, 108, "in the black edge");
        assert_eq!(GAME.to_game((0, 500), true).0, 90, "while a button is held");
    }

    /// The real pointer is on a screen with 150 % and the player sees theirs on one with 100 %, or the other way round.
    #[test]
    fn the_mouse_is_equally_fast_on_both_screens() {
        for (step, times, all) in [(3, 1.0 / 1.5, 80), (1, 1.5, 60), (-1, 1.0 / 1.25, -32), (7, 1.0, 280)] {
            let mut rest = (0.0, 0.0);
            let mut go = |step: i32| (0..40).map(|_| scaled((step, -step), times, &mut rest)).fold((0, 0), sum);
            assert_eq!((go(step), go(-step)), ((all, -all), (-all, all)), "{step} {times}");
        }
    }
    fn sum(a: Point, b: Point) -> Point {
        (a.0 + b.0, a.1 + b.1)
    }

    #[test]
    fn a_game_that_windows_makes_bigger_hears_the_dot_that_one_sees() {
        let screens = [Screen { place: Rect::new(0, 0, 1920, 1080), scale: 1.25, ..Screen::default() }];
        let inside = Rect::new(144, 139, 1600, 900);
        let window = Seen { frame: Rect::new(143, 75, 1602, 965), inside, edge: (-9, 0), ..Seen::default() };
        let window = old(window, 1.25);
        let real = Rect::new(144, 114, 1600, 925);
        let part = Part { id: 1, big: Rect::new(26, 0, 1868, 1080), real, grown: grown(&window, &screens) };
        for x in 26..1894 {
            let seen = (f64::from(x - 26) + 0.5) * 1280.0 / 1868.0;
            let place = part.to_game((x, 500), false);
            let heard = (f64::from(place.0) / 1.25).round() - 115.0;
            assert!((seen - heard - 0.5).abs() <= 0.501, "{x}: {seen} is seen, {heard} is heard");
            assert_eq!(part.to_game(part.to_player(place), false), place);
        }
    }

    #[test]
    fn a_box_that_was_moved_for_us_is_not_clicked_by_accident() {
        // It hangs out of the game, and we show it further to the left.
        let question =
            Part { id: 2, big: Rect::new(1620, 930, 300, 150), real: Rect::new(1300, 750, 200, 100), grown: None };
        let map = map(&[question.clone(), GAME]);
        assert_eq!(map.target((1630, 940)), question.to_game((1630, 940), false));
        let beside = map.target((1880, 800));
        assert_eq!(beside, GAME.to_game((1880, 800), false), "nothing is there");
        let hidden = (1850, 1000);
        assert!(holds(&question.big, hidden));
        // This place shows the game, but the real box lies over that dot.
        let under = map.target((1800, 929));
        assert!(!holds(&question.real, under) && holds(&GAME.real, under), "{under:?}");
    }

    #[test]
    fn other_windows_over_ours_are_not_ours() {
        let mut map = map(&[GAME]);
        assert!(map.is_ours((500, 500)) && !map.is_ours((2000, 500)));
        let place = Rect::new(400, 400, 200, 200);
        map.covers.push(Cover { id: 9, place, pieces: vec![place], whole: true, stays: true, list: false });
        assert!(!map.is_ours((500, 500)) && map.is_ours((700, 500)));
        assert_eq!(map.on_screen((2500, -20)), (1919, 0));
    }

    #[test]
    fn a_game_that_holds_the_pointer_holds_ours_too() {
        let map = map(&[GAME]);
        assert_eq!(map.held_in(&Rect::new(0, 0, 1920, 1080)), None, "nobody holds it");
        assert_eq!(map.held_in(&Rect::new(1500, 900, 100, 100)), None, "another program holds it somewhere else");
        let (from, to) = map.held_in(&GAME.real).unwrap();
        assert_eq!((from, to), ((26, 0), (1893, 1079)));
        assert_eq!((map.target(from), map.target(to)), ((108, 91), (1387, 830)));
        // Below its menu bar, which is 20 dots high.
        let (from, to) = map.held_in(&Rect::new(108, 111, 1280, 720)).unwrap();
        assert_eq!((map.target(from), map.target(to)), ((108, 111), (1387, 830)));
    }
}

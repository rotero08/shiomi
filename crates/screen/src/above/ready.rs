//! When is a picture of a running game finished? With newer graphics drivers a game hands its picture over before the
//! card has drawn it. The X server puts it into the window at once and passes a sign of the card on to the desktop,
//! which waits for that. Nobody else hears of this sign. So whoever looks at the window too early sees what lay in that
//! place before, an older picture of the game, and everything would jump back for a moment.
//!
//! We do two things against that. The X server keeps a list for us: which picture was handed over with which sign. And
//! for each new picture we ask it for a small favour that it can only do after that sign: to copy one dot, where nobody
//! sees it. When the card is done with the copy, it gives a sign of our own. By then everything that the X server had
//! to draw itself is finished too.
//!
//! One can also come too late. Nobody tells the game that we still read its picture, so it draws in the same place again
//! when it needs the place. Usually that is long after. But when another program keeps the card busy, our work waits in
//! line, and then we would get a picture from several turns later. Such a picture is left out, see `was_too_slow`.
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs::File,
    io::{ErrorKind, Read as _},
    os::fd::{AsFd, FromRawFd, OwnedFd},
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use smithay::{
    backend::{drm::DrmDeviceFd, egl::EGLDisplay},
    reexports::{
        calloop::{Interest, Mode, PostAction, RegistrationToken, generic::Generic},
        drm::control::{Device as _, syncobj},
    },
};
use x11rb::{
    NONE,
    connection::{Connection as _, RequestConnection as _},
    protocol::{
        dri3::{self, ConnectionExt as _, Syncobj},
        present::{self, ConnectionExt as _, PIXMAP_SYNCED_REQUEST},
        record::{self, ConnectionExt as _},
        xproto::{ConnectionExt as _, Pixmap, Window},
    },
    rust_connection::{RustConnection, Stream as _},
};

use super::{
    Above,
    pictures::{Asking, Picture},
    x::{Named, X},
};
use crate::{graphics, host::Host, say};

/// A game that needs longer than this for one picture was stopped while it drew. Then its sign never comes.
const LOST: Duration = Duration::from_millis(250);
/// After so many questions without any answer at all the X server cannot do it.
const TRIES: u32 = 3;
/// So many handed over pictures are remembered. The one that we look for is almost always the last.
const MANY: usize = 64;
/// When other programs hand over pictures while the game stands still, the list is read once in this time.
const PAUSE: Duration = Duration::from_secs(1);
/// The number of the sign that is given from the start, for pictures that have none.
const GIVEN: u64 = 1;
/// No message on the list is longer, and no request that hands over a picture is shorter.
const LONGEST: usize = 16 << 20;
const SHORTEST: usize = 88;

/// A sign of the card: on which line, and the how manieth there.
type Sign = (Syncobj, u64);

/// A picture that we wait for.
pub struct Asked {
    number: u64,
    /// The end of the number that the X server gives to the question.
    request: u16,
    pub window: Window,
    pub named: Named,
    pub picture: Picture,
    /// If a program handed it over.
    pub borrowed: Option<Borrowed>,
    since: Instant,
}

/// A picture in a place that belongs to the game. The game draws there again when it needs the place, and nobody asks
/// us before.
#[derive(Clone, Copy)]
pub struct Borrowed {
    window: Window,
    place: u64,
    sign: Sign,
    /// It came at this moment at the earliest.
    pub since: Instant,
}

pub struct Ready {
    conn: Arc<RustConnection>,
    root: Window,
    list: List,
    card: DrmDeviceFd,
    /// Our own signs, as the card and as the X server know them.
    line: syncobj::Handle,
    line_there: Syncobj,
    last: u64,
    /// Wakes the main loop when one of them was given.
    bell: File,
    /// The dot is copied from here to there. All copies onto one window take their turn.
    dot: Pixmap,
    window: Window,
    /// The oldest one first.
    asked: VecDeque<Asked>,
    /// So many answers in a row did not come. None: there was one already, so the X server can do it.
    lost: Option<u32>,
    /// All pictures that were asked for last had a sign of their own, so none of them can have come too early.
    pub sure: bool,
}

impl Ready {
    pub fn new(x: &X, display: &EGLDisplay) -> Result<Self> {
        let conn = x.conn();
        for name in [dri3::X11_EXTENSION_NAME, present::X11_EXTENSION_NAME, record::X11_EXTENSION_NAME] {
            ensure!(conn.extension_information(name)?.is_some(), "the X server has no {name}");
        }
        let version = conn.present_query_version(1, 4)?.reply()?;
        ensure!((version.major_version, version.minor_version) >= (1, 4), "the X server knows no signs of the card");
        let able = conn.present_query_capabilities(x.root())?.reply()?.capabilities;
        ensure!(able & u32::from(present::Capability::SYNCOBJ) != 0, "the X server passes no signs of the card on");
        let (_, card) = graphics::signs(display)?;
        let card = card.context("the graphics driver gives no signs")?;
        let list = List::begin(&conn, x.own())?;
        // From here on `drop` cleans up.
        let line = card.create_syncobj(false).context("no line of signs")?;
        let mut ready = Self {
            root: x.root(),
            list,
            line,
            line_there: conn.generate_id()?,
            last: GIVEN,
            bell: bell()?,
            dot: conn.generate_id()?,
            window: x.unseen_window()?,
            asked: VecDeque::new(),
            lost: Some(0),
            sure: false,
            card,
            conn,
        };
        ready.begin().context("the X server does not take our signs")?;
        Ok(ready)
    }

    fn begin(&mut self) -> Result<()> {
        self.card.syncobj_timeline_signal(&[self.line], &[GIVEN])?;
        let line = self.card.syncobj_to_fd(self.line, false)?;
        self.conn.dri3_import_syncobj(self.line_there, self.root, line)?.check()?;
        let depth = self.conn.get_geometry(self.window)?.reply()?.depth;
        self.conn.create_pixmap(depth, self.dot, self.root, 1, 1)?.check()?;
        Ok(())
    }

    /// Asks when this picture is finished. It came at the moment `since` at the earliest. A fault means that this way is
    /// broken, not that the window is gone.
    pub fn ask(&mut self, x: &X, window: Window, since: Instant, named: Named, picture: Picture) -> Result<()> {
        // The X server has written down everything that was handed over before it named this picture.
        self.list.read()?;
        let known = self.list.known.sign_of(picture.place, |pixmap| x.lies_at(pixmap));
        self.sure &= known.is_some();
        let (line, point) = known.unwrap_or((self.line_there, GIVEN));
        self.last += 1;
        let (number, how) = (self.last, u32::from(present::Option::ASYNC | present::Option::COPY));
        let (to, from, ours, none) = (self.window, self.dot, self.line_there, NONE);
        let question = self.conn.present_pixmap_synced(
            to,
            from,
            number as u32,
            none,
            none,
            0,
            0,
            none,
            line,
            ours,
            point,
            number,
            how,
            0,
            0,
            0,
            &[],
        )?;
        let request = question.sequence_number() as u16;
        drop(question);
        self.card.syncobj_eventfd(self.line, number, self.bell.as_fd(), false).context("the card's signs")?;
        self.conn.flush()?;
        let borrowed = known.map(|sign| Borrowed { window, place: picture.place, sign, since });
        self.asked.push_back(Asked { number, request, window, named, picture, borrowed, since: Instant::now() });
        Ok(())
    }

    /// The bell rang: these pictures are finished.
    pub fn answered(&mut self) -> Result<Vec<Asked>> {
        // What stands in it only says how often it rang.
        let _ = self.bell.read(&mut [0; 8]);
        let given = self.given()?;
        let done = self.asked.iter().take_while(|asked| asked.number <= given).count();
        if done > 0 {
            self.lost = None;
        }
        Ok(self.asked.drain(..done).collect())
    }

    /// The number of the newest of our own signs that was given.
    fn given(&self) -> Result<u64> {
        let mut now = [0];
        self.card.syncobj_timeline_query(&[self.line], &mut now, false).context("the card's signs")?;
        Ok(now[0])
    }

    /// The X server did not take this question, because the program that gives the sign is gone.
    pub fn refused(&mut self, request: u16) -> Option<Asked> {
        let at = self.asked.iter().position(|asked| asked.request == request)?;
        self.sure = false;
        self.asked.remove(at)
    }

    /// The card has read this picture just now. Can the game have drawn into the same place before that?
    pub fn was_too_slow(&mut self, x: &X, read: Borrowed) -> Result<bool> {
        if x.shows(read.window) == Some(read.place) {
            return Ok(false);
        }
        // The answer came after everything that was handed over until then had been written down.
        self.list.read()?;
        let Some(others) = self.list.known.all_others(read.sign) else { return Ok(false) };
        // The card makes a game's pictures one after the other. While one in the other places is not finished, the work
        // in this place has not begun.
        let given = self.given()?;
        let mut waits = self.asked.iter().filter(|asked| asked.number > given).filter_map(|asked| asked.borrowed);
        Ok(!waits.any(|newer| others.contains(&newer.sign)))
    }

    /// When the oldest question was asked that has no answer yet.
    pub fn waits_since(&self) -> Option<Instant> {
        self.asked.front().map(|asked| asked.since)
    }

    /// The answer is lost, and all later ones wait behind it. Then the pictures are taken as they are.
    pub fn stop_waiting(&mut self, x: &X) -> Result<Vec<Asked>> {
        self.lost = self.lost.map(|lost| lost + 1);
        ensure!(self.lost.is_none_or(|lost| lost < TRIES), "the X server does not answer");
        // The questions go away together with the window.
        let old = std::mem::replace(&mut self.window, x.unseen_window()?);
        self.conn.destroy_window(old)?;
        self.sure = false;
        Ok(self.asked.drain(..).collect())
    }

    pub fn forget(&mut self, gone: impl Fn(Window) -> bool) {
        self.asked.retain(|asked| !gone(asked.window));
    }
}

impl Drop for Ready {
    fn drop(&mut self) {
        // If the way to the X server is broken, all of this is gone anyway.
        let _ = self.conn.destroy_window(self.window).map(drop);
        let _ = self.conn.free_pixmap(self.dot).map(drop);
        let _ = self.conn.dri3_free_syncobj(self.line_there).map(drop);
        let _ = self.conn.flush();
        let _ = self.card.destroy_syncobj(self.line);
    }
}

/// A file in memory that the card can write into, and that the main loop can wait for.
fn bell() -> Result<File> {
    // SAFETY: the answer is a file that belongs to nobody else.
    let bell = unsafe {
        let number = libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK);
        ensure!(number >= 0, std::io::Error::last_os_error());
        OwnedFd::from_raw_fd(number)
    };
    Ok(bell.into())
}

/// A program handed over a picture.
#[derive(Debug, PartialEq)]
struct Handed {
    window: Window,
    picture: Pixmap,
    sign: Sign,
}

/// The X server's list of all pictures that programs hand over. It tells us of each one before it answers any later
/// question of ours. So after an answer the list only has to be read, and nobody has to wait for it.
struct List {
    /// On this way the X server does nothing else. When it is closed, the list ends.
    conn: RustConnection,
    /// What was read and is no whole message yet.
    bytes: Vec<u8>,
    /// The number of the extension that takes pictures over.
    present: u8,
    known: Known,
}

/// What stood on the list.
#[derive(Default)]
struct Known {
    /// The newest one last.
    handed: VecDeque<Handed>,
    /// The places where these pictures lie.
    places: HashMap<Pixmap, u64>,
    /// These places belong to none of them: there the X server itself draws.
    others: VecDeque<u64>,
}

impl List {
    /// `ours`: any window of our own, so that our questions are left out.
    fn begin(ours: &RustConnection, window: Window) -> Result<Self> {
        let present = ours.extension_information(present::X11_EXTENSION_NAME)?.context("no pictures")?.major_opcode;
        let (conn, _) = RustConnection::connect(None).context("a second way to the X server")?;
        conn.record_query_version(1, 13)?.reply()?;
        let context = conn.generate_id()?;
        let (major, minor) = (present, u16::from(PIXMAP_SYNCED_REQUEST));
        let wanted = record::Range {
            ext_requests: record::ExtRange {
                major: record::Range8 { first: major, last: major },
                minor: record::Range16 { first: minor, last: minor },
            },
            ..Default::default()
        };
        conn.record_create_context(context, 0, &[record::CS::ALL_CLIENTS.into()], &[wanted])?.check()?;
        conn.record_unregister_clients(context, &[window])?.check()?;
        // From now on the answers go on and on, so we read them ourselves.
        drop(conn.record_enable_context(context)?);
        conn.flush()?;
        Ok(Self { conn, bytes: Vec::new(), present, known: Known::default() })
    }

    /// Takes in what the X server has written since the last time. Never waits.
    fn read(&mut self) -> Result<()> {
        let (mut part, mut files) = ([0; 4096], Vec::new());
        // Not without an end, even if a program hands over pictures quicker than we read.
        for _ in 0..1024 {
            match self.conn.stream().read(&mut part, &mut files) {
                Ok(0) => bail!("the X server has ended the list"),
                Ok(count) => self.bytes.extend_from_slice(&part[..count]),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => return Err(e).context("the list of pictures"),
            }
        }
        let handed = &mut self.known.handed;
        understand(&mut self.bytes, self.present, |new| handed.push_back(new))?;
        handed.drain(..handed.len().saturating_sub(MANY));
        Ok(())
    }
}

impl Known {
    /// The sign that came with the newest picture in this place. None: no program handed it over, or it was before we
    /// listened. `ask` tells where a picture lies.
    fn sign_of(&mut self, place: u64, ask: impl Fn(Pixmap) -> Option<u64>) -> Option<Sign> {
        let found = self.find(place, &ask);
        if found.is_some() || self.handed.is_empty() || self.others.contains(&place) {
            return found;
        }
        // A number can belong to another picture than before.
        self.places.clear();
        let found = self.find(place, &ask);
        if found.is_none() {
            self.others.push_back(place);
            self.others.drain(..self.others.len().saturating_sub(MANY));
        }
        found
    }

    fn find(&mut self, place: u64, ask: &impl Fn(Pixmap) -> Option<u64>) -> Option<Sign> {
        if self.places.len() > MANY * 4 {
            self.places.clear();
        }
        let mut lies = |picture| *self.places.entry(picture).or_insert_with(|| ask(picture).unwrap_or(0));
        self.handed.iter().rev().find(|handed| lies(handed.picture) == place).map(|handed| handed.sign)
    }

    /// The pictures in all other places of the game, if it has used all of them after the picture with this sign. Then
    /// it draws into this place next, or has done so already. Games that wait for the screen draw several pictures in
    /// advance, so that is nothing rare.
    fn all_others(&self, sign: Sign) -> Option<Vec<Sign>> {
        // If it is not on the list any more, a lot came after it.
        let Some(at) = self.handed.iter().rposition(|handed| handed.sign == sign) else { return Some(Vec::new()) };
        let of_game = |handed: &&Handed| handed.window == self.handed[at].window;
        let newer: Vec<Sign> = self.handed.range(at + 1..).filter(of_game).map(|handed| handed.sign).collect();
        // In two rounds each place was there at least once.
        let last = self.handed.iter().rev().filter(of_game).take((newer.len() + 1) * 2);
        let others = last.map(|handed| handed.picture).collect::<HashSet<_>>().len() - 1;
        (!newer.is_empty() && newer.len() >= others).then(|| newer[..others].to_vec())
    }
}

/// Four bytes as a number, in the order of this computer. The X server writes to us in that order.
fn number(bytes: &[u8], at: usize) -> u32 {
    bytes.get(at..at + 4).and_then(|four| four.try_into().ok()).map_or(0, u32::from_ne_bytes)
}

/// Takes all whole messages out of what was read. Each has 32 bytes, and an answer has more behind them.
fn understand(bytes: &mut Vec<u8>, present: u8, mut found: impl FnMut(Handed)) -> Result<()> {
    const ANSWER: u8 = 1;
    const LONG_EVENT: u8 = 35;
    const FROM_PROGRAM: u8 = 1;
    let mut at = 0;
    while let Some(head) = bytes.get(at..at + 32) {
        let more = matches!(head[0] & 0x7f, ANSWER | LONG_EVENT).then(|| number(head, 4) as usize * 4).unwrap_or(0);
        ensure!(more <= LONGEST, "the X server's list is broken");
        let Some(inside) = bytes.get(at + 32..at + 32 + more) else { break };
        // A program on another computer can have the other order of bytes. No game on our card does.
        let same_order = head[9] == 0;
        if head[0] == ANSWER && head[1] == FROM_PROGRAM && same_order {
            requests(inside, present, &mut found);
        }
        at += 32 + more;
    }
    bytes.drain(..at);
    Ok(())
}

/// One or several requests of one program, as it sent them.
fn requests(mut bytes: &[u8], present: u8, found: &mut impl FnMut(Handed)) {
    while let [major, minor, a, b, ..] = *bytes {
        let long = usize::from(u16::from_ne_bytes([a, b])) * 4;
        // Only very long ones have a zero here, and we do not want any of those.
        let Some(request) = bytes.get(..long).filter(|request| !request.is_empty()) else { return };
        if (major, minor) == (present, PIXMAP_SYNCED_REQUEST) && long >= SHORTEST {
            // In the memory of the program the two halves of a long number lie in this computer's order too.
            let point = request[40..48].try_into().map_or(0, u64::from_ne_bytes);
            let (window, picture) = (number(request, 4), number(request, 8));
            found(Handed { window, picture, sign: (number(request, 32), point) });
        }
        bytes = &bytes[long..];
    }
}

impl Above {
    /// From now on we know when a picture is finished, if this X server can say it.
    pub fn listen_for_pictures(&mut self) {
        if self.listening.is_none() {
            // Tried only once, until our picture is switched on the next time.
            self.listening = Some(Vec::new());
            self.tried("a picture is taken as soon as it comes", Self::begin_listening);
        }
    }

    fn begin_listening(&mut self) -> Result<()> {
        let ready = Ready::new(&self.x, self.core.draw.renderer.egl_context().display())?;
        let (bell, list) = (ready.bell.try_clone()?, ready.list.conn.stream().as_fd().try_clone_to_owned()?);
        let handle = self.core.handle.clone();
        let rings = Generic::new(bell, Interest::READ, Mode::Level);
        let rings = handle.insert_source(rings, |_, _, above: &mut Self| {
            above.pictures_are_finished();
            Ok(PostAction::Continue)
        });
        let grows = Generic::new(list, Interest::READ, Mode::Level);
        let grows = handle.insert_source(grows, |_, _, above: &mut Self| {
            above.list_grew();
            Ok(PostAction::Disable)
        });
        let tokens = [rings.map_err(|e| anyhow!("{}", e.error))?, grows.map_err(|e| anyhow!("{}", e.error))?];
        self.listening = Some(tokens.into());
        self.pictures.ready = Some(ready);
        Ok(())
    }

    /// Nobody needs to know it while we are off, and the X server has less to do.
    pub fn stop_listening(&mut self) {
        self.listening.take().into_iter().flatten().for_each(|token| self.core.handle.remove(token));
        self.news.clear();
        self.pictures.forget_all(&mut self.core.draw.renderer);
    }

    /// With each question the list is read anyway. This is only for pictures of other programs, while the game stands
    /// still, so that they don't pile up.
    fn list_grew(&mut self) {
        let Some(ready) = &mut self.pictures.ready else { return };
        if let Err(e) = ready.list.read() {
            return self.cannot_know(e);
        }
        let grows: Option<RegistrationToken> = self.listening.iter().flatten().nth(1).copied();
        self.after(PAUSE, move |above| {
            // Switched off meanwhile: then nobody has this token any more.
            let _ = grows.map(|grows| above.core.handle.enable(&grows));
        });
    }

    pub fn cannot_know(&mut self, why: anyhow::Error) {
        say!("from now on a picture is taken as soon as it comes: {why:#}");
        self.stop_listening();
        self.listening = Some(Vec::new());
        self.look_again();
    }

    /// Something was drawn into these windows of the game, or they are new.
    pub fn look_again(&mut self) {
        let family = self.family.iter();
        self.news
            .extend(family.flat_map(|family| [family.main.id].into_iter().chain(family.pieces.iter().map(|p| p.id))));
    }

    /// Asks when the newest pictures are finished. The answers come through the main loop.
    pub fn ask_for_pictures(&mut self) {
        let knows = self.pictures.ready.is_some();
        // Of a game that draws hundreds of pictures a second only some are asked for.
        if self.news.is_empty() || (knows && !self.is_worth_it(self.asked_at)) {
            return;
        }
        self.asked_at = Instant::now();
        // While we worked on something else, the message about it lay there.
        let since = self.asked_at.checked_sub(self.core.worked).unwrap_or(self.asked_at);
        self.pictures.ready.iter_mut().for_each(|ready| ready.sure = true);
        for window in std::mem::take(&mut self.news) {
            let (x, renderer) = (&mut self.x, &mut self.core.draw.renderer);
            match self.pictures.ask(x, renderer, window, since) {
                Ok(Asking::Waits) => {}
                Ok(Asking::There) => self.picture_is_there(),
                Ok(Asking::Never(why)) => {
                    self.cannot_know(why);
                    return self.ask_for_pictures();
                }
                // It is gone, and we hear of that soon.
                Err(e) if crate::chatty() => say!("the window {window:#x}: {e:#}"),
                Err(_) => {}
            }
        }
        if self.pictures.waits_since().is_some() && !std::mem::replace(&mut self.lost_comes, true) {
            self.after(LOST, Self::look_for_lost);
        }
    }

    fn picture_is_there(&mut self) {
        let now = self.now();
        self.core.draw.is_there(now);
    }

    fn pictures_are_finished(&mut self) {
        match self.pictures.ready.as_mut().map(Ready::answered) {
            Some(Ok(asked)) => self.take_pictures(asked),
            Some(Err(e)) => self.cannot_know(e),
            None => {}
        }
    }

    fn take_pictures(&mut self, asked: Vec<Asked>) {
        if asked.is_empty() {
            return;
        }
        let (x, renderer) = (&mut self.x, &mut self.core.draw.renderer);
        let taken = self.pictures.take_all(x, renderer, asked);
        self.picture_is_there();
        self.tried("a picture", |_| taken);
    }

    /// The X server says that it did not do something. Was it one of our questions?
    pub fn question_failed(&mut self, request: u16) {
        let asked = self.pictures.ready.as_mut().and_then(|ready| ready.refused(request));
        self.take_pictures(asked.into_iter().collect());
    }

    /// The program that would give the sign was killed while it drew, or it hangs.
    fn look_for_lost(&mut self) {
        self.lost_comes = false;
        let Some(since) = self.pictures.waits_since() else { return };
        if since.elapsed() < LOST {
            self.lost_comes = true;
            return self.after(LOST - since.elapsed().min(LOST), Self::look_for_lost);
        }
        match self.pictures.ready.as_mut().map(|ready| ready.stop_waiting(&self.x)) {
            Some(Ok(asked)) => self.take_pictures(asked),
            Some(Err(e)) => self.cannot_know(e),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use x11rb::protocol::present::PixmapSyncedRequest;

    use super::*;

    const PRESENT: u8 = 148;
    const GAME: Window = 0x40_0001;

    /// As a game sends it.
    fn request(picture: Pixmap, sign: Sign) -> Vec<u8> {
        let request = PixmapSyncedRequest {
            window: GAME,
            pixmap: picture,
            serial: 9,
            valid: 0,
            update: 0,
            x_off: 0,
            y_off: 0,
            target_crtc: 0,
            acquire_syncobj: sign.0,
            release_syncobj: 0x40_00ff,
            acquire_point: sign.1,
            release_point: 77,
            options: 0,
            target_msc: 0,
            divisor: 0,
            remainder: 0,
            notifies: Vec::new().into(),
        };
        let mut bytes = request.serialize(PRESENT).0.concat();
        // The library writes the length only when it sends.
        let long = (bytes.len() / 4) as u16;
        bytes[2..4].copy_from_slice(&long.to_ne_bytes());
        bytes
    }

    /// As the X server puts it on the list. `kind`: 1 is a request of a program.
    fn message(kind: u8, other_order: bool, inside: &[u8]) -> Vec<u8> {
        let mut bytes = vec![1, kind, 0, 0];
        bytes.extend(((inside.len() / 4) as u32).to_ne_bytes());
        bytes.extend([0, u8::from(other_order), 0, 0]);
        bytes.resize(32, 0);
        bytes.extend(inside);
        bytes
    }

    fn all(bytes: &mut Vec<u8>) -> Vec<Handed> {
        let mut all = Vec::new();
        understand(bytes, PRESENT, |handed| all.push(handed)).unwrap();
        all
    }

    #[test]
    fn handed_over_pictures_are_read_from_the_list() {
        let (one, two, three) = ((0x40_0010, 1 << 40), (0x40_0010, 5), (0x60_0010, 6));
        let mut bytes = message(4, false, &[]);
        bytes.extend(message(1, false, &[request(7, one), request(8, two)].concat()));
        // A message to all programs, one of another kind, and one of a program that writes the other way round.
        bytes.extend([34; 32]);
        bytes.extend(message(1, false, &[vec![PRESENT, 1, 2, 0], vec![0; 4]].concat()));
        bytes.extend(message(1, true, &request(1, one)));
        bytes.extend(message(1, false, &request(9, three)));
        let handed = |picture, sign| Handed { window: GAME, picture, sign };
        let (mut whole, wanted) = (bytes.clone(), [handed(7, one), handed(8, two), handed(9, three)]);
        assert_eq!(all(&mut whole), wanted);
        assert!(whole.is_empty());
        // It can come in any pieces.
        let (mut piece, mut found) = (Vec::new(), Vec::new());
        for part in bytes.chunks(13) {
            piece.extend_from_slice(part);
            found.extend(all(&mut piece));
        }
        assert_eq!(found, wanted);
    }

    #[test]
    fn a_broken_list_does_no_harm() {
        assert!(understand(&mut vec![1; 32], PRESENT, |_| ()).is_err(), "far too long");
        // A request that is longer than its message, one without a length and one that is too short.
        for inside in [[PRESENT, 5, 255, 0], [PRESENT, 5, 0, 0], [PRESENT, 5, 1, 0]] {
            assert_eq!(all(&mut message(1, false, &inside)), []);
        }
    }

    #[test]
    fn each_place_belongs_to_the_newest_picture_in_it() {
        let (mut known, asked) = (Known::default(), std::cell::Cell::new(0));
        let place = |picture: Pixmap| {
            asked.set(asked.get() + 1);
            (picture < 10).then_some(u64::from(picture) * 100)
        };
        assert_eq!(known.sign_of(100, place), None, "nothing was handed over");
        assert_eq!(asked.get(), 0);
        for (n, picture) in [1, 2, 3, 1, 2, 3, 99].into_iter().enumerate() {
            known.handed.push_back(Handed { window: GAME, picture, sign: (5, n as u64) });
        }
        assert_eq!(known.sign_of(200, place), Some((5, 4)));
        assert_eq!(known.sign_of(300, place), Some((5, 5)));
        assert_eq!(asked.get(), 3, "each picture is only asked for once");
        // A place where the X server itself draws. That is looked at closely, but only once.
        assert_eq!(known.sign_of(777, place), None);
        let before = asked.get();
        assert_eq!((known.sign_of(777, place), asked.get()), (None, before));
        // A new picture has the number of an old one.
        let place = |picture: Pixmap| Some(u64::from(picture) * 1000);
        known.handed.push_back(Handed { window: GAME, picture: 2, sign: (5, 8) });
        assert_eq!(known.sign_of(2000, place), Some((5, 8)));
    }

    #[test]
    fn a_game_comes_back_when_all_other_places_are_used() {
        // The places in the order in which they were handed over. We have read the one with this number in the row. The
        // answer has the numbers of the pictures in the other places.
        let others = |places: &[Pixmap], read: u64| {
            let handed = |window, picture, n| Handed { window, picture, sign: (window, n) };
            // Another program does the same at the same time.
            let both = |(n, picture): (usize, &Pixmap)| [handed(GAME, *picture, n as u64), handed(9, 90, n as u64)];
            let known = Known { handed: places.iter().enumerate().flat_map(both).collect(), ..Known::default() };
            known.all_others((GAME, read)).map(|all| all.into_iter().map(|sign| sign.1).collect::<Vec<_>>())
        };
        let five = [1, 2, 3, 4, 5, 1, 2, 3, 4, 5, 1, 2];
        assert_eq!(others(&five, 11), None, "it is the newest one");
        assert_eq!(others(&five, 8), None, "one place is free");
        assert_eq!(others(&five, 7), Some(vec![8, 9, 10, 11]), "all four others were used");
        assert_eq!(others(&five, 5), Some(vec![6, 7, 8, 9]), "it was used again already");
        assert_eq!(others(&[1, 2, 1, 2], 2), Some(vec![3]), "a game with only two places");
        assert_eq!(others(&[1, 2, 3, 1, 2, 3], 4), None);
        assert_eq!(others(&five, 99), Some(vec![]), "nobody remembers it");
    }
}

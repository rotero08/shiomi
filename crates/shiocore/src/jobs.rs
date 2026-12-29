//! Small jobs for the engine's program without a game: how fast every filter is on this computer, and one enlarged
//! picture, for example to show a filter in the settings.
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    engine::{Picture, find_program},
    system,
    talk::OpenWindow,
    wish::Filter,
};

/// How fast one filter is here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Measured {
    pub name: String,
    pub filter: Filter,
    /// Milliseconds of the graphics card for one picture, from 1280x720 to 1920x1080. A film with 60 pictures a second
    /// needs less than 12, because the desktop also wants some time. None: the filter does not work on this computer.
    pub ms: Option<f32>,
}

/// One graphics card of this computer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    /// For `Options::card`. It says where the card sits, so it stays the same at every start.
    pub id: String,
    pub name: String,
    /// The desktop uses this one, and so does the engine if you name none.
    pub automatic: bool,
}

/// All graphics cards that a driver here can draw with. Mostly it is one, and then there is nothing to choose. This
/// takes a few hundredths of a second, or longer when a card sleeps to save power.
pub fn cards(program: Option<&Path>) -> Result<Vec<Card>> {
    let answer = run(program, &["cards"], None, Vec::new())?;
    serde_json::from_slice(&answer).context("the answer of the engine's program")
}

/// Tries every filter on this card, or on the one that the desktop uses. This takes a second or two on a good card, and
/// the picture of a running game suffers meanwhile. `program`: the engine's program, or None as in `Options::program`.
/// If your program ends before the answer is there, the measuring ends too.
pub fn measure(program: Option<&Path>, card: Option<&str>) -> Result<Vec<Measured>> {
    let words: Vec<&str> = ["measure"].into_iter().chain(card).collect();
    // One empty line. A script gives nothing at all, and then nobody looks whether it is still there.
    let answer = run(program, &words, card, b"\n".to_vec())?;
    serde_json::from_slice(&answer).context("the answer of the engine's program")
}

/// All windows on the desktop that can be enlarged while they run, the one in front first. Programs that do not use the
/// desktop's X server are not among them, and neither are your own windows. This takes a few milliseconds.
pub fn windows(program: Option<&Path>) -> Result<Vec<OpenWindow>> {
    let answer = run(program, &["windows"], None, Vec::new())?;
    let all: Vec<_> = serde_json::from_slice(&answer).context("the answer of the engine's program")?;
    Ok(all.into_iter().filter(is_of_others).collect())
}

/// An app that offers to enlarge games is no game itself.
fn is_of_others(window: &OpenWindow) -> bool {
    window.process != Some(std::process::id())
}

/// Listens which window is in front. When it is dropped, the listening ends.
pub struct Front {
    _way: ChildStdin,
}

/// Tells which window is in front, now and after every change. None: one that cannot be enlarged, or your own. It needs no
/// work while nothing changes. For apps that enlarge a known game by itself when it starts.
pub fn front(program: Option<&Path>) -> Result<(Front, Receiver<Option<OpenWindow>>)> {
    let program = program.map_or_else(find_program, Path::to_owned);
    let mut command = Command::new(&program);
    command.arg("front").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child =
        system::quietly(&mut command).spawn().with_context(|| format!("{} could not be started", program.display()))?;
    let way = child.stdin.take().context("no way to the program")?;
    let said = child.stdout.take().context("no way to the program")?;
    let (tell, news) = mpsc::channel();
    thread::Builder::new().name("window in front".into()).spawn(move || {
        for line in BufReader::new(said).lines().map_while(Result::ok) {
            let Ok(window) = serde_json::from_str::<Option<OpenWindow>>(&line) else { continue };
            if tell.send(window.filter(is_of_others)).is_err() {
                break;
            }
        }
        let _ = child.wait();
    })?;
    Ok((Front { _way: way }, news))
}

/// Enlarges one picture as the engine would do it during a game. This takes about a third of a second.
pub fn enlarge(
    program: Option<&Path>,
    picture: &Picture,
    (w, h): (u32, u32),
    filter: &Filter,
    sharpness: f32,
) -> Result<Picture> {
    ensure!(picture.rgba.len() as u64 == u64::from(picture.w) * u64::from(picture.h) * 4, "the picture is broken");
    let mut file = format!("{} {}\n", picture.w, picture.h).into_bytes();
    file.extend_from_slice(&picture.rgba);
    let words = [
        "enlarge".to_owned(),
        w.to_string(),
        h.to_string(),
        serde_json::to_string(filter)?,
        sharpness.clamp(0.0, 1.0).to_string(),
    ];
    let rgba = run(program, &words.each_ref().map(String::as_str), None, file)?;
    ensure!(rgba.len() as u64 == u64::from(w) * u64::from(h) * 4, "the answer has the wrong size");
    Ok(Picture { w, h, rgba })
}

/// Starts the engine's program for one job, gives it `input` and waits for everything that it says.
fn run(program: Option<&Path>, words: &[&str], card: Option<&str>, input: Vec<u8>) -> Result<Vec<u8>> {
    let program = program.map_or_else(find_program, Path::to_owned);
    let mut command = Command::new(&program);
    command
        .args(words)
        .envs(system::card_setting(card))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child =
        system::quietly(&mut command).spawn().with_context(|| format!("{} could not be started", program.display()))?;
    let mut to = child.stdin.take().context("no way to the program")?;
    let mut said = child.stderr.take().context("no way to the program")?;
    // On threads of their own, because the program may answer before it has read everything. Our end of the way stays
    // open until the answer is there. If we are gone before, a long job sees that and ends too.
    let writer = thread::spawn(move || to.write_all(&input).map(|()| to));
    let errors = thread::spawn(move || {
        let mut text = String::new();
        said.read_to_string(&mut text).map(|_| text).unwrap_or_default()
    });
    let mut answer = Vec::new();
    child.stdout.take().context("no way to the program")?.read_to_end(&mut answer)?;
    let status = child.wait()?;
    let _ = writer.join();
    if !status.success() {
        let text = errors.join().unwrap_or_default();
        bail!("{}", text.trim().lines().last().unwrap_or("the engine's program failed"));
    }
    Ok(answer)
}

//! Tries the engine by hand, without an app around it.
//!
//! - `try FOLDER [WISH as JSON] -- PROGRAM [WORDS...]` starts the engine and a program on its screen
//! - `try FOLDER [WISH as JSON] --over WORD` puts the engine over a running window with this word in its class or title
//! - `try FOLDER` finds an engine again that already runs there
//!
//! Then it takes orders, one in each line: on, off, full, window, wide DOTS, wish JSON, picture FILE.ppm, shown
//! FILE.ppm, speed, small, front, close, stop, quit. After `quit` the game goes on alone.
use std::{
    io::{self, BufRead},
    path::Path,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

use anyhow::{Context, Result, bail};
use shiocore::{Engine, Event, Options, WindowSize, Wish};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let folder = Path::new(args.first().context("needed: a private folder")?);
    let start = Instant::now();
    let after = |sign: &str| args.iter().position(|word| word == sign).map(|n| &args[n + 1..]);
    let wish = args.get(1).filter(|word| !word.starts_with("--"));
    let wish = wish.map_or_else(|| Ok(Wish::default()), |text| serde_json::from_str(text))?;
    let class = "shiocore-try".into();
    // Examples lie one folder deeper than the engine's program. None: beside this one.
    let file = std::env::current_exe()?.ancestors().nth(2).map(|target| target.join(shiocore::PROGRAM));
    let file = file.filter(|file| file.is_file());
    let options = Options { folder: folder.into(), class, wish, program: file.clone(), ..Options::default() };
    let mut child = None;
    let (engine, events) = if let Some(program) = after("--") {
        let (engine, events) = Engine::start(&options)?;
        let name = program.first().context("needed: a program after --")?;
        child = Some(Command::new(name).args(&program[1..]).envs(engine.environment()).spawn().context("the program")?);
        (engine, events)
    } else if let Some(word) = after("--over").and_then(|words| words.first()) {
        let all = shiocore::windows(file.as_deref())?;
        let found = all.iter().find(|window| window.class.contains(word) || window.title.contains(word));
        let window = found.with_context(|| format!("no such window among these: {all:#?}"))?.window;
        Engine::start(&Options { window: Some(window), ..options })?
    } else {
        Engine::join(folder)?
    };
    println!("{:7.3} ready: {:?}", start.elapsed().as_secs_f64(), engine.environment());
    let (engine, open) = (Arc::new(engine), Arc::new(AtomicBool::new(false)));
    if let Some(mut child) = child {
        let (engine, open) = (engine.clone(), open.clone());
        // The engine cannot know that a program ended before it opened a window. Whoever started it has to say so.
        std::thread::spawn(move || {
            let ended = child.wait();
            println!("        the program ended: {ended:?}");
            if !open.load(Ordering::Relaxed) {
                let _ = engine.stop();
            }
        });
    }
    let wish = Arc::new(Mutex::new(Wish::default()));
    // Also after the last order: if the engine breaks, a new one only comes while somebody has this.
    let (now, _kept) = (wish.clone(), engine.clone());
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if let Err(e) = order(&engine, &now, &line) {
                println!("        {e:#}");
            }
        }
    });
    for event in events {
        println!("{:7.3} {event:?}", start.elapsed().as_secs_f64());
        match event {
            Event::Wished(new) => *wish.lock().unwrap_or_else(|e| e.into_inner()) = new,
            Event::View(view) => open.store(view.open, Ordering::Relaxed),
            _ => {}
        }
    }
    Ok(())
}

fn order(engine: &Engine, now: &Mutex<Wish>, line: &str) -> Result<()> {
    let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
    let change = |change: &dyn Fn(&mut Wish)| {
        let mut wish = now.lock().unwrap_or_else(|e| e.into_inner());
        change(&mut wish);
        engine.wish(&wish)
    };
    match word {
        "on" => change(&|wish| wish.on = true),
        "off" => change(&|wish| wish.on = false),
        "full" => change(&|wish| wish.full_screen = true),
        "window" => change(&|wish| wish.full_screen = false),
        "wide" => {
            let wide = rest.parse()?;
            change(&|wish| wish.window = WindowSize::Wide(wide))
        }
        "wish" => {
            let new: Wish = serde_json::from_str(rest)?;
            change(&|wish| *wish = new.clone())
        }
        "picture" | "shown" => {
            let begun = Instant::now();
            let picture = engine.picture(word == "shown")?;
            println!("        {}x{} in {} ms", picture.w, picture.h, begun.elapsed().as_millis());
            let rgb = picture.rgba.as_chunks::<4>().0.iter().flat_map(|dot| [dot[0], dot[1], dot[2]]);
            let head = format!("P6 {} {} 255\n", picture.w, picture.h);
            Ok(std::fs::write(rest, head.into_bytes().into_iter().chain(rgb).collect::<Vec<u8>>())?)
        }
        "speed" => engine.speed(true),
        "small" => engine.minimise(),
        "front" => engine.front(rest),
        "close" => engine.close(),
        "stop" => engine.stop(),
        "quit" => std::process::exit(0),
        _ => bail!("no such order"),
    }
}

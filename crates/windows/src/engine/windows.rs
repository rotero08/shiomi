//! For the library: which windows can be made bigger, and which of them is in front.
use std::{
    io::{self, Write as _},
    sync::mpsc,
};

use anyhow::Result;
use shiocore::{OpenWindow, programs::file_name};

use super::{
    above::count_real_dots,
    family::{belongs, stands_alone},
    screens,
    seen::{self, Id, Seen},
    watch::{Front, Watch},
};

/// The one in front comes first.
pub fn all() -> Vec<OpenWindow> {
    count_real_dots();
    list(seen::front())
}

fn list(front: Id) -> Vec<OpenWindow> {
    let all = seen::all(&screens::all());
    let in_front = all.iter().find(|window| window.id == front);
    let open = |window: &Seen| {
        let program = seen::file_of(window.process);
        OpenWindow {
            window: window.id,
            // Many programs give their windows a new class at every start. The name of the file stays.
            class: program.as_deref().map_or_else(|| window.class.clone(), |file| file_name(file).to_lowercase()),
            title: window.title.clone(),
            program,
            process: Some(window.process),
            w: window.inside.w,
            h: window.inside.h,
            front: in_front.is_some_and(|front| belongs(&all, front, window)),
        }
    };
    let mut open: Vec<_> = all.iter().filter(|window| stands_alone(window)).map(open).collect();
    // A program with two windows has only one in front: the top one.
    let first = open.iter().position(|window| window.front);
    open.iter_mut().enumerate().for_each(|(n, window)| window.front = Some(n) == first);
    open.sort_by_key(|window| !window.front);
    open
}

/// Writes which window is in front, now and after every change: one line of JSON each time. It ends together with its
/// input, so it never stays behind when the program that asked is gone.
pub fn watch() -> Result<()> {
    std::thread::spawn(|| {
        let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
        std::process::exit(0);
    });
    count_real_dots();
    let (tell, heard) = mpsc::channel();
    // Only of our own process everything would be told, so this costs almost nothing.
    let _watch = Watch::new(std::process::id(), move |front| {
        let _ = tell.send(front);
    })?;
    let (mut told, mut last, mut fronts) = (None, None, Front::default());
    loop {
        let (front, again) = fronts.look();
        if last.replace(front) != Some(front) {
            let front = list(front).into_iter().find(|window| window.front);
            if told.as_ref() != Some(&front) {
                writeln!(io::stdout(), "{}", serde_json::to_string(&front)?)?;
                told = Some(front);
            }
        }
        let first = match again.map(|time| heard.recv_timeout(time)) {
            None => Some(heard.recv()?),
            Some(news) => news.ok(),
        };
        for front in first.into_iter().chain(heard.try_iter()) {
            // Another window came or went, so the one in front can have changed too.
            last = None;
            front.into_iter().for_each(|front| fronts.comes(front));
        }
    }
}

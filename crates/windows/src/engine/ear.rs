//! Listens to the programs that use us, over a socket in the private folder. One line of JSON for each message. Every
//! program has a thread that reads, and the main thread writes.
use std::{
    fs,
    io::{ErrorKind, Read, Write},
    net::Shutdown,
    path::PathBuf,
    thread,
    time::Duration,
};

use anyhow::{Context, Result};
use shiocore::{Event, talk::LONGEST};
use shiocore_engine::{orders::lines, say};
use uds_windows::{UnixListener, UnixStream};

use super::post::{News, Post};

/// Whoever does not read for so long is dropped. It can connect again.
const DEAF: Duration = Duration::from_millis(50);

#[derive(Default)]
pub struct Ear {
    socket: Option<PathBuf>,
    listeners: Vec<Listener>,
}

struct Listener {
    number: u64,
    way: UnixStream,
    speed: bool,
}

impl Ear {
    /// Whoever connects believes that everything is ready, so this comes last.
    pub fn open(&mut self, socket: PathBuf, post: Post) -> Result<()> {
        let _ = fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).with_context(|| socket.display().to_string())?;
        self.socket = Some(socket);
        thread::Builder::new().name("programs".into()).spawn(move || {
            for (number, way) in (1..).zip(listener.incoming()) {
                let joined = way.context("the way").and_then(|way| {
                    let ours = way.try_clone()?;
                    ours.set_write_timeout(Some(DEAF))?;
                    post.send(News::Joined(number, ours));
                    let post = post.clone();
                    thread::Builder::new().name("a program".into()).spawn(move || listen(way, number, &post))?;
                    Ok(())
                });
                if let Err(e) = joined {
                    say!("a program could not connect: {e:#}");
                }
            }
        })?;
        Ok(())
    }

    pub fn join(&mut self, number: u64, way: UnixStream) {
        self.listeners.push(Listener { number, way, speed: false });
    }
    pub fn leave(&mut self, number: u64) {
        self.listeners.retain(|listener| listener.number != number);
    }

    pub fn tell(&mut self, event: &Event) {
        self.tell_some(event, |_| true);
    }
    pub fn tell_one(&mut self, number: u64, event: &Event) {
        self.tell_some(event, |listener| listener.number == number);
    }
    pub fn tell_speed(&mut self, event: &Event) {
        self.tell_some(event, |listener| listener.speed);
    }
    pub fn is_alone(&self) -> bool {
        self.listeners.is_empty()
    }
    pub fn wants_speed(&self) -> bool {
        self.listeners.iter().any(|listener| listener.speed)
    }
    pub fn set_speed(&mut self, number: u64, on: bool) {
        self.listeners.iter_mut().filter(|listener| listener.number == number).for_each(|listener| listener.speed = on);
    }

    fn tell_some(&mut self, event: &Event, wanted: impl Fn(&Listener) -> bool) {
        let Ok(mut line) = serde_json::to_vec(event) else { return };
        line.push(b'\n');
        self.listeners.retain_mut(|listener| !wanted(listener) || listener.way.write_all(&line).is_ok());
    }

    /// Nobody new can join, and the others hear nothing more after what they were told.
    pub fn close(&mut self) {
        if let Some(socket) = self.socket.take() {
            let _ = fs::remove_file(socket);
        }
        self.listeners.retain(|listener| listener.way.shutdown(Shutdown::Write).is_ok());
    }
}

fn listen(mut way: UnixStream, number: u64, post: &Post) {
    let (mut half, mut buffer) = (Vec::new(), [0; 4096]);
    loop {
        match way.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => half.extend_from_slice(&buffer[..count]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => break,
        }
        if half.len() as u64 > LONGEST {
            say!("a program sent a message without an end");
            break;
        }
        for order in lines(&mut half) {
            post.send(News::Order(number, order));
        }
    }
    post.send(News::Left(number));
}

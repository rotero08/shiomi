//! Listens to the programs that use us, over a socket in the private folder. One line of JSON for each message.
use std::{
    fs,
    io::{ErrorKind, Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
};

use anyhow::{Context, Result, anyhow};
use shiocore::{Event, Order, talk::LONGEST};
use shiocore_engine::orders::lines;
use smithay::reexports::calloop::{Interest, LoopHandle, Mode, PostAction, RegistrationToken, generic::Generic};

use crate::{host::Host, say};

#[derive(Default)]
pub struct Ear {
    socket: Option<PathBuf>,
    listeners: Vec<Listener>,
    count: u64,
}

struct Listener {
    number: u64,
    socket: UnixStream,
    source: RegistrationToken,
    /// The beginning of a line whose end has not come yet.
    half: Vec<u8>,
    speed: bool,
}

impl Ear {
    /// Opens the socket. Whoever connects can start a game at once, so this comes last.
    pub fn open<H: Host>(&mut self, socket: PathBuf, handle: &LoopHandle<'static, H>) -> Result<()> {
        let _ = fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).with_context(|| socket.display().to_string())?;
        listener.set_nonblocking(true)?;
        handle
            .insert_source(Generic::new(listener, Interest::READ, Mode::Level), |_, listener, host| {
                while let Ok((socket, _)) = listener.accept() {
                    if let Err(e) = new_listener(host, socket) {
                        say!("a program could not connect: {e:#}");
                    }
                }
                Ok(PostAction::Continue)
            })
            .map_err(|e| anyhow!("the socket: {}", e.error))?;
        self.socket = Some(socket);
        Ok(())
    }

    pub fn tell<H>(&mut self, event: &Event, handle: &LoopHandle<'static, H>) {
        self.tell_some(event, handle, |_| true);
    }
    pub fn tell_speed<H>(&mut self, event: &Event, handle: &LoopHandle<'static, H>) {
        self.tell_some(event, handle, |listener| listener.speed);
    }
    pub fn tell_one<H>(&mut self, number: u64, event: &Event, handle: &LoopHandle<'static, H>) {
        self.tell_some(event, handle, |listener| listener.number == number);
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

    fn tell_some<H>(&mut self, event: &Event, handle: &LoopHandle<'static, H>, wanted: impl Fn(&Listener) -> bool) {
        let Ok(mut line) = serde_json::to_vec(event) else { return };
        line.push(b'\n');
        // Whoever does not read any more is dropped. We never wait for it, and it can connect again.
        let deaf = |listener: &mut Listener| wanted(listener) && listener.socket.write_all(&line).is_err();
        for listener in self.listeners.extract_if(.., deaf) {
            handle.remove(listener.source);
        }
    }

    pub fn close(&mut self) {
        if let Some(socket) = self.socket.take() {
            let _ = fs::remove_file(socket);
        }
    }
}

fn new_listener<H: Host>(host: &mut H, socket: UnixStream) -> Result<()> {
    socket.set_nonblocking(true)?;
    let core = host.core_mut();
    core.ear.count += 1;
    let number = core.ear.count;
    let source = core
        .handle
        .insert_source(Generic::new(socket.try_clone()?, Interest::READ, Mode::Level), move |_, _, host| {
            hear(host, number);
            Ok(PostAction::Continue)
        })
        .map_err(|e| anyhow!("{}", e.error))?;
    core.ear.listeners.push(Listener { number, socket, source, half: Vec::new(), speed: false });
    host.greet(number);
    Ok(())
}

fn hear<H: Host>(host: &mut H, number: u64) {
    let its = |listener: &mut Listener| listener.number == number;
    let Some(listener) = host.core_mut().ear.listeners.iter_mut().find(|listener| listener.number == number) else {
        return;
    };
    let (orders, open) = listener.read();
    for order in orders {
        host.obey(order, number);
    }
    if !open {
        let core = host.core_mut();
        for gone in core.ear.listeners.extract_if(.., its) {
            core.handle.remove(gone.source);
        }
    }
}

impl Listener {
    /// All whole messages that are there, and whether the program is still connected.
    fn read(&mut self) -> (Vec<Order>, bool) {
        let mut buffer = [0; 4096];
        let open = loop {
            match self.socket.read(&mut buffer) {
                Ok(0) => break false,
                Ok(count) => self.half.extend_from_slice(&buffer[..count]),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => break e.kind() == ErrorKind::WouldBlock,
            }
            if self.half.len() as u64 > LONGEST {
                say!("a program sent a message without an end");
                break false;
            }
        };
        (lines(&mut self.half), open)
    }
}

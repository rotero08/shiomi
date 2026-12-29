//! Whether a running game stretches its own picture is found out by the common part, see `eye.rs` there. Here stands when
//! somebody looks.
use std::time::Instant;

use anyhow::{Result, anyhow};
use shiocore_engine::eye::{Answer, Eye, News, Next};
use smithay::reexports::calloop::{LoopHandle, channel};

use crate::{host::Host, say};

pub fn open<H: Host>(handle: &LoopHandle<'static, H>) -> Result<Eye> {
    let (answers, all) = channel::channel();
    handle
        .insert_source(all, |event, _, host: &mut H| {
            if let channel::Event::Msg(answer) = event {
                host.stretching_seen(answer);
            }
        })
        .map_err(|e| anyhow!("{}", e.error))?;
    Ok(Eye::new(move |answer| {
        let _ = answers.send(answer);
    }))
}

fn calm() {
    // SAFETY: only this thread gets slower.
    unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 10) };
}

/// What `host.rs` does with it.
pub trait Looks: Host {
    /// Asked after every round of messages.
    fn look_for_stretching(&mut self) {
        let Some(size) = self.core().draw.size().filter(|_| self.deeds().on) else { return };
        let (number, check) = (self.core().draw.pictures, self.core_mut().draw.check.take());
        match self.core_mut().eye.next(Instant::now(), size, number, check) {
            Next::Nothing => {}
            Next::Wait(until) => self.wake_in(until.saturating_duration_since(Instant::now())),
            Next::Forget => self.core_mut().draw.take_back(None),
            Next::Look => {
                let begun = self.core_mut().draw.start_reading();
                let begun = begun.and_then(|()| {
                    self.when_card_is_done(|host| {
                        let read = host.core_mut().draw.read_now();
                        let read = read.and_then(|(size, rgba)| {
                            host.core_mut().eye.again = host.was_read(&rgba);
                            host.core().eye.look(size, rgba, calm)
                        });
                        if let Err(e) = read {
                            host.cannot_look(&e);
                        }
                    })
                });
                if let Err(e) = begun {
                    self.cannot_look(&e);
                }
            }
        }
    }

    fn cannot_look(&mut self, why: &anyhow::Error) {
        say!("the picture cannot be looked at: {why:#}");
        self.core_mut().eye.answered(Instant::now(), None);
    }

    fn stretching_seen(&mut self, answer: Answer) {
        let Answer { size, look, plan } = answer;
        let core = self.core_mut();
        if core.eye.is_old(size) {
            return;
        }
        match (core.eye.answered(Instant::now(), look), look, plan) {
            (News::Stretched, Some(look), Some(plan)) => {
                let way = look.way.map(|(way, _)| way);
                say!("the game stretches {:?} to {:?} by itself: {way:?}", look.own, look.content());
                core.draw.prepare_undo(plan, size);
            }
            (News::NotAnyMore, ..) => {
                say!("the game does not stretch its picture any more");
                core.draw.take_back(None);
            }
            _ => {}
        }
    }
}
impl<H: Host> Looks for H {}

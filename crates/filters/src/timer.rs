//! Measures how long the graphics card works on a picture, without waiting for it.
use std::{collections::VecDeque, time::Instant};

use crate::gpu::{Clock, Gpu};

#[derive(Default)]
pub struct Timer {
    free: Vec<Clock>,
    running: Option<(Clock, Instant)>,
    waiting: VecDeque<(Clock, Instant)>,
}

impl Timer {
    pub fn begin(&mut self, gpu: &Gpu) {
        // A card that is far behind does not need even more questions.
        if self.running.is_some() || self.waiting.len() >= 8 {
            return;
        }
        let Some(clock) = self.free.pop().or_else(|| gpu.clock()) else { return };
        gpu.begin(&clock);
        self.running = Some((clock, Instant::now()));
    }

    pub fn end(&mut self, gpu: &Gpu) {
        if let Some(running) = self.running.take() {
            gpu.end(&running.0);
            self.waiting.push_back(running);
        }
    }

    /// Everything that the card has finished since the last question: when it was begun, and the milliseconds of work.
    pub fn done(&mut self, gpu: &Gpu) -> Vec<(Instant, f32)> {
        let mut all = Vec::new();
        while let Some(time) = self.waiting.front().and_then(|(clock, _)| gpu.time(clock)) {
            let Some((clock, begun)) = self.waiting.pop_front() else { break };
            all.push((begun, time));
            self.free.push(clock);
        }
        if !all.is_empty() && gpu.clock_jumped() {
            all.clear();
        }
        all
    }
}

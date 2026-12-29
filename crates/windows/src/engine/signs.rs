//! Tells when the graphics card has done everything that it was given until now. We never wait for it.
use std::collections::VecDeque;

use anyhow::{Context, Result};
use windows::{
    Win32::Graphics::Direct3D11::{D3D11_FENCE_FLAG_NONE, ID3D11Device5, ID3D11DeviceContext4, ID3D11Fence},
    core::Interface,
};

use shiocore_filters::Gpu;

use super::post::Bell;

/// `T`: what has to be done then.
pub struct Signs<T> {
    context: ID3D11DeviceContext4,
    fence: ID3D11Fence,
    last: u64,
    pub bell: Bell,
    open: VecDeque<(u64, T)>,
}

impl<T> Signs<T> {
    pub fn new(gpu: &Gpu) -> Result<Self> {
        let old = "this Windows or its graphics driver is too old: it gives no signs";
        let device: ID3D11Device5 = gpu.device.cast().context(old)?;
        let mut fence: Option<ID3D11Fence> = None;
        unsafe { device.CreateFence(0, D3D11_FENCE_FLAG_NONE, &mut fence) }.context(old)?;
        let fence = fence.context(old)?;
        Ok(Self {
            context: gpu.context.cast().context(old)?,
            fence,
            last: 0,
            bell: Bell::new()?,
            open: VecDeque::new(),
        })
    }

    pub fn ask(&mut self, then: T) -> Result<()> {
        self.last += 1;
        unsafe {
            self.context.Signal(&self.fence, self.last)?;
            self.fence.SetEventOnCompletion(self.last, self.bell.0)?;
            // The card only begins when it hears that this was all for now.
            self.context.Flush();
        }
        self.open.push_back((self.last, then));
        Ok(())
    }

    /// The next one of those whose time has come.
    pub fn next(&mut self) -> Option<T> {
        let done = unsafe { self.fence.GetCompletedValue() };
        self.open.pop_front_if(|(number, _)| *number <= done).map(|(_, then)| then)
    }
}

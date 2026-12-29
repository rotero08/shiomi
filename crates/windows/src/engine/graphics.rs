//! The way to the graphics card.
use anyhow::{Context, Result};
use shiocore_filters::Gpu;
use windows::{
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{
                D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
            },
            Direct3D11::{
                D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device, ID3D11Multithread,
            },
            Dxgi::IDXGIAdapter,
        },
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    },
    core::Interface,
};

use super::cards;

/// `card`: from `cards::all`. None, or one that is gone: the one that Windows gives to everybody.
pub fn gpu(card: Option<&str>) -> Result<Gpu> {
    Gpu::new(device(card)?)
}

pub fn device(card: Option<&str>) -> Result<ID3D11Device> {
    let adapter: Option<IDXGIAdapter> = match card {
        Some(id) => cards::find(id)?.map(Into::into),
        None => None,
    };
    // With a card of our choice Windows wants no other word about its kind.
    let kind = if adapter.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_HARDWARE };
    let mut device = None;
    unsafe {
        // Windows' parts for pictures want this once on each thread. It does no harm if somebody did it already.
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        D3D11CreateDevice(
            adapter.as_ref(),
            kind,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
    }
    .context("the graphics card is too old, it needs Direct3D 11")?;
    let device: ID3D11Device = device.context("no way to the graphics card")?;
    // Windows brings the game's pictures from threads of its own.
    _ = unsafe { device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true) };
    Ok(device)
}

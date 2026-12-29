//! The graphics cards of this computer, and the one that the player picked.
use anyhow::{Context, Result};
use shiocore::Card;
use shiocore_filters::text;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_DESC1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIAdapter1, IDXGIFactory1,
};

/// All cards, first the one that the main screen is connected to. Games get that one too, if nobody says otherwise.
pub fn all() -> Result<Vec<Card>> {
    Ok(found()?.into_iter().map(|(_, card)| card).collect())
}

pub fn find(id: &str) -> Result<Option<IDXGIAdapter1>> {
    Ok(found()?.into_iter().find(|(_, card)| card.id == id).map(|(adapter, _)| adapter))
}

fn found() -> Result<Vec<(IDXGIAdapter1, Card)>> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.context("no way to the graphics cards")?;
    let mut cards: Vec<(IDXGIAdapter1, Card)> = Vec::new();
    for adapter in (0..).map_while(|n| unsafe { factory.EnumAdapters1(n) }.ok()) {
        let desc = unsafe { adapter.GetDesc1() }?;
        // Windows brings a card that is only software. Nobody wants to choose that one.
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        let same = cards.iter().filter(|(_, card)| card.id.starts_with(&kind(&desc))).count();
        let id = if same == 0 { kind(&desc) } else { format!("{}-{}", kind(&desc), same + 1) };
        let name = text(&desc.Description);
        let automatic = cards.is_empty();
        cards.push((adapter, Card { id, name, automatic }));
    }
    Ok(cards)
}

/// Windows counts its cards anew at each start, so only what the card says about itself stays the same.
fn kind(desc: &DXGI_ADAPTER_DESC1) -> String {
    format!("{:04x}-{:04x}-{:08x}-{:02x}", desc.VendorId, desc.DeviceId, desc.SubSysId, desc.Revision)
}

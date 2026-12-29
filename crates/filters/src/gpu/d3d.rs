//! Direct3D 11, which every Windows since 7 has. Things are made by the device, and any thread may do that. The work is
//! given to the card by one thread only.
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::HashMap,
    mem, ptr, slice,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use windows::{
    Win32::{
        Foundation::{RECT, TRUE},
        Graphics::{
            Direct3D::{
                D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
                Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, pD3DCompile},
                ID3DBlob,
            },
            Direct3D11::*,
            Dxgi::{Common::*, IDXGIDevice},
        },
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
    },
    core::{BOOL, Interface, PCSTR, s, w},
};

use super::{
    Kind, Paint, Run, Tex, Value, Values, finished,
    hlsl::{self, Runs},
};
use crate::chain;

/// The rows of a window are counted from its top, like those of every picture.
pub const BOTTOM_FIRST: bool = false;

/// So many values fit into the buffer that a shader gets.
const SPACES: usize = 16;

/// The number of a picture in the list. It is never used again, so an old one finds nothing.
pub type Id = u32;

#[derive(Default)]
struct Pictures {
    last: Id,
    all: HashMap<Id, Picture>,
}

/// A picture, and the ways to use it that its kind has.
#[derive(Clone)]
struct Picture {
    texture: ID3D11Texture2D,
    read: ID3D11ShaderResourceView,
    write: Option<ID3D11UnorderedAccessView>,
    draw: Option<ID3D11RenderTargetView>,
}

/// A picture that somebody else made. It is in the list for as long as this is kept.
pub struct Kept {
    pub tex: Tex,
    pub texture: ID3D11Texture2D,
    pictures: Arc<Mutex<Pictures>>,
}

impl Drop for Kept {
    fn drop(&mut self) {
        self.pictures.lock().unwrap_or_else(PoisonError::into_inner).all.remove(&self.tex.id);
    }
}

pub struct Program {
    shader: Shader,
    /// The names of its values, in the order of the buffer.
    values: Vec<String>,
}
enum Shader {
    Runs(ID3D11ComputeShader),
    Paints(ID3D11PixelShader),
}

/// A few whole numbers that shaders count up, and a copy that we can read without waiting.
pub struct Counts {
    found: ID3D11Buffer,
    write: ID3D11UnorderedAccessView,
    copy: ID3D11Buffer,
    long: usize,
}

/// A picture that is on its way to us.
pub struct Reading {
    copy: ID3D11Texture2D,
    /// Windows gives its own pictures like that: blue, green, red.
    blue_first: bool,
}

/// Measures the work between two moments.
pub struct Clock {
    /// How fast the card's clock runs, and whether it changed in between.
    speed: ID3D11Query,
    begin: ID3D11Query,
    end: ID3D11Query,
}

pub struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext1,
    pictures: Arc<Mutex<Pictures>>,
    /// Reads the nearest dot.
    near: ID3D11SamplerState,
    /// Mixes the four dots around the point.
    smooth: ID3D11SamplerState,
    corners: ID3D11VertexShader,
    /// Draws only inside of a part.
    cut: ID3D11RasterizerState,
    over: ID3D11BlendState,
    values: ID3D11Buffer,
    window: RefCell<Option<ID3D11RenderTargetView>>,
    jumped: Cell<bool>,
}

/// A text of Windows in a place that is longer than the text. Behind its end anything can stand.
pub fn text(wide: &[u16]) -> String {
    String::from_utf16_lossy(wide.split(|letter| *letter == 0).next().unwrap_or_default())
}

/// Most functions of Direct3D put what they made into a place that they get.
fn made<T>(make: impl FnOnce(Option<*mut Option<T>>) -> windows::core::Result<()>) -> Result<T> {
    let mut place = None;
    make(Some(&mut place))?;
    place.context("the graphics driver gives nothing")
}

impl Gpu {
    pub fn new(device: ID3D11Device) -> Result<Self> {
        unsafe {
            let context = device.GetImmediateContext()?.cast().context("this Windows is too old")?;
            let sampler = |how: D3D11_FILTER| {
                let edge = D3D11_TEXTURE_ADDRESS_CLAMP;
                let desc = D3D11_SAMPLER_DESC {
                    Filter: how,
                    AddressU: edge,
                    AddressV: edge,
                    AddressW: edge,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                };
                made(|to| device.CreateSamplerState(&desc, to))
            };
            let cut = D3D11_RASTERIZER_DESC {
                FillMode: D3D11_FILL_SOLID,
                CullMode: D3D11_CULL_NONE,
                DepthClipEnable: TRUE,
                ScissorEnable: TRUE,
                ..Default::default()
            };
            let mut over = D3D11_BLEND_DESC::default();
            over.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: TRUE,
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let values = D3D11_BUFFER_DESC {
                ByteWidth: (SPACES * 16) as u32,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            };
            let corners = code(&hlsl::corners())?;
            Ok(Self {
                context,
                pictures: Arc::default(),
                near: sampler(D3D11_FILTER_MIN_MAG_MIP_POINT)?,
                smooth: sampler(D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT)?,
                corners: made(|to| device.CreateVertexShader(&corners, None, to))?,
                cut: made(|to| device.CreateRasterizerState(&cut, to))?,
                over: made(|to| device.CreateBlendState(&over, to))?,
                values: made(|to| device.CreateBuffer(&values, None, to))?,
                window: RefCell::new(None),
                jumped: Cell::new(false),
                device,
            })
        }
    }

    /// For another thread, which may load and make things for this one. It must not give work to the card.
    pub fn for_loading(&self) -> Result<Self> {
        Ok(Self { pictures: self.pictures.clone(), ..Self::new(self.device.clone())? })
    }

    /// The name of the card.
    pub fn about(&self) -> String {
        let name = || unsafe {
            let desc = self.device.cast::<IDXGIDevice>()?.GetAdapter()?.GetDesc()?;
            anyhow::Ok(text(&desc.Description))
        };
        let level = unsafe { self.device.GetFeatureLevel() }.0;
        format!("{}\nDirect3D {}.{}", name().unwrap_or_default(), level >> 12, level >> 8 & 15)
    }

    /// From now on, what has no other target is drawn into this.
    pub fn draw_into(&self, window: Option<ID3D11RenderTargetView>) {
        self.window.replace(window);
    }

    // ---- shaders ----

    pub fn compute(&self, text: &str) -> Result<Program> {
        let text = hlsl::of(text)?;
        let code = code(&text)?;
        let shader = made(|to| unsafe { self.device.CreateComputeShader(&code, None, to) })?;
        Program::new(Shader::Runs(shader), text.values)
    }
    /// A part of a trained model.
    pub fn trained(&self, text: &str) -> Result<Program> {
        self.compute(&chain::of(text))
    }
    /// A shader that is run for every dot of its target.
    pub fn painter(&self, text: &str) -> Result<Program> {
        let text = hlsl::of(text)?;
        let code = code(&text)?;
        let shader = made(|to| unsafe { self.device.CreatePixelShader(&code, None, to) })?;
        Program::new(Shader::Paints(shader), text.values)
    }
    /// It goes by itself when nobody has it any more.
    pub fn forget(&self, _: &Program) {}

    fn set(&self, program: &Program, values: Values) {
        let mut all = [[0u32; 4]; SPACES];
        for (name, value) in values {
            let Some(n) = program.values.iter().position(|known| known == name) else { continue };
            all[n] = match *value {
                Value::Int(n) => [n as u32, 0, 0, 0],
                Value::Ints([a, b]) => [a as u32, b as u32, 0, 0],
                Value::Place(four) => four.map(|n| n as u32),
                Value::Float(n) => [n.to_bits(), 0, 0, 0],
                Value::Floats([a, b]) => [a.to_bits(), b.to_bits(), 0, 0],
                Value::Four(four) => four.map(f32::to_bits),
            };
        }
        unsafe { self.context.UpdateSubresource(&self.values, 0, None, all.as_ptr().cast(), 0, 0) };
    }

    // ---- pictures ----

    fn list(&self) -> MutexGuard<'_, Pictures> {
        self.pictures.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn picture(&self, tex: Tex) -> Option<Picture> {
        self.list().all.get(&tex.id).cloned()
    }

    pub fn tex(&self, size: (i32, i32), kind: Kind) -> Result<Tex> {
        self.make(size, kind, None)
    }

    /// A picture of exact numbers, row by row.
    pub fn numbers(&self, size: (i32, i32), numbers: &[f32]) -> Result<Tex> {
        ensure!(numbers.len() as i64 == i64::from(size.0) * i64::from(size.1), "the numbers do not fill the picture");
        self.make(size, Kind::Number, Some(numbers))
    }

    fn make(&self, (w, h): (i32, i32), kind: Kind, numbers: Option<&[f32]>) -> Result<Tex> {
        ensure!(w > 0 && h > 0 && w <= 16384 && h <= 16384, "a picture of {w}x{h} dots is not possible");
        let (read, write, draw) = (D3D11_BIND_SHADER_RESOURCE, D3D11_BIND_UNORDERED_ACCESS, D3D11_BIND_RENDER_TARGET);
        let (format, uses) = match kind {
            Kind::Colour => (DXGI_FORMAT_R8G8B8A8_UNORM, read | write | draw),
            Kind::Fine => (DXGI_FORMAT_R10G10B10A2_UNORM, read | draw),
            Kind::Half => (DXGI_FORMAT_R16G16B16A16_FLOAT, read | write),
            Kind::Grey => (DXGI_FORMAT_R8_UNORM, read | draw),
            Kind::Number => (DXGI_FORMAT_R32_FLOAT, read),
        };
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w as u32,
            Height: h as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BindFlags: uses.0 as u32,
            ..Default::default()
        };
        let first = numbers.map(|numbers| D3D11_SUBRESOURCE_DATA {
            pSysMem: numbers.as_ptr().cast(),
            SysMemPitch: w as u32 * 4,
            SysMemSlicePitch: 0,
        });
        let first = first.as_ref().map(std::ptr::from_ref);
        let texture = made(|to| unsafe { self.device.CreateTexture2D(&desc, first, to) })?;
        self.adopt(texture)
    }

    /// Puts a picture into the list that Windows or somebody else made.
    pub fn adopt(&self, texture: ID3D11Texture2D) -> Result<Tex> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut desc) };
        let can = |what: D3D11_BIND_FLAG| desc.BindFlags & what.0 as u32 != 0;
        let write = can(D3D11_BIND_UNORDERED_ACCESS)
            .then(|| made(|to| unsafe { self.device.CreateUnorderedAccessView(&texture, None, to) }));
        let draw = can(D3D11_BIND_RENDER_TARGET)
            .then(|| made(|to| unsafe { self.device.CreateRenderTargetView(&texture, None, to) }));
        let picture = Picture {
            read: made(|to| unsafe { self.device.CreateShaderResourceView(&texture, None, to) })?,
            write: write.transpose()?,
            draw: draw.transpose()?,
            texture,
        };
        let mut list = self.list();
        list.last += 1;
        let id = list.last;
        list.all.insert(id, picture);
        Ok(Tex { id, w: desc.Width as i32, h: desc.Height as i32 })
    }

    pub fn keep(&self, texture: ID3D11Texture2D) -> Result<Kept> {
        Ok(Kept { tex: self.adopt(texture.clone())?, texture, pictures: self.pictures.clone() })
    }

    /// An empty picture with the colours in the order that Windows uses for its own ones, because only such a picture
    /// can take a copy of those.
    pub fn like_windows(&self, (w, h): (i32, i32)) -> Result<Kept> {
        ensure!(w > 0 && h > 0 && w <= 16384 && h <= 16384, "a picture of {w}x{h} dots is not possible");
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w as u32,
            Height: h as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        self.keep(made(|to| unsafe { self.device.CreateTexture2D(&desc, None, to) })?)
    }

    /// A picture of these dots: red, green, blue and how solid, the top row first.
    pub fn picture_of(&self, size: (i32, i32), rgba: &[u8]) -> Result<Kept> {
        let tex = self.tex(size, Kind::Colour)?;
        let texture = self.picture(tex).context("no picture")?.texture;
        let kept = Kept { tex, texture, pictures: self.pictures.clone() };
        self.upload(tex, rgba)?;
        Ok(kept)
    }

    pub fn free(&self, tex: Tex) {
        self.list().all.remove(&tex.id);
    }

    pub fn upload(&self, tex: Tex, rgba: &[u8]) -> Result<()> {
        ensure!(rgba.len() == tex.w as usize * tex.h as usize * 4, "the picture has the wrong size");
        let picture = self.picture(tex).context("no picture")?;
        let (dots, row) = (rgba.as_ptr().cast(), tex.w as u32 * 4);
        unsafe { self.context.UpdateSubresource(&picture.texture, 0, None, dots, row, 0) };
        Ok(())
    }

    /// The dots of a picture as RGBA, top row first. Waits for the graphics card.
    pub fn read(&self, tex: Tex) -> Vec<u8> {
        let mut rgba = self.start_read(tex).map(|reading| self.take(reading, tex.size())).unwrap_or_default();
        rgba.resize(tex.w as usize * tex.h as usize * 4, 0);
        // The game may leave anything in the fourth value.
        rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|dot| dot[3] = 255);
        rgba
    }

    /// The same without waiting: when the card is done with everything that it was given until now, `take` has the
    /// dots.
    pub fn start_read(&self, tex: Tex) -> Result<Reading> {
        let picture = self.picture(tex).context("no picture")?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { picture.texture.GetDesc(&mut desc) };
        let blue_first = desc.Format == DXGI_FORMAT_B8G8R8A8_UNORM;
        ensure!(blue_first || desc.Format == DXGI_FORMAT_R8G8B8A8_UNORM, "another kind of picture");
        let desc = D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            MiscFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..desc
        };
        let copy: ID3D11Texture2D = made(|to| unsafe { self.device.CreateTexture2D(&desc, None, to) })?;
        unsafe { self.context.CopyResource(&copy, &picture.texture) };
        Ok(Reading { copy, blue_first })
    }
    pub fn take(&self, reading: Reading, (w, h): (i32, i32)) -> Vec<u8> {
        let (row, rows) = (w.max(0) as usize * 4, h.max(0) as usize);
        let mut rgba = Vec::with_capacity(row * rows);
        self.look(&reading.copy, |from, pitch| {
            // SAFETY: the picture has this size, and each row begins `pitch` bytes after the last one.
            (0..rows).for_each(|n| rgba.extend_from_slice(unsafe { slice::from_raw_parts(from.add(n * pitch), row) }));
        });
        rgba.resize(row * rows, 0);
        if reading.blue_first {
            rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|dot| dot.swap(0, 2));
        }
        rgba
    }

    /// Looks into something that was copied for us. Waits if the graphics card still has to fill it.
    fn look(&self, copy: &ID3D11Resource, look: impl FnOnce(*const u8, usize)) {
        let mut place = D3D11_MAPPED_SUBRESOURCE::default();
        unsafe {
            if self.context.Map(copy, 0, D3D11_MAP_READ, 0, Some(&mut place)).is_ok() {
                look(place.pData.cast(), place.RowPitch as usize);
                self.context.Unmap(copy, 0);
            }
        }
    }

    // ---- work ----

    /// What a shader reads, and how it reads it.
    fn ins(&self, ins: &[(Tex, bool)]) -> (Vec<Option<ID3D11ShaderResourceView>>, Vec<Option<ID3D11SamplerState>>) {
        let how = |smooth: bool| Some(if smooth { self.smooth.clone() } else { self.near.clone() });
        ins.iter().map(|(tex, smooth)| (self.picture(*tex).map(|picture| picture.read), how(*smooth))).unzip()
    }

    pub fn paint(&self, Paint { program, target, whole, part, ins, values, over }: &Paint) {
        let target = match target {
            Some(tex) => self.picture(*tex).and_then(|picture| picture.draw),
            None => self.window.borrow().clone(),
        };
        let (Some(target), Shader::Paints(shader)) = (target, &program.shader) else { return };
        let (views, samplers) = self.ins(ins);
        let context = &self.context;
        self.set(program, values);
        let view = D3D11_VIEWPORT {
            TopLeftX: whole.x as f32,
            TopLeftY: whole.y as f32,
            Width: whole.w as f32,
            Height: whole.h as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        unsafe {
            context.OMSetRenderTargets(Some(&[Some(target)]), None);
            context.OMSetBlendState(over.then_some(&self.over), None, u32::MAX);
            context.RSSetState(&self.cut);
            context.RSSetViewports(Some(&[view]));
            context.RSSetScissorRects(Some(&[rect(part)]));
            context.IASetInputLayout(None);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            context.VSSetShader(&self.corners, None);
            context.PSSetShader(shader, None);
            context.PSSetConstantBuffers(0, Some(&[Some(self.values.clone())]));
            context.PSSetSamplers(0, Some(&samplers));
            context.PSSetShaderResources(0, Some(&views));
            context.Draw(3, 0);
            // What is still read somewhere can't be drawn into.
            context.PSSetShaderResources(0, Some(&vec![None; views.len()]));
            context.OMSetRenderTargets(None, None);
        }
    }

    /// Fills a part of the window with one colour.
    pub fn fill(&self, _: (i32, i32), part: super::Rect, colour: [f32; 4]) {
        let Some(window) = self.window.borrow().clone() else { return };
        unsafe { self.context.ClearView(&window, &colour, Some(&[rect(&part)])) };
    }

    pub fn run(&self, Run { program, ins, outs, values, counts, groups }: &Run) {
        let Shader::Runs(shader) = &program.shader else { return };
        let (views, samplers) = self.ins(ins);
        let mut writes: Vec<_> =
            outs.iter().map(|(tex, _)| self.picture(*tex).and_then(|picture| picture.write)).collect();
        if let Some(counts) = counts {
            writes.resize(hlsl::COUNTS as usize, None);
            writes.push(Some(counts.write.clone()));
        }
        let context = &self.context;
        self.set(program, values);
        unsafe {
            let write = |all: &[Option<ID3D11UnorderedAccessView>]| {
                context.CSSetUnorderedAccessViews(0, all.len() as u32, Some(all.as_ptr()), None);
            };
            context.CSSetShader(shader, None);
            context.CSSetConstantBuffers(0, Some(&[Some(self.values.clone())]));
            context.CSSetSamplers(0, Some(&samplers));
            context.CSSetShaderResources(0, Some(&views));
            write(&writes);
            context.Dispatch(groups.0 as u32, groups.1 as u32, 1);
            // What is still written somewhere can't be read.
            write(&vec![None; writes.len()]);
            context.CSSetShaderResources(0, Some(&vec![None; views.len()]));
        }
    }
    /// Direct3D knows by itself what has to be done before a picture can be used in another way.
    pub fn settle(&self) {}

    // ---- numbers that shaders count ----

    pub fn counts(&self, long: usize) -> Result<Counts> {
        let desc = D3D11_BUFFER_DESC { ByteWidth: long as u32 * 4, StructureByteStride: 4, ..Default::default() };
        let found = D3D11_BUFFER_DESC {
            BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as u32,
            MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as u32,
            ..desc
        };
        let copy =
            D3D11_BUFFER_DESC { Usage: D3D11_USAGE_STAGING, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, ..desc };
        let found: ID3D11Buffer = made(|to| unsafe { self.device.CreateBuffer(&found, None, to) })?;
        let write = made(|to| unsafe { self.device.CreateUnorderedAccessView(&found, None, to) })?;
        Ok(Counts { found, write, copy: made(|to| unsafe { self.device.CreateBuffer(&copy, None, to) })?, long })
    }
    pub fn free_counts(&self, _: &Counts) {}
    /// The numbers to begin with.
    pub fn set_counts(&self, counts: &Counts, numbers: &[u32]) {
        let mut all = numbers.to_vec();
        all.resize(counts.long, 0);
        unsafe { self.context.UpdateSubresource(&counts.found, 0, None, all.as_ptr().cast(), 0, 0) };
    }
    /// Brings them to where we can read them.
    pub fn fetch_counts(&self, counts: &Counts) {
        unsafe { self.context.CopyResource(&counts.copy, &counts.found) };
    }
    /// What was fetched last. Waits if the card is not that far yet.
    pub fn read_counts(&self, counts: &Counts) -> Vec<u32> {
        let mut all = vec![0; counts.long];
        self.look(&counts.copy, |from, _| {
            // SAFETY: the copy has room for exactly so many numbers.
            all.copy_from_slice(unsafe { slice::from_raw_parts(from.cast(), counts.long) });
        });
        all
    }

    // ---- time ----

    fn query(&self, what: D3D11_QUERY) -> Result<ID3D11Query> {
        let desc = D3D11_QUERY_DESC { Query: what, MiscFlags: 0 };
        made(|to| unsafe { self.device.CreateQuery(&desc, to) })
    }
    /// What the card says about it. It stays as it was if there is no answer yet.
    fn ask<T>(&self, query: &ID3D11Query, mut answer: T) -> T {
        let (place, long) = (std::ptr::from_mut(&mut answer), size_of::<T>() as u32);
        let how = D3D11_ASYNC_GETDATA_DONOTFLUSH.0 as u32;
        // There is nothing better to do with an error than to go on without an answer.
        _ = unsafe { self.context.GetData(query, Some(place.cast()), long, how) };
        answer
    }

    /// None: this driver can't measure.
    pub fn clock(&self) -> Option<Clock> {
        let moment = || self.query(D3D11_QUERY_TIMESTAMP).ok();
        Some(Clock { speed: self.query(D3D11_QUERY_TIMESTAMP_DISJOINT).ok()?, begin: moment()?, end: moment()? })
    }
    pub fn begin(&self, clock: &Clock) {
        unsafe {
            self.context.Begin(&clock.speed);
            self.context.End(&clock.begin);
        }
    }
    pub fn end(&self, clock: &Clock) {
        unsafe {
            self.context.End(&clock.end);
            self.context.End(&clock.speed);
        }
    }
    /// Milliseconds of work. None: the card is not done yet.
    pub fn time(&self, clock: &Clock) -> Option<f32> {
        let speed = self.ask(&clock.speed, D3D11_QUERY_DATA_TIMESTAMP_DISJOINT::default());
        if speed.Frequency == 0 {
            return None;
        }
        self.jumped.set(self.jumped.get() || speed.Disjoint.as_bool());
        let (begin, end) = (self.ask(&clock.begin, 0u64), self.ask(&clock.end, 0u64));
        Some((end.saturating_sub(begin) as f64 * 1000.0 / speed.Frequency as f64) as f32)
    }
    /// The card changed its speed in the middle since the last question, so its times mean nothing.
    pub fn clock_jumped(&self) -> bool {
        self.jumped.take()
    }

    /// What this thread has loaded can be used by the others from now on. Here that is always so.
    pub fn pass_on(&self) {}

    /// Waits until the card has done everything.
    pub fn finish(&self) {
        let Ok(done) = self.query(D3D11_QUERY_EVENT) else { return };
        unsafe {
            self.context.End(&done);
            self.context.Flush();
        }
        while !self.ask(&done, BOOL(0)).as_bool() && self.check("").is_ok() {
            thread::sleep(Duration::from_micros(50));
        }
    }

    /// The driver was started again or the card is gone. Then nothing works any more that was made before.
    pub fn check(&self, what: &str) -> Result<()> {
        unsafe { self.device.GetDeviceRemovedReason() }.with_context(|| format!("{what}: the graphics driver gave up"))
    }
}

impl Program {
    fn new(shader: Shader, values: Vec<String>) -> Result<Self> {
        ensure!(values.len() <= SPACES, "too many values");
        Ok(Self { shader, values })
    }
}

fn rect(part: &super::Rect) -> RECT {
    RECT { left: part.x, top: part.y, right: part.x + part.w.max(0), bottom: part.y + part.h.max(0) }
}

/// So many shaders were not finished.
static COMPILED: AtomicUsize = AtomicUsize::new(0);

/// How many shaders had to be compiled since the start. It should be none.
pub fn compiled() -> usize {
    COMPILED.load(Ordering::Relaxed)
}

fn code(shader: &hlsl::Shader) -> Result<Cow<'static, [u8]>> {
    match finished::find(&shader.text) {
        Some(code) => Ok(code.into()),
        None => compile(shader).map(Cow::from),
    }
}

/// Windows has its own compiler for these texts. It is big, so it only comes when it is needed.
pub fn compile(shader: &hlsl::Shader) -> Result<Vec<u8>> {
    COMPILED.fetch_add(1, Ordering::Relaxed);
    let name = w!("d3dcompiler_47.dll");
    // SAFETY: the function has this form in every Windows since 8.1.
    let compile: pD3DCompile = unsafe {
        let library = LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32).context("Windows' compiler")?;
        mem::transmute(GetProcAddress(library, s!("D3DCompile")))
    };
    let compile = compile.context("Windows' compiler is another one")?;
    let (mut code, mut said) = (None::<ID3DBlob>, None::<ID3DBlob>);
    let (text, how) = (&shader.text, D3DCOMPILE_OPTIMIZATION_LEVEL3);
    let kind = match shader.runs {
        Runs::Corners => s!("vs_5_0"),
        Runs::Dots => s!("ps_5_0"),
        Runs::Groups => s!("cs_5_0"),
    };
    let (start, long, none) = (text.as_ptr().cast(), text.len(), PCSTR::null());
    // SAFETY: the text lives longer than the call.
    let done = unsafe {
        compile(
            start,
            long,
            none,
            ptr::null(),
            None.into(),
            s!("run"),
            kind,
            how,
            0,
            (&mut code).into(),
            (&mut said).into(),
        )
    };
    match (done.ok(), code) {
        (Ok(()), Some(code)) => Ok(bytes(&code).to_vec()),
        (done, _) => {
            let said = said.map(|said| String::from_utf8_lossy(bytes(&said)).chars().take(600).collect::<String>());
            bail!("a shader does not compile: {}", said.unwrap_or_else(|| format!("{done:?}")))
        }
    }
}

fn bytes(blob: &ID3DBlob) -> &[u8] {
    // SAFETY: the two answers belong together, and what they mean stays as long as the blob does.
    unsafe { slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize()) }
}

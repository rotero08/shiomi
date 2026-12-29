//! OpenGL ES 3.1.
use std::cell::RefCell;

use anyhow::{Result, anyhow, bail, ensure};
use glow::HasContext;

use super::{Kind, Paint, Run, Tex, Value, Values};
use crate::{chain, loops};

/// The rows of a window are counted from its bottom.
pub const BOTTOM_FIRST: bool = true;

/// Every shader begins like this.
const HEAD: &str = "#version 310 es
precision highp float;
precision highp int;
precision highp sampler2D;
precision highp image2D;
";

/// One triangle that covers everything, so no list of points is needed.
const CORNERS: &str = "void main() {
    vec2 corner = vec2(float((gl_VertexID & 1) << 2), float((gl_VertexID & 2) << 1));
    gl_Position = vec4(corner - 1.0, 0.0, 1.0);
}";

// From the extension EXT_disjoint_timer_query. All drivers that we know have it.
const TIME_ELAPSED: u32 = 0x88BF;
const DISJOINT: u32 = 0x8FBB;

pub type Id = glow::Texture;
/// Measures the work between two moments.
pub type Clock = glow::Query;
/// A picture that is on its way to us.
pub type Reading = glow::Buffer;

pub struct Program {
    id: glow::Program,
    /// The trained numbers, if they do not stand in the text.
    table: Option<glow::Buffer>,
}

/// A few whole numbers that shaders count up, and a copy that we can read without waiting.
pub struct Counts {
    found: glow::Buffer,
    copy: glow::Buffer,
    long: usize,
}

pub struct Gpu {
    pub gl: glow::Context,
    /// Reads the nearest dot.
    near: glow::Sampler,
    /// Mixes the four dots around the point.
    smooth: glow::Sampler,
    corners: glow::Shader,
    empty: glow::VertexArray,
    frame: glow::Framebuffer,
    is_intel: bool,
    has_clock: bool,
    /// Asked once for each shader, because asking is slow.
    places: RefCell<Vec<(glow::Program, &'static str, Option<glow::UniformLocation>)>>,
}

impl Gpu {
    /// # Safety
    /// The context must be the current one now and whenever one of these functions is used.
    pub unsafe fn new(gl: glow::Context) -> Result<Self> {
        let version = gl.version();
        ensure!((version.major, version.minor) >= (3, 1), "the graphics card is too old, it needs OpenGL ES 3.1");
        unsafe {
            let near = sampler(&gl, glow::NEAREST)?;
            let smooth = sampler(&gl, glow::LINEAR)?;
            let corners = shader(&gl, glow::VERTEX_SHADER, CORNERS)?;
            let empty = gl.create_vertex_array().map_err(|e| anyhow!(e))?;
            let frame = gl.create_framebuffer().map_err(|e| anyhow!(e))?;
            let is_intel = gl.get_parameter_string(glow::VENDOR).contains("Intel");
            let has_clock = gl.supported_extensions().contains("GL_EXT_disjoint_timer_query");
            Ok(Self { gl, near, smooth, corners, empty, frame, is_intel, has_clock, places: RefCell::default() })
        }
    }

    /// The name of the card, and what its driver can do.
    pub fn about(&self) -> String {
        let say = |what: u32| unsafe { self.gl.get_parameter_string(what) };
        format!("{}\n{}", say(glow::RENDERER), say(glow::VERSION))
    }

    pub fn compute(&self, text: &str) -> Result<Program> {
        unsafe {
            let part = shader(&self.gl, glow::COMPUTE_SHADER, text)?;
            let program = link(&self.gl, &[part]);
            self.gl.delete_shader(part);
            Ok(Program { id: program?, table: None })
        }
    }

    /// A part of a trained model, written so that this card's compiler makes a good program out of it.
    pub fn trained(&self, text: &str) -> Result<Program> {
        match loops::of(text).filter(|_| self.is_intel) {
            Some((text, numbers)) => Ok(Program { table: Some(self.table(&numbers)?), ..self.compute(&text)? }),
            None => self.compute(&chain::of(text)),
        }
    }

    /// A shader that is run for every dot of its target.
    pub fn painter(&self, text: &str) -> Result<Program> {
        unsafe {
            let part = shader(&self.gl, glow::FRAGMENT_SHADER, text)?;
            let program = link(&self.gl, &[self.corners, part]);
            self.gl.delete_shader(part);
            Ok(Program { id: program?, table: None })
        }
    }

    pub fn forget(&self, program: &Program) {
        self.places.borrow_mut().retain(|(id, ..)| *id != program.id);
        unsafe {
            self.gl.delete_program(program.id);
            program.table.iter().for_each(|table| self.gl.delete_buffer(*table));
        }
    }

    fn place(&self, program: glow::Program, name: &'static str) -> Option<glow::UniformLocation> {
        let mut places = self.places.borrow_mut();
        if let Some((.., place)) = places.iter().find(|(p, n, _)| *p == program && *n == name) {
            return *place;
        }
        let place = unsafe { self.gl.get_uniform_location(program, name) };
        places.push((program, name, place));
        place
    }

    fn set(&self, program: glow::Program, values: Values) {
        let gl = &self.gl;
        for (name, value) in values {
            let at = self.place(program, name);
            let at = at.as_ref();
            unsafe {
                match *value {
                    Value::Int(n) => gl.uniform_1_i32(at, n),
                    Value::Ints([a, b]) => gl.uniform_2_i32(at, a, b),
                    Value::Place([x, y, w, h]) => gl.uniform_4_i32(at, x, y, w, h),
                    Value::Float(n) => gl.uniform_1_f32(at, n),
                    Value::Floats([a, b]) => gl.uniform_2_f32(at, a, b),
                    Value::Four([a, b, c, d]) => gl.uniform_4_f32(at, a, b, c, d),
                }
            }
        }
    }

    fn table(&self, numbers: &[f32]) -> Result<glow::Buffer> {
        unsafe {
            let table = self.gl.create_buffer().map_err(|e| anyhow!(e))?;
            self.gl.bind_buffer(glow::UNIFORM_BUFFER, Some(table));
            self.gl.buffer_data_u8_slice(glow::UNIFORM_BUFFER, &bytes(numbers), glow::STATIC_DRAW);
            self.gl.bind_buffer(glow::UNIFORM_BUFFER, None);
            Ok(table)
        }
    }

    pub fn tex(&self, (w, h): (i32, i32), kind: Kind) -> Result<Tex> {
        ensure!(w > 0 && h > 0 && w <= 16384 && h <= 16384, "a picture of {w}x{h} dots is not possible");
        unsafe {
            let id = self.gl.create_texture().map_err(|e| anyhow!(e))?;
            self.gl.bind_texture(glow::TEXTURE_2D, Some(id));
            self.gl.tex_storage_2d(glow::TEXTURE_2D, 1, format(kind), w, h);
            self.gl.bind_texture(glow::TEXTURE_2D, None);
            Ok(Tex { id, w, h })
        }
    }

    pub fn free(&self, tex: Tex) {
        unsafe { self.gl.delete_texture(tex.id) }
    }

    pub fn upload(&self, tex: Tex, rgba: &[u8]) -> Result<()> {
        ensure!(rgba.len() == tex.w as usize * tex.h as usize * 4, "the picture has the wrong size");
        unsafe {
            self.gl.bind_texture(glow::TEXTURE_2D, Some(tex.id));
            self.gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            let dots = glow::PixelUnpackData::Slice(Some(rgba));
            self.gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, tex.w, tex.h, glow::RGBA, glow::UNSIGNED_BYTE, dots);
            self.gl.bind_texture(glow::TEXTURE_2D, None);
        }
        Ok(())
    }

    /// A picture of exact numbers, row by row.
    pub fn numbers(&self, size: (i32, i32), numbers: &[f32]) -> Result<Tex> {
        let tex = self.tex(size, Kind::Number)?;
        ensure!(numbers.len() == tex.w as usize * tex.h as usize, "the numbers do not fill the picture");
        let bytes = bytes(numbers);
        unsafe {
            self.gl.bind_texture(glow::TEXTURE_2D, Some(tex.id));
            self.gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
            let dots = glow::PixelUnpackData::Slice(Some(&bytes));
            self.gl.tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, tex.w, tex.h, glow::RED, glow::FLOAT, dots);
            self.gl.bind_texture(glow::TEXTURE_2D, None);
        }
        Ok(tex)
    }

    /// The dots of a picture as RGBA, top row first. Waits for the graphics card.
    pub fn read(&self, tex: Tex) -> Vec<u8> {
        let mut rgba = vec![0; tex.w as usize * tex.h as usize * 4];
        self.draws_into(tex, || unsafe {
            self.gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            let dots = glow::PixelPackData::Slice(Some(&mut rgba));
            self.gl.read_pixels(0, 0, tex.w, tex.h, glow::RGBA, glow::UNSIGNED_BYTE, dots);
        });
        // The game may leave anything in the fourth value.
        rgba.as_chunks_mut::<4>().0.iter_mut().for_each(|dot| dot[3] = 255);
        rgba
    }

    /// The same without waiting: when the card is done with everything that it was given until now, `take` has the
    /// dots.
    pub fn start_read(&self, tex: Tex) -> Result<Reading> {
        let long = tex.w * tex.h * 4;
        unsafe {
            let buffer = self.gl.create_buffer().map_err(|e| anyhow!(e))?;
            self.gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(buffer));
            self.gl.buffer_data_size(glow::PIXEL_PACK_BUFFER, long, glow::STREAM_READ);
            self.draws_into(tex, || {
                self.gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
                let to = glow::PixelPackData::BufferOffset(0);
                self.gl.read_pixels(0, 0, tex.w, tex.h, glow::RGBA, glow::UNSIGNED_BYTE, to);
            });
            self.gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
            Ok(buffer)
        }
    }
    pub fn take(&self, buffer: Reading, (w, h): (i32, i32)) -> Vec<u8> {
        let mut rgba = vec![0; w.max(0) as usize * h.max(0) as usize * 4];
        self.read_buffer(buffer, &mut rgba);
        unsafe { self.gl.delete_buffer(buffer) };
        rgba
    }

    /// Waits if the graphics card still has to fill it.
    fn read_buffer(&self, buffer: glow::Buffer, bytes: &mut [u8]) {
        unsafe {
            self.gl.bind_buffer(glow::COPY_READ_BUFFER, Some(buffer));
            let from = self.gl.map_buffer_range(glow::COPY_READ_BUFFER, 0, bytes.len() as i32, glow::MAP_READ_BIT);
            if !from.is_null() {
                std::ptr::copy_nonoverlapping(from, bytes.as_mut_ptr(), bytes.len());
                self.gl.unmap_buffer(glow::COPY_READ_BUFFER);
            }
            self.gl.bind_buffer(glow::COPY_READ_BUFFER, None);
        }
    }

    /// Everything that `draw` draws goes into this picture.
    fn draws_into(&self, tex: Tex, draw: impl FnOnce()) {
        unsafe {
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.frame));
            let (kind, part) = (glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D);
            self.gl.framebuffer_texture_2d(glow::FRAMEBUFFER, kind, part, Some(tex.id), 0);
            draw();
            self.gl.framebuffer_texture_2d(glow::FRAMEBUFFER, kind, part, None, 0);
            self.gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        }
    }

    pub fn paint(&self, paint: &Paint) {
        match paint.target {
            Some(tex) => self.draws_into(tex, || self.paint_here(paint)),
            None => self.paint_here(paint),
        }
    }
    fn paint_here(&self, Paint { program, whole, part, ins, values, over, .. }: &Paint) {
        let gl = &self.gl;
        unsafe {
            gl.disable(glow::BLEND);
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(part.x, part.y, part.w, part.h);
            gl.viewport(whole.x, whole.y, whole.w, whole.h);
            gl.use_program(Some(program.id));
            self.bind(ins);
            self.set(program.id, values);
            if *over {
                gl.enable(glow::BLEND);
                gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            }
            gl.bind_vertex_array(Some(self.empty));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.bind_vertex_array(None);
            self.unbind(ins.len());
            gl.disable(glow::SCISSOR_TEST);
            gl.enable(glow::BLEND);
        }
    }

    /// Fills a part of the window with one colour. `part` is counted from the top.
    pub fn fill(&self, window: (i32, i32), part: super::Rect, [r, g, b, a]: [f32; 4]) {
        let gl = &self.gl;
        unsafe {
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(part.x, window.1 - part.bottom(), part.w.max(0), part.h.max(0));
            gl.clear_color(r, g, b, a);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.disable(glow::SCISSOR_TEST);
        }
    }

    pub fn run(&self, Run { program, ins, outs, values, counts, groups }: &Run) {
        let gl = &self.gl;
        let mut after = glow::TEXTURE_FETCH_BARRIER_BIT | glow::SHADER_IMAGE_ACCESS_BARRIER_BIT;
        unsafe {
            gl.use_program(Some(program.id));
            if program.table.is_some() {
                gl.bind_buffer_base(glow::UNIFORM_BUFFER, 0, program.table);
            }
            if let Some(counts) = counts {
                gl.bind_buffer_base(glow::SHADER_STORAGE_BUFFER, 0, Some(counts.found));
                after |= glow::BUFFER_UPDATE_BARRIER_BIT | glow::SHADER_STORAGE_BARRIER_BIT;
            }
            self.bind(ins);
            self.set(program.id, values);
            for (unit, (out, kind)) in (0..).zip(*outs) {
                gl.bind_image_texture(unit, Some(out.id), 0, false, 0, glow::WRITE_ONLY, format(*kind));
            }
            gl.dispatch_compute(groups.0 as u32, groups.1 as u32, 1);
            gl.memory_barrier(after);
            self.unbind(ins.len());
            if counts.is_some() {
                gl.bind_buffer_base(glow::SHADER_STORAGE_BUFFER, 0, None);
            }
        }
    }
    /// After the last `run`: from now on the pictures are read and changed in other ways too.
    pub fn settle(&self) {
        unsafe { self.gl.memory_barrier(glow::FRAMEBUFFER_BARRIER_BIT | glow::TEXTURE_UPDATE_BARRIER_BIT) };
    }

    /// Puts pictures on the reading places 0, 1, 2 …
    fn bind(&self, ins: &[(Tex, bool)]) {
        for (unit, (tex, smooth)) in (0..).zip(ins) {
            unsafe {
                self.gl.active_texture(glow::TEXTURE0 + unit);
                self.gl.bind_texture(glow::TEXTURE_2D, Some(tex.id));
                self.gl.bind_sampler(unit, Some(if *smooth { self.smooth } else { self.near }));
            }
        }
    }
    fn unbind(&self, count: usize) {
        for unit in 0..count as u32 {
            unsafe {
                self.gl.active_texture(glow::TEXTURE0 + unit);
                self.gl.bind_texture(glow::TEXTURE_2D, None);
                self.gl.bind_sampler(unit, None);
            }
        }
        unsafe {
            self.gl.active_texture(glow::TEXTURE0);
            self.gl.use_program(None);
        }
    }

    pub fn counts(&self, long: usize) -> Result<Counts> {
        let buffer = |kind: u32, how: u32| unsafe {
            let buffer = self.gl.create_buffer().map_err(|e| anyhow!(e))?;
            self.gl.bind_buffer(kind, Some(buffer));
            self.gl.buffer_data_size(kind, long as i32 * 4, how);
            self.gl.bind_buffer(kind, None);
            anyhow::Ok(buffer)
        };
        Ok(Counts {
            found: buffer(glow::SHADER_STORAGE_BUFFER, glow::DYNAMIC_COPY)?,
            copy: buffer(glow::COPY_READ_BUFFER, glow::STREAM_READ)?,
            long,
        })
    }
    pub fn free_counts(&self, counts: &Counts) {
        [counts.found, counts.copy].into_iter().for_each(|buffer| unsafe { self.gl.delete_buffer(buffer) });
    }
    /// The numbers to begin with.
    pub fn set_counts(&self, counts: &Counts, numbers: &[u32]) {
        let bytes: Vec<u8> = numbers.iter().take(counts.long).flat_map(|n| n.to_ne_bytes()).collect();
        unsafe {
            self.gl.bind_buffer(glow::SHADER_STORAGE_BUFFER, Some(counts.found));
            self.gl.buffer_sub_data_u8_slice(glow::SHADER_STORAGE_BUFFER, 0, &bytes);
            self.gl.bind_buffer(glow::SHADER_STORAGE_BUFFER, None);
        }
    }
    /// Brings them to where we can read them.
    pub fn fetch_counts(&self, counts: &Counts) {
        let gl = &self.gl;
        unsafe {
            gl.bind_buffer(glow::COPY_READ_BUFFER, Some(counts.found));
            gl.bind_buffer(glow::COPY_WRITE_BUFFER, Some(counts.copy));
            gl.copy_buffer_sub_data(glow::COPY_READ_BUFFER, glow::COPY_WRITE_BUFFER, 0, 0, counts.long as i32 * 4);
            gl.bind_buffer(glow::COPY_READ_BUFFER, None);
            gl.bind_buffer(glow::COPY_WRITE_BUFFER, None);
        }
    }
    /// What was fetched last. Waits if the card is not that far yet.
    pub fn read_counts(&self, counts: &Counts) -> Vec<u32> {
        let mut bytes = vec![0; counts.long * 4];
        self.read_buffer(counts.copy, &mut bytes);
        bytes.as_chunks::<4>().0.iter().map(|four| u32::from_ne_bytes(*four)).collect()
    }

    /// None: this driver can't measure.
    pub fn clock(&self) -> Option<Clock> {
        self.has_clock.then(|| unsafe { self.gl.create_query() }.ok()).flatten()
    }
    pub fn begin(&self, clock: &Clock) {
        unsafe { self.gl.begin_query(TIME_ELAPSED, *clock) };
    }
    pub fn end(&self, _: &Clock) {
        unsafe { self.gl.end_query(TIME_ELAPSED) };
    }
    /// Milliseconds of work. None: the card is not done yet.
    pub fn time(&self, clock: &Clock) -> Option<f32> {
        unsafe {
            (self.gl.get_query_parameter_u32(*clock, glow::QUERY_RESULT_AVAILABLE) != 0)
                .then(|| self.gl.get_query_parameter_u32(*clock, glow::QUERY_RESULT) as f32 / 1_000_000.0)
        }
    }
    /// The card changed its speed in the middle since the last question, so its times mean nothing.
    pub fn clock_jumped(&self) -> bool {
        unsafe { self.gl.get_parameter_i32(DISJOINT) != 0 }
    }

    /// What this thread has loaded can be used by the others from now on.
    pub fn pass_on(&self) {
        self.finish();
    }

    /// Waits until the card has done everything.
    pub fn finish(&self) {
        unsafe { self.gl.finish() };
    }

    /// An error of the driver since the last question. Asking costs time, so this is for tests and after loading.
    pub fn check(&self, what: &str) -> Result<()> {
        match unsafe { self.gl.get_error() } {
            glow::NO_ERROR => Ok(()),
            e => bail!("{what}: the graphics driver reports error {e:#x}"),
        }
    }
}

fn format(kind: Kind) -> u32 {
    match kind {
        Kind::Colour => glow::RGBA8,
        Kind::Fine => glow::RGB10_A2,
        Kind::Half => glow::RGBA16F,
        Kind::Grey => glow::R8,
        Kind::Number => glow::R32F,
    }
}

fn bytes(numbers: &[f32]) -> Vec<u8> {
    numbers.iter().flat_map(|n| n.to_ne_bytes()).collect()
}

unsafe fn sampler(gl: &glow::Context, how: u32) -> Result<glow::Sampler> {
    unsafe {
        let sampler = gl.create_sampler().map_err(|e| anyhow!(e))?;
        let edge = glow::CLAMP_TO_EDGE;
        for (name, value) in [
            (glow::TEXTURE_MIN_FILTER, how),
            (glow::TEXTURE_MAG_FILTER, how),
            (glow::TEXTURE_WRAP_S, edge),
            (glow::TEXTURE_WRAP_T, edge),
        ] {
            gl.sampler_parameter_i32(sampler, name, value as i32);
        }
        Ok(sampler)
    }
}

unsafe fn shader(gl: &glow::Context, kind: u32, text: &str) -> Result<glow::Shader> {
    unsafe {
        let shader = gl.create_shader(kind).map_err(|e| anyhow!(e))?;
        gl.shader_source(shader, &format!("{HEAD}{text}"));
        gl.compile_shader(shader);
        if !gl.get_shader_compile_status(shader) {
            let log = gl.get_shader_info_log(shader);
            gl.delete_shader(shader);
            bail!("a shader does not compile: {}", log.chars().take(600).collect::<String>());
        }
        Ok(shader)
    }
}

unsafe fn link(gl: &glow::Context, parts: &[glow::Shader]) -> Result<glow::Program> {
    unsafe {
        let program = gl.create_program().map_err(|e| anyhow!(e))?;
        parts.iter().for_each(|part| gl.attach_shader(program, *part));
        gl.link_program(program);
        parts.iter().for_each(|part| gl.detach_shader(program, *part));
        if !gl.get_program_link_status(program) {
            let log = gl.get_program_info_log(program);
            gl.delete_program(program);
            bail!("a shader does not link: {}", log.chars().take(600).collect::<String>());
        }
        Ok(program)
    }
}

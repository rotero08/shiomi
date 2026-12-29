//! The graphics card, in the few words that the filters need. On Linux it is spoken to in OpenGL ES 3.1 (`gl.rs`), on
//! Windows in Direct3D 11 (`d3d.rs`). All pictures are stored with their top row first.
#[cfg(windows)]
mod d3d;
#[cfg(any(windows, test))]
pub mod finished;
#[cfg(not(windows))]
mod gl;
#[cfg(any(windows, test))]
pub mod hlsl;

use shiocore::Rect;

#[cfg(windows)]
pub use d3d::{BOTTOM_FIRST, Clock, Counts, Gpu, Id, Kept, Program, Reading, compile, compiled, text};
#[cfg(not(windows))]
pub use gl::{BOTTOM_FIRST, Clock, Counts, Gpu, Id, Program, Reading};

/// A picture on the graphics card. Copying this only copies its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tex {
    pub id: Id,
    pub w: i32,
    pub h: i32,
}

impl Tex {
    pub fn size(&self) -> (i32, i32) {
        (self.w, self.h)
    }
    pub fn all(&self) -> Rect {
        Rect::new(0, 0, self.w, self.h)
    }
}

/// How the dots of a picture are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Eight bits for red, green, blue and a fourth value, as on the screen.
    Colour,
    /// Ten bits for each colour. For a result that something is still done with.
    Fine,
    /// Four numbers that may be below zero or above one.
    Half,
    /// One value with eight bits.
    Grey,
    /// One exact number.
    Number,
}

/// A value that a shader knows by its name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Int(i32),
    Ints([i32; 2]),
    Place([i32; 4]),
    Float(f32),
    Floats([f32; 2]),
    Four([f32; 4]),
}
pub type Values<'a> = &'a [(&'static str, Value)];

impl From<i32> for Value {
    fn from(n: i32) -> Self {
        Self::Int(n)
    }
}
impl From<bool> for Value {
    fn from(yes: bool) -> Self {
        Self::Int(yes.into())
    }
}
impl From<(i32, i32)> for Value {
    fn from((a, b): (i32, i32)) -> Self {
        Self::Ints([a, b])
    }
}
impl From<Rect> for Value {
    fn from(place: Rect) -> Self {
        Self::Place([place.x, place.y, place.w, place.h])
    }
}
impl From<f32> for Value {
    fn from(n: f32) -> Self {
        Self::Float(n)
    }
}
impl From<(f32, f32)> for Value {
    fn from((a, b): (f32, f32)) -> Self {
        Self::Floats([a, b])
    }
}
impl From<[f32; 4]> for Value {
    fn from(four: [f32; 4]) -> Self {
        Self::Four(four)
    }
}

/// One run of a shader that works out every dot of its target.
pub struct Paint<'a> {
    pub program: &'a Program,
    /// None: the window.
    pub target: Option<Tex>,
    /// Where the picture stands in the target, and the part of that which is drawn.
    pub whole: Rect,
    pub part: Rect,
    /// What it reads. The second value: smoothly, with the four dots around the point mixed.
    pub ins: &'a [(Tex, bool)],
    pub values: Values<'a>,
    /// The fourth value of each new dot says how much of it lies over what is there already.
    pub over: bool,
}

/// One run of a shader that writes where it wants, in many small groups at the same time.
pub struct Run<'a> {
    pub program: &'a Program,
    pub ins: &'a [(Tex, bool)],
    pub outs: &'a [(Tex, Kind)],
    pub values: Values<'a>,
    pub counts: Option<&'a Counts>,
    /// So many groups side by side, and one above the other.
    pub groups: (i32, i32),
}

/// How many groups of `block` dots cover `long` dots.
pub fn groups(long: i32, block: i32) -> i32 {
    (long.max(0) + block - 1) / block
}

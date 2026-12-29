//! Finds out where two pictures differ. Some games send sixty equal pictures a second, and those must not cost
//! anything.
use anyhow::{Result, ensure};
use shiocore::Rect;

use crate::gpu::{Counts, Gpu, Program, Run, Tex, groups};

pub const LOOK: &str = "layout(local_size_x = 16, local_size_y = 16) in;
layout(binding = 0) uniform sampler2D before;
layout(binding = 1) uniform sampler2D now;
layout(std430, binding = 0) buffer Found { uint left; uint top; uint right; uint bottom; uint fields; };
shared uint l, t, r, b;
void main() {
    if (gl_LocalInvocationIndex == 0u) { l = 0xffffffffu; t = 0xffffffffu; r = 0u; b = 0u; }
    memoryBarrierShared();
    barrier();
    uvec2 p = gl_GlobalInvocationID.xy;
    bool inside = all(lessThan(p, uvec2(textureSize(now, 0))));
    if (inside && any(notEqual(texelFetch(before, ivec2(p), 0).rgb, texelFetch(now, ivec2(p), 0).rgb))) {
        atomicMin(l, p.x); atomicMin(t, p.y); atomicMax(r, p.x + 1u); atomicMax(b, p.y + 1u);
    }
    memoryBarrierShared();
    barrier();
    if (gl_LocalInvocationIndex == 0u && r > 0u) {
        atomicMin(left, l); atomicMin(top, t); atomicMax(right, r); atomicMax(bottom, b);
        atomicAdd(fields, 1u);
    }
}";
/// The picture is looked at in fields of this size.
const FIELD: i32 = 16;
/// What the shader finds before it has seen anything: left, top, right, bottom, and the number of changed fields.
const NOTHING: [u32; 5] = [u32::MAX, u32::MAX, 0, 0, 0];

/// What is new in a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    /// The smallest place that holds every changed dot.
    pub place: Rect,
    /// How much of the picture changed, from 0 to 1, counted in small fields.
    pub part: f32,
}

pub struct Compare {
    program: Program,
    found: Counts,
}

impl Compare {
    pub fn new(gpu: &Gpu) -> Result<Self> {
        Ok(Self { program: gpu.compute(LOOK)?, found: gpu.counts(NOTHING.len())? })
    }

    /// Gives the work to the graphics card. Both pictures must have the same size.
    pub fn start(&self, gpu: &Gpu, before: Tex, now: Tex) -> Result<()> {
        ensure!(before.size() == now.size(), "two different sizes");
        gpu.set_counts(&self.found, &NOTHING);
        gpu.run(&Run {
            program: &self.program,
            ins: &[(before, false), (now, false)],
            outs: &[],
            values: &[],
            counts: Some(&self.found),
            groups: (groups(now.w, FIELD), groups(now.h, FIELD)),
        });
        gpu.fetch_counts(&self.found);
        Ok(())
    }

    /// What is new in the picture that was compared last. None: nothing. Waits if the work is not done yet.
    pub fn result(&self, gpu: &Gpu, now: Tex) -> Option<Change> {
        let found: Vec<i32> = gpu.read_counts(&self.found).into_iter().map(|n| n as i32).collect();
        let [x, y, right, bottom, fields] = found[..] else { return None };
        let part = fields as f32 / (groups(now.w, FIELD) * groups(now.h, FIELD)).max(1) as f32;
        (right > 0).then_some(Change { place: Rect::new(x, y, right - x, bottom - y), part })
    }
}

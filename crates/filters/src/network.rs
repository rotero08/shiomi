//! Runs a trained model: a row of compute shaders that hand pictures to each other.
use anyhow::{Context, Result, ensure};
use shiocore::{Model, Rect};

use crate::{
    artcnn, cunny,
    gpu::{Gpu, Kind, Program, Run, Tex, groups},
    grown,
};

/// What a model file becomes: shaders and the pictures between them. Picture 0 is the input, 1 the result, twice as
/// big.
pub struct Recipe {
    pub passes: Vec<Pass>,
    /// Pictures from number 1 on.
    pub between: Vec<Between>,
}

pub struct Between {
    /// So many times the size of the input, across and down.
    pub times: (i32, i32),
    pub kind: Kind,
}

pub struct Pass {
    pub code: String,
    pub ins: Vec<usize>,
    pub outs: Vec<usize>,
    /// Dots that one group of the shader draws, in the picture it writes.
    pub block: (i32, i32),
}

pub struct Network {
    passes: Vec<Ready>,
    between: Vec<Between>,
}

/// A pass on the graphics card.
struct Ready {
    program: Program,
    pass: Pass,
}

impl Network {
    pub fn load(gpu: &Gpu, model: Model) -> Result<Self> {
        let recipe = recipe(model).with_context(|| model.name())?;
        ensure!(!recipe.passes.is_empty() && !recipe.between.is_empty(), "{} is empty", model.name());
        let mut passes = Vec::new();
        for pass in recipe.passes {
            let program = gpu.trained(&pass.code).with_context(|| model.name())?;
            passes.push(Ready { program, pass });
        }
        gpu.check(model.name())?;
        Ok(Self { passes, between: recipe.between })
    }

    /// The pictures that this model needs for an input of this size.
    pub fn pictures(&self, gpu: &Gpu, (w, h): (i32, i32)) -> Result<Vec<Tex>> {
        self.between.iter().map(|b| gpu.tex((w * b.times.0, h * b.times.1), b.kind)).collect()
    }

    /// So many dots around a change change too: every shader looks one dot further.
    pub fn reach(&self) -> i32 {
        self.passes.len() as i32 + 1
    }

    /// Draws `part` of the input again, twice as big. The other dots of the result keep what is there from the last
    /// time.
    pub fn run(&self, gpu: &Gpu, input: Tex, between: &[Tex], part: Rect) {
        let picture = |number: usize| if number == 0 { input } else { between[number - 1] };
        for (Ready { program, pass }, groups) in self.passes.iter().zip(self.parts(part, input.all())) {
            // Only the game's own picture is read smoothly, for its colours.
            let ins: Vec<_> = pass.ins.iter().map(|n| (picture(*n), *n == 0)).collect();
            let outs: Vec<_> = pass.outs.iter().map(|n| (picture(*n), self.between[n - 1].kind)).collect();
            gpu.run(&Run {
                program,
                ins: &ins,
                outs: &outs,
                values: &[("in_size", input.size().into()), ("first", (groups.x, groups.y).into())],
                counts: None,
                groups: (groups.w, groups.h),
            });
        }
        gpu.settle();
    }

    /// Which groups each pass has to draw, so that `part` of the result is right. The pictures in between are used
    /// several times in one run, so nothing in them is left from the last time. Every pass has to draw all that the
    /// next one looks at: one dot more on each side. Counted from the last pass to the first, because a pass always
    /// draws whole groups.
    fn parts(&self, part: Rect, whole: Rect) -> Vec<Rect> {
        let mut need = part.common(&whole).unwrap_or(whole);
        let mut all = Vec::with_capacity(self.passes.len());
        for Ready { pass, .. } in self.passes.iter().rev() {
            let times = self.between[pass.outs[0] - 1].times;
            let area = |at: i32, long: i32, times: i32, block: i32| {
                let first = at * times / block;
                let count = groups((at + long) * times, block) - first;
                (first, count, first * block / times, groups(count * block, times))
            };
            let (x, across, left, wide) = area(need.x, need.w, times.0, pass.block.0);
            let (y, down, top, high) = area(need.y, need.h, times.1, pass.block.1);
            all.push(Rect::new(x, y, across, down));
            need = grown(Rect::new(left, top, wide, high), 1, whole).unwrap_or(whole);
        }
        all.reverse();
        all
    }

    pub fn free(&self, gpu: &Gpu) {
        self.passes.iter().for_each(|ready| gpu.forget(&ready.program));
    }
}

fn recipe(model: Model) -> Result<Recipe> {
    match model {
        Model::CunnyFast => cunny::recipe(include_str!("../models/CuNNy-fast-NVL.hlsl")),
        Model::Cunny4x16 => cunny::recipe(include_str!("../models/CuNNy-4x16-NVL.hlsl")),
        Model::Cunny4x24 => cunny::recipe(include_str!("../models/CuNNy-4x24-NVL.hlsl")),
        Model::Cunny8x32 => cunny::recipe(include_str!("../models/CuNNy-8x32-NVL.hlsl")),
        Model::ArtcnnC4f16 => artcnn::recipe(include_str!("../models/ArtCNN-C4F16.glsl")),
        Model::ArtcnnC4f32 => artcnn::recipe(include_str!("../models/ArtCNN-C4F32.glsl")),
    }
}

/// Every shader of every model, with a name.
#[cfg(any(windows, test))]
pub fn shaders() -> Result<Vec<(String, String)>> {
    let mut all = Vec::new();
    for model in Model::ALL {
        let passes = (0..).zip(recipe(model)?.passes);
        all.extend(passes.map(|(n, pass)| (format!("{} {n}", model.name()), crate::chain::of(&pass.code))));
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loops;

    #[test]
    fn every_model_becomes_a_sound_recipe() {
        for model in Model::ALL {
            let recipe = recipe(model).unwrap();
            let count = recipe.between.len();
            assert!(recipe.passes.len() >= 3, "{model:?}");
            assert_eq!(recipe.between[0].times, (2, 2), "{model:?}");
            assert_eq!(recipe.passes.last().unwrap().outs, [1], "{model:?} ends with the result");
            let mut ready = vec![0];
            for pass in &recipe.passes {
                assert!(pass.ins.iter().all(|n| ready.contains(n)), "{model:?} reads before it writes");
                assert!(pass.outs.iter().all(|n| (1..=count).contains(n)));
                assert!(pass.code.contains("void main()") && !pass.code.contains("//!"), "{model:?}");
                assert_eq!(
                    loops::of(&pass.code).is_some(),
                    pass.code.contains("0 += "),
                    "{model:?} as loops for Intel"
                );
                ready.extend(&pass.outs);
            }
        }
    }
}

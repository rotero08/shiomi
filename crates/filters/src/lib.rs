//! ShioCore's filters: from the game's picture to the one on the screen. Everything runs on the graphics card. How it is
//! spoken to on each system stands in `gpu`, the rest is the same everywhere. Nothing in here knows about windows or
//! games.
mod artcnn;
mod chain;
pub mod check;
mod compare;
mod cunny;
mod fit;
mod fsr;
mod gpu;
/// Only for the driver of Intel's cards on Linux.
#[cfg(any(not(windows), test))]
mod loops;
mod network;
mod pace;
pub mod picture;
mod steps;
mod timer;
mod undo;

use std::collections::HashMap;

use anyhow::{Context, Result, ensure};
use shiocore::{Colours, Filter, Fit, Model, Rect, Step};

pub use compare::{Change, Compare};
#[cfg(not(windows))]
pub use glow;
pub use gpu::{Gpu, Kind, Reading, Tex};
#[cfg(windows)]
pub use gpu::{Kept, compile, compiled, finished::entry, text};
use gpu::{Paint, Program, Values};
pub use network::Network;
pub use pace::Pace;
use steps::Tool;
pub use timer::Timer;
pub use undo::{Checked, Undo};

/// Every shader that this library can need, with a name, in the language of Windows. So they can be finished beforehand.
#[cfg(any(windows, test))]
pub fn shaders() -> Result<Vec<(String, gpu::hlsl::Shader)>> {
    let mut all = network::shaders()?;
    all.extend(undo::shaders());
    all.extend(Tool::ALL.map(|tool| (format!("{tool:?}"), tool.shader())));
    all.push(("compare".to_owned(), compare::LOOK.to_owned()));
    let turned = all.into_iter().map(|(name, text)| Ok((name.clone(), gpu::hlsl::of(&text).context(name)?)));
    turned.chain([Ok(("corners".to_owned(), gpu::hlsl::corners()))]).collect()
}

/// All filters with everything they keep on the graphics card.
pub struct Filters {
    pub gpu: Gpu,
    networks: HashMap<Model, Network>,
    tools: HashMap<Tool, Program>,
    stages: Vec<Stage>,
    /// The steps and the input for which `stages` were made.
    made_for: Option<(Vec<Step>, (i32, i32))>,
    /// Dots of the input that are new since the last run. None: nothing.
    changed: Option<Rect>,
    /// For a game that stretches its picture by itself.
    undo: Option<Undo>,
    /// Such a picture as it came, in the size of the screen.
    plain: Option<Tex>,
    /// For the clear scaling: pictures that are already as wide as wanted, and the numbers for both directions. The
    /// ones that were used last stand at the end.
    across: Vec<Tex>,
    weights: Vec<(bool, Sizes, Tex, i32)>,
    /// The finished picture, while something is still to be done with it.
    fitted: Vec<Tex>,
}

/// The clear scaling is needed for so many different sizes at the same time.
const SCALINGS: usize = 2;

type Sizes = (i32, i32);

struct Stage {
    step: Step,
    /// The first one is the result.
    pictures: Vec<Tex>,
}

/// Where in the target something is drawn. In a window, OpenGL counts the rows from the bottom.
#[derive(Clone, Copy)]
struct Aim {
    whole: Rect,
    part: Rect,
    /// The target has its bottom row first, like a window.
    flip: bool,
}

/// The last way of the picture, after all steps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Finish {
    pub fit: Fit,
    pub sharpness: f32,
    /// Strength of the old television.
    pub television: f32,
}

/// What `run` made of the game's picture, for `show`.
#[derive(Clone, Copy, Debug)]
pub struct Done {
    picture: Tex,
    /// How many rows the picture had before all steps.
    rows: i32,
    /// The game's picture as it came, if the steps got a smaller one that was worked out from it.
    scene: Option<Tex>,
}

impl Done {
    /// Without any steps.
    pub fn plain(scene: Tex) -> Self {
        Self { picture: scene, rows: scene.h, scene: None }
    }
}

/// Where the game's own dots stay.
#[derive(Clone, Copy)]
struct Over {
    /// The game's picture in the size of the target.
    plain: Tex,
    /// Where the place of the filtered picture begins in it.
    corner: (i32, i32),
    keep: Tex,
    fields: (f32, f32),
}

impl Filters {
    pub fn new(gpu: Gpu) -> Self {
        Self {
            gpu,
            networks: HashMap::new(),
            tools: HashMap::new(),
            stages: Vec::new(),
            made_for: None,
            changed: None,
            undo: None,
            plain: None,
            across: Vec::new(),
            weights: Vec::new(),
            fitted: Vec::new(),
        }
    }

    /// A model that was loaded, here or on another thread with a context that shares its things with this one.
    pub fn add(&mut self, model: Model, network: Network) {
        self.networks.insert(model, network);
    }
    pub fn has(&self, model: Model) -> bool {
        self.networks.contains_key(&model)
    }

    /// Tells that a part of the input is new. `run` then only draws that part again.
    pub fn changed(&mut self, part: Rect) {
        self.changed = Some(self.changed.map_or(part, |old| old.around(&part)));
    }

    /// The game stretches its picture by itself, and this takes it back: from now on the steps get the small picture.
    /// It can come from another thread with a context that shares its things with this one. None: the game does not.
    pub fn undo(&mut self, undo: Option<Undo>) {
        if let Some(old) = std::mem::replace(&mut self.undo, undo) {
            old.free(&self.gpu);
        }
        // What is there from the last time belongs to another picture.
        self.forget_stages();
    }
    /// The small picture that the last run worked out.
    pub fn small(&self) -> Option<Tex> {
        self.undo.as_ref().map(|undo| undo.small)
    }
    /// How many times bigger a picture gets that is as big as this one and comes to this place. What counts is the
    /// picture that the steps get: if the game stretches its picture by itself, that is the small one.
    pub fn times(&self, scene: Tex, place: Rect) -> f64 {
        let undone = self.undo.as_ref().filter(|undo| undo.fits(scene));
        let (from, part) = undone.map_or((scene, scene.all()), |undo| (undo.small, undo.plan().place));
        let to = scaled(part, scene.size(), place);
        let one = |to: i32, from: i32| f64::from(to) / f64::from(from.max(1));
        one(to.w, from.w).max(one(to.h, from.h))
    }
    /// How the last picture fits to what the plan says. None: there was no new one since the last question. Waits if
    /// the card is not done yet.
    pub fn checked(&mut self) -> Option<Checked> {
        self.undo.as_mut()?.checked(&self.gpu)
    }
    /// `checked` has something to say, now or soon.
    pub fn is_checking(&self) -> bool {
        self.undo.as_ref().is_some_and(Undo::has_news)
    }

    /// Runs all steps. What comes out stays as it is until the next run.
    pub fn run(&mut self, filter: &Filter, scene: Tex) -> Result<Done> {
        let small = self.undo.as_mut().filter(|undo| undo.fits(scene)).map(|undo| {
            self.changed = undo.run(&self.gpu, scene, self.changed.take());
            undo.small
        });
        let picture = self.steps(filter, small.unwrap_or(scene))?;
        Ok(Done { picture, rows: small.unwrap_or(scene).h, scene: small.map(|_| scene) })
    }

    fn steps(&mut self, filter: &Filter, input: Tex) -> Result<Tex> {
        let steps: Vec<Step> =
            filter.steps.iter().copied().filter(|step| !matches!(step, Step::Television(_))).collect();
        let whole = Rect::new(0, 0, input.w, input.h);
        if self.made_for.as_ref().is_none_or(|(old, size)| *old != steps || *size != input.size()) {
            self.changed = Some(whole);
            self.make_stages(&steps, input.size())?;
        }
        let mut part = self.changed.take().and_then(|part| part.common(&whole));
        let mut picture = input;
        for n in 0..self.stages.len() {
            if let Some(area) = part {
                match self.step(n, picture, area) {
                    Ok(next) => part = Some(next),
                    Err(e) => {
                        self.forget_stages();
                        return Err(e);
                    }
                }
            }
            picture = self.stages[n].pictures[0];
        }
        Ok(picture)
    }

    fn make_stages(&mut self, steps: &[Step], input: Sizes) -> Result<()> {
        self.forget_stages();
        let (mut w, mut h) = input;
        for step in steps {
            let pictures = match step {
                Step::Bigger(model) => {
                    let network =
                        self.networks.get(model).with_context(|| format!("{} is not loaded", model.name()))?;
                    let pictures = network.pictures(&self.gpu, (w, h))?;
                    (w, h) = (w * 2, h * 2);
                    pictures
                }
                Step::ThinnerLines(_) => {
                    vec![
                        self.gpu.tex((w, h), Kind::Colour)?,
                        self.gpu.tex((w, h), Kind::Grey)?,
                        self.gpu.tex((w, h), Kind::Grey)?,
                    ]
                }
                _ => vec![self.gpu.tex((w, h), Kind::Colour)?],
            };
            self.stages.push(Stage { step: *step, pictures });
        }
        self.made_for = Some((steps.to_vec(), input));
        Ok(())
    }

    fn forget_stages(&mut self) {
        self.made_for = None;
        for tex in self.stages.drain(..).flat_map(|stage| stage.pictures) {
            self.gpu.free(tex);
        }
    }

    /// Runs one step for the changed `area` of its input. The answer is the changed area of its result.
    fn step(&mut self, n: usize, input: Tex, area: Rect) -> Result<Rect> {
        let step = self.stages[n].step;
        let whole = input.all();
        let out = self.stages[n].pictures[0];
        if let Step::Bigger(model) = step {
            let network = self.networks.get(&model).context("the model is gone")?;
            let part = grown(area, network.reach(), whole).unwrap_or(whole);
            network.run(&self.gpu, input, &self.stages[n].pictures, part);
            return Ok(Rect::new(part.x * 2, part.y * 2, part.w * 2, part.h * 2));
        }
        let reach = match step {
            Step::Sharper(_) => 1,
            Step::LessNoise(_) => 2,
            Step::SmoothColours(_) => 24,
            Step::ThinnerLines(_) => 4 + 2 * steps::soft_reach(input.h),
            _ => 0,
        };
        let part = grown(area, reach, whole).unwrap_or(whole);
        let aim = Aim { whole, part, flip: false };
        match step {
            Step::Sharper(s) => self.paint(Some(out), Tool::Sharper, &aim, &[(input, false)], s, &[])?,
            Step::LessNoise(s) => self.paint(Some(out), Tool::LessNoise, &aim, &[(input, false)], s, &[])?,
            Step::SmoothColours(s) => self.paint(Some(out), Tool::SmoothColours, &aim, &[(input, false)], s, &[])?,
            Step::Colours(c) => self.colours(out, &aim, input, c)?,
            Step::ThinnerLines(s) => self.thinner(n, &aim, input, s)?,
            Step::Bigger(_) | Step::Television(_) => {}
        }
        Ok(part)
    }

    fn colours(&mut self, out: Tex, aim: &Aim, input: Tex, c: Colours) -> Result<()> {
        let values = [c.brightness, c.contrast, c.saturation, c.gamma];
        self.paint(Some(out), Tool::Colours, aim, &[(input, false)], 1.0, &[("values", values.into())])
    }

    fn thinner(&mut self, n: usize, aim: &Aim, input: Tex, strength: f32) -> Result<()> {
        let [out, one, two] = self.stages[n].pictures[..] else { anyhow::bail!("three pictures are needed") };
        // `one` is used twice, so every part draws a few dots more than the ones after it look at.
        let more = |by: i32| Aim { part: grown(aim.part, by, aim.whole).unwrap_or(aim.part), ..*aim };
        let far = steps::soft_reach(input.h);
        self.paint(Some(one), Tool::Edges, &more(2 + 2 * far), &[(input, false)], 1.0, &[])?;
        for (from, to, along, by) in [(one, two, (1, 0), 2 + far), (two, one, (0, 1), 2)] {
            let values = [("along", along.into()), ("far", far.into())];
            self.paint(Some(to), Tool::Soften, &more(by), &[(from, false)], 1.0, &values)?;
        }
        self.paint(Some(out), Tool::Pull, aim, &[(input, true), (one, true)], strength, &[])
    }

    /// Draws the picture into `place` of the target that is bound now, a window of the size `window`. The rest stays as
    /// it is.
    pub fn show(&mut self, done: Done, finish: &Finish, window: Sizes, place: Rect) -> Result<()> {
        self.bring(done, finish, None, place, |part| in_window(window, part))
    }

    /// Puts a picture into the window as it is, dot for dot.
    pub fn put(&mut self, picture: Tex, window: Sizes, (x, y): (i32, i32)) -> Result<()> {
        let aim = in_window(window, Rect::new(x, y, picture.w, picture.h));
        self.paint(None, Tool::Dots, &aim, &[(picture, true)], 1.0, &[])
    }

    /// Fills a part of the window with one colour: red, green, blue, and how solid it is.
    pub fn fill(&self, window: Sizes, part: Rect, colour: [f32; 4]) {
        self.gpu.fill(window, part, colour);
    }

    /// The same as `show`, into a picture that is exactly as big as the result.
    pub fn show_into(&mut self, done: Done, finish: &Finish, target: Tex) -> Result<()> {
        self.bring(done, finish, Some(target), target.all(), |part| Aim { whole: part, part, flip: false })
    }

    /// `aim`: from a part of the place to the one of the target.
    fn bring(
        &mut self,
        done: Done,
        finish: &Finish,
        target: Option<Tex>,
        place: Rect,
        aim: impl Fn(Rect) -> Aim,
    ) -> Result<()> {
        let undone = self.undo.as_ref().map(|undo| (undo.plan().place, undo.keep));
        let Some((scene, (stretched, keep))) = done.scene.zip(undone) else {
            return self.finish(done, finish, target, &aim(place), None);
        };
        let plain = self.plain_in(scene, (place.w, place.h))?;
        // The stretched part, in dots of the target.
        let part = scaled(stretched, scene.size(), place);
        if part != place {
            self.paint(target, Tool::Dots, &aim(place), &[(plain, true)], 1.0, &[])?;
        }
        let corner = (part.x - place.x, part.y - place.y);
        let fields = (stretched.w as f32 / 8.0, stretched.h as f32 / 8.0);
        self.finish(done, finish, target, &aim(part), Some(Over { plain, corner, keep, fields }))
    }

    /// The game's picture as it came, in this size.
    fn plain_in(&mut self, scene: Tex, size: Sizes) -> Result<Tex> {
        if scene.size() == size {
            return Ok(scene);
        }
        if self.plain.is_none_or(|tex| tex.size() != size)
            && let Some(old) = self.plain.replace(self.gpu.tex(size, Kind::Colour)?)
        {
            self.gpu.free(old);
        }
        let plain = self.plain.context("no picture")?;
        self.fit(scene, Fit::Lanczos, Some(plain), &Aim { whole: plain.all(), part: plain.all(), flip: false })?;
        Ok(plain)
    }

    fn finish(
        &mut self,
        done: Done,
        finish: &Finish,
        target: Option<Tex>,
        aim: &Aim,
        over: Option<Over>,
    ) -> Result<()> {
        let size = (aim.whole.w, aim.whole.h);
        let mut after = Vec::new();
        if finish.television > 0.0 {
            after.push((Tool::Television, finish.television, done.rows as f32));
        }
        if finish.sharpness > 0.0 {
            let tool = if finish.fit == Fit::Fsr { Tool::FsrSharper } else { Tool::Sharper };
            after.push((tool, finish.sharpness.min(1.0), 0.0));
        }
        self.keep_fitted(after.len(), size)?;
        let whole = Rect::new(0, 0, size.0, size.1);
        let between = Aim { whole, part: whole, flip: false };
        let first = if after.is_empty() { (target, aim) } else { (Some(self.fitted[0]), &between) };
        self.fit(done.picture, finish.fit, first.0, first.1)?;
        if let Some(over) = over {
            self.lay_over(over, first.0, first.1)?;
        }
        let last = after.len().saturating_sub(1);
        for (n, (tool, strength, rows)) in after.into_iter().enumerate() {
            let (to, aim) = if n == last { (target, aim) } else { (Some(self.fitted[n + 1]), &between) };
            self.paint(to, tool, aim, &[(self.fitted[n], false)], strength, &[("rows", rows.into())])?;
        }
        Ok(())
    }

    /// Draws the game's own dots over the filtered ones, where that is better.
    fn lay_over(&mut self, over: Over, target: Option<Tex>, aim: &Aim) -> Result<()> {
        let ins = [(over.plain, false), (over.keep, true)];
        let values = [("corner", over.corner.into()), ("fields", over.fields.into())];
        self.paint(target, Tool::Keep, aim, &ins, 1.0, &values)
    }

    fn keep_fitted(&mut self, count: usize, size: Sizes) -> Result<()> {
        if self.fitted.len() != count || self.fitted.iter().any(|tex| tex.size() != size) {
            self.fitted.drain(..).for_each(|tex| self.gpu.free(tex));
            for _ in 0..count {
                self.fitted.push(self.gpu.tex(size, Kind::Fine)?);
            }
        }
        Ok(())
    }

    /// Brings the picture to the exact size.
    fn fit(&mut self, picture: Tex, fit: Fit, target: Option<Tex>, aim: &Aim) -> Result<()> {
        let to = (aim.whole.w, aim.whole.h);
        ensure!(to.0 > 0 && to.1 > 0, "no room for the picture");
        let smaller = to.0 < picture.w || to.1 < picture.h;
        let tool = match fit {
            _ if to == picture.size() => Tool::Dots,
            Fit::Smooth => Tool::Smooth,
            Fit::Dots if !smaller => Tool::Dots,
            Fit::Fsr if !smaller => Tool::Fsr,
            _ => return self.clear_fit(picture, target, aim),
        };
        let smooth = matches!(tool, Tool::Smooth | Tool::Dots);
        self.paint(target, tool, aim, &[(picture, smooth)], 1.0, &[])
    }

    /// Lanczos, first across and then down, so it only reads a few dots for each new one.
    fn clear_fit(&mut self, picture: Tex, target: Option<Tex>, aim: &Aim) -> Result<()> {
        let across = self.across((aim.whole.w, picture.h))?;
        let first = Aim { whole: across.all(), part: across.all(), flip: false };
        let ratio = (picture.w as f32 / aim.whole.w as f32, picture.h as f32 / aim.whole.h as f32);
        for (from, to, aim, down) in [(picture, Some(across), &first, false), (across, target, aim, true)] {
            let sizes = if down { (from.h, aim.whole.h) } else { (from.w, aim.whole.w) };
            let (weights, count) = self.weights(down, sizes)?;
            let ins = [(from, false), (weights, false), (picture, false)];
            let values = [("count", count.into()), ("down", down.into()), ("ratio", ratio.into())];
            self.paint(to, Tool::Weighted, aim, &ins, 1.0, &values)?;
        }
        Ok(())
    }

    /// A picture for the first direction.
    fn across(&mut self, size: Sizes) -> Result<Tex> {
        let tex = match self.across.iter().position(|tex| tex.size() == size) {
            Some(n) => self.across.remove(n),
            None => self.gpu.tex(size, Kind::Fine)?,
        };
        self.across.push(tex);
        if self.across.len() > SCALINGS {
            self.gpu.free(self.across.remove(0));
        }
        Ok(tex)
    }

    /// The numbers for one direction as a picture, and how many dots are read for each new one.
    fn weights(&mut self, down: bool, sizes: Sizes) -> Result<(Tex, i32)> {
        let one = match self.weights.iter().position(|(d, s, ..)| (*d, *s) == (down, sizes)) {
            Some(n) => self.weights.remove(n),
            None => {
                let weights = fit::weights(sizes.0, sizes.1);
                let tex = self.gpu.numbers((sizes.1, weights.count + 1), &weights.values)?;
                (down, sizes, tex, weights.count)
            }
        };
        self.weights.push(one);
        // Each of them needs two, one for each direction.
        if self.weights.len() > 2 * SCALINGS {
            self.gpu.free(self.weights.remove(0).2);
        }
        Ok((one.2, one.3))
    }

    /// Runs one small shader, into a picture or into the window.
    fn paint(
        &mut self,
        target: Option<Tex>,
        tool: Tool,
        aim: &Aim,
        ins: &[(Tex, bool)],
        strength: f32,
        values: Values,
    ) -> Result<()> {
        if !self.tools.contains_key(&tool) {
            let program = self.gpu.painter(&tool.shader()).with_context(|| format!("{tool:?}"))?;
            self.tools.insert(tool, program);
        }
        let mut all = vec![
            ("place", aim.whole.into()),
            ("flip", aim.flip.into()),
            ("in_size", ins[0].0.size().into()),
            ("strength", strength.clamp(0.0, 1.0).into()),
        ];
        all.extend_from_slice(values);
        self.gpu.paint(&Paint {
            program: &self.tools[&tool],
            target,
            whole: aim.whole,
            part: aim.part,
            ins,
            values: &all,
            over: tool == Tool::Keep,
        });
        Ok(())
    }
}

impl Finish {
    pub fn of(filter: &Filter, sharpness: f32) -> Self {
        let television = filter.steps.iter().find_map(|step| match step {
            Step::Television(strength) => Some(*strength),
            _ => None,
        });
        // FSR 1 has two parts, and without the second one it looks soft. A trained model needs none of that.
        let whole = filter.fit == Fit::Fsr && filter.models().next().is_none();
        let sharpness = if whole { 1.0 - (1.0 - fsr::USUAL) * (1.0 - sharpness.clamp(0.0, 1.0)) } else { sharpness };
        Self { fit: filter.fit, sharpness, television: television.unwrap_or(0.0) }
    }
}

/// Where this part of a picture stands when the whole one is brought to `place`, in whole dots.
fn scaled(part: Rect, picture: Sizes, place: Rect) -> Rect {
    let one = |at: i32, from: i32, to: i32| (f64::from(at) * f64::from(to) / f64::from(from.max(1))).round() as i32;
    let (x, right) = (one(part.x, picture.0, place.w), one(part.right(), picture.0, place.w));
    let (y, bottom) = (one(part.y, picture.1, place.h), one(part.bottom(), picture.1, place.h));
    Rect::new(place.x + x, place.y + y, (right - x).max(1), (bottom - y).max(1))
}

/// This place of a window.
fn in_window(window: Sizes, place: Rect) -> Aim {
    let y = if gpu::BOTTOM_FIRST { window.1 - place.bottom() } else { place.y };
    let whole = Rect { y, ..place };
    Aim { whole, part: whole, flip: gpu::BOTTOM_FIRST }
}

/// The part with `by` more dots on every side, but not outside of the picture.
fn grown(part: Rect, by: i32, whole: Rect) -> Option<Rect> {
    Rect::new(part.x - by, part.y - by, part.w + 2 * by, part.h + 2 * by).common(&whole)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fsr_always_has_both_parts() {
        let of = |filter: &Filter, sharpness| Finish::of(filter, sharpness).sharpness;
        let fsr = Filter::fit(Fit::Fsr);
        assert!((of(&fsr, 0.0) - fsr::USUAL).abs() < 1e-6 && of(&fsr, 0.5) > fsr::USUAL && of(&fsr, 1.0) == 1.0);
        assert_eq!(of(&Filter { fit: Fit::Fsr, ..Filter::model(Model::CunnyFast) }, 0.0), 0.0);
        assert_eq!(of(&Filter::fit(Fit::Lanczos), 0.3), 0.3);
    }

    #[test]
    fn a_changed_part_grows_but_stays_inside() {
        let whole = Rect::new(0, 0, 100, 50);
        assert_eq!(grown(Rect::new(10, 10, 5, 5), 3, whole), Some(Rect::new(7, 7, 11, 11)));
        assert_eq!(grown(Rect::new(0, 45, 5, 5), 9, whole), Some(Rect::new(0, 36, 14, 14)));
        assert_eq!(grown(Rect::new(300, 0, 5, 5), 9, whole), None);
    }

    #[test]
    fn a_part_of_the_picture_keeps_its_place() {
        let part = Rect::new(25, 0, 1870, 1052);
        assert_eq!(scaled(part, (1920, 1052), Rect::new(0, 14, 1920, 1052)), Rect::new(25, 14, 1870, 1052));
        assert_eq!(scaled(part, (1920, 1052), Rect::new(0, 0, 960, 526)), Rect::new(13, 0, 935, 526));
        assert_eq!(scaled(Rect::new(0, 19, 1280, 720), (1280, 739), Rect::new(5, 5, 2560, 1478)).y, 43);
    }
}

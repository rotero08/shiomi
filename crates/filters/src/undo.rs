//! Takes back what a game did to its own picture. Many games draw a small one and stretch it over the whole screen, and
//! a filter can do little with that. `shiocore::find` finds out how a game does it, and here the graphics card works
//! out the small picture again.
//!
//! Every picture is checked: the small one is stretched again as the game did it, and compared. Where something else
//! comes out, for example because the game wrote its text over the stretched drawing, the game's own dots stay.
use anyhow::Result;
use shiocore::{
    Rect,
    stretch::{Plan, Table},
};

use crate::gpu::{Counts, Gpu, Kind, Program, Run, Tex, groups};

/// The picture is checked in fields of this size. All shaders in here work in groups of the same size.
const FIELD: i32 = 8;
/// Next to hard edges some games cut off numbers that are brighter than white or darker than black. So what comes out
/// is not right yet, and it is corrected so many times, by so many times the mistake that is left.
const CUT_OFF: &[f32] = &[2.5, 1.8, 1.0];
/// If the picture was mixed as real light, the dark dots are known much more exactly than the bright ones. In one more
/// round they count more.
const DARK_ONES: &[f32] = &[1.6];
/// The numbers that are counted while a picture is checked: `busy`, `wrong` and `beside` in the shaders.
const LONG: usize = 3;
/// So many bright dots beside the picture mean that it has another place now.
const BESIDE: u32 = 100;
/// The nearest dots beside it do not count, because a place is not always a whole number.
const NEXT_TO: i32 = 2;

/// `tex` is read in one direction, with the shares that `table` has for each new dot.
const HEAD: &str = "layout(local_size_x = 8, local_size_y = 8) in;
layout(binding = 0) uniform sampler2D tex;
layout(binding = 1) uniform sampler2D table;
layout(binding = 2) uniform sampler2D other;
uniform ivec2 first;
uniform ivec2 corner;
uniform int count;
uniform float more;
vec3 to_light(vec3 c) {
    return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3(2.4)), step(vec3(0.04045), c));
}
vec3 to_colour(vec3 c) {
    c = clamp(c, 0.0, 1.0);
    return mix(c * 12.92, 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055, step(vec3(0.0031308), c));
}
// How much light one step of a colour is. A bright step is worth many dark ones.
vec3 steps_of(vec3 c) {
    return mix(vec3(1.0 / 12.92), 2.4 / 1.055 * pow((c + 0.055) / 1.055, vec3(1.4)), step(vec3(0.04045), c)) / 255.0;
}
float step_of(vec3 c) {
    return steps_of(vec3(max(c.r, max(c.g, c.b)))).r;
}
// The last value is 0 where nobody can know the dot. Otherwise it says how much changes if every dot that was read
// changes by one step. With plain numbers that is one step again.
vec4 mixed(ivec2 o) {
    int me = DOWN ? o.y : o.x, start = int(texelFetch(table, ivec2(me, 0), 0).r);
    vec4 sum = vec4(0.0);
    for (int i = 0; i < count; i++) {
        ivec2 p = DOWN ? ivec2(o.x, start + i) : ivec2(start + i, o.y);
        vec4 one = texelFetch(tex, corner + p, 0);
        sum += vec4(IN(one.rgb), DOWN ? one.a : STEP(one.rgb)) * texelFetch(table, ivec2(me, i + 1), 0).r;
    }
    return sum;
}
";
/// The first direction. In between, values may be brighter than white.
const ACROSS: &str = "layout(binding = 0, rgba16f) writeonly uniform image2D result;
void main() {
    ivec2 o = first * 8 + ivec2(gl_GlobalInvocationID.xy);
    imageStore(result, o, mixed(o));
}";
/// The second direction, with the small picture as the result.
const SMALL: &str = "layout(binding = 0, rgba8) writeonly uniform image2D result;
void main() {
    ivec2 o = first * 8 + ivec2(gl_GlobalInvocationID.xy);
    imageStore(result, o, vec4(clamp(OUT(mixed(o).rgb), 0.0, 1.0), 1.0));
}";
/// What is still wrong, compared with the picture in `other`.
const REST: &str = "layout(binding = 0, rgba16f) writeonly uniform image2D result;
uniform ivec2 place;
void main() {
    ivec2 o = first * 8 + ivec2(gl_GlobalInvocationID.xy);
    vec3 right = texelFetch(other, place + o, 0).rgb;
    vec3 rest = OTHER(right) - clamp(mixed(o).rgb, 0.0, 1.0);
    if (LIGHT) rest *= max(steps_of(vec3(0.0)) / steps_of(right), 0.02);
    imageStore(result, o, vec4(rest, 1.0));
}";
/// The small picture of the last round, with what was missing.
const BETTER: &str = "layout(binding = 0, rgba8) writeonly uniform image2D result;
void main() {
    ivec2 o = first * 8 + ivec2(gl_GlobalInvocationID.xy);
    vec3 now = clamp(OTHER(texelFetch(other, o, 0).rgb) + more * mixed(o).rgb, 0.0, 1.0);
    imageStore(result, o, vec4(OUT(now), 1.0));
}";
/// For each field: how far the worst dot is off, and how different its dots are from each other.
const CHECK: &str = "layout(binding = 0, rgba8) writeonly uniform image2D result;
uniform ivec2 place;
uniform ivec2 whole;
shared uint worst, low, high;
void main() {
    if (gl_LocalInvocationIndex == 0u) { worst = 0u; low = 255u; high = 0u; }
    memoryBarrierShared();
    barrier();
    ivec2 field = first + ivec2(gl_WorkGroupID.xy), o = field * 8 + ivec2(gl_LocalInvocationID.xy);
    ivec2 at = place + o;
    vec4 sum = mixed(o);
    if (all(lessThan(o, whole)) && sum.a > 0.00001) {
        vec3 right = round(texelFetch(other, at, 0).rgb * 255.0);
        // The small picture is rounded. Next to white paper that can move a black dot by some steps.
        float more = LIGHT ? sum.a : 0.0;
        vec3 from = round(clamp(OUT(sum.rgb - more), 0.0, 1.0) * 255.0);
        vec3 to = round(clamp(OUT(sum.rgb + more), 0.0, 1.0) * 255.0);
        vec3 off = max(max(from - right, right - to), 0.0);
        atomicMax(worst, uint(max(off.r, max(off.g, off.b))));
        uint grey = uint((right.r + 2.0 * right.g + right.b) / 4.0);
        atomicMin(low, grey);
        atomicMax(high, grey);
    }
    memoryBarrierShared();
    barrier();
    if (gl_LocalInvocationIndex == 0u) {
        imageStore(result, field, vec4(float(worst), float(max(high, low) - low), 0.0, 255.0) / 255.0);
    }
}";
/// How much of the game's own dots stays in each field. Next to a wrong field nothing can be trusted either.
const KEEP: &str = "layout(local_size_x = 8, local_size_y = 8) in;
layout(binding = 0) uniform sampler2D fields;
layout(binding = 0, rgba8) writeonly uniform image2D result;
layout(std430, binding = 0) buffer Found { uint busy; uint wrong; uint beside; };
void main() {
    ivec2 o = ivec2(gl_GlobalInvocationID.xy), size = textureSize(fields, 0);
    if (any(greaterThanEqual(o, size))) return;
    float worst = 0.0;
    for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
        worst = max(worst, texelFetch(fields, clamp(o + ivec2(x, y), ivec2(0), size - 1), 0).r);
    }
    imageStore(result, o, vec4(clamp((worst * 255.0 - 3.0) / 3.0, 0.0, 1.0)));
    vec2 me = texelFetch(fields, o, 0).rg * 255.0;
    if (me.g > 7.5) atomicAdd(busy, 1u);
    if (me.g > 7.5 && me.r > 5.5) atomicAdd(wrong, 1u);
}";

/// Counts what is not black in `part`: its corner, and the dot after its end.
const COUNT: &str = "layout(local_size_x = 8, local_size_y = 8) in;
layout(binding = 0) uniform sampler2D tex;
layout(std430, binding = 0) buffer Found { uint busy; uint wrong; uint beside; };
uniform ivec4 part;
void main() {
    ivec2 at = part.xy + ivec2(gl_GlobalInvocationID.xy);
    if (any(greaterThanEqual(at, part.zw))) return;
    vec3 c = texelFetch(tex, at, 0).rgb;
    if (max(c.r, max(c.g, c.b)) > 0.06) atomicAdd(beside, 1u);
}";

/// How a picture fits to the plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Checked {
    /// Which part of it was not stretched like that, from 0 to 1. Only fields with something in them count.
    pub wrong: f32,
    /// Something bright stands beside its place, where everything was black before.
    pub beside: bool,
}

pub struct Undo {
    plan: Plan,
    /// The size of the game's whole picture.
    whole: (i32, i32),
    /// The plan's numbers as pictures, across and down.
    back: [Numbers; 2],
    forth: [Numbers; 2],
    /// Has its small width already, but still its big height. And the way back.
    half: Tex,
    wide: Tex,
    /// The picture as it was before the game stretched it.
    pub small: Tex,
    /// Only if it is corrected afterwards: what is still wrong, and the next small picture.
    rounds: Option<(Tex, Tex)>,
    fields: Tex,
    /// For each field, from 0 to 1: how much of the game's own dots stays.
    pub keep: Tex,
    programs: Programs,
    found: Counts,
    /// Nobody has read the last answer yet, and the card has a newer one already.
    news: bool,
    newer: bool,
    /// Nothing was worked out yet.
    empty: bool,
}

/// The numbers of a table as a picture, and how many dots are read for each new one.
#[derive(Clone, Copy)]
struct Numbers(Tex, i32);

struct Programs {
    /// From the game's picture or the small one, and from what is still wrong.
    across: Program,
    across_rest: Option<Program>,
    small: Program,
    rest: Option<Program>,
    better: Option<Program>,
    check: Program,
    keep: Program,
    count: Program,
}

/// By how many times the mistake that is left the small picture is corrected, round by round.
fn corrections(plan: &Plan) -> &'static [f32] {
    match (plan.way.swings(), plan.way.light) {
        (true, _) => CUT_OFF,
        (false, true) => DARK_ONES,
        _ => &[],
    }
}

/// What a shader does with the colours that it reads from its table's picture and from the other one, and with those
/// that it writes. In between it counts with real light, if the game did that too.
#[derive(Clone, Copy, Default)]
struct Turns {
    read: bool,
    other: bool,
    write: bool,
}

fn text(light: bool, down: bool, turns: Turns, body: &str) -> String {
    let turn = |wanted: bool, name: &'static str| if wanted && light { name } else { "" };
    let (read, other) = (turn(turns.read, "to_light"), turn(turns.other, "to_light"));
    let (write, step) = (turn(turns.write, "to_colour"), if light { "step_of(c)" } else { "1.0" });
    format!(
        "#define DOWN {down}\n#define LIGHT {light}\n#define STEP(c) {step}\n#define IN {read}\n#define OTHER {other}\n\
         #define OUT {write}\n{HEAD}{body}"
    )
}

/// What a game needs that mixed its picture like this: first what is always used, then what only corrects.
fn texts(light: bool) -> [String; 6] {
    let (none, read) = (Turns::default(), Turns { read: true, ..Turns::default() });
    let (other, write) = (Turns { other: true, ..none }, Turns { write: true, ..none });
    [
        text(light, false, read, ACROSS),
        text(light, true, write, SMALL),
        text(light, true, write, CHECK),
        text(light, false, none, ACROSS),
        text(light, true, other, REST),
        text(light, true, Turns { write: true, ..other }, BETTER),
    ]
}

/// Every shader of this file that can be needed, with a name.
#[cfg(any(windows, test))]
pub fn shaders() -> impl Iterator<Item = (String, String)> {
    let ways = [("plain", false), ("light", true)].into_iter();
    let both =
        ways.flat_map(|(name, light)| (0..).zip(texts(light)).map(move |(n, text)| (format!("undo {name} {n}"), text)));
    both.chain([("undo keep".to_owned(), KEEP.to_owned()), ("undo count".to_owned(), COUNT.to_owned())])
}

impl Programs {
    fn new(gpu: &Gpu, plan: &Plan) -> Result<Self> {
        let [across, small, check, across_rest, rest, better] = texts(plan.way.light);
        let more = !corrections(plan).is_empty();
        let round = |text: &str| more.then(|| gpu.compute(text)).transpose();
        Ok(Self {
            across: gpu.compute(&across)?,
            across_rest: round(&across_rest)?,
            small: gpu.compute(&small)?,
            rest: round(&rest)?,
            better: round(&better)?,
            check: gpu.compute(&check)?,
            keep: gpu.compute(KEEP)?,
            count: gpu.compute(COUNT)?,
        })
    }

    fn all(&self) -> impl Iterator<Item = &Program> {
        let some = [&self.across_rest, &self.rest, &self.better].into_iter().flatten();
        [&self.across, &self.small, &self.check, &self.keep, &self.count].into_iter().chain(some)
    }
}

/// One shader with everything it reads and writes.
struct Work<'a> {
    program: &'a Program,
    from: Tex,
    /// Where the picture begins in `from`.
    corner: (i32, i32),
    numbers: Numbers,
    other: Option<Tex>,
    to: Tex,
    kind: Kind,
    /// The part of the result that is worked out again.
    part: Rect,
    more: f32,
}

impl Undo {
    /// `whole`: the size of the game's picture. The plan's place has to lie inside.
    pub fn new(gpu: &Gpu, plan: Plan, whole: (i32, i32)) -> Result<Self> {
        let (place, own) = (plan.place, plan.own);
        anyhow::ensure!(place.common(&Rect::new(0, 0, whole.0, whole.1)) == Some(place), "not a part of the picture");
        let numbers = |table: &Table| -> Result<Numbers> {
            let tex = gpu.numbers((table.long as i32, table.count as i32 + 1), &table.values)?;
            Ok(Numbers(tex, table.count as i32))
        };
        let fields = (groups(place.w, FIELD), groups(place.h, FIELD));
        let rounds = (!corrections(&plan).is_empty())
            .then(|| -> Result<_> { Ok((gpu.tex((place.w, place.h), Kind::Half)?, gpu.tex(own, Kind::Colour)?)) });
        Ok(Self {
            whole,
            back: [numbers(&plan.back[0])?, numbers(&plan.back[1])?],
            forth: [numbers(&plan.forth[0])?, numbers(&plan.forth[1])?],
            half: gpu.tex((own.0, place.h), Kind::Half)?,
            wide: gpu.tex((place.w, own.1), Kind::Half)?,
            small: gpu.tex(own, Kind::Colour)?,
            rounds: rounds.transpose()?,
            fields: gpu.tex(fields, Kind::Colour)?,
            keep: gpu.tex(fields, Kind::Colour)?,
            programs: Programs::new(gpu, &plan)?,
            found: gpu.counts(LONG)?,
            news: false,
            newer: false,
            empty: true,
            plan,
        })
    }

    pub fn free(self, gpu: &Gpu) {
        let numbers = self.back.into_iter().chain(self.forth).map(|numbers| numbers.0);
        let rounds = self.rounds.into_iter().flat_map(|(rest, next)| [rest, next]);
        let pictures = [self.half, self.wide, self.small, self.fields, self.keep];
        numbers.chain(rounds).chain(pictures).for_each(|tex| gpu.free(tex));
        self.programs.all().for_each(|program| gpu.forget(program));
        gpu.free_counts(&self.found);
    }

    pub fn plan(&self) -> &Plan {
        &self.plan
    }
    pub fn fits(&self, scene: Tex) -> bool {
        self.whole == scene.size()
    }

    /// Works out the small picture. `changed`: the part of the game's picture that is new since the last time. The
    /// answer is the part of the small one that is new now.
    pub fn run(&mut self, gpu: &Gpu, scene: Tex, changed: Option<Rect>) -> Option<Rect> {
        let Plan { place, .. } = self.plan;
        let whole = Rect::new(0, 0, place.w, place.h);
        let changed = if std::mem::take(&mut self.empty) { Some(scene.all()) } else { changed };
        let part = changed?.common(&place)?;
        let part = Rect { x: part.x - place.x, y: part.y - place.y, ..part };
        // The rounds use the same pictures again and again, so nothing is left there from the last time.
        let part = if self.rounds.is_some() { whole } else { part };
        let (x, right) = self.plan.back[0].touched(part.x as usize, part.right() as usize);
        let (y, bottom) = self.plan.back[1].touched(part.y as usize, part.bottom() as usize);
        let small = Rect::new(x as i32, y as i32, (right - x) as i32, (bottom - y) as i32);
        let half = Rect { y: part.y, h: part.h, ..small };
        let corner = (place.x, place.y);
        let plain = Work {
            program: &self.programs.across,
            from: scene,
            corner,
            numbers: self.back[0],
            other: None,
            to: self.half,
            kind: Kind::Half,
            part: half,
            more: 0.0,
        };
        self.work(gpu, &plain);
        let down = Work {
            program: &self.programs.small,
            from: self.half,
            corner: (0, 0),
            numbers: self.back[1],
            to: self.small,
            kind: Kind::Colour,
            part: small,
            ..plain
        };
        self.work(gpu, &down);
        self.correct(gpu, scene);
        self.check(gpu, scene, small);
        Some(small)
    }

    /// The small picture is stretched again, across. The answer is the part that is new.
    fn forth_across(&self, gpu: &Gpu, small: Tex, part: Rect) -> Rect {
        let (x, right) = self.plan.forth[0].touched(part.x as usize, part.right() as usize);
        let part = Rect { x: x as i32, w: (right - x) as i32, ..part };
        self.work(
            gpu,
            &Work {
                program: &self.programs.across,
                from: small,
                corner: (0, 0),
                numbers: self.forth[0],
                other: None,
                to: self.wide,
                kind: Kind::Half,
                part,
                more: 0.0,
            },
        );
        part
    }

    /// Makes it better step by step.
    fn correct(&mut self, gpu: &Gpu, scene: Tex) {
        let programs = (&self.programs.rest, &self.programs.across_rest, &self.programs.better);
        let (Some((rest, next)), (Some(find), Some(across), Some(better))) = (self.rounds, programs) else { return };
        let (mut small, mut next) = (self.small, next);
        for more in corrections(&self.plan) {
            self.forth_across(gpu, small, small.all());
            let wrong = Work {
                program: find,
                from: self.wide,
                corner: (0, 0),
                numbers: self.forth[1],
                other: Some(scene),
                to: rest,
                kind: Kind::Half,
                part: rest.all(),
                more: *more,
            };
            self.work(gpu, &wrong);
            let half = self.half;
            self.work(
                gpu,
                &Work {
                    program: across,
                    from: rest,
                    numbers: self.back[0],
                    other: None,
                    to: half,
                    part: half.all(),
                    ..wrong
                },
            );
            self.work(
                gpu,
                &Work {
                    program: better,
                    from: half,
                    numbers: self.back[1],
                    other: Some(small),
                    to: next,
                    kind: Kind::Colour,
                    part: next.all(),
                    ..wrong
                },
            );
            std::mem::swap(&mut small, &mut next);
        }
        (self.small, self.rounds) = (small, Some((rest, next)));
    }

    /// Compares the game's picture with what comes out if the small one is stretched again.
    fn check(&mut self, gpu: &Gpu, scene: Tex, small: Rect) {
        let across = self.forth_across(gpu, self.small, small);
        let (y, bottom) = self.plan.forth[1].touched(small.y as usize, small.bottom() as usize);
        self.work(
            gpu,
            &Work {
                program: &self.programs.check,
                from: self.wide,
                corner: (0, 0),
                numbers: self.forth[1],
                other: Some(scene),
                to: self.fields,
                kind: Kind::Colour,
                part: Rect { y: y as i32, h: (bottom - y) as i32, ..across },
                more: 0.0,
            },
        );
        gpu.set_counts(&self.found, &[0; LONG]);
        let keep = Run {
            program: &self.programs.keep,
            ins: &[(self.fields, false)],
            outs: &[(self.keep, Kind::Colour)],
            values: &[],
            counts: Some(&self.found),
            groups: (groups(self.keep.w, FIELD), groups(self.keep.h, FIELD)),
        };
        gpu.run(&keep);
        gpu.settle();
        for part in beside(&self.plan.room, &self.plan.place) {
            gpu.run(&Run {
                program: &self.programs.count,
                ins: &[(scene, false)],
                outs: &[],
                // Its corner, and the dot after its end.
                values: &[("part", Rect { w: part.right(), h: part.bottom(), ..part }.into())],
                groups: (groups(part.w, FIELD), groups(part.h, FIELD)),
                ..keep
            });
        }
        if self.news {
            // Nobody has read the last answer yet. With a new one in its place, we would have to wait for that too.
            self.newer = true;
        } else {
            self.fetch(gpu);
        }
    }

    /// Brings the answer to where we can read it.
    fn fetch(&mut self, gpu: &Gpu) {
        gpu.fetch_counts(&self.found);
        (self.news, self.newer) = (true, false);
    }

    /// There is an answer that nobody has read.
    pub fn has_news(&self) -> bool {
        self.news
    }

    /// How the last picture fits. None: there was no new one since the last question, or it is all black. Waits if the
    /// card is not done yet.
    pub fn checked(&mut self, gpu: &Gpu) -> Option<Checked> {
        if !std::mem::take(&mut self.news) {
            return None;
        }
        let found = gpu.read_counts(&self.found);
        if self.newer {
            self.fetch(gpu);
        }
        let [busy, wrong, beside] = found[..] else { return None };
        let beside = beside >= BESIDE;
        (busy > 0 || beside).then(|| Checked { wrong: wrong as f32 / busy.max(1) as f32, beside })
    }

    fn work(&self, gpu: &Gpu, work: &Work) {
        let (part, numbers) = (work.part, work.numbers);
        // The picture with the fields has one dot for each group, the others eight times eight.
        let first = (part.x / FIELD, part.y / FIELD);
        let count = (groups(part.right(), FIELD) - first.0, groups(part.bottom(), FIELD) - first.1);
        if count.0 <= 0 || count.1 <= 0 {
            return;
        }
        let mut ins = vec![(work.from, false), (numbers.0, false)];
        ins.extend(work.other.map(|other| (other, false)));
        gpu.run(&Run {
            program: work.program,
            ins: &ins,
            outs: &[(work.to, work.kind)],
            values: &[
                ("first", first.into()),
                ("corner", work.corner.into()),
                ("place", (self.plan.place.x, self.plan.place.y).into()),
                ("whole", (self.plan.place.w, self.plan.place.h).into()),
                ("count", numbers.1.into()),
                ("more", work.more.into()),
            ],
            counts: None,
            groups: count,
        });
    }
}

/// What is left of the room around a place.
fn beside(room: &Rect, place: &Rect) -> impl Iterator<Item = Rect> {
    let (left, right) = (place.x - NEXT_TO - room.x, room.right() - place.right() - NEXT_TO);
    let (top, bottom) = (place.y - NEXT_TO - room.y, room.bottom() - place.bottom() - NEXT_TO);
    let all = [
        Rect { w: left, ..*room },
        Rect { x: room.right() - right, w: right, ..*room },
        Rect::new(place.x, room.y, place.w, top),
        Rect::new(place.x, room.bottom() - bottom, place.w, bottom),
    ];
    all.into_iter().filter(|part| part.w > 0 && part.h > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beside_a_place_is_the_rest_of_the_room() {
        let (room, place) = (Rect::new(0, 19, 1920, 1080), Rect::new(240, 19, 1440, 1080));
        let sides: Vec<Rect> = beside(&room, &place).collect();
        assert_eq!(sides, [Rect::new(0, 19, 238, 1080), Rect::new(1682, 19, 238, 1080)]);
        assert_eq!(beside(&room, &room).count(), 0);
        let flat = Rect::new(0, 119, 1920, 880);
        assert_eq!(
            beside(&room, &flat).collect::<Vec<_>>(),
            [Rect::new(0, 19, 1920, 98), Rect::new(0, 1001, 1920, 98)]
        );
    }
}

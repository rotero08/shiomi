//! The small steps of a filter, each one a short shader of our own. The two of FSR stand in `fsr.rs`.
use crate::fsr;

/// Every one of these shaders begins with this. `at` is the dot of the target that is drawn now, counted from its top
/// left.
const HEAD: &str = "uniform ivec4 place;
uniform bool flip;
uniform ivec2 in_size;
uniform float strength;
layout(binding = 0) uniform sampler2D tex;
out vec4 colour;
vec2 at() { vec2 o = gl_FragCoord.xy - vec2(place.xy); return flip ? vec2(o.x, float(place.w) - o.y) : o; }
vec3 px(ivec2 p) { return texelFetch(tex, clamp(p, ivec2(0), in_size - 1), 0).rgb; }
float grey(vec3 c) { return dot(c, vec3(0.299, 0.587, 0.114)); }
// Always the same number for the same place, so that a still picture stays still.
float dice(vec2 p) { return fract(52.9829189 * fract(dot(p, vec2(0.06711056, 0.00583715)))); }
";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Smooth,
    Dots,
    /// One direction of the clear scaling. The numbers for each dot come from a second picture.
    Weighted,
    Fsr,
    Sharper,
    FsrSharper,
    LessNoise,
    SmoothColours,
    Colours,
    Edges,
    Soften,
    Pull,
    Television,
    /// The dots of the game's own picture, where they are better than what the filter made.
    Keep,
}

impl Tool {
    #[cfg(any(windows, test))]
    pub const ALL: [Self; 14] = [
        Self::Smooth,
        Self::Dots,
        Self::Weighted,
        Self::Fsr,
        Self::Sharper,
        Self::FsrSharper,
        Self::LessNoise,
        Self::SmoothColours,
        Self::Colours,
        Self::Edges,
        Self::Soften,
        Self::Pull,
        Self::Television,
        Self::Keep,
    ];

    pub fn shader(self) -> String {
        let body = match self {
            Self::Smooth => SMOOTH,
            Self::Dots => DOTS,
            Self::Weighted => WEIGHTED,
            Self::Fsr => fsr::BIGGER,
            Self::Sharper => fsr::SHARPER,
            Self::FsrSharper => fsr::SHARPER_WITH_CARE,
            Self::LessNoise => LESS_NOISE,
            Self::SmoothColours => SMOOTH_COLOURS,
            Self::Colours => COLOURS,
            Self::Edges => EDGES,
            Self::Soften => SOFTEN,
            Self::Pull => PULL,
            Self::Television => TELEVISION,
            Self::Keep => KEEP,
        };
        format!("{HEAD}{body}")
    }
}

/// How many dots far the edges are softened, for a picture that is this high. Bigger pictures have thicker lines.
pub fn soft_reach(rows: i32) -> i32 {
    (rows / 270).clamp(1, 12)
}

const SMOOTH: &str = "void main() { colour = vec4(texture(tex, at() / vec2(place.zw)).rgb, 1.0); }";

/// Every dot becomes a block with sharp edges. Where an edge falls inside a dot of the screen, that one is mixed, so
/// all blocks look equally wide.
const DOTS: &str = "void main() {
    vec2 times = max(vec2(place.zw) / vec2(in_size), vec2(1.0));
    vec2 p = at() / vec2(place.zw) * vec2(in_size);
    vec2 part = fract(p) * times;
    vec2 inside = clamp(part, 0.0, 0.5) + clamp(part - times + 0.5, 0.0, 0.5);
    colour = vec4(texture(tex, (floor(p) + inside) / vec2(in_size)).rgb, 1.0);
}";

/// Runs twice, first across and then down, so that only a few dots are read for each new one. In between, values may be
/// a little darker than black or brighter than white, so they are stored in half the range. At the end nothing may be
/// brighter or darker than the nearest dots of the picture, otherwise letters get a seam.
const WEIGHTED: &str = "layout(binding = 1) uniform sampler2D weights;
layout(binding = 2) uniform sampler2D picture;
uniform int count;
uniform bool down;
uniform vec2 ratio;
void main() {
    ivec2 o = ivec2(at());
    int me = down ? o.y : o.x;
    int first = int(texelFetch(weights, ivec2(me, 0), 0).r);
    vec3 sum = vec3(0.0);
    for (int i = 0; i < count; i++) {
        vec3 c = px(down ? ivec2(o.x, first + i) : ivec2(first + i, o.y));
        sum += c * texelFetch(weights, ivec2(me, i + 1), 0).r;
    }
    if (!down) { colour = vec4(sum * 0.5 + 0.25, 1.0); return; }
    vec2 middle = (vec2(o) + 0.5) * ratio, wide = max(ratio, vec2(1.0));
    ivec2 from = ivec2(floor(middle - wide - 0.5)) + 1, to = ivec2(ceil(middle + wide - 0.5)) - 1;
    vec3 low = vec3(9.0), high = vec3(-9.0);
    ivec2 last = textureSize(picture, 0) - 1;
    for (int y = from.y; y <= to.y; y++) for (int x = from.x; x <= to.x; x++) {
        vec3 c = texelFetch(picture, clamp(ivec2(x, y), ivec2(0), last), 0).rgb;
        low = min(low, c);
        high = max(high, c);
    }
    colour = vec4(clamp((sum - 0.25) * 2.0, low, high), 1.0);
}";

/// Mixes each dot with those around it that have nearly the same colour, so lines stay.
const LESS_NOISE: &str = "void main() {
    ivec2 p = ivec2(at());
    vec3 me = px(p), sum = me;
    float all = 1.0, near = mix(0.01, 0.1, strength);
    for (int y = -2; y <= 2; y++) for (int x = -2; x <= 2; x++) {
        if (x == 0 && y == 0) continue;
        vec3 c = px(p + ivec2(x, y)), d = c - me;
        float w = exp(-dot(d, d) / (2.0 * near * near) - float(x * x + y * y) / 4.5);
        sum += c * w;
        all += w;
    }
    colour = vec4(sum / all, 1.0);
}";

/// Where a soft area has visible steps, it takes the mean of four far dots. All four must be nearly the same as this
/// one, so lines and letters stay as they are.
const SMOOTH_COLOURS: &str = "void main() {
    ivec2 p = ivec2(at());
    vec3 me = px(p);
    float most = mix(1.5, 5.0, strength) / 255.0;
    for (int i = 1; i <= 3; i++) {
        float turn = dice(vec2(p) + float(i) * 17.0) * 6.2831853;
        float far = (0.3 + 0.7 * dice(vec2(p.yx) + float(i) * 31.0)) * float(i) * 8.0;
        ivec2 a = ivec2(round(vec2(cos(turn), sin(turn)) * far)), b = ivec2(-a.y, a.x);
        vec3 one = px(p + a), two = px(p - a), three = px(p + b), four = px(p - b);
        vec3 off = max(max(abs(one - me), abs(two - me)), max(abs(three - me), abs(four - me)));
        me = mix((one + two + three + four) * 0.25, me, step(vec3(most), off));
    }
    colour = vec4(me + (dice(vec2(p) + 5.0) - 0.5) / 255.0, 1.0);
}";

/// `values`: brightness, contrast, saturation, gamma. 1 changes nothing.
const COLOURS: &str = "uniform vec4 values;
void main() {
    vec3 c = px(ivec2(at())) * values.x;
    c = (c - 0.5) * values.y + 0.5;
    c = mix(vec3(grey(c)), c, values.z);
    colour = vec4(pow(clamp(c, 0.0, 1.0), vec3(1.0 / max(values.w, 0.05))), 1.0);
}";

// Thinner lines, in four parts: find the edges, soften them twice, then pull every dot a little away from the middle of
// the line. The idea is the one of Anime4K's `Thin`, the code is ours.
const EDGES: &str = "void main() {
    ivec2 p = ivec2(at());
    float a = grey(px(p + ivec2(-1, -1))), b = grey(px(p + ivec2(0, -1))), c = grey(px(p + ivec2(1, -1)));
    float d = grey(px(p + ivec2(-1, 0))), f = grey(px(p + ivec2(1, 0)));
    float g = grey(px(p + ivec2(-1, 1))), h = grey(px(p + ivec2(0, 1))), i = grey(px(p + ivec2(1, 1)));
    vec2 slope = vec2(c + 2.0 * f + i - a - 2.0 * d - g, g + 2.0 * h + i - a - 2.0 * b - c) / 4.0;
    colour = vec4(vec3(pow(length(slope), 0.7)), 1.0);
}";
const SOFTEN: &str = "uniform ivec2 along;
uniform int far;
void main() {
    ivec2 p = ivec2(at());
    float soft = float(far) * 0.5, sum = 0.0, all = 0.0;
    for (int i = -far; i <= far; i++) {
        float w = exp(-float(i * i) / (2.0 * soft * soft));
        sum += px(p + along * i).r * w;
        all += w;
    }
    colour = vec4(vec3(sum / all), 1.0);
}";
const PULL: &str = "layout(binding = 1) uniform sampler2D edges;
void main() {
    vec2 one = 1.0 / vec2(in_size), here = at() * one;
    vec2 slope = vec2(texture(edges, here + vec2(one.x, 0.0)).r - texture(edges, here - vec2(one.x, 0.0)).r,
                      texture(edges, here + vec2(0.0, one.y)).r - texture(edges, here - vec2(0.0, one.y)).r);
    vec2 way = slope / (length(slope) + 0.01) * strength * 0.6 * float(in_size.y) / 1080.0;
    colour = vec4(texture(tex, here - way * one).rgb, 1.0);
}";

/// Dark gaps between the rows of the game's picture and stripes of red, green and blue, as on an old television. `rows`
/// is how many rows the picture had before it was enlarged. Bright places keep thicker rows, so the picture does not
/// get too dark.
const TELEVISION: &str = "uniform float rows;
void main() {
    vec2 o = at();
    vec3 c = px(ivec2(o));
    ivec2 p = ivec2(o), x = ivec2(2, 0), y = ivec2(0, 2);
    vec3 glow = (px(p + x) + px(p - x) + px(p + y) + px(p - y)) * 0.25;
    float lines = min(rows, float(place.w) / 3.0);
    float off = abs(fract(o.y / float(place.w) * lines) - 0.5) * 2.0;
    vec3 thick = mix(vec3(0.45), vec3(0.95), c);
    vec3 row = exp(-pow(vec3(off) / thick, vec3(2.0)) * 1.4);
    int stripe = int(o.x) % 3;
    vec3 mask = vec3(stripe == 0 ? 1.0 : 0.72, stripe == 1 ? 1.0 : 0.72, stripe == 2 ? 1.0 : 0.72);
    colour = vec4(mix(c, (c * row * mask + glow * 0.12) * 1.45, strength), 1.0);
}";

/// `keep` says for each field of the picture how much of its own dots stays. `corner`: where this place begins in the
/// picture. `fields`: so many of them lie side by side in the place.
const KEEP: &str = "layout(binding = 1) uniform sampler2D keep;
uniform ivec2 corner;
uniform vec2 fields;
void main() {
    vec2 o = at();
    float own = texture(keep, o / vec2(place.zw) * fields / vec2(textureSize(keep, 0))).r;
    if (own == 0.0) discard;
    colour = vec4(px(corner + ivec2(o)) * own, own);
}";

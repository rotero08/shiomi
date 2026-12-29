//! AMD FidelityFX Super Resolution 1, written new in GLSL ES after `ffx_fsr1.h` (commit
//! a21ffb8f6c13233ba336352bdff293894c706575 of github.com/GPUOpen-Effects/FidelityFX-FSR). Names and layout are ours,
//! the calculation is AMD's:
//!
//! Copyright (c) 2021 Advanced Micro Devices, Inc. All rights reserved. Permission is hereby granted, free of charge,
//! to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the
//! Software without restriction, including without limitation the rights to use, copy, modify, merge, publish,
//! distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished
//! to do so, subject to the following conditions: The above copyright notice and this permission notice shall be
//! included in all copies or substantial portions of the Software. THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY
//! OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
//! PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
//! DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
//! CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

/// EASU: finds the direction of an edge around the dot and stretches the scaling along it. It reads these twelve dots:
/// ```text
///     b c
///   e f g h
///   i j k l
///     n o
/// ```
pub const BIGGER: &str = "float bright(vec3 c) { return c.b * 0.5 + (c.r * 0.5 + c.g); }
void look(inout vec2 way, inout float edge, float share, float a, float b, float c, float d, float e) {
    vec2 slope = vec2(d - b, e - a);
    vec2 most = max(vec2(abs(d - c), abs(e - c)), vec2(abs(c - b), abs(c - a)));
    vec2 clear = clamp(abs(slope) / max(most, vec2(1e-6)), 0.0, 1.0);
    way += slope * share;
    edge += dot(clear * clear, vec2(share));
}
void tap(inout vec3 sum, inout float all, vec2 off, vec2 way, vec2 stretch, float lobe, float end, vec3 c) {
    vec2 v = vec2(dot(off, way), dot(off, vec2(-way.y, way.x))) * stretch;
    float d = min(dot(v, v), end);
    float window = 0.4 * d - 1.0, base = lobe * d - 1.0;
    float w = (25.0 / 16.0 * window * window - 9.0 / 16.0) * base * base;
    sum += c * w;
    all += w;
}
void main() {
    vec2 p = at() / vec2(place.zw) * vec2(in_size) - 0.5;
    ivec2 o = ivec2(floor(p));
    p -= vec2(o);
    vec3 b = px(o + ivec2(0, -1)), c = px(o + ivec2(1, -1));
    vec3 e = px(o + ivec2(-1, 0)), f = px(o), g = px(o + ivec2(1, 0)), h = px(o + ivec2(2, 0));
    vec3 i = px(o + ivec2(-1, 1)), j = px(o + ivec2(0, 1)), k = px(o + ivec2(1, 1)), l = px(o + ivec2(2, 1));
    vec3 n = px(o + ivec2(0, 2)), q = px(o + ivec2(1, 2));
    float bb = bright(b), cc = bright(c), ee = bright(e), ff = bright(f), gg = bright(g), hh = bright(h);
    float ii = bright(i), jj = bright(j), kk = bright(k), ll = bright(l), nn = bright(n), qq = bright(q);
    vec2 way = vec2(0.0);
    float edge = 0.0;
    look(way, edge, (1.0 - p.x) * (1.0 - p.y), bb, ee, ff, gg, jj);
    look(way, edge, p.x * (1.0 - p.y), cc, ff, gg, hh, kk);
    look(way, edge, (1.0 - p.x) * p.y, ff, ii, jj, kk, nn);
    look(way, edge, p.x * p.y, gg, jj, kk, ll, qq);
    float size = dot(way, way);
    way = size < 1.0 / 32768.0 ? vec2(1.0, 0.0) : way / sqrt(size);
    edge = edge * 0.5;
    edge *= edge;
    float longer = 1.0 / max(abs(way.x), abs(way.y));
    vec2 stretch = vec2(1.0 + (longer - 1.0) * edge, 1.0 - 0.5 * edge);
    float lobe = 0.5 + (0.25 - 0.04 - 0.5) * edge, end = 1.0 / lobe;
    vec3 sum = vec3(0.0);
    float all = 0.0;
    tap(sum, all, vec2(0.0, -1.0) - p, way, stretch, lobe, end, b);
    tap(sum, all, vec2(1.0, -1.0) - p, way, stretch, lobe, end, c);
    tap(sum, all, vec2(-1.0, 1.0) - p, way, stretch, lobe, end, i);
    tap(sum, all, vec2(0.0, 1.0) - p, way, stretch, lobe, end, j);
    tap(sum, all, vec2(0.0, 0.0) - p, way, stretch, lobe, end, f);
    tap(sum, all, vec2(-1.0, 0.0) - p, way, stretch, lobe, end, e);
    tap(sum, all, vec2(1.0, 1.0) - p, way, stretch, lobe, end, k);
    tap(sum, all, vec2(2.0, 1.0) - p, way, stretch, lobe, end, l);
    tap(sum, all, vec2(2.0, 0.0) - p, way, stretch, lobe, end, h);
    tap(sum, all, vec2(1.0, 0.0) - p, way, stretch, lobe, end, g);
    tap(sum, all, vec2(1.0, 2.0) - p, way, stretch, lobe, end, q);
    tap(sum, all, vec2(0.0, 2.0) - p, way, stretch, lobe, end, n);
    vec3 low = min(min(f, g), min(j, k)), high = max(max(f, g), max(j, k));
    colour = vec4(clamp(sum / all, low, high), 1.0);
}";

/// How strong the second part is if nobody says anything else. Magpie uses the same.
pub const USUAL: f32 = 0.87;

/// RCAS: sharpens as much as possible without going over the brightest or under the darkest of the dots around.
macro_rules! sharper {
    ($before:literal, $times:literal) => {
        concat!(
            $before,
            "void main() {
    ivec2 p = ivec2(at());
    vec3 b = px(p + ivec2(0, -1)), d = px(p + ivec2(-1, 0)), e = px(p);
    vec3 f = px(p + ivec2(1, 0)), h = px(p + ivec2(0, 1));
    vec3 low = min(min(b, d), min(f, h)), high = max(max(b, d), max(f, h));
    vec3 down = min(low, e) / max(4.0 * high, vec3(1e-5));
    vec3 up = (1.0 - max(high, e)) / min(4.0 * low - 4.0, vec3(-1e-5));
    vec3 lobes = max(-down, up);
    float lobe = clamp(max(lobes.r, max(lobes.g, lobes.b)), -(0.25 - 1.0 / 16.0), 0.0) * strength",
            $times,
            ";
    colour = vec4((lobe * (b + d + f + h) + e) / (4.0 * lobe + 1.0), 1.0);
}"
        )
    };
}

/// The second part without its rule for noise. Every filter can use it at its end.
pub const SHARPER: &str = sharper!("", "");
/// The whole second part of FSR 1: where a dot stands out from all around it, half as much, because that is mostly noise.
pub const SHARPER_WITH_CARE: &str = sharper!(
    "float bright(vec3 c) { return c.b * 0.5 + (c.r * 0.5 + c.g); }
float care(float b, float d, float e, float f, float h) {
    float range = max(max(max(b, d), max(f, h)), e) - min(min(min(b, d), min(f, h)), e);
    return 1.0 - 0.5 * clamp(abs(0.25 * (b + d + f + h) - e) / max(range, 1e-6), 0.0, 1.0);
}
",
    " * care(bright(b), bright(d), bright(e), bright(f), bright(h))"
);

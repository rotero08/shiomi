//! Our shaders are written in the language of OpenGL. Direct3D has another one, and here the one becomes the other. This
//! only knows the forms that our own shaders have, not the whole language.
use anyhow::{Context, Result, ensure};

/// A shader for Direct3D 11. It begins with the function `run`.
#[derive(Debug)]
pub struct Shader {
    pub text: String,
    /// The names of its values. Each one has sixteen bytes of their buffer for itself, in this order.
    pub values: Vec<String>,
    pub runs: Runs,
}

/// How often a shader is run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runs {
    /// For the corners of what is drawn.
    Corners,
    /// For every dot of its target.
    Dots,
    /// In groups, and it writes where it wants.
    Groups,
}

/// One triangle that covers everything, so no list of points is needed.
pub fn corners() -> Shader {
    let text = "float4 run(uint n : SV_VertexID) : SV_Position {
    return float4(float((n & 1) << 2) - 1.0, 1.0 - float((n & 2) << 1), 0.0, 1.0);
}";
    Shader { text: text.to_owned(), values: Vec::new(), runs: Runs::Corners }
}

/// The numbers that shaders count up have this place. The pictures that they write have the ones before it.
pub const COUNTS: u32 = 7;

/// The same things with their names here.
const WORDS: &str = "#define vec2 float2
#define vec3 float3
#define vec4 float4
#define ivec2 int2
#define ivec3 int3
#define ivec4 int4
#define uvec2 uint2
#define uvec3 uint3
#define mat3 float3x3
#define mat3x4 float3x4
#define mat4 float4x4
#define mix lerp
#define fract frac
#define sampler2D Texture2D<float4>
#define lessThan(a, b) ((a) < (b))
#define greaterThanEqual(a, b) ((a) >= (b))
#define notEqual(a, b) ((a) != (b))
#define textureLod(t, p, l) t.SampleLevel(t##_how, p, l)
#define texture(t, p) textureLod(t, p, 0.0)
#define imageStore(o, p, v) o[p] = v
#define barrier GroupMemoryBarrierWithGroupSync
#define atomicMin InterlockedMin
#define atomicMax InterlockedMax
#define atomicAdd InterlockedAdd
void memoryBarrierShared() {}
float4 texelFetch(Texture2D<float4> t, int2 p, int l) { return t.Load(int3(p, l)); }
int2 textureSize(Texture2D<float4> t, int l) { uint w, h; t.GetDimensions(w, h); return int2(w, h); }
";

/// Around a shader that works out one dot.
const PAINTS: (&str, &str) = (
    "static float4 gl_FragCoord, colour;\n",
    "float4 run(float4 here : SV_Position) : SV_Target { gl_FragCoord = here; main(); return colour; }\n",
);

/// Around one that works in groups.
const RUNS: (&str, &str) = (
    "static uint3 gl_WorkGroupID, gl_LocalInvocationID, gl_GlobalInvocationID;
static uint gl_LocalInvocationIndex;
",
    "void run(uint3 a : SV_GroupID, uint3 b : SV_GroupThreadID, uint3 c : SV_DispatchThreadID, uint d : SV_GroupIndex) {
    gl_WorkGroupID = a; gl_LocalInvocationID = b; gl_GlobalInvocationID = c; gl_LocalInvocationIndex = d;
    main();
}
",
);

/// The files of CuNNy come from Direct3D, and our text for OpenGL explains their words. Here nobody has to.
const KNOWN: [&str; 6] = ["float", "int", "uint", "min16float", "mul(", "saturate("];

pub fn of(text: &str) -> Result<Shader> {
    let (mut body, mut values, mut group) = (String::with_capacity(text.len() * 5 / 4), Vec::new(), None);
    for line in casts(text).lines() {
        // Everything that is declared stands at the beginning of a line.
        if line.starts_with("layout(") {
            body += &layout(line, &mut group).with_context(|| line.to_owned())?;
        } else if let Some(value) = line.strip_prefix("uniform ") {
            values.push(value.trim_end_matches(';').to_owned());
        } else if let Some(rest) = line.strip_prefix("const ") {
            body += &format!("static const {rest}");
        } else if let Some(rest) = line.strip_prefix("shared ") {
            body += &format!("groupshared {rest}");
        } else if line != "out vec4 colour;" && !is_known(line) {
            body += line;
        }
        body.push('\n');
    }
    let (before, after) = if group.is_some() { RUNS } else { PAINTS };
    let mut head = format!("{WORDS}{before}");
    if let Some([x, y, z]) = group {
        head += &format!("#define gl_WorkGroupSize uint3({x}, {y}, {z})\n");
    }
    if !values.is_empty() {
        let lines: String = (0..).zip(&values).map(|(n, value)| format!("{value} : packoffset(c{n});\n")).collect();
        head += &format!("cbuffer Values : register(b0) {{\n{lines}}};\n");
    }
    let start = group.map(|[x, y, z]| format!("[numthreads({x}, {y}, {z})]\n")).unwrap_or_default();
    let name = |value: String| value.rsplit(' ').next().map(str::to_owned).unwrap_or_default();
    let (text, values) = (format!("{head}{body}{start}{after}"), values.into_iter().map(name).collect());
    Ok(Shader { text, values, runs: if group.is_some() { Runs::Groups } else { Runs::Dots } })
}

fn is_known(line: &str) -> bool {
    line.strip_prefix("#define ").is_some_and(|rest| KNOWN.iter().any(|word| rest.starts_with(word)))
}

/// `layout(binding = 1) uniform sampler2D edges;`, and the other lines that begin like this.
fn layout(line: &str, group: &mut Option<[u32; 3]>) -> Result<String> {
    let (inside, rest) = line["layout(".len()..].split_once(')').context("no end")?;
    let numbers = |text: &str| -> Vec<u32> {
        text.split(|c: char| !c.is_ascii_digit()).filter_map(|number| number.parse().ok()).collect()
    };
    if inside.starts_with("local_size_x") {
        let sizes = numbers(inside);
        let size = |n: usize| sizes.get(n).copied().unwrap_or(1);
        *group = Some([size(0), size(1), size(2)]);
        return Ok(String::new());
    }
    let place = inside.split_once("binding = ").and_then(|(_, place)| numbers(place).first().copied());
    let place = place.context("no place")?;
    let name = rest.trim_end_matches(';').rsplit(' ').next().context("no name")?;
    if rest.contains("sampler2D ") {
        return Ok(format!(
            "Texture2D<float4> {name} : register(t{place}); SamplerState {name}_how : register(s{place});"
        ));
    }
    if rest.contains("image2D ") {
        ensure!(place < COUNTS || inside.contains("rgba8"), "too many results");
        let kind = if inside.contains("rgba8") { "unorm float4" } else { "float4" };
        return Ok(format!("RWTexture2D<{kind}> {name} : register(u{place});"));
    }
    // `buffer Found { uint left; uint top; };`: each name becomes a place in a list.
    let (_, names) = rest.split_once('{').filter(|(before, _)| before.contains("buffer ")).context("unknown")?;
    let names =
        names.split('}').next().unwrap_or_default().split(';').filter_map(|one| one.trim().strip_prefix("uint "));
    let names: String = (0..).zip(names).map(|(n, name)| format!("#define {name} counted[{n}]\n")).collect();
    Ok(format!("RWStructuredBuffer<uint> counted : register(u{COUNTS});\n{names}"))
}

/// Kinds of values that are made out of others with their name: `vec3(0.0)`.
const MADE: [&str; 15] = [
    "vec2", "vec3", "vec4", "ivec2", "ivec3", "ivec4", "uvec2", "uvec3", "V4", "float2", "float3", "float4", "int2",
    "uint2", "uint3",
];

/// Made out of only one other value it has another form there: `((vec3)(0.0))`.
fn casts(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut marks: Vec<(usize, &str)> = Vec::new();
    // For each bracket that is open: the name before it, if it is one of these, and whether it has only one value.
    let mut open: Vec<(Option<(usize, usize)>, bool)> = Vec::new();
    for (at, byte) in bytes.iter().enumerate() {
        match byte {
            b'(' => {
                let start =
                    bytes[..at].iter().rposition(|b| !b.is_ascii_alphanumeric() && *b != b'_').map_or(0, |n| n + 1);
                open.push((MADE.contains(&&text[start..at]).then_some((start, at)), true));
            }
            b',' => open.last_mut().into_iter().for_each(|last| last.1 = false),
            b')' => {
                if let Some((Some((start, end)), true)) = open.pop() {
                    marks.extend([(start, "(("), (end, ")"), (at + 1, ")")]);
                }
            }
            _ => {}
        }
    }
    marks.sort_by_key(|mark| mark.0);
    let (mut all, mut done) = (String::with_capacity(text.len() + marks.len() * 2), 0);
    for (at, mark) in marks {
        all += &text[done..at];
        all += mark;
        done = at;
    }
    all + &text[done..]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With a folder in `SHADERS_TO` they are written there, and a compiler can look at them (`packaging/shaders.sh`).
    #[test]
    fn every_shader_is_understood() {
        let folder = std::env::var_os("SHADERS_TO");
        for (name, shader) in crate::shaders().unwrap() {
            for word in ["layout(", "uniform ", "[isize"] {
                assert!(!shader.text.contains(word), "{name} still has {word}");
            }
            if let Some(folder) = &folder {
                let kind = match shader.runs {
                    Runs::Corners => "vert",
                    Runs::Dots => "frag",
                    Runs::Groups => "comp",
                };
                let file = std::path::Path::new(folder).join(format!("{}.{kind}.hlsl", name.replace(' ', "-")));
                std::fs::write(file, shader.text).unwrap();
            }
        }
    }

    #[test]
    fn one_value_becomes_a_cast() {
        assert_eq!(casts("a = vec3(0.0) + vec3(1.0, 2.0, 3.0);"), "a = ((vec3)(0.0)) + vec3(1.0, 2.0, 3.0);");
        assert_eq!(casts("vec2(f(a, b))"), "((vec2)(f(a, b)))");
        assert_eq!(casts("vec4(vec3(grey(c)), 1.0)"), "vec4(((vec3)(grey(c))), 1.0)");
        assert_eq!(casts("vec4(vec4(x))"), "((vec4)(((vec4)(x))))");
        assert_eq!(casts("#define L0(x, y) V4(O(T0, x, y))"), "#define L0(x, y) ((V4)(O(T0, x, y)))");
        assert_eq!(casts("vec2 at() { return my_vec2(x); }"), "vec2 at() { return my_vec2(x); }");
        assert_eq!(casts("a) (b"), "a) (b", "nothing breaks it");
    }

    #[test]
    fn a_shader_for_dots() {
        let shader = of("uniform ivec4 place;\nuniform bool flip;\nlayout(binding = 1) uniform sampler2D edges;\n\
                         out vec4 colour;\nvoid main() { colour = texture(edges, vec2(0.5)); }")
        .unwrap();
        assert_eq!(shader.values, ["place", "flip"]);
        for part in [
            "cbuffer Values : register(b0) {\nivec4 place : packoffset(c0);\nbool flip : packoffset(c1);\n};",
            "Texture2D<float4> edges : register(t1); SamplerState edges_how : register(s1);",
            "void main() { colour = texture(edges, ((vec2)(0.5))); }",
            ": SV_Target {",
        ] {
            assert!(shader.text.contains(part), "{part} is missing in\n{}", shader.text);
        }
        assert!(!shader.text.contains("out vec4") && !shader.text.contains("uniform "));
    }

    #[test]
    fn a_shader_for_groups() {
        let shader = of("#define DOWN true\nlayout(local_size_x = 8, local_size_y = 4) in;\n\
                         layout(binding = 0, rgba16f) writeonly uniform image2D result;\n\
                         layout(std430, binding = 0) buffer Found { uint busy; uint wrong; };\n\
                         const vec3 GREY = vec3(0.2, 0.7, 0.1);\nshared uint low, high;\n\
                         #define float2 vec2\n#define mul(a, b) ((b) * (a))\nvoid main() { atomicAdd(busy, 1u); }")
        .unwrap();
        assert!(shader.values.is_empty() && !shader.text.contains("cbuffer"));
        for part in [
            "#define DOWN true\n",
            "[numthreads(8, 4, 1)]\nvoid run(",
            "#define gl_WorkGroupSize uint3(8, 4, 1)",
            "RWTexture2D<float4> result : register(u0);",
            "RWStructuredBuffer<uint> counted : register(u7);\n#define busy counted[0]\n#define wrong counted[1]\n",
            "static const vec3 GREY = ",
            "groupshared uint low, high;",
        ] {
            assert!(shader.text.contains(part), "{part} is missing in\n{}", shader.text);
        }
        assert!(!shader.text.contains("#define float2") && !shader.text.contains("#define mul"));
    }

    #[test]
    fn a_strange_line_is_an_error() {
        assert!(of("layout(binding = 0) uniform WHAT it;\nvoid main() {}").is_err());
        assert!(of("layout(something) in;\nvoid main() {}").is_err());
        assert!(of("layout(").is_err());
    }
}

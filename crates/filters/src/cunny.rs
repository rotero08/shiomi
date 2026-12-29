//! Reads the model files of CuNNy (GPL-3.0-or-later). They are written in HLSL for Magpie. We keep them unchanged and
//! turn their few kinds of lines into GLSL while loading.
use anyhow::{Context, Result, ensure};

use crate::{
    gpu::Kind,
    network::{Between, Pass, Recipe},
};

const HEAD: &str = "layout(local_size_x = 64) in;
uniform ivec2 in_size;
uniform ivec2 first;
#define float2 vec2
#define float3 vec3
#define float4 vec4
#define uint2 uvec2
#define uint3 uvec3
#define int2 ivec2
#define min16float float
#define min16float3 vec3
#define min16float3x4 mat3x4
#define V4 vec4
#define M4 mat4
#define mul(a, b) ((b) * (a))
#define saturate(x) clamp(x, 0.0, 1.0)
#define O(t, x, y) textureLod(t, pos + vec2(x, y) * pt, 0.0)
vec2 GetInputPt() { return 1.0 / vec2(in_size); }
uvec2 GetInputSize() { return uvec2(in_size); }
uvec2 GetOutputSize() { return uvec2(in_size * 2); }
vec2 GetOutputPt() { return 0.5 / vec2(in_size); }
uvec2 Rmp8x8(uint i) { return uvec2(i & 7u, i >> 3u); }
const mat3 RY = mat3(0.299, 0.587, 0.114, -0.169, -0.331, 0.5, 0.5, -0.419, -0.081);
const mat3 YR = mat3(1, -0.00093, 1.401687, 1, -0.3437, -0.71417, 1, 1.77216, 0.00099);
";

pub fn recipe(file: &str) -> Result<Recipe> {
    let mut passes = Vec::new();
    for part in file.split("//!PASS ").skip(1) {
        passes.push(pass(part).with_context(|| format!("part {}", passes.len() + 1))?);
    }
    let count = passes.iter().flat_map(|p| p.ins.iter().chain(&p.outs)).copied().max().unwrap_or(0);
    let times = |n: usize| if n == 1 { (2, 2) } else { (1, 1) };
    let between = (1..=count).map(|n| Between { times: times(n), kind: Kind::Colour }).collect();
    Ok(Recipe { passes, between })
}

fn pass(part: &str) -> Result<Pass> {
    let value = |name: &str| {
        let line = part.lines().find_map(|line| line.strip_prefix(name)).with_context(|| format!("no {name}"))?;
        anyhow::Ok(line.trim())
    };
    let names = |list: &str| list.split(',').map(|name| name.trim().to_owned()).collect::<Vec<_>>();
    let (ins, outs) = (names(value("//!IN ")?), names(value("//!OUT ")?));
    let block: i32 = value("//!BLOCK_SIZE ")?.parse()?;
    ensure!((1..=64).contains(&block) && ins.len() <= 16 && outs.len() <= 8, "strange numbers");
    let mut code = String::from(HEAD);
    for (n, name) in ins.iter().enumerate() {
        code += &format!("layout(binding = {n}) uniform sampler2D {name};\n");
    }
    for (n, name) in outs.iter().enumerate() {
        code += &format!("layout(binding = {n}, rgba8) writeonly uniform image2D o_{name};\n");
    }
    for line in part.lines().skip(1).filter(|line| !line.starts_with("//!")) {
        code += &translate(line, &outs, block);
        code.push('\n');
    }
    let numbers = |names: &[String]| names.iter().map(|name| number(name)).collect::<Result<Vec<_>>>();
    let (ins, outs) = (numbers(&ins)?, numbers(&outs)?);
    Ok(Pass { code, ins, outs, block: (block, block) })
}

fn number(name: &str) -> Result<usize> {
    match name {
        "INPUT" => Ok(0),
        "OUTPUT" => Ok(1),
        other => {
            let n = other.strip_prefix('T').and_then(|n| n.parse::<usize>().ok()).filter(|n| *n < 64);
            Ok(2 + n.with_context(|| format!("unknown picture {other}"))?)
        }
    }
}

fn translate(line: &str, outs: &[String], block: i32) -> String {
    let text = line.trim();
    if text.starts_with("static const float3x3 RY") {
        return String::new();
    }
    if text.starts_with("void Pass") {
        return format!(
            "void main() {{ uvec2 blockStart = (gl_WorkGroupID.xy + uvec2(first)) * {block}u; \
             uvec3 tid = uvec3(gl_LocalInvocationIndex);"
        );
    }
    // T0[gxy] = r0;
    let store = outs.iter().find_map(|name| {
        let (at, what) = text.strip_prefix(&format!("{name}["))?.split_once("] = ")?;
        Some(format!(
            "imageStore(o_{name}, ivec2({}), {});",
            at.replace("gxy", "ivec2(gxy)"),
            what.trim_end_matches(';')
        ))
    });
    let line = store.unwrap_or_else(|| line.to_owned());
    let line = if text.starts_with("V4 r0") { line.replace("= 0.0", "= V4(0.0)") } else { line };
    line.replace("((gxy >> 1) + 0.5)", "(vec2(gxy >> 1u) + 0.5)")
        .replace("(gxy + 0.5)", "(vec2(gxy) + 0.5)")
        .replace("INPUT.SampleLevel(SL, ", "textureLod(INPUT, ")
        .replace("* opt, 0)", "* opt, 0.0)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_become_glsl() {
        let outs = ["T0".to_owned(), "OUTPUT".to_owned()];
        assert_eq!(translate("\tT0[gxy] = r0;", &outs, 8), "imageStore(o_T0, ivec2(ivec2(gxy)), r0);");
        assert_eq!(translate("V4 r0 = 0.0, r1 = 0.0;", &outs, 8), "V4 r0 = V4(0.0), r1 = V4(0.0);");
        assert_eq!(translate("float2 pos = (gxy + 0.5) * pt;", &outs, 8), "float2 pos = (vec2(gxy) + 0.5) * pt;");
    }

    #[test]
    fn a_broken_file_is_an_error_and_no_crash() {
        assert!(recipe("//!PASS 1\n//!IN INPUT\n//!OUT T0\n//!BLOCK_SIZE x").is_err());
        assert!(recipe("//!PASS 1\n//!IN WHAT\n//!OUT T0\n//!BLOCK_SIZE 8\nvoid Pass1() {}").is_err());
        assert!(recipe("").unwrap().passes.is_empty());
    }
}

//! Reads the model files of ArtCNN (MIT). They are written for the player mpv and only draw brightness. The colours
//! come from the game's own picture.
use std::collections::HashMap;

use anyhow::{Context, Result, ensure};

use crate::{
    gpu::Kind,
    network::{Between, Pass, Recipe},
};

const HEAD: &str = "uniform ivec2 in_size;
uniform ivec2 first;
#define V4 vec4
#define M4 mat4
#define F float
#define WORK (gl_WorkGroupID + uvec3(first, 0))
#define GLOBAL (WORK * gl_WorkGroupSize + gl_LocalInvocationID)
const vec3 GREY = vec3(0.2126, 0.7152, 0.0722);
// Outside of the picture everything is zero. The model learned it that way.
bool inside(ivec2 p, ivec2 size) { return all(greaterThanEqual(p, ivec2(0))) && all(lessThan(p, size)); }
vec4 tap(sampler2D t, ivec2 p) { return inside(p, textureSize(t, 0)) ? texelFetch(t, p, 0) : vec4(0.0); }
vec4 grey(sampler2D t, ivec2 p) { return vec4(dot(tap(t, p).rgb, GREY)); }
";

/// Puts the new brightness and the old colours together. Four new dots lie in the four values of one dot of `drawn`.
const JOIN: &str = "layout(local_size_x = 8, local_size_y = 8) in;
layout(binding = 0) uniform sampler2D INPUT;
layout(binding = 1) uniform sampler2D drawn;
layout(binding = 0, rgba8) writeonly uniform image2D out_image;
// Shares of the four nearest dots in one direction, for a new dot a quarter before or after the middle of an old one.
const vec4 SHARES = vec4(-0.0703125, 0.8671875, 0.2265625, -0.0234375);
vec3 spread(ivec2 p) {
    ivec2 way = (p & 1) * 2 - 1;
    vec3 sum = vec3(0.0);
    for (int y = 0; y < 4; y++) for (int x = 0; x < 4; x++) {
        ivec2 from = clamp((p >> 1) + way * (ivec2(x, y) - 1), ivec2(0), in_size - 1);
        sum += texelFetch(INPUT, from, 0).rgb * SHARES[x] * SHARES[y];
    }
    return sum;
}
void main() {
    ivec2 p = ivec2(GLOBAL.xy);
    if (!inside(p, in_size * 2)) return;
    ivec2 part = p & 1;
    float bright = clamp(texelFetch(drawn, p >> 1, 0)[part.y * 2 + part.x], 0.0, 1.0);
    vec3 old = spread(p);
    imageStore(out_image, p, vec4(clamp(old + bright - dot(old, GREY), 0.0, 1.0), 1.0));
}";

pub fn recipe(file: &str) -> Result<Recipe> {
    let mut passes = Vec::new();
    let mut between = vec![Between { times: (2, 2), kind: Kind::Colour }];
    let mut names = HashMap::from([("LUMA".to_owned(), 0)]);
    for part in file.split("//!DESC ").skip(1).filter(|part| part.contains("//!SAVE ")) {
        passes.push(pass(part, &mut names, &mut between).with_context(|| format!("part {}", passes.len() + 1))?);
    }
    let drawn = between.len();
    ensure!(drawn > 1, "no part writes anything");
    let code = format!("{HEAD}{JOIN}");
    passes.push(Pass { code, ins: vec![0, drawn], outs: vec![1], block: (8, 8) });
    Ok(Recipe { passes, between })
}

fn pass(part: &str, names: &mut HashMap<String, usize>, between: &mut Vec<Between>) -> Result<Pass> {
    let value =
        |name: &str| part.lines().find_map(|line| line.strip_prefix(name)).with_context(|| format!("no {name}"));
    let numbers: Vec<i32> = value("//!COMPUTE ")?.split_whitespace().map(str::parse).collect::<Result<_, _>>()?;
    let [block_w, block_h, group_w, group_h] = numbers[..] else { anyhow::bail!("four numbers after COMPUTE") };
    ensure!(numbers.iter().all(|n| (1..=256).contains(n)), "strange numbers");
    let times = |line: &str| match value(line)?.split_whitespace().collect::<Vec<_>>()[..] {
        ["LUMA.w" | "LUMA.h", "1.0", "*"] => Ok(1),
        ["LUMA.w" | "LUMA.h", "2.0", "*"] => Ok(2),
        ["LUMA.w" | "LUMA.h", "4.0", "*"] => Ok(4),
        _ => anyhow::bail!("unknown size after {line}"),
    };
    let times = (times("//!WIDTH ")?, times("//!HEIGHT ")?);
    let binds: Vec<&str> = part.lines().filter_map(|line| line.strip_prefix("//!BIND ")).map(str::trim).collect();
    let ins = binds.iter().map(|name| names.get(*name).copied().with_context(|| format!("unknown picture {name}")));
    let ins = ins.collect::<Result<Vec<_>>>()?;
    let mut code = format!("layout(local_size_x = {group_w}, local_size_y = {group_h}) in;\n{HEAD}");
    for (n, name) in binds.iter().enumerate() {
        code += &format!("layout(binding = {n}) uniform sampler2D {name}_raw;\n#define {name}_mul 1.0\n");
    }
    code += "layout(binding = 0, rgba16f) writeonly uniform image2D out_image;\n";
    let body = part.split_once("#endif").context("no text")?.1;
    // The dots of a group and one more on each side. Direct3D wants to see plain numbers there.
    let room = format!("[{}][{}];", group_h + 2, group_w + 2);
    for line in body.lines().take_while(|line| !line.starts_with("//!")) {
        code += &translate(line).replace("[isize.y][isize.x];", &room);
        code.push('\n');
    }
    between.push(Between { times, kind: Kind::Half });
    names.insert(value("//!SAVE ")?.trim().to_owned(), between.len());
    Ok(Pass { code, ins, outs: vec![between.len()], block: (block_w, block_h) })
}

/// OpenGL ES never turns a whole number into another kind by itself, and `const` is only for things known before.
fn translate(line: &str) -> String {
    let text = line.trim_start();
    let line = if line.starts_with(char::is_whitespace) && text.starts_with("const ") {
        text.trim_start_matches("const ")
    } else {
        line
    };
    line.replace("void hook()", "void main()")
        .replace("uvec2 local_xy = gl_LocalInvocationID.xy", "ivec2 local_xy = ivec2(gl_LocalInvocationID.xy)")
        .replace("(uint ", "(int ")
        .replace("gl_WorkGroupID", "WORK")
        .replace("gl_GlobalInvocationID", "GLOBAL")
        .replace("texelFetch(LUMA_raw, ", "grey(LUMA_raw, ")
        .replace("texelFetch(", "tap(")
        .replace(", 0).x", ").x")
        .replace("), 0)", "))")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_become_strict_glsl() {
        assert_eq!(translate("    const F a = inp[0][local_xy.y + 0];"), "F a = inp[0][local_xy.y + 0];");
        assert_eq!(translate("const ivec2 ksize = ivec2(3, 3);"), "const ivec2 ksize = ivec2(3, 3);");
        let from = "inp[0][y][x] = F(LUMA_mul * texelFetch(LUMA_raw, input_base + ivec2(0, 0), 0).x);";
        assert_eq!(translate(from), "inp[0][y][x] = F(LUMA_mul * grey(LUMA_raw, input_base + ivec2(0, 0)).x);");
    }

    #[test]
    fn a_broken_file_is_an_error_and_no_crash() {
        assert!(recipe("").is_err());
        assert!(recipe("//!DESC a\n//!SAVE b\n//!COMPUTE 1 2").is_err());
    }
}

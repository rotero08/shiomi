//! The files of the trained models are long rows of sums, up to 576 in one shader, each with its own numbers. NVIDIA's
//! and AMD's compilers make good programs out of them (`chain.rs`). Intel's compiler does not: it works for a minute or
//! never ends, and most numbers find no place in the registers of the card. So there the same sums are written as short
//! loops, in the same order, and the numbers stand in a table. Loops everywhere would be wrong: on NVIDIA they are up
//! to seven times slower.
use std::collections::HashMap;

use crate::chain::{Sum, sum};

/// Every input picture is looked at in so many places: three by three dots.
const PLACES: usize = 9;

/// The same shader with loops, and its table: all numbers, and at the end how often each loop runs. If the compiler
/// knew that before, it would write all rounds one after the other again.
/// None: there are no sums in it, or they do not have this simple form.
pub fn of(code: &str) -> Option<(String, Vec<f32>)> {
    let sums = Sums::read(code)?;
    let long = sums.numbers.values().next()?.len();
    let (numbers, input) = match long {
        16 => ("mat4", "vec4"),
        12 => ("mat3x4", "vec3"),
        4 => ("vec4", "float"),
        _ => return None,
    };
    let count = sums.results.len();
    let (mut loops, mut table) = (String::new(), Vec::new());
    for (n, nine) in sums.inputs.chunks(PLACES).enumerate() {
        let first = n * PLACES * count;
        let from = places(nine)?;
        loops += &format!("for (int i = 0; i < rounds; i++) {{\n{input} v = {from};\nint n = {first} + i * {count};\n");
        for (k, result) in sums.results.iter().enumerate() {
            loops += &format!("{result} += W[n + {k}] * v;\n");
        }
        loops += "}\n";
    }
    for at in (0..sums.inputs.len()).flat_map(|input| (0..count).map(move |result| (input, result))) {
        table.extend(sums.numbers.get(&at).filter(|numbers| numbers.len() == long)?);
    }
    let head =
        format!("layout(std140, binding = 0) uniform Weights {{ {numbers} W[{}]; int rounds; }};", table.len() / long);
    table.push(f32::from_bits(PLACES as u32));
    // The first line says how big a group is. It has to stay the first one.
    let (group, before) = sums.before.split_once('\n')?;
    Some((format!("{group}\n{head}\n{before}{loops}{}", sums.after), table))
}

/// All sums of one shader.
#[derive(Default)]
struct Sums {
    /// The text before and after them.
    before: String,
    after: String,
    /// Where each input comes from, in the order of the file.
    inputs: Vec<String>,
    results: Vec<String>,
    /// By the places in the two lists.
    numbers: HashMap<(usize, usize), Vec<f32>>,
}

impl Sums {
    fn read(code: &str) -> Option<Self> {
        let mut sums = Self::default();
        // Which input a variable holds right now. The files use the same few names again and again.
        let mut now = HashMap::new();
        for line in code.lines() {
            let parts = line.split(';').map(str::trim).filter(|part| !part.is_empty());
            let fetches = parts.map(fetch).collect::<Option<Vec<_>>>().unwrap_or_default();
            let sum = sum(line).map(|sum| Some((sum.result, sum.input, list(&sum)?)));
            if fetches.is_empty() && sum.is_none() {
                let text = if sums.inputs.is_empty() { &mut sums.before } else { &mut sums.after };
                *text += line;
                text.push('\n');
                continue;
            }
            // Something else stands between the sums, so they can't be moved together.
            if !sums.after.trim().is_empty() {
                return None;
            }
            for (name, from) in fetches {
                now.insert(name, sums.inputs.len());
                sums.inputs.push(from.to_owned());
            }
            if let Some(sum) = sum {
                let (result, input, numbers) = sum?;
                let known = sums.results.iter().position(|name| name == result);
                let result = known.unwrap_or_else(|| {
                    sums.results.push(result.to_owned());
                    sums.results.len() - 1
                });
                sums.numbers.insert((*now.get(input)?, result), numbers);
            }
        }
        (!sums.inputs.is_empty() && sums.inputs.len().is_multiple_of(PLACES)).then_some(sums)
    }
}

/// `s0_0_0 = L0(-1.0, -1.0)` or `V4 inp_0_0_0 = inp[0][local_xy.y + 0][local_xy.x + 0]`: a variable, and where its
/// value comes from.
fn fetch(text: &str) -> Option<(&str, &str)> {
    let (name, from) = text.split_once(" = ")?;
    let picture = from.strip_prefix('L').is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    (picture || from.starts_with("inp[")).then_some((name.rsplit(' ').next()?, from))
}

fn list(sum: &Sum) -> Option<Vec<f32>> {
    let (_, inside) = sum.numbers.strip_suffix(')')?.split_once('(')?;
    inside.split(',').map(|number| number.trim().parse().ok()).collect()
}

/// One text for all nine places, with the round `i` in it.
fn places(nine: &[String]) -> Option<String> {
    let same = |text: &dyn Fn(usize, usize) -> String| (0..PLACES).all(|i| nine.get(i) == Some(&text(i % 3, i / 3)));
    let first = nine.first()?;
    if let Some((name, _)) = first.split_once('(') {
        let place = |at: usize| ["-1.0", "0.0", "1.0"][at];
        return same(&|x, y| format!("{name}({}, {})", place(x), place(y)))
            .then(|| format!("{name}(float(i % 3 - 1), float(i / 3 - 1))"));
    }
    let (name, _) = first.split_once("][")?;
    same(&|x, y| format!("{name}][local_xy.y + {y}][local_xy.x + {x}]"))
        .then(|| format!("{name}][local_xy.y + i / 3][local_xy.x + i % 3]"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small shader in the form of CuNNy. Each number says what it belongs to: picture, place and result.
    fn small() -> String {
        let mut code = String::from("layout(local_size_x = 64) in;\nvoid main() {\n\tV4 r0 = V4(0.5), r1 = V4(0.5);\n");
        for picture in 0..2 {
            for place in 0..9 {
                let at = |n: i32| format!("{:.1}", (n - 1) as f32);
                code += &format!("\ts0_{place} = L{picture}({}, {});\n", at(place % 3), at(place / 3));
                for result in 0..2 {
                    let numbers = vec![format!("{picture}{place}{result}.0"); 16].join(", ");
                    code += &format!("\tr{result} += mul(s0_{place}, M4({numbers}));\n");
                }
            }
        }
        code + "\tr0 += V4(1.0, 2.0, 3.0, 4.0);\n\tT0[gxy] = r0;\n}\n"
    }

    #[test]
    fn sums_become_loops_with_a_table() {
        let (code, table) = of(&small()).unwrap();
        assert!(
            code.starts_with(
                "layout(local_size_x = 64) in;\nlayout(std140, binding = 0) uniform Weights { mat4 W[36];"
            )
        );
        assert_eq!(code.matches("for (").count(), 2);
        assert!(
            code.contains("vec4 v = L1(float(i % 3 - 1), float(i / 3 - 1));\nint n = 18 + i * 2;\nr0 += W[n + 0] * v;")
        );
        assert!(code.ends_with("}\n\tr0 += V4(1.0, 2.0, 3.0, 4.0);\n\tT0[gxy] = r0;\n}\n"), "the rest stays");
        // Picture 1, place 4, result 1.
        assert_eq!(table[(18 + 4 * 2 + 1) * 16], 141.0);
        assert_eq!((table.len(), table[36 * 16].to_bits()), (36 * 16 + 1, 9));
    }

    #[test]
    fn other_forms_stay_as_they_are() {
        assert_eq!(of("layout(local_size_x = 8) in;\nvoid main() {}"), None);
        assert_eq!(of(&small().replace("L1(0.0, 0.0)", "L1(2.0, 0.0)")), None, "a strange place");
        assert_eq!(
            of(&small().replace("\ts0_8 = L0", "\tr0 = max(r0, V4(0.0));\n\ts0_8 = L0")),
            None,
            "work between the sums"
        );
        assert_eq!(of(&small().replacen("\tr1 += mul", "\t// r1 += mul", 1)), None, "one sum is missing");
    }

    #[test]
    fn lines_are_understood() {
        let numbers = "V4(1, -2e-1, 3, 4)";
        let known = Sum { result: "result0", input: "inp_0_1_0", numbers };
        assert_eq!(sum("    result0 += V4(1, -2e-1, 3, 4) * inp_0_1_0;"), Some(known));
        let known = Sum { result: "r2", input: "s0_0_0", numbers };
        assert_eq!(sum("\tr2 += mul(s0_0_0, V4(1, -2e-1, 3, 4));"), Some(known));
        assert_eq!(list(&sum(&format!("r2 += {numbers} * a;")).unwrap()), Some(vec![1.0, -0.2, 3.0, 4.0]));
        assert_eq!(sum("\tr0 += V4(1, 2, 3, 4);"), None, "it belongs to no input");
        assert_eq!(
            fetch("V4 inp_0_1_0 = inp[0][local_xy.y + 0][local_xy.x + 1]").map(|(name, _)| name),
            Some("inp_0_1_0")
        );
        assert_eq!(fetch("inp[0][y][x] = V4(1.0)"), None);
        assert_eq!(fetch("float2 pt = float2(GetInputPt())"), None);
    }
}

//! The trained models are long rows of sums. As they stand in the files, NVIDIA's compiler works out one whole product
//! after the other and adds it afterwards. Written as small steps that multiply and add at once, the same sums take
//! between a tenth and more than a half less time (`docs/FINDINGS.md`, part 12). AMD's compiler writes them like this by
//! itself.

/// The small steps for one input. The numbers in brackets are the rows of the trained numbers.
const STEPS: &str = "
vec4 mul_add(vec4 v, mat4 m, vec4 sum) {
    sum += v.x * m[0]; sum += v.y * m[1]; sum += v.z * m[2]; return sum + v.w * m[3];
}
vec4 mul_add(vec3 v, mat3x4 m, vec4 sum) { sum += v.x * m[0]; sum += v.y * m[1]; return sum + v.z * m[2]; }
";

/// The same shader with these steps in place of whole products.
pub fn of(code: &str) -> String {
    let mut all = String::with_capacity(code.len() * 9 / 8);
    for (n, line) in code.lines().enumerate() {
        match sum(line).filter(|sum| sum.numbers.starts_with('M')) {
            Some(Sum { result, input, numbers }) => {
                all += &format!("{result} = mul_add({input}, {numbers}, {result});");
            }
            None => all += line,
        }
        all.push('\n');
        // The first line says how big a group is. It has to stay the first one.
        if n == 0 {
            all += STEPS;
        }
    }
    all
}

/// `r0 += mul(s0_0_0, M4(…));` or `result0 += M4(…) * inp_0_0_0;`
#[derive(Debug, PartialEq)]
pub struct Sum<'a> {
    pub result: &'a str,
    pub input: &'a str,
    /// The trained numbers as they stand in the file: `M4(…)`.
    pub numbers: &'a str,
}

pub fn sum(line: &str) -> Option<Sum<'_>> {
    let (result, sum) = line.trim().strip_suffix(';')?.split_once(" += ")?;
    let (input, numbers) = match sum.strip_prefix("mul(") {
        Some(inside) => inside.strip_suffix(')')?.split_once(", ")?,
        None => sum.rsplit_once(" * ").map(|(numbers, input)| (input, numbers))?,
    };
    numbers.ends_with(')').then_some(Sum { result, input, numbers })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_products_become_steps() {
        let code = of("layout(local_size_x = 64) in;\n\
                       \tr0 += mul(s0_0_0, M4(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16));\n\
                       result1 += M4(1, 2, 3, 4) * inp_0_1_0;\n\
                       \tr1 += V4(1, 2, 3, 4) * s0_0_0;\n\
                       \tr0 += V4(1, 2, 3, 4);\n");
        let lines: Vec<&str> = code.lines().collect();
        assert_eq!(lines[0], "layout(local_size_x = 64) in;");
        assert!(code.contains(STEPS));
        assert_eq!(
            lines[lines.len() - 4..],
            [
                "r0 = mul_add(s0_0_0, M4(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16), r0);",
                "result1 = mul_add(inp_0_1_0, M4(1, 2, 3, 4), result1);",
                "\tr1 += V4(1, 2, 3, 4) * s0_0_0;",
                "\tr0 += V4(1, 2, 3, 4);",
            ],
            "sums with one number for each value are such steps already"
        );
    }
}

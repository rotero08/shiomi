//! The picture of a game's pointer, and how it gets bigger. Both desktops want the colours in the same order.

/// The picture of a game's pointer, with colours as the desktop wants them.
#[derive(Clone, Debug, PartialEq)]
pub struct Dots {
    pub w: i32,
    pub h: i32,
    pub hot: (i32, i32),
    pub dots: Vec<[u8; 4]>,
}

/// The desktop's pictures have blue first, and colours that are already mixed with the see-through part.
pub fn to_shared([r, g, b, a]: [u8; 4]) -> [u8; 4] {
    let mixed = |colour: u8| ((u16::from(colour) * u16::from(a) + 127) / 255) as u8;
    [mixed(b), mixed(g), mixed(r), a]
}

impl Dots {
    /// Another size, with hard or soft edges.
    pub fn scaled(&self, (w, h): (i32, i32), smooth: bool) -> Vec<[u8; 4]> {
        let (w, h) = (w.max(1), h.max(1));
        if (w, h) == (self.w, self.h) {
            return self.dots.clone();
        }
        let at = |x: i32, y: i32| self.dots[(y.clamp(0, self.h - 1) * self.w + x.clamp(0, self.w - 1)) as usize];
        let (step_x, step_y) = (self.w as f32 / w as f32, self.h as f32 / h as f32);
        let mut dots = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                let (from_x, from_y) = ((x as f32 + 0.5) * step_x, (y as f32 + 0.5) * step_y);
                if !smooth {
                    dots.push(at(from_x as i32, from_y as i32));
                    continue;
                }
                let (left, top) = ((from_x - 0.5).floor(), (from_y - 0.5).floor());
                let (part_x, part_y) = (from_x - 0.5 - left, from_y - 0.5 - top);
                let (left, top) = (left as i32, top as i32);
                let four = [at(left, top), at(left + 1, top), at(left, top + 1), at(left + 1, top + 1)];
                dots.push(std::array::from_fn(|n| {
                    let [a, b, c, d] = four.map(|dot| f32::from(dot[n]));
                    let (above, below) = (a + (b - a) * part_x, c + (d - c) * part_x);
                    (above + (below - above) * part_y).round() as u8
                }));
            }
        }
        dots
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_mixed_for_the_desktop() {
        assert_eq!(to_shared([255, 128, 0, 255]), [0, 128, 255, 255]);
        assert_eq!(to_shared([255, 128, 0, 0]), [0, 0, 0, 0]);
        assert_eq!(to_shared([200, 100, 50, 128]), [25, 50, 100, 128]);
    }

    #[test]
    fn pointers_grow_with_hard_or_soft_edges() {
        let black_white = Dots { w: 2, h: 1, hot: (0, 0), dots: vec![[0; 4], [255; 4]] };
        let hard = black_white.scaled((4, 2), false);
        assert_eq!(hard, [[0; 4], [0; 4], [255; 4], [255; 4], [0; 4], [0; 4], [255; 4], [255; 4]]);
        let soft = black_white.scaled((4, 1), true);
        assert_eq!(soft, [[0; 4], [64; 4], [191; 4], [255; 4]]);
        assert_eq!(black_white.scaled((2, 1), true), black_white.dots);
    }
}

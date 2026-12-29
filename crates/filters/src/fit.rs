//! Numbers for the clear scaling (Lanczos). They depend only on the two sizes, so they are calculated once.

/// How far it looks, in dots.
const REACH: f64 = 3.0;

pub struct Weights {
    /// Dots that are read for every new one.
    pub count: i32,
    /// Row by row: first the number of the first dot to read, then `count` rows with the share of each dot.
    pub values: Vec<f32>,
}

pub fn weights(from: i32, to: i32) -> Weights {
    let ratio = f64::from(from) / f64::from(to);
    // Wider when the picture gets smaller, so that no line falls between two dots.
    let wide = ratio.max(1.0);
    let count = (2.0 * REACH * wide).ceil() as i32;
    let long = to as usize;
    let mut values = vec![0.0; long * (count as usize + 1)];
    for me in 0..long {
        let middle = (me as f64 + 0.5) * ratio;
        let first = (middle - REACH * wide - 0.5).floor() + 1.0;
        let shares: Vec<f64> = (0..count).map(|i| lanczos((first + f64::from(i) + 0.5 - middle) / wide)).collect();
        let all: f64 = shares.iter().sum();
        values[me] = first as f32;
        for (i, share) in shares.iter().enumerate() {
            values[(i + 1) * long + me] = (share / all) as f32;
        }
    }
    Weights { count, values }
}

fn lanczos(x: f64) -> f64 {
    let sinc =
        |x: f64| if x.abs() < 1e-9 { 1.0 } else { (x * std::f64::consts::PI).sin() / (x * std::f64::consts::PI) };
    if x.abs() < REACH { sinc(x) * sinc(x / REACH) } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_always_add_up_to_one() {
        for (from, to) in [(1280, 1920), (2560, 1920), (739, 1080), (5000, 7), (1, 1000)] {
            let w = weights(from, to);
            for me in 0..to as usize {
                let sum: f32 = (1..=w.count as usize).map(|row| w.values[row * to as usize + me]).sum();
                assert!((sum - 1.0).abs() < 1e-4, "{from} to {to}, dot {me}: {sum}");
            }
        }
    }

    #[test]
    fn the_same_size_changes_nothing() {
        let w = weights(100, 100);
        for me in 0..100 {
            let first = w.values[me];
            let own = (me as f32 - first) as usize;
            assert!((w.values[(own + 1) * 100 + me] - 1.0).abs() < 1e-6);
        }
    }
}

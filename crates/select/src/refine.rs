//! Fits a rough outline to the picture's own edges: the colour guided filter of He, Sun & Tang ("Guided Image
//! Filtering", IEEE TPAMI 35, 2013). In each window the outline is written as a linear function of the colour, so it
//! turns where the colour turns, and stays soft where hair or leaves mix with what is behind them.

use rayon::prelude::*;

/// `rough` (0..1, `w` × `h`) fitted to the picture `guide` (three planes of 0..1) in windows of `2 radius + 1` pixels.
/// `smooth` is the colour variance that counts as flat.
pub fn guided(rough: &[f32], guide: &[Vec<f32>; 3], (w, h): (usize, usize), radius: usize, smooth: f32) -> Vec<f32> {
    let mean = |v: Vec<f32>| box_mean(&v, w, h, radius);
    let times = |a: &[f32], b: &[f32]| -> Vec<f32> { a.par_iter().zip(b).map(|(a, b)| a * b).collect() };
    let [r, g, b] = guide;
    let mean_p = mean(rough.to_vec());
    let means: Vec<Vec<f32>> = [r, g, b].into_par_iter().map(|c| mean(c.clone())).collect();
    let cross: Vec<Vec<f32>> = [r, g, b].into_par_iter().map(|c| mean(times(c, rough))).collect();
    let pairs = [(0, 0), (0, 1), (0, 2), (1, 1), (1, 2), (2, 2)];
    let squares: Vec<Vec<f32>> = pairs.into_par_iter().map(|(i, j)| mean(times(&guide[i], &guide[j]))).collect();
    // per window: the slope along each colour and the offset
    let fit: Vec<[f32; 4]> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let m = [means[0][i], means[1][i], means[2][i]];
            let c = [0, 1, 2].map(|k| cross[k][i] - m[k] * mean_p[i]);
            let s = |k: usize, a: usize, b: usize| squares[k][i] - m[a] * m[b] + if a == b { smooth } else { 0.0 };
            let (rr, rg, rb, gg, gb, bb) = (s(0, 0, 0), s(1, 0, 1), s(2, 0, 2), s(3, 1, 1), s(4, 1, 2), s(5, 2, 2));
            let (i0, i1, i2) = (gg * bb - gb * gb, gb * rb - rg * bb, rg * gb - gg * rb);
            let det = rr * i0 + rg * i1 + rb * i2;
            if det.abs() < 1e-18 {
                return [0.0, 0.0, 0.0, mean_p[i]];
            }
            let (i3, i4, i5) = (rr * bb - rb * rb, rg * rb - rr * gb, rr * gg - rg * rg);
            let a = [(i0 * c[0] + i1 * c[1] + i2 * c[2]) / det, (i1 * c[0] + i3 * c[1] + i4 * c[2]) / det, (i2 * c[0] + i4 * c[1] + i5 * c[2]) / det];
            [a[0], a[1], a[2], mean_p[i] - a[0] * m[0] - a[1] * m[1] - a[2] * m[2]]
        })
        .collect();
    let fit: Vec<Vec<f32>> = (0..4).into_par_iter().map(|k| mean(fit.iter().map(|f| f[k]).collect())).collect();
    (0..w * h).into_par_iter().map(|i| (fit[0][i] * r[i] + fit[1][i] * g[i] + fit[2][i] * b[i] + fit[3][i]).clamp(0.0, 1.0)).collect()
}

/// The mean over a square window, cut off at the picture's border.
fn box_mean(v: &[f32], w: usize, h: usize, radius: usize) -> Vec<f32> {
    let rows = |v: &[f32], w: usize| -> Vec<f32> {
        let mut out = vec![0.0; v.len()];
        out.par_chunks_mut(w).zip(v.par_chunks(w)).for_each(|(out, row)| {
            let mut sum: f64 = row.iter().take(radius).map(|v| f64::from(*v)).sum();
            for (x, o) in out.iter_mut().enumerate() {
                sum += row.get(x + radius).map_or(0.0, |v| f64::from(*v));
                if x > radius {
                    sum -= f64::from(row[x - radius - 1]);
                }
                let n = (x + radius).min(row.len() - 1) - x.saturating_sub(radius) + 1;
                *o = (sum / n as f64) as f32;
            }
        });
        out
    };
    let turn = |v: &[f32], w: usize, h: usize| -> Vec<f32> {
        let mut out = vec![0.0; v.len()];
        out.par_chunks_mut(h).enumerate().for_each(|(x, column)| column.iter_mut().enumerate().for_each(|(y, o)| *o = v[y * w + x]));
        out
    };
    turn(&rows(&turn(&rows(v, w), w, h), h), h, w)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rough_outline_moves_to_the_edge_in_the_picture() {
        let (w, h) = (60, 40);
        // the picture turns from dark to light at x = 30; the outline was drawn 4 pixels off and blurred
        let plane: Vec<f32> = (0..w * h).map(|i| if i % w < 30 { 0.2 } else { 0.8 }).collect();
        let rough: Vec<f32> = (0..w * h).map(|i| (((i % w) as f32 - 26.0) / 8.0 + 0.5).clamp(0.0, 1.0)).collect();
        let out = guided(&rough, &[plane.clone(), plane.clone(), plane], (w, h), 8, 1e-4);
        let row = &out[20 * w..21 * w];
        assert!(row[31] - row[28] > 0.5, "the step is at the picture's edge: {:?}", &row[20..40]);
        assert!(row[5] < 0.05 && row[55] > 0.95);
    }
}

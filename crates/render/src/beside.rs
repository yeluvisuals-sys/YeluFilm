//! Running a clip's effects in order, with colour nodes that stand side by side.
//!
//! Nodes side by side ([`EffectInstance::beside`]) all get the picture that comes out of the step
//! before them, and what each of them changes is added up. So a node that changes nothing leaves its
//! neighbours as they are, and two nodes that work on different parts of the picture never see each
//! other's work. The sum is made in display values, where equal steps look equal.

use filmcraft_color::{linear_to_srgb, srgb_to_linear};
use filmcraft_project::EffectInstance;
use rayon::prelude::*;

use crate::image::Image;

/// Whether some enabled effects of `effects` run side by side, which only the CPU does.
pub(crate) fn any<'a>(effects: impl Iterator<Item = &'a EffectInstance>) -> bool {
    let effects: Vec<&EffectInstance> = effects.collect();
    effects.chunk_by(|a, b| a.beside(b)).any(|step| step.iter().filter(|e| e.enabled).count() > 1)
}

/// Run `effects` on `img` in order, each through `apply`. False when `cancelled` said to stop.
pub(crate) fn run<'a>(
    img: &mut Image,
    effects: impl Iterator<Item = &'a EffectInstance>,
    cancelled: impl Fn() -> bool,
    mut apply: impl FnMut(&mut Image, &EffectInstance),
) -> bool {
    let effects: Vec<&EffectInstance> = effects.collect();
    for step in effects.chunk_by(|a, b| a.beside(b)) {
        let step: Vec<&EffectInstance> = step.iter().copied().filter(|e| e.enabled).collect();
        if let [only] = step[..] {
            if cancelled() {
                return false;
            }
            apply(img, only);
            continue;
        }
        if step.is_empty() {
            continue;
        }
        let before = img.clone();
        let mut sum = vec![0.0f32; img.px.len()];
        for node in step {
            if cancelled() {
                return false;
            }
            let mut after = before.clone();
            apply(&mut after, node);
            if after.px.len() == sum.len() {
                add_change(&mut sum, &before, &after);
            }
        }
        add_sum(img, &sum);
    }
    true
}

/// Display values that go on below black and above white, so nothing is cut off on the way.
fn encode(v: f32) -> f32 {
    linear_to_srgb(v.abs()).copysign(v)
}
fn decode(v: f32) -> f32 {
    srgb_to_linear(v.abs()).copysign(v)
}

const ROW: usize = 4096;

fn add_change(sum: &mut [f32], before: &Image, after: &Image) {
    sum.par_chunks_mut(ROW).zip(before.px.par_chunks(ROW)).zip(after.px.par_chunks(ROW)).for_each(|((sum, before), after)| {
        for ((s, b), a) in sum.as_chunks_mut::<4>().0.iter_mut().zip(before.as_chunks::<4>().0).zip(after.as_chunks::<4>().0) {
            let alpha = b[3];
            if alpha > 0.0 && a != b {
                for k in 0..3 {
                    s[k] += encode(a[k] / alpha) - encode(b[k] / alpha);
                }
            }
        }
    });
}

fn add_sum(img: &mut Image, sum: &[f32]) {
    img.px.par_chunks_mut(ROW).zip(sum.par_chunks(ROW)).for_each(|(px, sum)| {
        for (p, s) in px.as_chunks_mut::<4>().0.iter_mut().zip(sum.as_chunks::<4>().0) {
            let alpha = p[3];
            for k in 0..3 {
                // what no node changed stays exactly as it was
                if s[k] != 0.0 {
                    let was = p[k] / alpha;
                    // two darkening nodes end at black, not below it
                    p[k] = decode((encode(was) + s[k]).max(encode(was).min(0.0))) * alpha;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use filmcraft_project::find_effect;

    /// Nodes that each add to one channel, in display values.
    fn run_nodes(groups: &[Option<u32>], changes: &[[f32; 3]]) -> [f32; 3] {
        let nodes: Vec<EffectInstance> = groups
            .iter()
            .zip(0..)
            .map(|(group, n)| {
                let mut e = find_effect("lumetri").unwrap().instance();
                (e.group, e.label) = (*group, Some(format!("{n}")));
                e
            })
            .collect();
        let mut img = Image::filled(2, 1, [0.25 * 0.5, 0.25 * 0.5, 0.25 * 0.5, 0.5]);
        assert!(run(
            &mut img,
            nodes.iter(),
            || false,
            |img, e| {
                let change = changes[e.label.as_ref().unwrap().parse::<usize>().unwrap()];
                for p in img.px.as_chunks_mut::<4>().0 {
                    // like exposure: a node's change depends on the picture it gets
                    (0..3).for_each(|k| p[k] *= change[k]);
                }
            }
        ));
        [img.px[0] / 0.5, img.px[1] / 0.5, img.px[2] / 0.5]
    }

    #[test]
    fn nodes_side_by_side_get_the_same_picture_and_their_changes_add_up() {
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4);
        let (red, green) = ([2.0, 1.0, 1.0], [1.0, 2.0, 1.0]);
        // different work: both are there in full
        assert!(near(run_nodes(&[Some(1), Some(1)], &[red, green]), [0.5, 0.5, 0.25]));
        // a node that does nothing takes nothing away from its neighbour
        assert!(near(run_nodes(&[Some(1), Some(1)], &[red, [1.0; 3]]), [0.5, 0.25, 0.25]));
        // the same work twice: side by side adds, one after the other multiplies
        let (beside, after) = (run_nodes(&[Some(1), Some(1)], &[red, red])[0], run_nodes(&[None, None], &[red, red])[0]);
        assert!(beside > 0.5 && beside < after && (after - 1.0).abs() < 1e-4, "{beside} {after}");
        // another step starts at another number, and dark never goes below black
        assert!(near(run_nodes(&[Some(1), Some(2)], &[red, red]), [1.0, 0.25, 0.25]));
        assert_eq!(run_nodes(&[Some(1), Some(1)], &[[0.0; 3], [0.0; 3]]), [0.0; 3]);
    }
}

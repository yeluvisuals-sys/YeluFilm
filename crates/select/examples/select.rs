//! `select RGBA_FILE WIDTH HEIGHT people|sky|water|plants|buildings|X,Y [OUT]`: follows a selection through raw RGBA
//! frames and writes one grey coverage picture per frame, raw, at the frames' size.

use filmcraft_select::{Click, Follower, Picture, Want};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<String> = std::env::args().collect();
    let [_, file, w, h, what, rest @ ..] = a.as_slice() else { return Err("select FILE WIDTH HEIGHT WHAT [OUT]".into()) };
    let (w, h): (usize, usize) = (w.parse()?, h.parse()?);
    let want = match what.as_str() {
        "people" => Want::People,
        "sky" => Want::Sky,
        "water" => Want::Water,
        "plants" => Want::Plants,
        "buildings" => Want::Buildings,
        at => {
            let (x, y) = at.split_once(',').ok_or("a place is X,Y (0..1)")?;
            Want::Thing(Click { x: x.parse()?, y: y.parse()? })
        }
    };
    let data = std::fs::read(file)?;
    let mut out = Vec::new();
    let mut follower: Option<Follower> = None;
    let mut held = None;
    for frame in data.chunks_exact(w * h * 4) {
        let began = std::time::Instant::now();
        let p = Picture::new(w, h, frame.to_vec())?;
        let coverage = match &mut follower {
            Some(f) => match held.take() {
                Some(middle) => {
                    let (a, b) = f.next_two(&middle, &p)?;
                    out.extend(a);
                    b
                }
                None => {
                    held = Some(p);
                    continue;
                }
            },
            None => {
                let (f, coverage) = Follower::start(&p, want, (w, h))?;
                follower = Some(f);
                coverage
            }
        };
        println!(
            "{:.2} s, {:.1} % selected",
            began.elapsed().as_secs_f32(),
            coverage.iter().map(|c| f64::from(*c)).sum::<f64>() / 2.55 / coverage.len() as f64
        );
        out.extend(coverage);
    }
    if let Some(path) = rest.first() {
        std::fs::write(path, out)?;
    }
    Ok(())
}

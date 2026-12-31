//! Writes every sound of the library as a 16-bit WAV file, to listen to: `write_all <folder> [seconds of music]`.

use std::io::Write as _;

fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let folder = args.next().unwrap_or_else(|| "sounds".into());
    let seconds = args.next().and_then(|s| s.parse().ok()).unwrap_or(filmcraft_sounds::DEFAULT_SECONDS);
    std::fs::create_dir_all(&folder)?;
    for sound in filmcraft_sounds::SOUNDS {
        let started = std::time::Instant::now();
        let Some(audio) = filmcraft_sounds::render(sound.id, seconds) else { continue };
        let took = started.elapsed().as_secs_f32();
        let data: Vec<u8> = audio.interleaved().iter().flat_map(|x| ((x * 32_767.0) as i16).to_le_bytes()).collect();
        let mut file = std::fs::File::create(format!("{folder}/{}.wav", sound.id))?;
        let rate = filmcraft_sounds::RATE;
        file.write_all(b"RIFF")?;
        file.write_all(&(36 + data.len() as u32).to_le_bytes())?;
        file.write_all(b"WAVEfmt ")?;
        for part in [16u32, 0x0002_0001, rate, rate * 4, 0x0010_0004] {
            file.write_all(&part.to_le_bytes())?;
        }
        file.write_all(b"data")?;
        file.write_all(&(data.len() as u32).to_le_bytes())?;
        file.write_all(&data)?;
        println!("{:<16} {:>6.1} s, made in {took:.2} s", sound.id, audio.seconds());
    }
    Ok(())
}

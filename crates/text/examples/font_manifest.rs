//! Writes the text font library's list of faces (`assets/text-fonts/fonts.txt`, see `src/library.rs`) from its font files.

use std::fmt::Write as _;
use std::path::Path;

use craft::font_catalog::{Source, read_faces};

fn main() -> std::io::Result<()> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/text-fonts");
    let mut lines = Vec::new();
    for entry in std::fs::read_dir(&folder)?.flatten().filter(|e| e.path().is_dir()) {
        for file in std::fs::read_dir(entry.path())?.flatten() {
            if !matches!(file.path().extension().and_then(|e| e.to_str()), Some("ttf" | "otf")) {
                continue;
            }
            let name = format!("{}/{}", entry.file_name().to_string_lossy(), file.file_name().to_string_lossy());
            for face in read_faces(&file.path(), Source::Bundled) {
                let mut weight = face.weight;
                let mut axes = face.variations.clone();
                // A variable font whose lightest weight goes by the name Regular: Regular is weight 400.
                if axes.is_empty() && face.variable && face.style == "Regular" && (weight - 400.0).abs() > 0.5 {
                    weight = 400.0;
                    axes.push((*b"wght", 400.0));
                }
                let mut settings = String::new();
                for (tag, value) in &axes {
                    let comma = if settings.is_empty() { "" } else { "," };
                    let _ = write!(settings, "{comma}{}={value}", String::from_utf8_lossy(tag));
                }
                let slope = if face.italic { "italic" } else { "upright" };
                lines.push(format!("{} | {} | {weight:.0} | {slope} | {name} | {settings}", face.family, face.style));
            }
        }
    }
    lines.sort();
    let head = "# Written by `cargo run -p filmcraft-text --example font_manifest`: family | style | weight | slope | file | axes\n";
    std::fs::write(folder.join("fonts.txt"), format!("{head}{}\n", lines.join("\n")))?;
    println!("{} faces", lines.len());
    Ok(())
}

//! The text font library: the font files that ship beside the program (`assets/text-fonts/` in the repository, `fonts`
//! next to an installed program). [`MANIFEST`] lists every face, the named weights of the variable fonts included, so
//! the program knows them all without opening a font file; a file is read when text first uses it.
//!
//! `cargo run -p filmcraft-text --example font_manifest` writes the list again after a font was added or removed.

use std::path::{Path, PathBuf};

use crate::fonts::{FaceData, FaceInfo};

/// The name of the list of faces in the library's folder.
pub const MANIFEST: &str = "fonts.txt";

/// Origin of the faces registered from the library.
pub const LIBRARY_ORIGIN: &str = "library";

/// Names another library folder, for a program that runs from an unusual place.
pub const DIR_VARIABLE: &str = "YELUFILM_FONTS_DIR";

/// The library's folder: what [`DIR_VARIABLE`] names, else `fonts` beside the program (or where a macOS bundle and a
/// Linux package keep such files), else, in a development build, the repository's own. `None` when there is none, as
/// on the web.
pub fn dir() -> Option<PathBuf> {
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    let mut candidates: Vec<PathBuf> = std::env::var_os(DIR_VARIABLE).map(PathBuf::from).into_iter().collect();
    if let Some(folder) = std::env::current_exe().ok().as_deref().and_then(Path::parent) {
        candidates.extend(["fonts", "../Resources/fonts", "../share/yelufilm/fonts"].map(|sub| folder.join(sub)));
    }
    if cfg!(debug_assertions) {
        candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/text-fonts"));
    }
    candidates.into_iter().find(|folder| folder.join(MANIFEST).is_file())
}

/// The faces of the library in [`dir`]; none without a library.
pub(crate) fn faces() -> Vec<FaceInfo> {
    let Some(folder) = dir() else { return Vec::new() };
    match std::fs::read_to_string(folder.join(MANIFEST)) {
        Ok(text) => text.lines().filter_map(|line| face(&folder, line)).collect(),
        Err(_) => Vec::new(),
    }
}

/// One line of the list: `family | style | weight | italic | file | axes`, the last as `wght=700,wdth=100` (empty for
/// a font as its file is). `None` for a comment, a damaged line, or a file outside the library.
fn face(folder: &Path, line: &str) -> Option<FaceInfo> {
    if line.starts_with('#') {
        return None;
    }
    let mut parts = line.split('|').map(str::trim);
    let (family, style, weight, slope, file, axes) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    if !Path::new(file).components().all(|c| matches!(c, std::path::Component::Normal(_))) {
        return None;
    }
    Some(FaceInfo {
        family: family.to_owned(),
        style: style.to_owned(),
        weight: weight.parse().ok()?,
        italic: slope == "italic",
        index: 0,
        data: FaceData::File(folder.join(file)),
        origin: LIBRARY_ORIGIN,
        axes: axes.split(',').filter(|a| !a.is_empty()).map(axis).collect::<Option<_>>()?,
    })
}

fn axis(text: &str) -> Option<([u8; 4], f32)> {
    let (tag, value) = text.split_once('=')?;
    Some((tag.as_bytes().try_into().ok()?, value.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts;

    /// The list matches the files: each file it names is there, each font file is in it, and the font pickers (which
    /// read the files themselves) offer the same family and style names, so a picked name is one titles draw with.
    #[test]
    fn the_list_names_every_font_as_the_pickers_do() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/text-fonts");
        let text = std::fs::read_to_string(folder.join(MANIFEST)).unwrap();
        let listed: Vec<FaceInfo> = text.lines().filter_map(|l| face(&folder, l)).collect();
        assert_eq!(listed.len(), text.lines().filter(|l| !l.starts_with('#')).count(), "a damaged line");
        let mut files: Vec<&PathBuf> = listed.iter().filter_map(|f| if let FaceData::File(p) = &f.data { Some(p) } else { None }).collect();
        files.sort();
        files.dedup();
        for file in &files {
            for shown in craft::font_catalog::read_faces(file, craft::font_catalog::Source::Bundled) {
                assert!(listed.iter().any(|f| f.family == shown.family && f.style == shown.style), "{} {} isn't listed", shown.family, shown.style);
            }
        }
        let on_disk = std::fs::read_dir(&folder)
            .unwrap()
            .flatten()
            .filter(|d| d.path().is_dir())
            .flat_map(|d| std::fs::read_dir(d.path()).unwrap().flatten())
            .filter(|f| matches!(f.path().extension().and_then(|e| e.to_str()), Some("ttf" | "otf")))
            .count();
        assert_eq!(files.len(), on_disk);
    }

    /// The weights of one variable font file are different faces: a heavier one is wider.
    #[test]
    fn a_variable_font_draws_its_named_weights() {
        let width = |style: &str| {
            let style = crate::TextStyle { family: "Montserrat".into(), style: style.into(), size: 100.0, ..Default::default() };
            crate::layout("Hamburg", &style, &crate::ParagraphStyle::default()).lines[0].width
        };
        let (thin, regular, black) = (width("Thin"), width("Regular"), width("Black"));
        assert!(thin < regular && regular < black, "{thin} {regular} {black}");
        let picked = fonts::resolve("Montserrat", "Black");
        assert!(!picked.synth_bold && !picked.missing);
    }
}

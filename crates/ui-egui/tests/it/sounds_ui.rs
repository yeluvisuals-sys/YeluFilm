//! Headless UI tests of the Music and Sounds panel and the Export page's YouTube destination.

use crate::support::{Drive, builder, demo_session, driver, launch, start};
use serde_json::json;

driver! {
    Driver;
    const CLICK_SETTLE: usize = 3;
}

impl Driver {
    fn demo(scratch: &str) -> Self {
        let mut session = demo_session();
        session.execute("file.projectSettings.scratchDisks", json!({"captured": scratch})).expect("scratch disk");
        let (harness, tx) = launch(session, builder());
        start(Driver { harness, tx })
    }

    fn clips(&mut self) -> usize {
        let seq = self.exec("sequence.inspect", json!({}));
        seq["audio"].as_array().into_iter().flatten().map(|track| track["items"].as_array().map_or(0, Vec::len)).sum()
    }
}

#[test]
fn a_searched_effect_is_added_to_the_timeline() {
    let dir = std::env::temp_dir().join(format!("filmcraft-sounds-ui-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut d = Driver::demo(&dir.to_string_lossy());
    d.exec("window.panel.MusicAndSounds", json!({}));
    d.frames(3);
    assert!(!d.ids("program.").is_empty(), "the picture stays in view");
    d.click("sounds.page.effects");
    d.click("sounds.query");
    d.ok("ui.type", json!({"text": "whoosh"}));
    d.frames(3);
    let found = d.ids("sounds.add.");
    assert!(found.iter().any(|id| id == "sounds.add.whoosh-fast") && !found.iter().any(|id| id == "sounds.add.rain"), "{found:?}");
    let before = d.clips();
    d.click("sounds.add.whoosh-fast");
    let start = std::time::Instant::now();
    while d.clips() == before && start.elapsed().as_secs() < 60 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        d.frames(1);
    }
    assert_eq!(d.clips(), before + 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Without a sign-in YeluFilm offers YouTube's own page, never a form that could not upload.
#[test]
fn youtube_without_a_sign_in_shows_the_set_up() {
    let dir = std::env::temp_dir();
    let mut d = Driver::demo(&dir.to_string_lossy());
    d.exec("mode.export", json!({}));
    d.frames(3);
    assert!(d.ids("export.youtube.").is_empty());
    d.click("export.destination.youtube");
    let ids = d.ids("export.youtube.");
    assert!(ids.iter().any(|id| id == "export.youtube.setUp") && !ids.iter().any(|id| id == "export.youtube.title"), "{ids:?}");
    d.click("export.youtube.setUp");
    let ids = d.ids("export.youtube.");
    for id in ["choose", "console", "terms", "privacy"] {
        assert!(ids.iter().any(|there| *there == format!("export.youtube.{id}")), "missing {id} in {ids:?}");
    }
    d.click("export.destination.mediaFile");
    assert!(d.ids("export.youtube.").is_empty());
}

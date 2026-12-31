//! The Smart Selection panel: pointing at something in the Program picture.

use crate::support::{Drive, Launch, builder, demo_session, driver};
use serde_json::json;

driver!(Driver);

/// Asking what a title must follow waits for a click in the picture: Escape gives up without starting anything, a click
/// starts the job.
#[test]
fn a_title_follows_what_is_clicked_in_the_picture() {
    let mut d = Driver::open(demo_session(), builder());
    let at = d.exec("sequence.inspect", json!({}))["playhead"].as_i64().unwrap();
    let title = d.exec("graphics.newText", json!({"text": "Title", "time": at}))["clip"].as_u64().unwrap();
    d.exec("timeline.select", json!({"clips": [title]}));
    d.ok("ui.panel.show", json!({"panel": "SmartSelect"}));
    d.frames(3);
    let follows = |d: &mut Driver| d.app().session.jobs.iter().filter(|j| j.label.starts_with("Follow: ")).count();

    d.ok("ui.click", json!({"id": "smart.follow"}));
    d.frames(3);
    assert!(d.element_rect("smart.pointing").is_some(), "the picture waits for a click");
    d.ok("ui.key", json!({"key": "Escape"}));
    d.frames(3);
    assert!(d.element_rect("smart.pointing").is_none(), "Escape gives up");
    assert_eq!(follows(&mut d), 0);

    d.ok("ui.click", json!({"id": "smart.follow"}));
    d.frames(3);
    let picture = d.expect_rect("program.picture");
    d.ok("ui.click", json!({"x": picture[0] + picture[2] * 0.4, "y": picture[1] + picture[3] * 0.4}));
    d.frames(3);
    assert!(d.element_rect("smart.pointing").is_none(), "one click is enough");
    assert_eq!(follows(&mut d), 1);
}

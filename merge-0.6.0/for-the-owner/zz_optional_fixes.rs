//! Tests for the two optional fixes in settings-return-and-open-folder.patch
//! (the reviewer's, from scratch/review-ours/zz_fail.rs). Each fails on the
//! merged tree without its fix and passes with it; both pass on 5d53524.
//! To try: copy to tests/, `cargo test -j2 --test <name>`, and delete it.

mod common;

use common::{Fixture, Ui, cmd};
use gpui_kit::TestAppContext;

#[gpui_kit::test]
fn return_in_settings_closes_it_and_removes_no_search_location(cx: &mut TestAppContext) {
    let fx = Fixture::new("review-settings-return");
    let mut ui = Ui::open(cx, &fx.dir);
    let roots = ui.read(|f| f.config().search_roots.clone());
    assert!(!roots.is_empty());
    ui.press(&cmd(","));
    assert!(ui.dialog_open());
    ui.press("enter");
    assert_eq!(ui.read(|f| f.config().search_roots.clone()), roots);
    assert!(!ui.dialog_open(), "Return is Done");
    ui.press(&cmd(","));
    ui.press("space");
    assert_eq!(ui.read(|f| f.config().search_roots.clone()), roots);
}

#[gpui_kit::test]
fn an_open_folder_put_back_at_once_shows_its_items(cx: &mut TestAppContext) {
    let fx = Fixture::new("review-open-folder-undo");
    let mut ui = Ui::open(cx, &fx.dir);
    ui.click("view-list");
    ui.select("Projects");
    ui.press("right");
    assert!(ui.names().contains(&"atlas".to_string()), "{:?}", ui.names());
    ui.select("Projects");
    ui.press(&cmd("backspace"));
    assert!(!ui.names().contains(&"Projects".to_string()));
    ui.press(&cmd("z"));
    ui.look_for_changes(2);
    assert!(fx.path("Projects/atlas").is_dir());
    assert!(
        ui.names().contains(&"atlas".to_string()),
        "the folder is back and open, without its items: {:?}",
        ui.names()
    );
}

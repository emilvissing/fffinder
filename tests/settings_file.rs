//! What the app reads from and writes to its files: `settings.json`,
//! `index_rules.json` and `window.json`. These tests turn writing on, which
//! the other UI tests never do. Each test program has a settings folder of
//! its own, so only the tests in this file share one, and they take turns.

mod common;

use common::{Fixture, Open, Ui, cmd};
use fffinder::finder::{AppState, PickerOptions};
use fffinder::model::Location;
use fffinder::settings;
use fffinder_core::config::{WindowPlacement, config_path};
use fffinder_core::index_rules::index_rules_path;
use fffinder_core::{Config, Engine, IndexRules, LocationRules, SearchRequest};
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Pixels, TestAppContext, VisualTestContext, px, size,
};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn take_turn() -> MutexGuard<'static, ()> {
    ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A window with tabs that writes its changes to the files, from a known start.
fn open_writing<'a>(cx: &'a mut TestAppContext, dir: &std::path::Path) -> Ui<'a> {
    let mut ui = Ui::open_with(
        cx,
        dir,
        Open {
            workspace: true,
            ..Default::default()
        },
    );
    ui.cx.update(|cx| settings::set_persist(true, cx));
    // Opening changed the settings before writing was on. This writes all of
    // that, so the file and the app agree.
    toggle_hidden(&mut ui);
    ui
}

fn toggle_hidden(ui: &mut Ui) {
    ui.press(&cmd("shift-."));
    ui.settle();
}

fn settings_file() -> Config {
    Config::read_from(&config_path()).expect("a settings file")
}

/// What was moved aside from a settings file that couldn't be read, taking it
/// away so these tests' shared folder starts clean for the next.
fn take_backup() -> String {
    let backup = fffinder_core::config::config_dir().join("settings.bad.json");
    let text = std::fs::read_to_string(&backup).expect("the bad file was kept");
    std::fs::remove_file(backup).unwrap();
    text
}

#[gpui_kit::test]
fn a_bad_file_at_launch_is_kept_when_the_first_change_replaces_it(cx: &mut TestAppContext) {
    let _turn = take_turn();
    let fx = Fixture::new("bad-at-launch");
    std::fs::write(config_path(), "{ a typo at launch").unwrap();

    // Its first change writes the settings file.
    let ui = open_writing(cx, &fx.dir);

    assert_eq!(
        settings_file().show_hidden,
        ui.read(|f| f.config().show_hidden)
    );
    assert_eq!(take_backup(), "{ a typo at launch");
}

#[gpui_kit::test]
fn a_new_tab_picks_up_a_hand_edit(cx: &mut TestAppContext) {
    let _turn = take_turn();
    let fx = Fixture::new("hand-edit");
    let mut ui = open_writing(cx, &fx.dir);

    let edited = Config {
        nu_font_size: 19.,
        ..settings_file()
    };
    edited.save_to(&config_path()).unwrap();
    ui.press(&cmd("t"));

    assert_eq!(ui.cx.update(settings::current).nu_font_size, 19.);
    assert_eq!(
        ui.read(|f| f.config().nu_font_size),
        19.,
        "and in the tabs already open"
    );
}

#[gpui_kit::test]
fn a_new_tab_picks_up_a_hand_edited_nu_path(cx: &mut TestAppContext) {
    let _turn = take_turn();
    let fx = Fixture::new("hand-edit-nu");
    // An empty file can't be run, and what goes wrong names it.
    let fake = fx.path("fake-nu");
    std::fs::write(&fake, "").unwrap();
    let mut ui = open_writing(cx, &fx.dir);

    let edited = Config {
        nu_path: Some(fake.clone()),
        ..settings_file()
    };
    edited.save_to(&config_path()).unwrap();
    ui.press(&cmd("t"));

    let in_use = ui.window(|_, cx| cx.global::<AppState>().nu.clone());
    assert_eq!(in_use, Some(fake));
    let error = ui.read(|f| f.user_actions_error().map(str::to_string));
    assert!(
        error.as_deref().is_some_and(|e| e.contains("fake-nu")),
        "the tabs already open read their actions again with it: {error:?}"
    );

    // The file is the next test's too.
    let restored = Config {
        nu_path: None,
        ..settings_file()
    };
    restored.save_to(&config_path()).unwrap();
}

#[gpui_kit::test]
fn a_new_tab_picks_up_hand_edited_index_rules(cx: &mut TestAppContext) {
    let _turn = take_turn();
    let fx = Fixture::new("hand-edit-rules");
    // A folder the index skips until a rule brings it back.
    std::fs::create_dir_all(fx.path("node_modules")).unwrap();
    std::fs::write(fx.path("node_modules/quarterly.js"), "1").unwrap();
    let mut ui = open_writing(cx, &fx.dir);
    let engine = ui.engine();
    let found = |engine: &Engine| {
        assert!(engine.wait_ready(Duration::from_secs(20)));
        let request = SearchRequest {
            query: "quarterly".into(),
            limit: 10,
            ..Default::default()
        };
        engine.search(&request).hits.len()
    };
    assert_eq!(found(&engine), 0);

    let mut rules = LocationRules::default();
    let brings_back = IndexRules {
        rules: vec!["!node_modules".into()],
        ..Default::default()
    };
    rules.set(&fx.dir, brings_back);
    rules.save().unwrap();
    ui.press(&cmd("t"));
    ui.settle();

    assert_eq!(engine.index_rules(), rules);
    assert_eq!(found(&engine), 1, "the location was indexed again by them");

    std::fs::write(index_rules_path(), "{ a typo").unwrap();
    ui.press(&cmd("t"));
    ui.settle();
    assert_eq!(
        engine.index_rules(),
        rules,
        "a file that can't be read leaves the rules as they are"
    );

    // The file is the next test's too, and none is no rules.
    std::fs::remove_file(index_rules_path()).unwrap();
    ui.press(&cmd("t"));
    ui.settle();
    assert_eq!(engine.index_rules(), LocationRules::default());
    assert_eq!(found(&engine), 0);
}

/// Open the index rules of the window's one search location in Settings and
/// type a rule that brings back `node_modules`.
fn type_a_rule(ui: &mut Ui) {
    ui.press(&cmd(","));
    ui.click(("root-rules", 0usize));
    ui.click("root-rules-input");
    ui.type_text("!node_modules");
}

fn apply_rules(ui: &mut Ui) {
    ui.click("root-rules-apply");
    assert!(ui.engine().wait_ready(Duration::from_secs(20)));
    ui.settle();
}

#[gpui_kit::test]
fn index_rules_applied_in_settings_are_written_to_their_file(cx: &mut TestAppContext) {
    let _turn = take_turn();
    let fx = Fixture::new("apply-rules");
    std::fs::create_dir_all(fx.path("node_modules")).unwrap();
    std::fs::write(fx.path("node_modules/quarterly.js"), "1").unwrap();
    // The file has an entry for a folder that is no search location, as a
    // location that was removed leaves, or a hand edit.
    let elsewhere = std::path::Path::new("/somewhere/else");
    let no_ignore_files = IndexRules {
        follow_ignore_files: false,
        ..Default::default()
    };
    let mut by_hand = LocationRules::default();
    by_hand.set(elsewhere, no_ignore_files.clone());
    by_hand.save().unwrap();
    let mut ui = open_writing(cx, &fx.dir);
    let engine = ui.engine();
    let before = std::fs::read(index_rules_path()).unwrap();
    let settings_before = std::fs::read(config_path()).unwrap();

    type_a_rule(&mut ui);
    ui.click("root-rules-hidden");
    ui.settle();
    assert_eq!(
        std::fs::read(index_rules_path()).unwrap(),
        before,
        "nothing is written before Apply"
    );
    assert_eq!(engine.index_rules(), by_hand, "and nothing applied");

    apply_rules(&mut ui);
    let file = LocationRules::read_from(&index_rules_path()).unwrap();
    assert_eq!(
        file.of(&fx.dir),
        IndexRules {
            rules: vec!["!node_modules".into()],
            index_hidden_and_ignored: true,
            follow_ignore_files: true,
        }
    );
    assert_eq!(file.of(elsewhere), no_ignore_files, "the other entry stays");
    assert_eq!(file.locations().count(), 2);
    assert_eq!(engine.index_rules(), file);
    assert_eq!(
        std::fs::read(config_path()).unwrap(),
        settings_before,
        "the settings file has no part in it"
    );

    // A new tab reads the file again, and finds the rules in use.
    ui.press("escape");
    ui.press(&cmd("t"));
    ui.settle();
    assert_eq!(engine.index_rules(), file);
    let request = SearchRequest {
        query: "quarterly".into(),
        limit: 10,
        ..Default::default()
    };
    assert!(engine.wait_ready(Duration::from_secs(20)));
    assert_eq!(engine.search(&request).hits.len(), 1);

    // The file is the next test's too.
    std::fs::remove_file(index_rules_path()).unwrap();
}

#[gpui_kit::test]
fn settings_says_when_the_index_rules_file_cant_be_read_and_apply_keeps_it(
    cx: &mut TestAppContext,
) {
    let _turn = take_turn();
    let fx = Fixture::new("rules-unreadable");
    let mut ui = open_writing(cx, &fx.dir);
    let engine = ui.engine();
    let aside = fffinder_core::config::config_dir().join("index_rules.bad.json");
    ui.press(&cmd(","));
    assert!(
        !ui.exists("rules-file-unreadable"),
        "no file is nothing to say"
    );
    ui.press("escape");

    std::fs::write(index_rules_path(), "{ a typo").unwrap();
    type_a_rule(&mut ui);
    let line = ui.snapshot("rules-file-unreadable");
    assert!(line.visible());
    let said = line.label().unwrap_or_default().to_string();
    assert!(
        said.contains("index_rules.json can’t be read") && said.contains("index_rules.bad.json"),
        "{said}"
    );
    assert_eq!(
        std::fs::read_to_string(index_rules_path()).unwrap(),
        "{ a typo",
        "what was written there is left alone until Apply"
    );
    assert!(!aside.exists());

    // Apply writes a file that can be read, and keeps the other beside it.
    let notes = ui.notification_count();
    apply_rules(&mut ui);
    assert_eq!(std::fs::read_to_string(&aside).unwrap(), "{ a typo");
    let file = LocationRules::read_from(&index_rules_path()).unwrap();
    assert_eq!(file.of(&fx.dir).rules, ["!node_modules"]);
    assert_eq!(engine.index_rules(), file);
    assert_eq!(ui.notification_count(), notes + 1, "and says so");
    assert!(!ui.exists("rules-file-unreadable"));

    // The files are the next test's too.
    std::fs::remove_file(aside).unwrap();
    std::fs::remove_file(index_rules_path()).unwrap();
}

#[cfg(unix)]
#[gpui_kit::test]
fn index_rules_that_cant_be_written_are_not_applied(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let _turn = take_turn();
    let fx = Fixture::new("rules-write-fails");
    let mut ui = open_writing(cx, &fx.dir);
    let engine = ui.engine();
    let folder = fffinder_core::config::config_dir();
    let set_mode = |mode: u32| {
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    type_a_rule(&mut ui);
    let notes = ui.notification_count();

    // No temporary file can be made in a folder that can't be written.
    set_mode(0o500);
    apply_rules(&mut ui);
    set_mode(0o700);

    assert!(!index_rules_path().exists());
    assert_eq!(engine.index_rules(), LocationRules::default());
    assert_eq!(ui.notification_count(), notes + 1, "Settings says so");
    assert_eq!(
        ui.snapshot("root-rules-apply").disabled(),
        None,
        "the rule is still there to apply"
    );

    apply_rules(&mut ui);
    assert_eq!(engine.index_rules().of(&fx.dir).rules, ["!node_modules"]);
    std::fs::remove_file(index_rules_path()).unwrap();
}

#[gpui_kit::test]
fn a_new_tab_ignores_a_file_it_cant_read(cx: &mut TestAppContext) {
    let _turn = take_turn();
    let fx = Fixture::new("hand-typo");
    let mut ui = open_writing(cx, &fx.dir);
    let favorite = fx.path("Projects");
    ui.update(|f, _, cx| f.add_favorite(favorite.clone(), cx));
    let before = ui.cx.update(settings::current);
    assert!(before.favorites.contains(&favorite));

    std::fs::write(config_path(), "{ a typo").unwrap();
    ui.press(&cmd("t"));

    assert_eq!(ui.cx.update(settings::current), before);

    // The next save puts all of it back, not only what changed.
    toggle_hidden(&mut ui);
    assert!(settings_file().favorites.contains(&favorite));
    assert_eq!(settings_file().show_hidden, !before.show_hidden);
    assert_eq!(take_backup(), "{ a typo");
}

#[cfg(unix)]
#[gpui_kit::test]
fn a_change_that_could_not_be_written_is_written_with_the_next(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let _turn = take_turn();
    let fx = Fixture::new("write-fails");
    let mut ui = open_writing(cx, &fx.dir);
    let folder = fffinder_core::config::config_dir();
    let hidden = ui.cx.update(settings::current).show_hidden;
    let on_top = ui.cx.update(settings::current).folders_first;
    let set_mode = |mode: u32| {
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
    };

    // No temporary file can be made in a folder that can't be written.
    set_mode(0o500);
    toggle_hidden(&mut ui);
    set_mode(0o700);
    assert_eq!(settings_file().show_hidden, hidden, "the write failed");

    ui.dispatch(fffinder::actions::ToggleFoldersFirst);
    ui.settle();

    let file = settings_file();
    assert_eq!(file.folders_first, !on_top, "the new change");
    assert_eq!(file.show_hidden, !hidden, "and the one before it");
}

/// Move the window without giving the wait before saving time to end.
fn resize_quickly(ui: &mut Ui, width: f32, height: f32) {
    VisualTestContext::from_window(ui.handle, ui.cx).simulate_resize(size(px(width), px(height)));
}

#[gpui_kit::test]
fn closing_a_window_right_after_resizing_it_saves_its_place(cx: &mut TestAppContext) {
    let _turn = take_turn();
    let fx = Fixture::new("place-close");
    let mut ui = open_writing(cx, &fx.dir);
    let _ = std::fs::remove_file(fffinder_core::config::config_dir().join("window.json"));

    resize_quickly(&mut ui, 913., 611.);
    assert_eq!(WindowPlacement::load(), None, "not saved yet");

    // The window's views go once nothing else holds on to them.
    ui.workspace = None;
    let handle = ui.handle;
    ui.cx
        .update_window(handle, |_, window, _| window.remove_window())
        .unwrap();
    ui.cx.run_until_parked();

    let saved = WindowPlacement::load().expect("saved on the way out");
    assert_eq!((saved.width, saved.height), (913., 611.));
}

#[gpui_kit::test]
fn quitting_right_after_resizing_saves_the_windows_place(cx: &mut TestAppContext) {
    let _turn = take_turn();
    let fx = Fixture::new("place-quit");
    let mut ui = open_writing(cx, &fx.dir);
    let _ = std::fs::remove_file(fffinder_core::config::config_dir().join("window.json"));

    resize_quickly(&mut ui, 947., 633.);
    assert_eq!(WindowPlacement::load(), None, "not saved yet");
    ui.cx.quit();

    let saved = WindowPlacement::load().expect("saved on the way out");
    assert_eq!((saved.width, saved.height), (947., 633.));
}

#[gpui_kit::test]
fn a_file_chooser_opens_in_the_middle_and_a_browser_where_the_last_was(cx: &mut TestAppContext) {
    let _turn = take_turn();
    let fx = Fixture::new("place-picker");
    let mut ui = Ui::open(cx, &fx.dir);
    let (x, y, width, height) = (31., 47., 907., 601.);
    WindowPlacement {
        x,
        y,
        width,
        height,
        maximized: false,
        display: None,
    }
    .save()
    .unwrap();
    let open = |ui: &mut Ui, picker: Option<PickerOptions>| -> AnyWindowHandle {
        let start = Location::Folder(ui.dir.clone());
        let opening = ui
            .cx
            .update(|cx| fffinder::open_window(start, None, picker, cx));
        let (handle, _) = ui
            .cx
            .foreground_executor()
            .block_test(opening)
            .expect("a window");
        ui.settle();
        handle
    };
    let bounds = |ui: &mut Ui, handle: AnyWindowHandle| -> Bounds<Pixels> {
        ui.cx
            .update_window(handle, |_, window, _| window.bounds())
            .unwrap()
    };

    let browser = open(&mut ui, None);
    assert_eq!(bounds(&mut ui, browser).size, size(px(width), px(height)));

    let chooser = open(&mut ui, Some(PickerOptions { multiple: false }));
    assert_eq!(bounds(&mut ui, chooser).size, size(px(1100.), px(700.)));
    let _ = std::fs::remove_file(fffinder_core::config::config_dir().join("window.json"));
}

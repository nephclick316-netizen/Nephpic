//! #17678: in a Bitmap document the Crop tool's Straighten is greyed (a turned crop is refused there), in the options bar
//! and the contextual task bar alike, and pressing it arms nothing. Other modes keep it.

use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;

use crate::NephpicApp;
use crate::state::Tool;

/// The Crop tool on a new document in `mode`.
fn app(mode: &str) -> Box<NephpicApp> {
    let mut app = NephpicApp::new(nephpic_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 200, "height": 100, "mode": "grayscale"})).unwrap();
    if mode == "bitmap" {
        app.run("image.mode.bitmap", json!({"method": "threshold"})).unwrap();
    }
    app.ui.tool = Tool::Crop;
    app
}

/// The Crop options bar, drawn wide enough for Straighten to show.
fn crop_bar(app: Box<NephpicApp>) -> egui_kittest::Harness<'static, Box<NephpicApp>> {
    let ctx = app.ctx().clone();
    let mut h = egui_kittest::Harness::builder().with_context(ctx).with_size(egui::vec2(1600.0, 60.0)).build_ui_state(
        |ui: &mut egui::Ui, app: &mut Box<NephpicApp>| {
            if !ui.ctx().fonts(|f| f.families().contains(&egui::FontFamily::Name("medium".into()))) {
                return;
            }
            crate::panels::options_bar(app, ui);
        },
        app,
    );
    NephpicApp::setup_context(&h.ctx, crate::theme::AppTheme::pro());
    h.run_steps(4);
    h
}

#[test]
fn straighten_is_greyed_in_a_bitmap_document_and_live_in_grayscale() {
    for (mode, greyed) in [("bitmap", true), ("grayscale", false)] {
        let h = crop_bar(app(mode));
        let node = h.get_by_label("Straighten");
        assert_eq!(node.accesskit_node().is_disabled(), greyed, "{mode}: Straighten greyed {greyed}");
    }
}

#[test]
fn straighten_arms_nothing_in_a_bitmap_document() {
    for (mode, arms) in [("bitmap", false), ("grayscale", true)] {
        let mut app = app(mode);
        // The task bar's and the keyboard's path to the button.
        crate::crop_ui::toggle_straighten(&mut app);
        assert_eq!(app.canvas_tools.crop.tool.straighten_armed(), arms, "{mode}: Straighten armed {arms}");
    }
}

//! Polygonal Lasso through the real canvas: a Ctrl-click (Cmd on macOS) on an open outline of two or more vertices
//! adds its point as the last vertex and closes the outline into one "Polygonal Lasso" step (#18112). Ctrl at the
//! first press still sets no point.

use egui::Modifiers;
use serde_json::json;

use crate::NephpicApp;
use crate::canvas::{ToolEvent, tool_event};
use crate::state::Tool;

fn polygon_app() -> Box<NephpicApp> {
    let mut app = NephpicApp::new(nephpic_engine::Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 500, "height": 400, "background": "transparent"})).unwrap();
    app.sync_views();
    app.ui.extras.snap = false;
    app.ui.tool = Tool::PolygonLasso;
    app
}

fn click(app: &mut NephpicApp, x: f64, y: f64, m: Modifiers) {
    tool_event(app, ToolEvent::Down { x, y, pressure: 1.0 }, m);
    tool_event(app, ToolEvent::Up { x, y }, m);
}

/// Whether document pixel `(x, y)` ended up selected.
fn selected(app: &NephpicApp, x: i32, y: i32) -> bool {
    app.session.active().unwrap().doc.selection.as_ref().is_some_and(|s| s.sample_channel(x, y, 0) > 0.5)
}

fn steps(app: &NephpicApp) -> (usize, Option<String>) {
    let history = &app.session.active().unwrap().history;
    (history.past_len(), history.undo_label().map(str::to_owned))
}

/// Two vertices, then a Ctrl-click: the outline closes at once into the triangle through the Ctrl-click's point.
#[test]
fn a_ctrl_click_closes_the_outline_at_its_point() {
    let mut app = polygon_app();
    let (before, _) = steps(&app);
    click(&mut app, 100.0, 100.0, Modifiers::NONE);
    click(&mut app, 300.0, 100.0, Modifiers::NONE);
    click(&mut app, 300.0, 300.0, Modifiers::COMMAND);
    assert!(!app.canvas_tools.selection.outline_open(), "the Ctrl-click closes");
    assert_eq!(steps(&app), (before + 1, Some("Polygonal Lasso".to_owned())), "one Polygonal Lasso step");
    assert!(selected(&app, 280, 200), "inside the triangle through the Ctrl-click's point");
    assert!(!selected(&app, 150, 250), "outside the triangle");
}

/// Ctrl at the very first press sets no point: no outline opens and nothing is recorded.
#[test]
fn ctrl_at_the_first_press_sets_no_point() {
    let mut app = polygon_app();
    let before = steps(&app);
    click(&mut app, 100.0, 100.0, Modifiers::COMMAND);
    assert!(!app.canvas_tools.selection.outline_open(), "no outline opens");
    assert_eq!(steps(&app), before, "nothing is recorded");
}

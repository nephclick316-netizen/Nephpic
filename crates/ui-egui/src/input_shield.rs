//! Keeps input meant for a floating window away from the canvas and the shortcuts.
//!
//! - Text fields of the floating windows (the agent, its contextual bar, the RAW Developer, the Gradient Editor) are
//!   registered with [`guard_text`]. While one of them has the keys, the frame's key and text events are held back
//!   before egui reads them ([`hold_typed_keys`]), so no tool key, view key, type-tool edit or shortcut sees them; the
//!   windows get them back ([`give_back_typed_keys`]) just before they draw, and whatever they leave is dropped
//!   ([`drop_leftover_keys`]).
//! - A scroll or pinch over a popup or floating window (a model list, a menu, a dialog) is not also a scroll of the
//!   canvas underneath ([`canvas_without_foreign_wheel`]).
//! - [`fixed_body`] lays a resizable window's contents out in exactly the window's size, so content can never make the
//!   window grow by itself.

use egui::{Context, Event, Id, RawInput};

fn fields_id() -> Id {
    Id::unique("nephpic_input_shield_fields")
}

fn held_id() -> Id {
    Id::unique("nephpic_input_shield_held")
}

/// Marks text field `id` as one whose keys belong to it alone. Call it where the field is drawn, every frame.
pub fn guard_text(ctx: &Context, id: Id) {
    ctx.data_mut(|d| {
        let fields = d.get_temp_mut_or_default::<Vec<Id>>(fields_id());
        if !fields.contains(&id) {
            fields.push(id);
        }
    });
}

/// Whether a guarded field has the keys.
pub fn typing_in_guarded_field(ctx: &Context) -> bool {
    let Some(focused) = ctx.memory(|m| m.focused()) else { return false };
    ctx.data(|d| d.get_temp::<Vec<Id>>(fields_id()).is_some_and(|f| f.contains(&focused)))
}

fn typed(event: &Event) -> bool {
    matches!(event, Event::Key { .. } | Event::Text(_) | Event::Paste(_) | Event::Copy | Event::Cut | Event::Ime(_))
}

/// Before the frame's input reaches egui: while a guarded field has the keys, takes the typed events out.
pub fn hold_typed_keys(ctx: &Context, raw: &mut RawInput) {
    if !typing_in_guarded_field(ctx) {
        ctx.data_mut(|d| d.remove_temp::<Vec<Event>>(held_id()));
        return;
    }
    let (held, kept): (Vec<Event>, Vec<Event>) = std::mem::take(&mut raw.events).into_iter().partition(typed);
    raw.events = kept;
    ctx.data_mut(|d| d.insert_temp(held_id(), held));
}

/// Hands the held events back, for the guarded fields that draw after this.
pub fn give_back_typed_keys(ctx: &Context) {
    let Some(held) = ctx.data_mut(|d| d.remove_temp::<Vec<Event>>(held_id())) else { return };
    if held.is_empty() {
        return;
    }
    ctx.input_mut(|i| i.events.extend(held));
    ctx.data_mut(|d| d.insert_temp(Id::unique("nephpic_input_shield_given"), true));
}

/// After the floating windows drew: the typed events they did not use go no further (Esc in a field does not also
/// deselect on the canvas).
pub fn drop_leftover_keys(ctx: &Context) {
    if ctx.data_mut(|d| d.remove_temp::<bool>(Id::unique("nephpic_input_shield_given"))).unwrap_or(false) {
        ctx.input_mut(|i| i.events.retain(|e| !typed(e)));
    }
}

/// Whether the pointer is over a layer drawn above `layer` (a popup, a menu, a floating window).
fn pointer_over_higher_layer(ctx: &Context, layer: egui::LayerId) -> bool {
    let Some(pos) = ctx.pointer_latest_pos() else { return false };
    ctx.layer_id_at(pos).is_some_and(|top| top != layer && top.order > layer.order)
}

/// Runs `show` (the canvas) without the frame's scroll and pinch when the pointer is over a popup or window above it.
pub fn canvas_without_foreign_wheel<R>(ui: &mut egui::Ui, show: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let ctx = ui.ctx().clone();
    if !pointer_over_higher_layer(&ctx, ui.layer_id()) {
        return show(ui);
    }
    let wheel = |e: &Event| matches!(e, Event::MouseWheel { .. } | Event::Zoom(_) | Event::Rotate(_));
    let (held, smooth) = ctx.input_mut(|i| {
        let held: Vec<Event> = i.events.iter().filter(|e| wheel(e)).cloned().collect();
        i.events.retain(|e| !wheel(e));
        (held, std::mem::take(&mut i.smooth_scroll_delta))
    });
    let out = show(ui);
    ctx.input_mut(|i| {
        i.events.extend(held);
        i.smooth_scroll_delta += smooth;
    });
    out
}

/// Lays `body` out in exactly the size the window was given and reports that size as its content, so a resizable
/// window keeps the size the user gave it: content that does not fit is clipped (scroll areas inside scroll it)
/// instead of stretching the window.
pub fn fixed_body<R>(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let rect = ui.available_rect_before_wrap();
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    let out = body(&mut child);
    ui.allocate_rect(rect, egui::Sense::hover());
    out
}

/// Adds text field `edit` and guards its keys ([`guard_text`]).
pub fn text_field(ui: &mut egui::Ui, edit: egui::TextEdit<'_>) -> egui::Response {
    let r = ui.add(edit);
    guard_text(ui.ctx(), r.id);
    r
}

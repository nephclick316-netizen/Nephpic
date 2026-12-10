use craft::layers::ui::tree::{LayerInfo, LayerTree};
use nephpic_color::{ColorMode, SampleType};
use nephpic_doc::{Document, Layer, LayerId};
use nephpic_engine::Session;
use nephpic_geom::Size;
use serde_json::json;

use super::PhotoLayers;
use crate::NephpicApp;

fn row(app: &NephpicApp, id: LayerId) -> LayerInfo {
    let document = app.session.active().unwrap();
    PhotoLayers::new(app, document, &Default::default(), false, None).info(&id)
}

#[test]
fn background_identity_uses_italics_in_each_document_mode() {
    for mode in [
        ColorMode::Rgb,
        ColorMode::Grayscale,
        ColorMode::Cmyk,
        ColorMode::Lab,
        ColorMode::Bitmap,
        ColorMode::Multichannel,
        ColorMode::Duotone,
        ColorMode::Indexed,
    ] {
        let mut document = Document::new("Mode fixture", Size::new(32, 24), mode, SampleType::U8);
        let mut background = Layer::raster("Localized background", document.pixel_format());
        background.locks.transparency = true;
        background.locks.position = true;
        let id = background.id;
        document.layers.push(background);
        assert!(document.is_background(id));

        let mut session = Session::new();
        session.add_document(document, None);
        let app = NephpicApp::new(session, crate::Services::default());
        let info = row(&app, id);
        let name = if mode == ColorMode::Indexed { "Index" } else { "Localized background" };
        assert_eq!(info.name, name, "{mode:?}");
        assert!(info.italic, "{mode:?}");
    }
}

#[test]
fn layer_from_background_returns_the_name_to_upright_even_if_the_name_is_retained() {
    let mut app = NephpicApp::new(Session::new(), crate::Services::default());
    app.run("file.new", json!({"width": 32, "height": 24})).unwrap();
    let id = app.session.active().unwrap().doc.background().unwrap().id;
    assert!(row(&app, id).italic);
    app.run("layer.new.layerFromBackground", json!({"name": "Background"})).unwrap();
    let info = row(&app, id);
    assert_eq!(info.name, "Background");
    assert!(!info.background);
    assert!(!info.italic);
}

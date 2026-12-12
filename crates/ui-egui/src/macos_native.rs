//! macOS native capabilities without any `unsafe` Rust code (`unsafe_code = "forbid"`):
//!
//! 1. **System-wide Screen Color Picker** (`AppKit::NSColorSampler`) — picks a color from
//!    anywhere on any display with Apple's native magnifying loupe, requiring no Screen
//!    Recording permission.
//! 2. **Instant On-Device Background Removal** (`Vision::VNGenerateForegroundInstanceMaskRequest`)
//!    — runs on the Apple Neural Engine (macOS 14+) in <150ms, completely offline, outputting
//!    a clean grayscale alpha mask that Nephpic applies as a non-destructive Layer Mask.
//! 3. **On-Device OCR** (`Vision::VNRecognizeTextRequest`) — extracts text blocks + bounding
//!    boxes from the active canvas so users or Nephclick AI can read or convert them to Type layers.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[cfg(target_os = "macos")]
const MACOS_HELPER_SWIFT: &str = r##"
import Foundation
import AppKit
import Vision
import CoreImage

let args = CommandLine.arguments
guard args.count >= 2 else {
    fputs("usage: nephpic-macos-helper <pick-color|remove-bg|ocr> ...\n", stderr)
    exit(2)
}

switch args[1] {
case "pick-color":
    let app = NSApplication.shared
    app.setActivationPolicy(.accessory)
    let sampler = NSColorSampler()
    sampler.show { selectedColor in
        if let color = selectedColor?.usingColorSpace(.sRGB) {
            let r = Int(round(color.redComponent * 255.0))
            let g = Int(round(color.greenComponent * 255.0))
            let b = Int(round(color.blueComponent * 255.0))
            print(String(format: "#%02X%02X%02X", r, g, b))
            fflush(stdout)
            exit(0)
        } else {
            exit(1)
        }
    }
    app.run()

case "remove-bg":
    guard args.count >= 4 else {
        fputs("usage: remove-bg <input.png> <output-mask.png>\n", stderr)
        exit(2)
    }
    if #available(macOS 14.0, *) {
        let inURL = URL(fileURLWithPath: args[2])
        let outURL = URL(fileURLWithPath: args[3])
        guard let ciImage = CIImage(contentsOf: inURL) else {
            fputs("failed to load input image\n", stderr)
            exit(1)
        }
        let handler = VNImageRequestHandler(ciImage: ciImage, options: [:])
        let request = VNGenerateForegroundInstanceMaskRequest()
        do {
            try handler.perform([request])
            guard let result = request.results?.first else {
                fputs("no foreground subject detected\n", stderr)
                exit(1)
            }
            let maskBuf = try result.generateScaledMaskForImage(forInstances: result.allInstances, from: handler)
            let maskCI = CIImage(cvPixelBuffer: maskBuf)
            let ctx = CIContext(options: nil)
            guard let cgMask = ctx.createCGImage(maskCI, from: maskCI.extent) else {
                fputs("failed to render mask image\n", stderr)
                exit(1)
            }
            let rep = NSBitmapImageRep(cgImage: cgMask)
            guard let png = rep.representation(using: .png, properties: [:]) else {
                fputs("failed to encode mask PNG\n", stderr)
                exit(1)
            }
            try png.write(to: outURL)
            exit(0)
        } catch {
            fputs("vision error: \(error.localizedDescription)\n", stderr)
            exit(1)
        }
    } else {
        fputs("VNGenerateForegroundInstanceMaskRequest requires macOS 14.0 or newer\n", stderr)
        exit(1)
    }

case "select-object-at":
    guard args.count >= 6 else {
        fputs("usage: select-object-at <input.png> <nx> <ny> <output-mask.png>\n", stderr)
        exit(2)
    }
    if #available(macOS 14.0, *) {
        let inURL = URL(fileURLWithPath: args[2])
        let nx = Double(args[3]) ?? 0.5
        let ny = Double(args[4]) ?? 0.5
        let outURL = URL(fileURLWithPath: args[5])
        guard let ciImage = CIImage(contentsOf: inURL) else {
            fputs("failed to load input image\n", stderr)
            exit(1)
        }
        let handler = VNImageRequestHandler(ciImage: ciImage, options: [:])
        let request = VNGenerateForegroundInstanceMaskRequest()
        do {
            try handler.perform([request])
            guard let result = request.results?.first else {
                fputs("no foreground instances found\n", stderr)
                exit(1)
            }
            let instBuf = result.instanceMask
            CVPixelBufferLockBaseAddress(instBuf, .readOnly)
            let w = CVPixelBufferGetWidth(instBuf)
            let h = CVPixelBufferGetHeight(instBuf)
            let bpr = CVPixelBufferGetBytesPerRow(instBuf)
            var pickedId: Int = 0
            if let base = CVPixelBufferGetBaseAddress(instBuf) {
                let ptr = base.assumingMemoryBound(to: UInt8.self)
                // Vision CVPixelBuffer origin is top-left in memory (row 0 = top)
                let cx = max(0, min(w - 1, Int(round(nx * Double(w - 1)))))
                let cy = max(0, min(h - 1, Int(round(ny * Double(h - 1)))))
                // Search tap point and small 5px neighborhood in case tap is right on an edge
                outer: for r in 0...5 {
                    for dy in -r...r {
                        for dx in -r...r {
                            let sx = cx + dx
                            let sy = cy + dy
                            if sx >= 0 && sx < w && sy >= 0 && sy < h {
                                let v = Int(ptr[sy * bpr + sx])
                                if v > 0 {
                                    pickedId = v
                                    break outer
                                }
                            }
                        }
                    }
                }
            }
            CVPixelBufferUnlockBaseAddress(instBuf, .readOnly)
            guard pickedId > 0 else {
                fputs("no foreground object at tapped point\n", stderr)
                exit(3)
            }
            let maskBuf = try result.generateScaledMaskForImage(forInstances: IndexSet(integer: pickedId), from: handler)
            let maskCI = CIImage(cvPixelBuffer: maskBuf)
            let ctx = CIContext(options: nil)
            guard let cgMask = ctx.createCGImage(maskCI, from: maskCI.extent) else {
                fputs("failed to render object mask\n", stderr)
                exit(1)
            }
            let rep = NSBitmapImageRep(cgImage: cgMask)
            guard let png = rep.representation(using: .png, properties: [:]) else {
                fputs("failed to encode mask PNG\n", stderr)
                exit(1)
            }
            try png.write(to: outURL)
            exit(0)
        } catch {
            fputs("vision object error: \(error.localizedDescription)\n", stderr)
            exit(1)
        }
    } else {
        fputs("select-object-at requires macOS 14.0+\n", stderr)
        exit(1)
    }

case "ocr":
    guard args.count >= 3 else {
        fputs("usage: ocr <input.png>\n", stderr)
        exit(2)
    }
    let inURL = URL(fileURLWithPath: args[2])
    guard let ciImage = CIImage(contentsOf: inURL) else {
        fputs("failed to load input image\n", stderr)
        exit(1)
    }
    let handler = VNImageRequestHandler(ciImage: ciImage, options: [:])
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.usesLanguageCorrection = true
    do {
        try handler.perform([request])
        var items: [[String: Any]] = []
        for obs in request.results ?? [] {
            if let top = obs.topCandidates(1).first {
                let b = obs.boundingBox
                items.append([
                    "text": top.string,
                    "x": b.origin.x,
                    "y": 1.0 - b.origin.y - b.size.height,
                    "w": b.size.width,
                    "h": b.size.height,
                    "confidence": Double(top.confidence)
                ])
            }
        }
        let jsonData = try JSONSerialization.data(withJSONObject: items, options: [])
        if let s = String(data: jsonData, encoding: .utf8) {
            print(s)
        }
        exit(0)
    } catch {
        fputs("ocr error: \(error.localizedDescription)\n", stderr)
        exit(1)
    }

case "scan-qr":
    guard args.count >= 3 else {
        fputs("usage: scan-qr <input.png>\n", stderr)
        exit(2)
    }
    let inURL = URL(fileURLWithPath: args[2])
    guard let ciImage = CIImage(contentsOf: inURL) else {
        fputs("failed to load input image\n", stderr)
        exit(1)
    }
    let handler = VNImageRequestHandler(ciImage: ciImage, options: [:])
    let request = VNDetectBarcodesRequest()
    do {
        try handler.perform([request])
        var items: [[String: Any]] = []
        for obs in request.results ?? [] {
            if let payload = obs.payloadStringValue, !payload.isEmpty {
                let b = obs.boundingBox
                items.append([
                    "payload": payload,
                    "symbology": obs.symbology.rawValue,
                    "x": b.origin.x,
                    "y": 1.0 - b.origin.y - b.size.height,
                    "w": b.size.width,
                    "h": b.size.height
                ])
            }
        }
        let jsonData = try JSONSerialization.data(withJSONObject: items, options: [])
        if let s = String(data: jsonData, encoding: .utf8) {
            print(s)
        }
        exit(0)
    } catch {
        fputs("scan-qr error: \(error.localizedDescription)\n", stderr)
        exit(1)
    }

case "qr-matrix":
    guard args.count >= 4 else {
        fputs("usage: qr-matrix <ec:L|M|Q|H> <payload_file>\n", stderr)
        exit(2)
    }
    let ec = args[2]
    let payloadData: Data
    do {
        payloadData = try Data(contentsOf: URL(fileURLWithPath: args[3]))
    } catch {
        fputs("failed to read payload: \(error.localizedDescription)\n", stderr)
        exit(1)
    }
    guard let filter = CIFilter(name: "CIQRCodeGenerator") else {
        fputs("CIQRCodeGenerator unavailable\n", stderr)
        exit(1)
    }
    filter.setValue(payloadData, forKey: "inputMessage")
    filter.setValue(ec, forKey: "inputCorrectionLevel")
    guard let output = filter.outputImage else {
        fputs("failed to generate QR image\n", stderr)
        exit(1)
    }
    let w = Int(output.extent.width.rounded())
    let h = Int(output.extent.height.rounded())
    let ctx = CIContext(options: [.workingColorSpace: NSNull()])
    guard let cg = ctx.createCGImage(output, from: output.extent) else {
        fputs("failed to create QR CGImage\n", stderr)
        exit(1)
    }
    let rep = NSBitmapImageRep(cgImage: cg)
    var bits = ""
    bits.reserveCapacity(w * h)
    for y in 0..<h {
        for x in 0..<w {
            let color = rep.colorAt(x: x, y: y)
            let dark = (color?.brightnessComponent ?? 1.0) < 0.5
            bits.append(dark ? "1" : "0")
        }
    }
    let outObj: [String: Any] = ["width": w, "height": h, "bits": bits]
    if let jsonData = try? JSONSerialization.data(withJSONObject: outObj, options: []),
       let s = String(data: jsonData, encoding: .utf8) {
        print(s)
        exit(0)
    }
    fputs("failed to encode QR matrix JSON\n", stderr)
    exit(1)

default:
    fputs("unknown command: \(args[1])\n", stderr)
    exit(2)
}
"##;

/// A single recognized barcode / QR code from macOS Vision.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ScannedBarcode {
    pub payload: String,
    pub symbology: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Raw QR code dark/light module matrix generated by macOS CoreImage (`CIQRCodeGenerator`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct QrMatrix {
    pub width: usize,
    pub height: usize,
    /// Row-major `'1'` (dark) / `'0'` (light) string of length `width * height`.
    pub bits: String,
}

/// A single recognized text region from macOS Vision OCR.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OcrTextBlock {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    #[serde(default)]
    pub confidence: f64,
}

/// Locate a bundled `nephpic-macos-helper` or compile it once on demand into the user's cache.
#[cfg(target_os = "macos")]
pub fn ensure_helper() -> Result<PathBuf, String> {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let bundled = dir.join("nephpic-macos-helper");
        if bundled.is_file() {
            return Ok(bundled);
        }
    }
    let cache_dir = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(".cache")
        .join("nephpic");
    std::fs::create_dir_all(&cache_dir).map_err(|e| format!("create cache dir: {e}"))?;
    let bin_path = cache_dir.join("nephpic-macos-helper-v3");
    if bin_path.is_file() {
        return Ok(bin_path);
    }
    let swift_path = cache_dir.join("nephpic-macos-helper-v3.swift");
    std::fs::write(&swift_path, MACOS_HELPER_SWIFT).map_err(|e| format!("write helper source: {e}"))?;
    let out = std::process::Command::new("swiftc")
        .args(["-O", "-framework", "AppKit", "-framework", "Vision", "-framework", "CoreImage"])
        .arg(&swift_path)
        .arg("-o")
        .arg(&bin_path)
        .output()
        .map_err(|e| format!("failed to run swiftc (install Xcode Command Line Tools): {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("swiftc failed: {stderr}"));
    }
    Ok(bin_path)
}

#[cfg(not(target_os = "macos"))]
pub fn ensure_helper() -> Result<PathBuf, String> {
    Err("macOS native helper is only available on macOS".to_string())
}

/// Launch Apple's native `NSColorSampler` loupe to pick a color from anywhere on any display.
/// Blocks the calling thread until the user clicks a color or presses Esc.
#[cfg(target_os = "macos")]
pub fn pick_screen_color_blocking() -> Result<[u8; 3], String> {
    let helper = ensure_helper()?;
    let out = std::process::Command::new(helper)
        .arg("pick-color")
        .output()
        .map_err(|e| format!("failed to launch screen color sampler: {e}"))?;
    if !out.status.success() {
        return Err("Screen color pick cancelled".to_string());
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    parse_hex_rgb(&text).ok_or_else(|| format!("unexpected color output: {text}"))
}

#[cfg(not(target_os = "macos"))]
pub fn pick_screen_color_blocking() -> Result<[u8; 3], String> {
    Err("System-wide screen color sampling is currently available on macOS".to_string())
}

/// Run Apple Vision foreground instance segmentation on `input_png` bytes and return grayscale mask PNG bytes.
#[cfg(target_os = "macos")]
pub fn remove_background_blocking(input_png: &[u8]) -> Result<Vec<u8>, String> {
    let helper = ensure_helper()?;
    let tmp = std::env::temp_dir().join(format!("nephpic-rmbg-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).map_err(|e| format!("temp dir: {e}"))?;
    let in_path = tmp.join("in.png");
    let out_path = tmp.join("mask.png");
    std::fs::write(&in_path, input_png).map_err(|e| format!("write input png: {e}"))?;
    let out = std::process::Command::new(helper)
        .arg("remove-bg")
        .arg(&in_path)
        .arg(&out_path)
        .output()
        .map_err(|e| format!("failed to run Vision background removal: {e}"))?;
    let res = if out.status.success() {
        std::fs::read(&out_path).map_err(|e| format!("read mask png: {e}"))
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    };
    let _ = std::fs::remove_file(&in_path);
    let _ = std::fs::remove_file(&out_path);
    res
}

#[cfg(not(target_os = "macos"))]
pub fn remove_background_blocking(_input_png: &[u8]) -> Result<Vec<u8>, String> {
    Err("On-device Vision background removal is available on macOS 14+".to_string())
}

/// Run Apple Vision OCR on `input_png` bytes and return recognized text blocks.
#[cfg(target_os = "macos")]
pub fn ocr_image_blocking(input_png: &[u8]) -> Result<Vec<OcrTextBlock>, String> {
    let helper = ensure_helper()?;
    let tmp = std::env::temp_dir().join(format!("nephpic-ocr-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).map_err(|e| format!("temp dir: {e}"))?;
    let in_path = tmp.join("in.png");
    std::fs::write(&in_path, input_png).map_err(|e| format!("write input png: {e}"))?;
    let out = std::process::Command::new(helper)
        .arg("ocr")
        .arg(&in_path)
        .output()
        .map_err(|e| format!("failed to run Vision OCR: {e}"))?;
    let _ = std::fs::remove_file(&in_path);
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(stdout.trim()).map_err(|e| format!("parse OCR JSON: {e}"))
}

#[cfg(not(target_os = "macos"))]
pub fn ocr_image_blocking(_input_png: &[u8]) -> Result<Vec<OcrTextBlock>, String> {
    Err("On-device Vision OCR is available on macOS".to_string())
}

/// Parse `#RRGGBB` into `[r, g, b]`.
pub fn parse_hex_rgb(s: &str) -> Option<[u8; 3]> {
    let hex = s.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some([r, g, b])
}

/// Format `[r, g, b]` as `#RRGGBB`.
pub fn format_hex_rgb(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

/// Encode the active document's flattened RGBA composite as PNG bytes (capped at `max_dim` for speed).
pub fn active_doc_png_bytes(app: &crate::NephpicApp, max_dim: u32) -> Result<(Vec<u8>, u32, u32), String> {
    let st = app.session.active().ok_or_else(|| "No active document".to_string())?;
    let rgba = nephpic_compose::thumbnail(&st.doc, max_dim);
    let image = nephpic_codecs::Image::from_u8(rgba.width, rgba.height, nephpic_codecs::ChannelLayout::Rgba, rgba.pixels)
        .map_err(|e| format!("build image: {e}"))?;
    let buf = nephpic_codecs::encode(&image, nephpic_codecs::Format::Png, &Default::default())
        .map_err(|e| format!("encode png: {e}"))?;
    Ok((buf, rgba.width, rgba.height))
}

/// Run instant macOS Vision background removal on the active document and apply the resulting
/// subject cutout as a non-destructive Layer Mask on the active layer.
pub fn run_instant_remove_background(app: &mut crate::NephpicApp) -> Result<String, String> {
    let (png_bytes, _, _) = active_doc_png_bytes(app, 2048)?;
    let mask_png = remove_background_blocking(&png_bytes)?;
    let decoded = nephpic_codecs::decode(&mask_png).map_err(|e| format!("decode mask: {e}"))?;
    let rgba = decoded.convert(nephpic_codecs::ChannelLayout::Rgba, nephpic_codecs::SampleType::U8);
    let mw = rgba.width();
    let mh = rgba.height();
    let mask_rgba = rgba.data();

    let st = app.session.active_mut().ok_or_else(|| "No active document".to_string())?;
    let doc_w = st.doc.size.width;
    let doc_h = st.doc.size.height;
    let Some(layer_id) = st.active_layer() else {
        return Err("No active layer to mask".to_string());
    };

    // Build a full-document grayscale mask resampled to doc_w x doc_h.
    let mut alpha = vec![0u8; (doc_w as usize) * (doc_h as usize)];
    for y in 0..doc_h {
        let sy = ((y as f64 + 0.5) * (mh as f64) / (doc_h as f64)).clamp(0.0, (mh.saturating_sub(1)) as f64) as u32;
        for x in 0..doc_w {
            let sx = ((x as f64 + 0.5) * (mw as f64) / (doc_w as f64)).clamp(0.0, (mw.saturating_sub(1)) as f64) as u32;
            let idx = ((sy * mw + sx) * 4) as usize;
            let lum = mask_rgba.get(idx).copied().unwrap_or(0);
            alpha[(y * doc_w + x) as usize] = lum;
        }
    }

    // Apply as a non-destructive layer mask on the active layer.
    let rect = nephpic_geom::Rect::from_size(nephpic_geom::Size::new(doc_w, doc_h));
    let surface = nephpic_raster::Surface::from_interleaved(nephpic_color::PixelFormat::GRAY8, rect, &alpha);
    let doc = std::sync::Arc::make_mut(st.doc_mut());
    if let Some(layer) = doc.layer_mut(layer_id) {
        layer.mask = Some(nephpic_doc::LayerMask { surface, enabled: true, linked: true, density: 1.0, feather: 0.0 });
    } else {
        return Err("Active layer not found".to_string());
    }
    st.record_damage();
    Ok("Background removed with macOS Vision and applied as a non-destructive Layer Mask.".to_string())
}

/// Run Apple Vision per-instance object selection at normalized document coordinates `(nx, ny)`.
#[cfg(target_os = "macos")]
pub fn select_object_at_blocking(input_png: &[u8], nx: f64, ny: f64) -> Result<Vec<u8>, String> {
    let helper = ensure_helper()?;
    let tmp = std::env::temp_dir().join(format!("nephpic-selobj-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).map_err(|e| format!("temp dir: {e}"))?;
    let in_path = tmp.join("in.png");
    let out_path = tmp.join("mask.png");
    std::fs::write(&in_path, input_png).map_err(|e| format!("write input png: {e}"))?;
    let out = std::process::Command::new(helper)
        .arg("select-object-at")
        .arg(&in_path)
        .arg(format!("{:.6}", nx.clamp(0.0, 1.0)))
        .arg(format!("{:.6}", ny.clamp(0.0, 1.0)))
        .arg(&out_path)
        .output()
        .map_err(|e| format!("failed to run Vision object selection: {e}"))?;
    let res = if out.status.success() {
        std::fs::read(&out_path).map_err(|e| format!("read mask png: {e}"))
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    };
    let _ = std::fs::remove_file(&in_path);
    let _ = std::fs::remove_file(&out_path);
    res
}

#[cfg(not(target_os = "macos"))]
pub fn select_object_at_blocking(_input_png: &[u8], _nx: f64, _ny: f64) -> Result<Vec<u8>, String> {
    Err("Vision object selection is available on macOS 14+".to_string())
}

/// Decode a grayscale Vision mask PNG and apply it as the active document's selection with full Undo support.
fn apply_mask_png_as_selection(app: &mut crate::NephpicApp, mask_png: &[u8], history_label: &str) -> Result<String, String> {
    let decoded = nephpic_codecs::decode(mask_png).map_err(|e| format!("decode mask: {e}"))?;
    let rgba = decoded.convert(nephpic_codecs::ChannelLayout::Rgba, nephpic_codecs::SampleType::U8);
    let mw = rgba.width();
    let mh = rgba.height();
    let mask_rgba = rgba.data();

    let st = app.session.active_mut().ok_or_else(|| "No active document".to_string())?;
    let doc_w = st.doc.size.width;
    let doc_h = st.doc.size.height;

    let mut alpha = vec![0u8; (doc_w as usize) * (doc_h as usize)];
    let mut non_zero = 0usize;
    for y in 0..doc_h {
        let sy = ((y as f64 + 0.5) * (mh as f64) / (doc_h as f64)).clamp(0.0, (mh.saturating_sub(1)) as f64) as u32;
        for x in 0..doc_w {
            let sx = ((x as f64 + 0.5) * (mw as f64) / (doc_w as f64)).clamp(0.0, (mw.saturating_sub(1)) as f64) as u32;
            let idx = ((sy * mw + sx) * 4) as usize;
            let lum = mask_rgba.get(idx).copied().unwrap_or(0);
            if lum > 12 {
                non_zero += 1;
            }
            alpha[(y * doc_w + x) as usize] = lum;
        }
    }
    if non_zero == 0 {
        return Err("No subject pixels detected".to_string());
    }

    let before = std::sync::Arc::clone(&st.doc);
    let rect = nephpic_geom::Rect::from_size(nephpic_geom::Size::new(doc_w, doc_h));
    let surface = nephpic_raster::Surface::from_interleaved(nephpic_color::PixelFormat::GRAY8, rect, &alpha);
    let doc = std::sync::Arc::make_mut(st.doc_mut());
    doc.selection = Some(surface);
    st.history.record(history_label, before, Default::default());
    st.record_damage();
    Ok(format!("{history_label} ({non_zero} px selected)"))
}

/// High-precision Select Subject powered by Apple Vision (`VNGenerateForegroundInstanceMaskRequest`).
pub fn run_vision_select_subject(app: &mut crate::NephpicApp) -> Result<String, String> {
    let (png_bytes, _, _) = active_doc_png_bytes(app, 2048)?;
    let mask_png = remove_background_blocking(&png_bytes)?;
    apply_mask_png_as_selection(app, &mask_png, "Select Subject (macOS Vision)")
}

/// Photoshop-style Tap-to-Select Object powered by Apple Vision per-instance segmentation.
pub fn run_vision_select_object_at(app: &mut crate::NephpicApp, doc_pt: [f64; 2]) -> Result<String, String> {
    let (doc_w, doc_h) = {
        let st = app.session.active().ok_or_else(|| "No active document".to_string())?;
        (st.doc.size.width.max(1) as f64, st.doc.size.height.max(1) as f64)
    };
    let nx = (doc_pt[0] / doc_w).clamp(0.0, 1.0);
    let ny = (doc_pt[1] / doc_h).clamp(0.0, 1.0);
    let (png_bytes, _, _) = active_doc_png_bytes(app, 2048)?;
    let mask_png = select_object_at_blocking(&png_bytes, nx, ny)?;
    apply_mask_png_as_selection(app, &mask_png, "Select Object (macOS Vision)")
}

/// Scans an image (PNG/JPEG bytes) for QR codes and barcodes using macOS Vision (`VNDetectBarcodesRequest`).
#[cfg(target_os = "macos")]
pub fn scan_qr_image_blocking(input_png: &[u8]) -> Result<Vec<ScannedBarcode>, String> {
    let helper = ensure_helper()?;
    let tmp = std::env::temp_dir().join(format!("nephpic_qr_in_{}.png", std::process::id()));
    std::fs::write(&tmp, input_png).map_err(|e| format!("write temp image: {e}"))?;
    let out = std::process::Command::new(helper).arg("scan-qr").arg(&tmp).output().map_err(|e| format!("run scan-qr: {e}"))?;
    let _ = std::fs::remove_file(&tmp);
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str::<Vec<ScannedBarcode>>(text.trim()).map_err(|e| format!("parse scan-qr json: {e}"))
}

#[cfg(not(target_os = "macos"))]
pub fn scan_qr_image_blocking(_input_png: &[u8]) -> Result<Vec<ScannedBarcode>, String> {
    Err("Vision QR scanning is currently available on macOS.".to_string())
}

/// Captures either the full screen (`region = false`) or an interactively selected screen region (`region = true`)
/// via macOS `screencapture` and decodes all QR codes / barcodes found in it.
#[cfg(target_os = "macos")]
pub fn scan_qr_screen_blocking(region: bool) -> Result<Vec<ScannedBarcode>, String> {
    let tmp = std::env::temp_dir().join(format!("nephpic_qr_screen_{}.png", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let mut cmd = std::process::Command::new("screencapture");
    if region {
        cmd.args(["-i", "-x"]);
    } else {
        cmd.arg("-x");
    }
    cmd.arg(&tmp);
    let status = cmd.status().map_err(|e| format!("run screencapture: {e}"))?;
    if !status.success() || !tmp.is_file() {
        let _ = std::fs::remove_file(&tmp);
        return Err(if region {
            "Screen region selection was cancelled.".to_string()
        } else {
            "Could not capture screen. Grant Screen Recording permission in System Settings > Privacy & Security.".to_string()
        });
    }
    let bytes = std::fs::read(&tmp).map_err(|e| format!("read capture: {e}"))?;
    let _ = std::fs::remove_file(&tmp);
    scan_qr_image_blocking(&bytes)
}

#[cfg(not(target_os = "macos"))]
pub fn scan_qr_screen_blocking(_region: bool) -> Result<Vec<ScannedBarcode>, String> {
    Err("Screen QR scanning is currently available on macOS.".to_string())
}

/// Generates a QR code dark/light module matrix via macOS CoreImage (`CIQRCodeGenerator`).
#[cfg(target_os = "macos")]
pub fn qr_matrix_macos_blocking(payload: &str, ec_level: &str) -> Result<QrMatrix, String> {
    if payload.is_empty() {
        return Err("QR payload is empty.".to_string());
    }
    let helper = ensure_helper()?;
    let tmp = std::env::temp_dir().join(format!("nephpic_qr_payload_{}.txt", std::process::id()));
    std::fs::write(&tmp, payload.as_bytes()).map_err(|e| format!("write payload: {e}"))?;
    let ec = match ec_level {
        "L" | "M" | "Q" | "H" => ec_level,
        _ => "M",
    };
    let out = std::process::Command::new(helper).args(["qr-matrix", ec]).arg(&tmp).output().map_err(|e| format!("run qr-matrix: {e}"))?;
    let _ = std::fs::remove_file(&tmp);
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str::<QrMatrix>(text.trim()).map_err(|e| format!("parse qr-matrix json: {e}"))
}

#[cfg(not(target_os = "macos"))]
pub fn qr_matrix_macos_blocking(_payload: &str, _ec_level: &str) -> Result<QrMatrix, String> {
    Err("CoreImage QR generation is currently available on macOS.".to_string())
}

/// Reads UTF-8 plain text from the OS clipboard.
pub fn read_clipboard_text() -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("pbpaste").output().map_err(|e| format!("pbpaste failed: {e}"))?;
        if !out.status.success() {
            return Err("Could not read clipboard.".to_string());
        }
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("System clipboard read is only wired on macOS.".to_string())
    }
}

/// Writes UTF-8 plain text to the OS clipboard.
pub fn write_clipboard_text(text: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use std::io::Write;
        let mut child = std::process::Command::new("pbcopy")
            .stdin(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("pbcopy failed: {e}"))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(text.as_bytes()).map_err(|e| format!("pbcopy write: {e}"))?;
        }
        let _ = child.wait();
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = text;
        Err("System clipboard write is only wired on macOS.".to_string())
    }
}

/// Opens a URL in the user's default browser.
pub fn open_url_in_browser(url: &str) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
    }
}

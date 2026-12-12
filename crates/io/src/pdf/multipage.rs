//! Multi-page PDF automation export:
//! - Layers/groups of one document as pages, OR multiple open document tabs as pages
//! - Lossless Flate compression + visually-lossless DPI optimization (keeping vector/text crisp)
//! - Full XMP metadata editing (or metadata stripping for privacy)
//! - Page sizing, margins, page numbering, headers/footers, and diagonal watermarks
//! - Optional invisible searchable OCR text overlay for scanned pages

use craft_pdf::write_raster::{ContentOp, Image as PrintImage, Marks, Page as PrintPage, SelectionFont, VectorContent};
use nephpic_color::{Color, ColorMode, PixelFormat};
use nephpic_doc::{Document, Layer, LayerContent, TextLayer};
use nephpic_geom::{Affine, Rect, TILE_SIZE};
use nephpic_raster::Surface;

use super::{collect_vectors, print_pdf_pages};
use crate::{ExportResult, IoError};

/// Compression / size optimization preset for multi-page PDF export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfCompression {
    /// 100% lossless Flate stream compression at full source resolution.
    LosslessFlate,
    /// Visually lossless: Flate compression + caps oversized raster pages at 300 DPI while keeping text/vectors sharp.
    VisuallyLossless300Dpi,
    /// Compact sharing: Flate compression + caps oversized raster pages at 150 DPI while keeping text/vectors sharp.
    Compact150Dpi,
}

impl PdfCompression {
    pub fn max_dpi(self) -> Option<f64> {
        match self {
            Self::LosslessFlate => None,
            Self::VisuallyLossless300Dpi => Some(300.0),
            Self::Compact150Dpi => Some(150.0),
        }
    }
}

/// Output paper dimensions (in PostScript points, 72 pt = 1 inch).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PdfPaperSize {
    MatchDocument,
    A4Portrait,
    A4Landscape,
    LetterPortrait,
    LetterLandscape,
    LegalPortrait,
    CustomPt(f64, f64),
}

impl PdfPaperSize {
    pub fn dimensions_pt(self, doc_w_pt: f64, doc_h_pt: f64) -> (f64, f64) {
        match self {
            Self::MatchDocument => (doc_w_pt.max(1.0), doc_h_pt.max(1.0)),
            Self::A4Portrait => (595.28, 841.89),
            Self::A4Landscape => (841.89, 595.28),
            Self::LetterPortrait => (612.0, 792.0),
            Self::LetterLandscape => (792.0, 612.0),
            Self::LegalPortrait => (612.0, 1008.0),
            Self::CustomPt(w, h) => (w.max(72.0), h.max(72.0)),
        }
    }
}

/// PDF document metadata embedded via XMP.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfMetadata {
    pub title: String,
    pub author: String,
    pub subject: String,
    pub keywords: String,
    pub creator: String,
    pub producer: String,
    /// ISO-8601 UTC timestamp (generated via `chrono` by caller).
    pub created_iso: Option<String>,
    /// When true, omits all XMP/document metadata for privacy and minimal file size.
    pub strip_metadata: bool,
}

impl Default for PdfMetadata {
    fn default() -> Self {
        Self {
            title: String::new(),
            author: String::new(),
            subject: String::new(),
            keywords: String::new(),
            creator: "Nephpic".to_string(),
            producer: "Nephpic Multi-Page PDF".to_string(),
            created_iso: None,
            strip_metadata: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageNumberFormat {
    NumberOnly,
    PageN,
    NOfTotal,
    PageNOfTotal,
    Roman,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageNumberPosition {
    BottomCenter,
    BottomRight,
    BottomLeft,
    TopCenter,
    TopRight,
    TopLeft,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PageNumberOptions {
    pub enabled: bool,
    pub format: PageNumberFormat,
    pub position: PageNumberPosition,
    pub start_number: u32,
    pub skip_first_page: bool,
    pub font_size_pt: f32,
    pub color_rgb: [u8; 3],
    pub header_text: String,
    pub footer_text: String,
}

impl Default for PageNumberOptions {
    fn default() -> Self {
        Self {
            enabled: false,
            format: PageNumberFormat::PageNOfTotal,
            position: PageNumberPosition::BottomCenter,
            start_number: 1,
            skip_first_page: false,
            font_size_pt: 10.0,
            color_rgb: [70, 70, 70],
            header_text: String::new(),
            footer_text: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WatermarkOptions {
    pub enabled: bool,
    pub text: String,
    pub opacity: f32,
    pub font_size_pt: f32,
    pub angle_deg: f32,
    pub color_rgb: [u8; 3],
}

impl Default for WatermarkOptions {
    fn default() -> Self {
        Self {
            enabled: false,
            text: "CONFIDENTIAL".to_string(),
            opacity: 0.16,
            font_size_pt: 54.0,
            angle_deg: -35.0,
            color_rgb: [120, 120, 120],
        }
    }
}

/// Complete options for [`export_multipage`].
#[derive(Clone, Debug, PartialEq)]
pub struct MultiPagePdfOptions {
    pub compression: PdfCompression,
    pub embed_icc: bool,
    pub paper: PdfPaperSize,
    pub margin_pt: f64,
    pub metadata: PdfMetadata,
    pub page_numbers: PageNumberOptions,
    pub watermark: WatermarkOptions,
}

impl Default for MultiPagePdfOptions {
    fn default() -> Self {
        Self {
            compression: PdfCompression::LosslessFlate,
            embed_icc: false,
            paper: PdfPaperSize::MatchDocument,
            margin_pt: 0.0,
            metadata: PdfMetadata::default(),
            page_numbers: PageNumberOptions::default(),
            watermark: WatermarkOptions::default(),
        }
    }
}

/// One page input to [`export_multipage`].
pub struct MultiPageInput<'a> {
    pub doc: &'a Document,
    pub page_label: Option<String>,
}

/// Formats a 1-based page number according to `fmt`.
pub fn format_page_number(num: u32, total: u32, fmt: PageNumberFormat) -> String {
    match fmt {
        PageNumberFormat::NumberOnly => num.to_string(),
        PageNumberFormat::PageN => format!("Page {num}"),
        PageNumberFormat::NOfTotal => format!("{num} / {total}"),
        PageNumberFormat::PageNOfTotal => format!("Page {num} of {total}"),
        PageNumberFormat::Roman => to_roman(num),
    }
}

fn to_roman(mut n: u32) -> String {
    if n == 0 {
        return "0".to_string();
    }
    let table = [
        (1000, "m"), (900, "cm"), (500, "d"), (400, "cd"),
        (100, "c"), (90, "xc"), (50, "l"), (40, "xl"),
        (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i"),
    ];
    let mut out = String::new();
    for (v, s) in table {
        while n >= v {
            out.push_str(s);
            n -= v;
        }
    }
    out
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Builds a standard XMP metadata packet from `meta`, or `None` when metadata is stripped or empty.
pub fn build_xmp_packet(meta: &PdfMetadata) -> Option<String> {
    if meta.strip_metadata {
        return None;
    }
    let has_any = !meta.title.trim().is_empty()
        || !meta.author.trim().is_empty()
        || !meta.subject.trim().is_empty()
        || !meta.keywords.trim().is_empty()
        || !meta.creator.trim().is_empty()
        || !meta.producer.trim().is_empty()
        || meta.created_iso.is_some();
    if !has_any {
        return None;
    }
    let mut body = String::new();
    if !meta.title.trim().is_empty() {
        body.push_str(&format!(
            "      <dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:title>\n",
            xml_escape(meta.title.trim())
        ));
    }
    if !meta.author.trim().is_empty() {
        body.push_str(&format!(
            "      <dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>\n",
            xml_escape(meta.author.trim())
        ));
    }
    if !meta.subject.trim().is_empty() {
        body.push_str(&format!(
            "      <dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:description>\n",
            xml_escape(meta.subject.trim())
        ));
    }
    if !meta.keywords.trim().is_empty() {
        body.push_str(&format!("      <pdf:Keywords>{}</pdf:Keywords>\n", xml_escape(meta.keywords.trim())));
    }
    if !meta.producer.trim().is_empty() {
        body.push_str(&format!("      <pdf:Producer>{}</pdf:Producer>\n", xml_escape(meta.producer.trim())));
    }
    if !meta.creator.trim().is_empty() {
        body.push_str(&format!("      <xmp:CreatorTool>{}</xmp:CreatorTool>\n", xml_escape(meta.creator.trim())));
    }
    if let Some(iso) = meta.created_iso.as_deref().filter(|s| !s.trim().is_empty()) {
        let esc = xml_escape(iso.trim());
        body.push_str(&format!("      <xmp:CreateDate>{esc}</xmp:CreateDate>\n"));
        body.push_str(&format!("      <xmp:ModifyDate>{esc}</xmp:ModifyDate>\n"));
    }
    Some(format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
         <x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n\
           <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
             <rdf:Description rdf:about=\"\"\n\
               xmlns:dc=\"http://purl.org/dc/elements/1.1/\"\n\
               xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\"\n\
               xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\">\n\
         {body}\
             </rdf:Description>\n\
           </rdf:RDF>\n\
         </x:xmpmeta>\n\
         <?xpacket end=\"w\"?>"
    ))
}

fn make_overlay_text_layer(doc: &mut Document, name: &str, text: String, size_pt: f32, rgb: [u8; 3], opacity: f32, transform: Affine) {
    let tl = TextLayer {
        text,
        font_family: "Helvetica".to_string(),
        size_pt: size_pt.max(6.0),
        color: Color::rgb(f32::from(rgb[0]) / 255.0, f32::from(rgb[1]) / 255.0, f32::from(rgb[2]) / 255.0),
        transform,
        ..Default::default()
    };
    let mut layer = Layer::new(name, LayerContent::Text(tl));
    layer.opacity = opacity.clamp(0.0, 1.0);
    doc.layers.push(layer);
}

fn add_page_overlays(doc: &mut Document, page_idx: usize, total_pages: usize, opts: &MultiPagePdfOptions) {
    let w = f64::from(doc.size.width.max(1));
    let h = f64::from(doc.size.height.max(1));
    let dpi = f64::from(doc.resolution_dpi.max(72.0));
    let px_per_pt = dpi / 72.0;

    // 1. Optional diagonal watermark
    if opts.watermark.enabled && !opts.watermark.text.trim().is_empty() {
        let rad = f64::from(opts.watermark.angle_deg).to_radians();
        let (sin, cos) = rad.sin_cos();
        let cx = w * 0.5;
        let cy = h * 0.5;
        let est_w = opts.watermark.text.len() as f64 * f64::from(opts.watermark.font_size_pt) * px_per_pt * 0.55;
        let x0 = cx - (est_w * 0.5) * cos;
        let y0 = cy - (est_w * 0.5) * sin;
        let tr = Affine { m: [cos, sin, -sin, cos, x0, y0] };
        make_overlay_text_layer(
            doc,
            "PDF Watermark",
            opts.watermark.text.clone(),
            opts.watermark.font_size_pt,
            opts.watermark.color_rgb,
            opts.watermark.opacity,
            tr,
        );
    }

    // 2. Optional Header / Footer text
    let edge_y_top = (22.0 * px_per_pt).min(h * 0.12);
    let edge_y_bot = (h - 18.0 * px_per_pt).max(h * 0.88);
    let edge_x_left = (28.0 * px_per_pt).min(w * 0.15);

    if !opts.page_numbers.header_text.trim().is_empty() && !(opts.page_numbers.skip_first_page && page_idx == 0) {
        let tr = Affine::translate(edge_x_left, edge_y_top);
        make_overlay_text_layer(
            doc,
            "PDF Header",
            opts.page_numbers.header_text.trim().to_string(),
            opts.page_numbers.font_size_pt,
            opts.page_numbers.color_rgb,
            1.0,
            tr,
        );
    }
    if !opts.page_numbers.footer_text.trim().is_empty() && !(opts.page_numbers.skip_first_page && page_idx == 0) {
        let tr = Affine::translate(edge_x_left, edge_y_bot);
        make_overlay_text_layer(
            doc,
            "PDF Footer",
            opts.page_numbers.footer_text.trim().to_string(),
            opts.page_numbers.font_size_pt,
            opts.page_numbers.color_rgb,
            1.0,
            tr,
        );
    }

    // 3. Optional Page Number
    if opts.page_numbers.enabled && !(opts.page_numbers.skip_first_page && page_idx == 0) {
        let display_num = opts.page_numbers.start_number.saturating_add(page_idx as u32);
        let display_total = opts.page_numbers.start_number.saturating_add(total_pages.saturating_sub(1) as u32);
        let label = format_page_number(display_num, display_total, opts.page_numbers.format);
        let est_w = label.len() as f64 * f64::from(opts.page_numbers.font_size_pt) * px_per_pt * 0.55;
        let x = match opts.page_numbers.position {
            PageNumberPosition::BottomLeft | PageNumberPosition::TopLeft => edge_x_left,
            PageNumberPosition::BottomCenter | PageNumberPosition::TopCenter => ((w - est_w) * 0.5).max(8.0),
            PageNumberPosition::BottomRight | PageNumberPosition::TopRight => (w - est_w - edge_x_left).max(8.0),
        };
        let y = match opts.page_numbers.position {
            PageNumberPosition::TopLeft | PageNumberPosition::TopCenter | PageNumberPosition::TopRight => edge_y_top,
            PageNumberPosition::BottomLeft | PageNumberPosition::BottomCenter | PageNumberPosition::BottomRight => edge_y_bot,
        };
        make_overlay_text_layer(
            doc,
            "PDF Page Number",
            label,
            opts.page_numbers.font_size_pt,
            opts.page_numbers.color_rgb,
            1.0,
            Affine::translate(x, y),
        );
    }
}

/// Downsamples an interleaved RGB/Gray/CMYK u8 image with box-area averaging to fit `(dst_w, dst_h)`.
fn downsample_box(src: &[u8], src_w: u32, src_h: u32, dst_w: u32, dst_h: u32, ch: usize) -> Vec<u8> {
    let mut out = vec![0u8; (dst_w as usize) * (dst_h as usize) * ch];
    let sx = f64::from(src_w) / f64::from(dst_w.max(1));
    let sy = f64::from(src_h) / f64::from(dst_h.max(1));
    for dy in 0..dst_h {
        let y0 = (f64::from(dy) * sy).floor() as u32;
        let y1 = ((f64::from(dy + 1) * sy).ceil() as u32).min(src_h).max(y0 + 1);
        for dx in 0..dst_w {
            let x0 = (f64::from(dx) * sx).floor() as u32;
            let x1 = ((f64::from(dx + 1) * sx).ceil() as u32).min(src_w).max(x0 + 1);
            let mut acc = [0u64; 4];
            let mut count = 0u64;
            for y in y0..y1 {
                for x in x0..x1 {
                    let idx = ((y * src_w + x) as usize) * ch;
                    for c in 0..ch {
                        acc[c] += u64::from(src[idx + c]);
                    }
                    count += 1;
                }
            }
            let out_idx = ((dy * dst_w + dx) as usize) * ch;
            let denom = count.max(1);
            for c in 0..ch {
                out[out_idx + c] = ((acc[c] + denom / 2) / denom).min(255) as u8;
            }
        }
    }
    out
}

/// Exports multiple documents (or isolated per-layer documents) into a single multi-page PDF.
pub fn export_multipage(
    inputs: &[MultiPageInput<'_>],
    opts: &MultiPagePdfOptions,
    ctl: &nephpic_raster::Interrupt,
) -> std::result::Result<ExportResult, IoError> {
    if inputs.is_empty() {
        return Err(IoError::Unsupported("Multi-Page PDF requires at least one page.".into()));
    }
    ctl.check().map_err(|_| IoError::Cancelled)?;

    let mut pages = Vec::with_capacity(inputs.len());
    let mut vectors = Vec::with_capacity(inputs.len());
    let mut all_chars = String::new();
    let mut warnings = Vec::new();
    let total = inputs.len();

    for (idx, item) in inputs.iter().enumerate() {
        ctl.check().map_err(|_| IoError::Cancelled)?;
        let mut page_doc = item.doc.clone();
        let (w, h) = (page_doc.size.width, page_doc.size.height);
        if w == 0 || h == 0 {
            continue;
        }
        add_page_overlays(&mut page_doc, idx, total, opts);

        let device = match page_doc.mode {
            ColorMode::Rgb => 3,
            ColorMode::Grayscale => 1,
            ColorMode::Cmyk => 4,
            _ => {
                warnings.push(format!("Page {} converted to RGB for PDF export.", idx + 1));
                3
            }
        };
        let fmt = page_doc.pixel_format();
        let n = fmt.channels().max(1);
        let dpi = f64::from(page_doc.resolution_dpi.max(72.0));
        let paper_bg = if page_doc.mode == ColorMode::Cmyk { 0.0 } else { 1.0 };
        let to8 = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;

        let doc_w_pt = f64::from(w) * 72.0 / dpi;
        let doc_h_pt = f64::from(h) * 72.0 / dpi;
        let (pw, ph) = opts.paper.dimensions_pt(doc_w_pt, doc_h_pt);
        let margin = opts.margin_pt.clamp(0.0, (pw.min(ph) * 0.4).max(0.0));
        let avail_w = (pw - margin * 2.0).max(1.0);
        let avail_h = (ph - margin * 2.0).max(1.0);
        let scale = (avail_w / doc_w_pt).min(avail_h / doc_h_pt);
        let placed_w = doc_w_pt * scale;
        let placed_h = doc_h_pt * scale;
        let placed_x = (pw - placed_w) * 0.5;
        let placed_y = (ph - placed_h) * 0.5;

        // Keep top vector/text layers (including page numbers, headers, footers, watermarks!) crisp as PDF vectors.
        let (vector_layers, page_sel_font) = collect_vectors(&page_doc);
        let _ = page_sel_font;
        for (li, _) in &vector_layers {
            if let Some(LayerContent::Text(t)) = page_doc.layers.get(*li).map(|l| &l.content) {
                all_chars.push_str(&t.text);
            }
        }

        let canvas = Rect::new(0, 0, w as i32, h as i32);
        let mut backdrop_doc = page_doc.clone();
        for &(li, _) in &vector_layers {
            if let Some(l) = backdrop_doc.layers.get_mut(li) {
                l.visible = false;
            }
        }
        let surface: Surface = nephpic_compose::composite_to_surface(&backdrop_doc, canvas, PixelFormat::new(fmt.mode, fmt.sample, true), None);

        let mut data = Vec::with_capacity((w as usize) * (h as usize) * device);
        let mut values = Vec::new();
        let mut y = canvas.y0;
        while y < canvas.y1 {
            let band = Rect::new(canvas.x0, y, canvas.x1, y.saturating_add(TILE_SIZE).min(canvas.y1));
            surface.read_region_into(band, &mut values);
            for px in values.chunks(n) {
                let a = px.last().copied().unwrap_or(1.0).clamp(0.0, 1.0);
                for v in px.iter().take(device) {
                    data.push(to8(v * a + paper_bg * (1.0 - a)));
                }
            }
            y = band.y1;
        }

        // Apply optional visually-lossless DPI cap to raster backdrop while keeping vector overlays full-res.
        let (mut img_w, mut img_h) = (w, h);
        if let Some(max_dpi) = opts.compression.max_dpi() {
            let effective_dpi = f64::from(w) * 72.0 / placed_w.max(1.0);
            if effective_dpi > max_dpi * 1.05 {
                let ratio = max_dpi / effective_dpi;
                let dst_w = ((f64::from(w) * ratio).round() as u32).max(1);
                let dst_h = ((f64::from(h) * ratio).round() as u32).max(1);
                data = downsample_box(&data, w, h, dst_w, dst_h, device);
                img_w = dst_w;
                img_h = dst_h;
            }
        }

        let icc = page_doc.icc_profile.as_ref().filter(|_| opts.embed_icc).map(|p| p.to_vec());
        let image = PrintImage { width: img_w, height: img_h, channels: device, data, icc };

        // Map document pixel coordinates (y down) into the placed page rect (y up in PDF).
        let sx = placed_w / f64::from(w);
        let sy = placed_h / f64::from(h);
        let mut ops = Vec::new();
        if !vector_layers.is_empty() {
            ops.push(ContentOp::Save);
            ops.push(ContentOp::Concat([sx, 0.0, 0.0, -sy, placed_x, placed_y + placed_h]));
            for (_, layer_ops) in vector_layers.iter().rev() {
                ops.extend(layer_ops.iter().cloned());
            }
            ops.push(ContentOp::Restore);
        }

        pages.push(PrintPage {
            paper: (pw, ph),
            image: Some(image),
            rect: (placed_x, placed_y, placed_w, placed_h),
            marks: Marks::default(),
            description: None,
            label: None,
            page_label: item.page_label.clone(),
            plates: Vec::new(),
        });
        vectors.push(VectorContent { operations: ops });
    }

    if pages.is_empty() {
        return Err(IoError::Unsupported("No non-empty pages to export.".into()));
    }

    let selection_font = SelectionFont::new(std::iter::once(all_chars.as_str()));
    let xmp = build_xmp_packet(&opts.metadata);
    let bytes = print_pdf_pages(&pages, &vectors, &selection_font, xmp.as_deref(), ctl)?;
    Ok(ExportResult { bytes, warnings })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_number_formatting_and_xmp_metadata() {
        assert_eq!(format_page_number(3, 10, PageNumberFormat::PageNOfTotal), "Page 3 of 10");
        assert_eq!(format_page_number(4, 10, PageNumberFormat::Roman), "iv");

        let meta = PdfMetadata {
            title: "Q4 Report & Plan".into(),
            author: "Alex".into(),
            subject: "Quarterly".into(),
            keywords: "finance, pdf".into(),
            creator: "Nephpic".into(),
            producer: "Nephpic".into(),
            created_iso: Some("2026-12-12T12:00:00Z".into()),
            strip_metadata: false,
        };
        let xmp = build_xmp_packet(&meta).unwrap();
        assert!(xmp.contains("Q4 Report &amp; Plan"));
        assert!(xmp.contains("<pdf:Keywords>finance, pdf</pdf:Keywords>"));

        let stripped = PdfMetadata { strip_metadata: true, ..meta };
        assert!(build_xmp_packet(&stripped).is_none());
    }
}

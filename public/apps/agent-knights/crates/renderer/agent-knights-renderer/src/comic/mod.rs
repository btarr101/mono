//! Deterministic comic preview renderer.
//!
//! Turns a validated storyboard + manga script + panel prompts + art bible into
//! standalone SVG pages (illustrative vector art or model-generated panel plates,
//! plus expressive lettering), an `index.html` gallery, and a render manifest.
//! No randomness, no timestamps.

use std::{
    collections::HashMap,
    f32::consts::{FRAC_PI_2, TAU},
    fmt::Write as _,
    fs,
    path::Path,
    process::Command,
};

use agent_knights_artifacts::{
    ArtBible, CardArtReference, DialogueKind, DialogueLine, MangaPanel, MangaScript, PanelImages, PanelPrompt, PanelPrompts,
    PanelWeight, RenderManifest, RenderedPanel, SCHEMA_VERSION, Storyboard, StoryboardFrame, StoryboardPage, sniff_image_mime,
};
use anyhow::{Context, Result, bail};
use base64::{Engine as _, engine::general_purpose::STANDARD};

const PAGE_WIDTH: f32 = 1000.0;
const PAGE_HEIGHT: f32 = 1400.0;
/// Default pixel width of exported final raster pages (3x the 1000px SVG page).
pub const HIGH_RES_PAGE_WIDTH: u32 = 3000;
/// Default pixel height of exported final raster pages (3x the 1400px SVG page).
pub const HIGH_RES_PAGE_HEIGHT: u32 = 4200;
const PAGE_MARGIN: f32 = 40.0;
const BOX_PADDING: f32 = 7.0;
const BOARD_STATE_FONT_SIZE: f32 = 6.2;
const NARRATION_FONT_SIZE: f32 = 8.8;
const DIALOGUE_FONT_SIZE: f32 = 9.2;
const SPEAKER_FONT_SIZE: f32 = 8.0;
const FONT_FAMILY: &str = "Arial, Helvetica, sans-serif";
const SFX_FONT_FAMILY: &str = "Impact, 'Arial Black', Arial, sans-serif";
const INK: &str = "#141414";
const PAPER: &str = "#f5f5f5";
const ACCENT: &str = "#141414";
const SFX_BURST: &str = "#d9d9d9";
const INDEX_STYLE: &str = r##"
body {
  margin: 0;
  padding: 24px;
  background: radial-gradient(circle at top, #2b2b34 0%, #15151a 70%);
  color: #f5f5f5;
  font-family: Arial, Helvetica, sans-serif;
}
h1 {
  font-size: 22px;
  font-weight: 700;
  letter-spacing: 0.04em;
  margin: 0 0 24px;
}
main {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 28px;
}
figure {
  margin: 0;
}
img {
  display: block;
  width: min(900px, 100%);
  height: auto;
  background: #ffffff;
  border-radius: 4px;
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.45);
}
figcaption {
  margin-top: 8px;
  font-size: 13px;
  color: #b9b9c4;
  text-align: center;
}
"##;

/// Result of a comic preview render: the manifest plus each written page's
/// relative path (e.g. `pages/page-01.svg`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComicRenderOutput {
    pub render_manifest: RenderManifest,
    pub page_paths: Vec<String>,
}

/// Render a mock illustrated SVG preview of the storyboard into `out_dir`.
///
/// Writes `pages/page-NN.svg` per storyboard page, `index.html`, and
/// `render-manifest.json`. Output is byte-for-byte deterministic for the same
/// inputs.
pub fn render_preview(
    storyboard: &Storyboard,
    script: &MangaScript,
    prompts: &PanelPrompts,
    art_bible: &ArtBible,
    out_dir: &Path,
) -> Result<ComicRenderOutput> {
    render_preview_internal(storyboard, script, prompts, art_bible, &HashMap::new(), out_dir)
}

/// Render the storyboard with model-generated panel plates embedded into each
/// frame (base64 data URIs so the SVGs stay standalone), then overlay the same
/// deterministic borders and lettering. Panels missing from `panel_images`
/// fall back to the illustrated vector art.
pub fn render_preview_with_plates(
    storyboard: &Storyboard,
    script: &MangaScript,
    prompts: &PanelPrompts,
    art_bible: &ArtBible,
    panel_images: &PanelImages,
    art_root: &Path,
    out_dir: &Path,
) -> Result<ComicRenderOutput> {
    let plates = load_plates(panel_images, art_root)?;
    render_preview_internal(storyboard, script, prompts, art_bible, &plates, out_dir)
}

/// Rasterize rendered SVG pages into high-resolution PNG finals under
/// `<out_dir>/final/`. Uses `rsvg-convert` (librsvg); set
/// `AGENT_KNIGHTS_RSVG_CONVERT` to override the binary path.
pub fn render_high_res_pages(page_paths: &[String], out_dir: &Path, width: u32, height: u32) -> Result<Vec<String>> {
    if page_paths.is_empty() {
        return Ok(Vec::new());
    }
    let tool = std::env::var("AGENT_KNIGHTS_RSVG_CONVERT").unwrap_or_else(|_| "rsvg-convert".to_owned());
    let final_dir = out_dir.join("final");
    fs::create_dir_all(&final_dir).with_context(|| format!("create final image directory {}", final_dir.display()))?;
    let mut outputs = Vec::with_capacity(page_paths.len());
    for page_path in page_paths {
        let svg_path = out_dir.join(page_path);
        let stem = Path::new(page_path)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .with_context(|| format!("page path `{page_path}` has no file stem"))?;
        let file_name = format!("{stem}.png");
        let png_path = final_dir.join(&file_name);
        let output = Command::new(&tool)
            .arg("--width")
            .arg(width.to_string())
            .arg("--height")
            .arg(height.to_string())
            .arg("--output")
            .arg(&png_path)
            .arg(&svg_path)
            .output()
            .with_context(|| {
                format!(
                    "run {tool} to rasterize {} (install librsvg/rsvg-convert or set AGENT_KNIGHTS_RSVG_CONVERT)",
                    svg_path.display()
                )
            })?;
        if !output.status.success() {
            bail!(
                "{tool} failed for {}: {}",
                svg_path.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        outputs.push(format!("final/{file_name}"));
    }
    Ok(outputs)
}

#[derive(Clone)]
struct PlateData {
    data_uri: String,
    detail: Option<DetailMap>,
}

/// Coarse edge-energy map of a panel plate used to place text in quiet areas.
#[derive(Clone)]
struct DetailMap {
    cols: usize,
    rows: usize,
    scores: Vec<f32>,
}

impl DetailMap {
    fn from_image_bytes(bytes: &[u8]) -> Option<Self> {
        let image = image::load_from_memory(bytes).ok()?;
        let gray = image.to_luma8();
        let width = gray.width();
        let height = gray.height();
        if width < 2 || height < 2 {
            return None;
        }
        let cols = 8usize;
        let rows = 10usize;
        let mut sums = vec![0.0_f32; cols * rows];
        let mut counts = vec![0_u32; cols * rows];
        let step_x = (width / 160).max(1);
        let step_y = (height / 160).max(1);
        let mut y = 0;
        while y + 1 < height {
            let mut x = 0;
            while x + 1 < width {
                let luma = gray.get_pixel(x, y)[0] as i32;
                let right = gray.get_pixel(x + 1, y)[0] as i32;
                let down = gray.get_pixel(x, y + 1)[0] as i32;
                let gradient = ((luma - right).abs() + (luma - down).abs()) as f32;
                let col = ((x as usize * cols) / width as usize).min(cols - 1);
                let row = ((y as usize * rows) / height as usize).min(rows - 1);
                let index = row * cols + col;
                sums[index] += gradient;
                counts[index] += 1;
                x += step_x;
            }
            y += step_y;
        }
        let mut scores = sums
            .into_iter()
            .zip(counts)
            .map(|(sum, count)| if count > 0 { sum / count as f32 } else { 0.0 })
            .collect::<Vec<_>>();
        let max = scores.iter().copied().fold(0.0_f32, f32::max).max(1.0);
        for score in &mut scores {
            *score = (*score / max).clamp(0.0, 1.0);
        }
        Some(Self { cols, rows, scores })
    }

    fn rect_density(&self, rect: Rect, panel_rect: Rect) -> f32 {
        if panel_rect.width <= 0.0 || panel_rect.height <= 0.0 {
            return 0.0;
        }
        let nx0 = ((rect.x - panel_rect.x) / panel_rect.width).clamp(0.0, 1.0);
        let ny0 = ((rect.y - panel_rect.y) / panel_rect.height).clamp(0.0, 1.0);
        let nx1 = ((rect.right() - panel_rect.x) / panel_rect.width).clamp(0.0, 1.0);
        let ny1 = ((rect.bottom() - panel_rect.y) / panel_rect.height).clamp(0.0, 1.0);
        if nx1 <= nx0 || ny1 <= ny0 {
            return 0.0;
        }
        let mut weighted = 0.0;
        let mut total = 0.0;
        for row in 0..self.rows {
            let cell_y0 = row as f32 / self.rows as f32;
            let cell_y1 = (row + 1) as f32 / self.rows as f32;
            let overlap_y = (ny1.min(cell_y1) - ny0.max(cell_y0)).max(0.0);
            if overlap_y <= 0.0 {
                continue;
            }
            for col in 0..self.cols {
                let cell_x0 = col as f32 / self.cols as f32;
                let cell_x1 = (col + 1) as f32 / self.cols as f32;
                let overlap_x = (nx1.min(cell_x1) - nx0.max(cell_x0)).max(0.0);
                if overlap_x <= 0.0 {
                    continue;
                }
                let area = overlap_x * overlap_y;
                weighted += self.scores[row * self.cols + col] * area;
                total += area;
            }
        }
        if total > 0.0 { weighted / total } else { 0.0 }
    }
}

fn load_plates(panel_images: &PanelImages, art_root: &Path) -> Result<HashMap<String, PlateData>> {
    let mut plates = HashMap::with_capacity(panel_images.panels.len());
    for panel in &panel_images.panels {
        let path = art_root.join(&panel.image_path);
        let bytes = fs::read(&path).with_context(|| format!("read panel plate {}", path.display()))?;
        if bytes.is_empty() {
            bail!("panel plate {} is empty", path.display());
        }
        let mime_type = plate_mime_type(&bytes, &panel.image_path);
        let detail = DetailMap::from_image_bytes(&bytes);
        plates.insert(
            panel.panel_id.clone(),
            PlateData {
                data_uri: format!("data:{mime_type};base64,{}", STANDARD.encode(bytes)),
                detail,
            },
        );
    }
    Ok(plates)
}

fn plate_mime_type(bytes: &[u8], source_path: &str) -> &'static str {
    if let Some(mime_type) = sniff_image_mime(bytes) {
        return mime_type;
    }
    match Path::new(source_path).extension().and_then(|extension| extension.to_str()) {
        Some("jpg") => "image/jpeg",
        Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        _ => "image/png",
    }
}

fn render_preview_internal(
    storyboard: &Storyboard,
    script: &MangaScript,
    prompts: &PanelPrompts,
    art_bible: &ArtBible,
    plates: &HashMap<String, PlateData>,
    out_dir: &Path,
) -> Result<ComicRenderOutput> {
    let panels_by_id: HashMap<&str, &MangaPanel> = script
        .scenes
        .iter()
        .flat_map(|scene| scene.panels.iter())
        .map(|panel| (panel.panel_id.as_str(), panel))
        .collect();
    let prompts_by_id: HashMap<&str, &PanelPrompt> = prompts
        .panels
        .iter()
        .map(|prompt| (prompt.panel_id.as_str(), prompt))
        .collect();

    let pages_dir = out_dir.join("pages");
    if pages_dir.exists() {
        fs::remove_dir_all(&pages_dir).with_context(|| format!("clear pages directory {}", pages_dir.display()))?;
    }
    fs::create_dir_all(&pages_dir).with_context(|| format!("create pages directory {}", pages_dir.display()))?;

    let mut page_paths = Vec::with_capacity(storyboard.pages.len());
    let mut panel_page_paths: HashMap<String, String> = HashMap::new();

    for page in &storyboard.pages {
        let file_name = format!("page-{:02}.svg", page.page_number);
        let relative_path = format!("pages/{file_name}");
        let svg = render_page_svg(page, &panels_by_id, art_bible, plates)?;
        let page_file = pages_dir.join(&file_name);
        fs::write(&page_file, svg).with_context(|| format!("write {}", page_file.display()))?;

        for frame in &page.frames {
            panel_page_paths.insert(frame.panel_id.clone(), relative_path.clone());
        }
        page_paths.push(relative_path);
    }

    let index_file = out_dir.join("index.html");
    let index_html = render_index_html(storyboard, &page_paths);
    fs::write(&index_file, index_html).with_context(|| format!("write {}", index_file.display()))?;

    let rendered_panels = script
        .scenes
        .iter()
        .flat_map(|scene| scene.panels.iter())
        .map(|panel| {
            let path = panel_page_paths
                .get(&panel.panel_id)
                .with_context(|| format!("script panel `{}` is not placed on any storyboard page", panel.panel_id))?
                .clone();
            let prompt = prompts_by_id.get(panel.panel_id.as_str()).copied();
            Ok(RenderedPanel {
                panel_id: panel.panel_id.clone(),
                path,
                prompt_hash: prompt.map(|prompt| prompt.prompt_hash.clone()),
                seed: prompt.map(|prompt| prompt.seed),
            })
        })
        .collect::<Result<Vec<_>>>()?;

    let backend = if plates.is_empty() {
        "mock-illustrated-svg-preview"
    } else {
        "model-panel-plates-svg-lettering"
    };
    let render_manifest = RenderManifest {
        schema: format!("ak.render_manifest.v{SCHEMA_VERSION}"),
        game_id: storyboard.game_id.clone(),
        backend: backend.to_owned(),
        panels: rendered_panels,
    };
    let manifest_file = out_dir.join("render-manifest.json");
    let manifest_json = serde_json::to_string_pretty(&render_manifest).context("serialize render manifest")?;
    fs::write(&manifest_file, manifest_json).with_context(|| format!("write {}", manifest_file.display()))?;

    Ok(ComicRenderOutput {
        render_manifest,
        page_paths,
    })
}

#[derive(Clone, Copy, Debug)]
struct Point {
    x: f32,
    y: f32,
}

#[derive(Clone, Copy, Debug)]
struct Rect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Rect {
    fn right(self) -> f32 { self.x + self.width }
    fn bottom(self) -> f32 { self.y + self.height }
    fn center(self) -> Point {
        Point {
            x: self.x + self.width * 0.5,
            y: self.y + self.height * 0.5,
        }
    }
}

#[derive(Clone)]
struct FrameShape {
    rect: Rect,
    polygon: Vec<Point>,
    safe: Rect,
    clip_id: String,
}

struct PanelArt<'a> {
    panel: &'a MangaPanel,
    shape: &'a FrameShape,
    seed: u64,
    descriptor: &'a str,
}

struct CharacterDraw<'a> {
    seat: usize,
    palette: &'a SeatPalette,
    pose: ActionPose,
    mood: ExpressionMood,
    words: &'a str,
    seed: u64,
    index: usize,
}

#[derive(Clone, Copy)]
struct CharacterAnchor {
    seat: usize,
    head: Point,
}

#[derive(Clone, Copy)]
struct SeatPalette {
    primary: &'static str,
    secondary: &'static str,
    accent: &'static str,
    hair: &'static str,
    skin: &'static str,
    trim: &'static str,
}

#[derive(Clone, Copy)]
struct ActionPose {
    left_hand: Point,
    right_hand: Point,
    tilt: f32,
    casting: bool,
    slashing: bool,
    defending: bool,
}

#[derive(Clone, Copy)]
enum ExpressionMood {
    Fierce,
    Shocked,
    Smug,
    Calm,
    Focused,
}

#[derive(Clone, Copy)]
enum BalloonKind {
    Speech,
    Shout,
    Thought,
}

#[derive(Clone, Copy)]
struct RichStyle {
    font_size: f32,
    fill: &'static str,
    weight: u32,
    italic: bool,
}

struct CardColors {
    body: &'static str,
    frame: &'static str,
    light: &'static str,
}

struct CardFrameSpec<'a> {
    name: &'a str,
    mana_cost: &'a str,
    type_line: &'a str,
    color_identity: &'a [String],
    art_href: Option<&'a str>,
    cw: f32,
    ch: f32,
    seed: u64,
    class_name: &'a str,
}

struct CardDepictionView<'a> {
    art: &'a PanelArt<'a>,
    art_bible: &'a ArtBible,
}

fn render_page_svg(
    page: &StoryboardPage,
    panels_by_id: &HashMap<&str, &MangaPanel>,
    art_bible: &ArtBible,
    plates: &HashMap<String, PlateData>,
) -> Result<String> {
    let mut svg = String::new();
    writeln!(svg, r#"<?xml version="1.0" encoding="UTF-8"?>"#)?;
    writeln!(
        svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {PAGE_WIDTH} {PAGE_HEIGHT}" width="{PAGE_WIDTH}" height="{PAGE_HEIGHT}">"##
    )?;
    writeln!(svg, "  <defs>")?;
    writeln!(
        svg,
        r##"    <pattern id="halftone-page" width="10" height="10" patternUnits="userSpaceOnUse" patternTransform="rotate(28)">
      <circle cx="5" cy="5" r="2.3" fill="{INK}"/>
    </pattern>"##
    )?;
    writeln!(
        svg,
        r##"    <radialGradient id="vignette-page" cx="50%" cy="50%" r="72%">
      <stop offset="55%" stop-color="#000000" stop-opacity="0"/>
      <stop offset="100%" stop-color="#000000" stop-opacity="0.42"/>
    </radialGradient>"##
    )?;
    writeln!(
        svg,
        r##"    <filter id="monochrome"><feColorMatrix type="saturate" values="0"/></filter>"##
    )?;
    writeln!(svg, "  </defs>")?;
    writeln!(
        svg,
        r##"  <rect x="0" y="0" width="{PAGE_WIDTH}" height="{PAGE_HEIGHT}" fill="#ffffff"/>"##
    )?;

    for (index, frame) in page.frames.iter().enumerate() {
        let panel = panels_by_id
            .get(frame.panel_id.as_str())
            .with_context(|| format!("storyboard references unknown panel `{}`", frame.panel_id))?;
        render_panel(&mut svg, frame, panel, index, art_bible, plates)?;
    }

    render_page_decor(&mut svg, page.page_number)?;
    writeln!(svg, "</svg>")?;
    Ok(svg)
}

fn render_page_decor(out: &mut String, page_number: u32) -> Result<()> {
    writeln!(out, r##"  <g class="page-decor">"##)?;
    writeln!(
        out,
        r##"    <polygon class="ink-slash" points="70,1360 122,1338 130,1346 78,1368" fill="{INK}"/>"##
    )?;
    writeln!(
        out,
        r##"    <polygon class="ink-slash" points="868,62 920,40 928,48 876,70" fill="{INK}"/>"##
    )?;
    writeln!(
        out,
        r##"    <polygon class="halftone-corner" points="0,0 150,0 0,110" fill="url(#halftone-page)" opacity="0.4"/>"##
    )?;
    writeln!(
        out,
        r##"    <polygon class="halftone-corner" points="{PAGE_WIDTH},0 {PAGE_WIDTH},120 {},0" fill="url(#halftone-page)" opacity="0.35"/>"##,
        PAGE_WIDTH - 110.0
    )?;
    writeln!(
        out,
        r##"    <text class="page-number" x="930" y="1372" text-anchor="end" font-family="{FONT_FAMILY}" font-size="20" font-weight="bold" fill="{INK}">PAGE {page_number}</text>"##
    )?;
    writeln!(out, "  </g>")?;
    Ok(())
}

fn render_panel(
    out: &mut String,
    frame: &StoryboardFrame,
    panel: &MangaPanel,
    index: usize,
    art_bible: &ArtBible,
    plates: &HashMap<String, PlateData>,
) -> Result<()> {
    let shape = build_frame_shape(frame, index, panel.weight, &panel.panel_id);
    let seed = panel_seed(panel, index);
    let descriptor = panel_descriptor(panel);
    let art = PanelArt {
        panel,
        shape: &shape,
        seed,
        descriptor: &descriptor,
    };

    writeln!(out, "  <defs>")?;
    writeln!(
        out,
        r##"    <clipPath id="{}"><polygon points="{}"/></clipPath>"##,
        shape.clip_id,
        points_attr(&shape.polygon)
    )?;
    writeln!(out, "  </defs>")?;

    let plate = plates.get(&panel.panel_id);
    if plate.is_some() {
        writeln!(out, r##"  <g class="panel-art" clip-path="url(#{})">"##, shape.clip_id)?;
    } else {
        writeln!(
            out,
            r##"  <g class="panel-art" clip-path="url(#{})" filter="url(#monochrome)">"##,
            shape.clip_id
        )?;
    }
    let anchors = if let Some(plate) = plate {
        render_panel_plate(out, &shape, &plate.data_uri)?;
        render_vignette(out, &shape)?;
        synthetic_anchors(panel, &shape)
    } else {
        render_background(out, &art)?;
        let anchors = render_characters(out, &art)?;
        render_card_props(out, &CardDepictionView { art: &art, art_bible })?;
        render_vignette(out, &shape)?;
        anchors
    };
    writeln!(out, "  </g>")?;

    writeln!(
        out,
        r##"  <polygon class="panel-border" points="{}" fill="none" stroke="{INK}" stroke-width="7" stroke-linejoin="miter"/>"##,
        points_attr(&shape.polygon)
    )?;
    render_panel_slashes(out, &shape, seed)?;

    writeln!(out, r##"  <g class="lettering">"##)?;
    render_lettering(
        out,
        panel,
        &shape,
        seed,
        &anchors,
        art_bible,
        plate.and_then(|plate| plate.detail.as_ref()),
    )?;
    writeln!(out, "  </g>")?;
    Ok(())
}

fn render_panel_plate(out: &mut String, shape: &FrameShape, data_uri: &str) -> Result<()> {
    let rect = shape.rect;
    writeln!(
        out,
        r##"    <image class="panel-plate" x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" preserveAspectRatio="xMidYMid slice" href="{}"/>"##,
        rect.x,
        rect.y,
        rect.width,
        rect.height,
        escape_xml(data_uri)
    )?;
    Ok(())
}

fn synthetic_anchors(panel: &MangaPanel, shape: &FrameShape) -> Vec<CharacterAnchor> {
    let rect = shape.rect;
    let count = panel.characters.len();
    if count == 0 {
        return Vec::new();
    }
    panel
        .characters
        .iter()
        .enumerate()
        .map(|(index, character)| {
            let t = if count == 1 { 0.5 } else { index as f32 / (count - 1) as f32 };
            CharacterAnchor {
                seat: character.seat,
                head: Point {
                    x: rect.x + rect.width * (0.18 + t * 0.64),
                    y: rect.y + rect.height * (0.42 + (index % 2) as f32 * 0.06),
                },
            }
        })
        .collect()
}

fn build_frame_shape(frame: &StoryboardFrame, index: usize, weight: PanelWeight, panel_id: &str) -> FrameShape {
    let content_w = PAGE_WIDTH - PAGE_MARGIN * 2.0;
    let content_h = PAGE_HEIGHT - PAGE_MARGIN * 2.0;
    let rect = Rect {
        x: PAGE_MARGIN + frame.x * content_w,
        y: PAGE_MARGIN + frame.y * content_h,
        width: (frame.width * content_w).max(1.0),
        height: (frame.height * content_h).max(1.0),
    };
    let seed = hash_str(panel_id);
    let variant = ((seed
        .wrapping_add((index as u64).wrapping_mul(3))
        .wrapping_add(u64::from(weight_rank(weight)) * 2))
        % 5) as u8;
    let min_dim = rect.width.min(rect.height);
    let max_cut = (min_dim * 0.22).max(4.0);
    let cut = (min_dim * (0.075 + hash_unit(seed, 7) * 0.03)).clamp(8.0, 38.0).min(max_cut);
    let polygon = panel_polygon(rect, cut, variant);
    let safe_inset_x = (cut * 0.62).clamp(8.0, (rect.width * 0.22).max(8.0));
    let safe_inset_y = (cut * 0.55).clamp(8.0, (rect.height * 0.22).max(8.0));
    let safe = Rect {
        x: rect.x + safe_inset_x,
        y: rect.y + safe_inset_y,
        width: (rect.width - safe_inset_x * 2.0).max(16.0),
        height: (rect.height - safe_inset_y * 2.0).max(16.0),
    };
    FrameShape {
        rect,
        polygon,
        safe,
        clip_id: format!("clip-{index}-{}", sanitize_id(panel_id)),
    }
}

fn panel_polygon(rect: Rect, cut: f32, variant: u8) -> Vec<Point> {
    let x0 = rect.x;
    let y0 = rect.y;
    let x1 = rect.right();
    let y1 = rect.bottom();
    let cut = cut.min(rect.width * 0.3).min(rect.height * 0.3);
    match variant {
        0 => vec![
            Point { x: x0 + cut, y: y0 },
            Point { x: x1, y: y0 },
            Point { x: x1, y: y1 - cut },
            Point { x: x1 - cut, y: y1 },
            Point { x: x0, y: y1 },
            Point { x: x0, y: y0 + cut },
        ],
        1 => vec![
            Point { x: x0, y: y0 },
            Point { x: x1 - cut, y: y0 },
            Point { x: x1, y: y0 + cut },
            Point { x: x1, y: y1 },
            Point { x: x0 + cut, y: y1 },
            Point { x: x0, y: y1 - cut },
        ],
        2 => vec![
            Point { x: x0, y: y0 },
            Point {
                x: x1 - cut * 0.7,
                y: y0,
            },
            Point { x: x1, y: y1 },
            Point { x: x0, y: y1 },
        ],
        3 => vec![
            Point {
                x: x0 + cut * 0.7,
                y: y0,
            },
            Point { x: x1, y: y0 },
            Point { x: x1, y: y1 },
            Point { x: x0, y: y1 },
        ],
        _ => vec![
            Point {
                x: x0,
                y: y0 + cut * 0.55,
            },
            Point { x: x1, y: y0 },
            Point {
                x: x1,
                y: y1 - cut * 0.55,
            },
            Point {
                x: x0 + cut * 0.4,
                y: y1,
            },
            Point {
                x: x0,
                y: y1 - cut * 0.2,
            },
        ],
    }
}

fn render_panel_slashes(out: &mut String, shape: &FrameShape, seed: u64) -> Result<()> {
    let rect = shape.rect;
    let x = rect.x + rect.width * (0.10 + hash_unit(seed, 41) * 0.08);
    let y = rect.y + rect.height * (0.10 + hash_unit(seed, 42) * 0.08);
    writeln!(out, r##"  <g class="panel-slash">"##)?;
    writeln!(
        out,
        r##"    <polygon points="{:.2},{:.2} {:.2},{:.2} {:.2},{:.2} {:.2},{:.2}" fill="{INK}"/>"##,
        x,
        y,
        x + 42.0,
        y - 18.0,
        x + 46.0,
        y - 10.0,
        x + 4.0,
        y + 8.0
    )?;
    let bx = rect.right() - rect.width * 0.14;
    let by = rect.bottom() - rect.height * 0.14;
    writeln!(
        out,
        r##"    <polygon points="{:.2},{:.2} {:.2},{:.2} {:.2},{:.2} {:.2},{:.2}" fill="{INK}"/>"##,
        bx,
        by,
        bx - 36.0,
        by + 16.0,
        bx - 40.0,
        by + 8.0,
        bx - 4.0,
        by - 8.0
    )?;
    writeln!(out, "  </g>")?;
    Ok(())
}

fn render_background(out: &mut String, art: &PanelArt<'_>) -> Result<()> {
    let rect = art.shape.rect;
    let paper = mood_paper(art.descriptor, art.seed);
    writeln!(
        out,
        r##"    <rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" fill="{paper}"/>"##,
        rect.x, rect.y, rect.width, rect.height
    )?;

    render_setting_features(out, art, rect)?;

    writeln!(
        out,
        r##"    <rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" fill="url(#halftone-page)" opacity="0.18"/>"##,
        rect.x, rect.y, rect.width, rect.height
    )?;
    let corner_size = (rect.width.min(rect.height) * 0.28).clamp(36.0, 130.0);
    writeln!(
        out,
        r##"    <polygon class="halftone-corner" points="{:.2},{:.2} {:.2},{:.2} {:.2},{:.2}" fill="url(#halftone-page)" opacity="0.48"/>"##,
        rect.x,
        rect.y,
        rect.x + corner_size,
        rect.y,
        rect.x,
        rect.y + corner_size * 0.8
    )?;

    let focus = panel_focus(art.shape, art.seed);
    render_speed_lines(out, art, focus)?;
    render_energy(out, art, focus)?;
    render_ink_splatters(out, art, rect)?;
    render_impact_flash(out, art, focus)?;
    Ok(())
}

fn render_setting_features(out: &mut String, art: &PanelArt<'_>, rect: Rect) -> Result<()> {
    let desc = art.descriptor;
    let seed = art.seed;
    let has_rain = contains_any(desc, &["rain", "storm", "roof", "sky", "lightning"]);
    let has_table = contains_any(desc, &["table", "war room", "room", "throne", "council", "hall"]);
    let has_arena = contains_any(desc, &["arena", "market", "street", "plaza", "courtyard"]);
    let has_dungeon = contains_any(desc, &["dungeon", "cell", "ruin", "tower", "crypt", "cave"]);
    let horizon = rect.y + rect.height * 0.66;

    if has_rain {
        writeln!(out, r##"    <g class="setting-weather">"##)?;
        for i in 0..5 {
            let cx = rect.x + rect.width * (0.10 + i as f32 * 0.20 + hash_unit(seed, 1010 + i) * 0.08);
            let cy = rect.y + rect.height * (0.08 + hash_unit(seed, 1020 + i) * 0.16);
            writeln!(
                out,
                r##"      <ellipse cx="{cx:.2}" cy="{cy:.2}" rx="{:.2}" ry="{:.2}" fill="#303947" opacity="0.16"/>"##,
                rect.width * (0.14 + hash_unit(seed, 1030 + i) * 0.08),
                rect.height * 0.05
            )?;
        }
        writeln!(
            out,
            r##"      <line x1="{:.2}" y1="{horizon:.2}" x2="{:.2}" y2="{horizon:.2}" stroke="#2b3038" stroke-width="2" opacity="0.45"/>"##,
            rect.x,
            rect.right()
        )?;
        for i in 0..6 {
            let bx = rect.x + rect.width * (0.06 + i as f32 * 0.16 + hash_unit(seed, 1040 + i) * 0.05);
            let bw = rect.width * (0.08 + hash_unit(seed, 1050 + i) * 0.08);
            let bh = rect.height * (0.06 + hash_unit(seed, 1060 + i) * 0.16);
            writeln!(
                out,
                r##"      <rect x="{bx:.2}" y="{:.2}" width="{bw:.2}" height="{bh:.2}" fill="#2f3640" opacity="0.28"/>"##,
                horizon - bh
            )?;
        }
        for i in 0..16 {
            let rx = rect.x + hash_unit(seed, 1070 + i) * rect.width;
            let ry = rect.y + hash_unit(seed, 1090 + i) * rect.height * 0.62;
            let len = 20.0 + hash_unit(seed, 1110 + i) * 42.0;
            writeln!(
                out,
                r##"      <line x1="{rx:.2}" y1="{ry:.2}" x2="{:.2}" y2="{:.2}" stroke="#2e3b4e" stroke-width="1.4" opacity="0.34"/>"##,
                rx - len * 0.22,
                ry + len
            )?;
        }
        if contains_any(desc, &["lightning", "storm"]) {
            let lx = rect.x + rect.width * (0.55 + hash_unit(seed, 1130) * 0.22);
            let ly = rect.y + rect.height * 0.12;
            let bolt = format!(
                "M {lx:.1} {ly:.1} L {:.1} {:.1} L {:.1} {:.1} L {:.1} {:.1} L {:.1} {:.1}",
                lx - 14.0,
                ly + rect.height * 0.10,
                lx + 10.0,
                ly + rect.height * 0.12,
                lx - 12.0,
                ly + rect.height * 0.24,
                lx + 18.0,
                ly + rect.height * 0.38
            );
            writeln!(
                out,
                r##"      <path class="lightning" d="{bolt}" fill="none" stroke="#fff3b0" stroke-width="8" opacity="0.45" stroke-linejoin="round"/>"##
            )?;
            writeln!(
                out,
                r##"      <path d="{bolt}" fill="none" stroke="#efc84a" stroke-width="3.5" stroke-linejoin="round"/>"##
            )?;
        }
        writeln!(out, "    </g>")?;
    } else if has_dungeon {
        writeln!(out, r##"    <g class="setting-dungeon">"##)?;
        for i in 1..6 {
            let y = rect.y + rect.height * (0.10 + i as f32 * 0.11);
            writeln!(
                out,
                r##"      <line x1="{:.2}" y1="{y:.2}" x2="{:.2}" y2="{y:.2}" stroke="#3b3445" stroke-width="2" opacity="0.22"/>"##,
                rect.x,
                rect.right()
            )?;
            for j in 0..5 {
                let x = rect.x + rect.width * ((j as f32 + if i % 2 == 0 { 0.2 } else { 0.6 }) / 5.0);
                writeln!(
                    out,
                    r##"      <line x1="{x:.2}" y1="{:.2}" x2="{x:.2}" y2="{y:.2}" stroke="#3b3445" stroke-width="1.6" opacity="0.18"/>"##,
                    y - rect.height * 0.11
                )?;
            }
        }
        for i in 0..2 {
            let px = rect.x + rect.width * (if i == 0 { 0.08 } else { 0.84 });
            let pw = rect.width * 0.08;
            writeln!(
                out,
                r##"      <polygon points="{px:.2},{:.2} {:.2},{:.2} {:.2},{:.2} {px:.2},{:.2}" fill="#2b2633" opacity="0.30"/>"##,
                horizon,
                px + pw,
                horizon,
                px + pw,
                rect.bottom(),
                rect.bottom()
            )?;
        }
        writeln!(out, "    </g>")?;
    } else if has_arena {
        writeln!(out, r##"    <g class="setting-arena">"##)?;
        writeln!(
            out,
            r##"      <polygon points="{:.2},{horizon:.2} {:.2},{horizon:.2} {:.2},{:.2} {:.2},{:.2}" fill="#7a5c3e" opacity="0.20"/>"##,
            rect.x,
            rect.right(),
            rect.right(),
            rect.bottom(),
            rect.x,
            rect.bottom()
        )?;
        for i in 0..14 {
            let px = rect.x + rect.width * (0.05 + i as f32 * 0.068);
            let py = horizon - rect.height * (0.02 + hash_unit(seed, 1150 + i) * 0.08);
            writeln!(
                out,
                r##"      <circle cx="{px:.2}" cy="{py:.2}" r="{:.2}" fill="{INK}" opacity="0.24"/>"##,
                3.0 + hash_unit(seed, 1170 + i) * 4.0
            )?;
        }
        let vx = rect.x + rect.width * 0.5;
        for i in 0..4 {
            let bottom_x = rect.x + rect.width * (i as f32 / 3.0);
            writeln!(
                out,
                r##"      <line x1="{bottom_x:.2}" y1="{:.2}" x2="{vx:.2}" y2="{horizon:.2}" stroke="{INK}" stroke-width="1.4" opacity="0.14"/>"##,
                rect.bottom()
            )?;
        }
        writeln!(out, "    </g>")?;
    } else if has_table {
        writeln!(out, r##"    <g class="setting-table">"##)?;
        let cx = rect.x + rect.width * 0.5;
        let cy = rect.y + rect.height * 0.80;
        writeln!(
            out,
            r##"      <ellipse cx="{cx:.2}" cy="{cy:.2}" rx="{:.2}" ry="{:.2}" fill="#5b4331" opacity="0.34"/>"##,
            rect.width * 0.38,
            rect.height * 0.10
        )?;
        writeln!(
            out,
            r##"      <ellipse cx="{cx:.2}" cy="{:.2}" rx="{:.2}" ry="{:.2}" fill="#8a6a4f" opacity="0.30"/>"##,
            cy - rect.height * 0.025,
            rect.width * 0.32,
            rect.height * 0.075
        )?;
        writeln!(
            out,
            r##"      <polygon points="{cx:.2},{:.2} {:.2},{:.2} {cx:.2},{:.2} {:.2},{:.2}" fill="#f3e6c4" opacity="0.35"/>"##,
            cy - rect.height * 0.055,
            cx + rect.width * 0.18,
            cy - rect.height * 0.02,
            cy - rect.height * 0.005,
            cx - rect.width * 0.18,
            cy - rect.height * 0.075
        )?;
        writeln!(out, "    </g>")?;
    } else {
        writeln!(out, r##"    <g class="setting-ground">"##)?;
        writeln!(
            out,
            r##"      <polygon points="{:.2},{:.2} {:.2},{:.2} {:.2},{:.2} {:.2},{:.2}" fill="#2b2b2b" opacity="0.10"/>"##,
            rect.x,
            rect.y + rect.height * 0.78,
            rect.right(),
            rect.y + rect.height * 0.78,
            rect.right(),
            rect.bottom(),
            rect.x,
            rect.bottom()
        )?;
        writeln!(
            out,
            r##"      <line x1="{:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="{INK}" stroke-width="1.6" opacity="0.22"/>"##,
            rect.x,
            rect.y + rect.height * 0.78,
            rect.right(),
            rect.y + rect.height * 0.78
        )?;
        writeln!(out, "    </g>")?;
    }
    Ok(())
}

fn render_speed_lines(out: &mut String, art: &PanelArt<'_>, focus: Point) -> Result<()> {
    let dramatic = match art.panel.weight {
        PanelWeight::Low => false,
        PanelWeight::Normal => false,
        PanelWeight::Climax => true,
        PanelWeight::Splash => true,
    };
    let action = contains_any(
        art.descriptor,
        &[
            "cast", "spell", "attack", "fight", "swing", "strike", "slash", "charge", "clash", "battle", "burst",
        ],
    );
    if !dramatic && !action {
        return Ok(());
    }
    let count = match art.panel.weight {
        PanelWeight::Low => 8,
        PanelWeight::Normal => 12,
        PanelWeight::Climax => 16,
        PanelWeight::Splash => 22,
    };
    let rect = art.shape.rect;
    let max_radius = rect.width.hypot(rect.height) * 0.62;
    let inner_radius = max_radius * if dramatic { 0.22 } else { 0.34 };
    let base_angle = hash_unit(art.seed, 31) * TAU;
    writeln!(out, r##"    <g class="speed-lines">"##)?;
    for i in 0..count {
        let salt = 1200 + i as u64;
        let angle = base_angle + i as f32 * TAU / count as f32 + (hash_unit(art.seed, salt) - 0.5) * 0.10;
        let spread = 0.012 + hash_unit(art.seed, salt + 100) * 0.026;
        let apex = Point {
            x: focus.x + angle.cos() * inner_radius,
            y: focus.y + angle.sin() * inner_radius,
        };
        let outer_a = Point {
            x: focus.x + (angle - spread).cos() * max_radius,
            y: focus.y + (angle - spread).sin() * max_radius,
        };
        let outer_b = Point {
            x: focus.x + (angle + spread).cos() * max_radius,
            y: focus.y + (angle + spread).sin() * max_radius,
        };
        let opacity = 0.45 + hash_unit(art.seed, salt + 200) * 0.32;
        writeln!(
            out,
            r##"      <polygon points="{:.2},{:.2} {:.2},{:.2} {:.2},{:.2}" fill="{INK}" opacity="{opacity:.2}"/>"##,
            apex.x, apex.y, outer_a.x, outer_a.y, outer_b.x, outer_b.y
        )?;
    }
    writeln!(out, "    </g>")?;
    Ok(())
}

fn render_energy(out: &mut String, art: &PanelArt<'_>, focus: Point) -> Result<()> {
    let strong = contains_any(
        art.descriptor,
        &[
            "cast",
            "spell",
            "magic",
            "summon",
            "attack",
            "fight",
            "swing",
            "strike",
            "slash",
            "blast",
            "burst",
            "storm",
            "lightning",
            "fire",
            "energy",
        ],
    );
    let spell = contains_any(
        art.descriptor,
        &["cast", "spell", "magic", "summon", "blast", "burst", "energy"],
    );
    if !strong && art.panel.cards_depicted.is_empty() {
        return Ok(());
    }
    let accent = art
        .panel
        .characters
        .first()
        .map(|character| seat_palette(character.seat).accent)
        .unwrap_or("#ffd23f");
    let min_dim = art.shape.rect.width.min(art.shape.rect.height);
    writeln!(out, r##"    <g class="energy">"##)?;
    if strong {
        let burst = star_polygon(focus, min_dim * 0.34, min_dim * 0.34, 12, 0.58, art.seed, 1300);
        writeln!(
            out,
            r##"      <polygon points="{}" fill="{accent}" opacity="0.16"/>"##,
            points_attr(&burst)
        )?;
    }
    let swirl_count = if spell { 4 } else { 2 };
    for i in 0..swirl_count {
        let salt = 1400 + i as u64;
        let radius = min_dim * (0.18 + hash_unit(art.seed, salt) * 0.20);
        let start_angle = hash_unit(art.seed, salt + 10) * TAU;
        let sweep = 1.6 + hash_unit(art.seed, salt + 20) * 1.2;
        let cx = focus.x + (hash_unit(art.seed, salt + 30) - 0.5) * min_dim * 0.18;
        let cy = focus.y + (hash_unit(art.seed, salt + 40) - 0.5) * min_dim * 0.18;
        let start = Point {
            x: cx + start_angle.cos() * radius,
            y: cy + start_angle.sin() * radius,
        };
        let control_a = Point {
            x: cx + (start_angle + sweep * 0.35).cos() * radius * 1.25,
            y: cy + (start_angle + sweep * 0.35).sin() * radius * 1.25,
        };
        let control_b = Point {
            x: cx + (start_angle + sweep * 0.75).cos() * radius * 0.80,
            y: cy + (start_angle + sweep * 0.75).sin() * radius * 0.80,
        };
        let end = Point {
            x: cx + (start_angle + sweep).cos() * radius * 0.45,
            y: cy + (start_angle + sweep).sin() * radius * 0.45,
        };
        let d = format!(
            "M {:.1} {:.1} C {:.1} {:.1} {:.1} {:.1} {:.1} {:.1}",
            start.x, start.y, control_a.x, control_a.y, control_b.x, control_b.y, end.x, end.y
        );
        writeln!(
            out,
            r##"      <path d="{d}" fill="none" stroke="{accent}" stroke-width="5.5" stroke-linecap="round" opacity="0.72"/>"##
        )?;
        writeln!(
            out,
            r##"      <path d="{d}" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" opacity="0.75"/>"##
        )?;
    }
    for i in 0..5 {
        let salt = 1500 + i as u64;
        let angle = hash_unit(art.seed, salt) * TAU;
        let distance = min_dim * (0.14 + hash_unit(art.seed, salt + 10) * 0.22);
        let center = Point {
            x: focus.x + angle.cos() * distance,
            y: focus.y + angle.sin() * distance,
        };
        let radius = 3.0 + hash_unit(art.seed, salt + 20) * 5.0;
        let spark = star_polygon(center, radius, radius, 4, 0.35, art.seed, salt + 30);
        writeln!(
            out,
            r##"      <polygon points="{}" fill="{accent}" opacity="0.85"/>"##,
            points_attr(&spark)
        )?;
    }
    writeln!(out, "    </g>")?;
    Ok(())
}

fn render_ink_splatters(out: &mut String, art: &PanelArt<'_>, rect: Rect) -> Result<()> {
    writeln!(out, r##"    <g class="ink-splatter">"##)?;
    let center = rect.center();
    for i in 0..5 {
        let salt = 2000 + i as u64;
        let angle = hash_unit(art.seed, salt) * TAU;
        let rx = rect.width * (0.34 + hash_unit(art.seed, salt + 10) * 0.13);
        let ry = rect.height * (0.33 + hash_unit(art.seed, salt + 20) * 0.13);
        let cx = center.x + angle.cos() * rx;
        let cy = center.y + angle.sin() * ry;
        let radius = 4.0 + hash_unit(art.seed, salt + 30) * 10.0;
        let opacity = 0.50 + hash_unit(art.seed, salt + 40) * 0.25;
        writeln!(
            out,
            r##"      <ellipse cx="{cx:.2}" cy="{cy:.2}" rx="{radius:.2}" ry="{:.2}" fill="{INK}" opacity="{opacity:.2}"/>"##,
            radius * (0.70 + hash_unit(art.seed, salt + 50) * 0.45)
        )?;
        for droplet in 0..2 {
            let d_angle = angle + (droplet as f32 + 1.0) * 0.7;
            let d_radius = radius * (1.5 + hash_unit(art.seed, salt + 60 + droplet) * 0.8);
            writeln!(
                out,
                r##"      <circle cx="{:.2}" cy="{:.2}" r="{:.2}" fill="{INK}" opacity="{opacity:.2}"/>"##,
                cx + d_angle.cos() * d_radius,
                cy + d_angle.sin() * d_radius,
                1.5 + hash_unit(art.seed, salt + 70 + droplet) * 2.5
            )?;
        }
    }
    writeln!(out, "    </g>")?;
    Ok(())
}

fn render_impact_flash(out: &mut String, art: &PanelArt<'_>, focus: Point) -> Result<()> {
    let strong = match art.panel.weight {
        PanelWeight::Low => false,
        PanelWeight::Normal => false,
        PanelWeight::Climax => true,
        PanelWeight::Splash => true,
    };
    if !strong {
        return Ok(());
    }
    let rect = art.shape.rect;
    let min_dim = rect.width.min(rect.height);
    let radius = min_dim * if art.panel.weight == PanelWeight::Splash { 0.42 } else { 0.30 };
    let burst = star_polygon(focus, radius, radius, 16, 0.42, art.seed, 2100);
    writeln!(out, r##"    <g class="impact-flash">"##)?;
    writeln!(
        out,
        r##"      <polygon points="{}" fill="#fff8b8" opacity="0.18"/>"##,
        points_attr(&burst)
    )?;
    let slash = vec![
        Point {
            x: rect.x - rect.width * 0.1,
            y: rect.y + rect.height * 0.30,
        },
        Point {
            x: rect.right() + rect.width * 0.1,
            y: rect.y + rect.height * 0.12,
        },
        Point {
            x: rect.right() + rect.width * 0.1,
            y: rect.y + rect.height * 0.20,
        },
        Point {
            x: rect.x - rect.width * 0.1,
            y: rect.y + rect.height * 0.38,
        },
    ];
    writeln!(
        out,
        r##"      <polygon points="{}" fill="#ffffff" opacity="0.22"/>"##,
        points_attr(&slash)
    )?;
    writeln!(out, "    </g>")?;
    Ok(())
}

fn render_vignette(out: &mut String, shape: &FrameShape) -> Result<()> {
    let rect = shape.rect;
    writeln!(
        out,
        r##"    <rect class="vignette" x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" fill="url(#vignette-page)"/>"##,
        rect.x, rect.y, rect.width, rect.height
    )?;
    Ok(())
}

fn render_characters(out: &mut String, art: &PanelArt<'_>) -> Result<Vec<CharacterAnchor>> {
    let characters = &art.panel.characters;
    if characters.is_empty() {
        return Ok(Vec::new());
    }
    let rect = art.shape.rect;
    let count = characters.len();
    let has_cards = !art.panel.cards_depicted.is_empty();
    let left = rect.x + rect.width * if has_cards { 0.15 } else { 0.16 };
    let right = rect.x + rect.width * if has_cards { 0.62 } else { 0.84 };
    let height_fraction = match count {
        1 => 0.56,
        2 => 0.50,
        3 => 0.44,
        _ => 0.38,
    };
    let base_fig_h = rect.height * height_fraction;
    let mut anchors = Vec::with_capacity(count);
    for (index, character) in characters.iter().enumerate() {
        let t = if count == 1 { 0.5 } else { index as f32 / (count - 1) as f32 };
        let jitter = (hash_unit(art.seed, 600 + index as u64) - 0.5) * rect.width * 0.05;
        let cx = left + (right - left) * t + jitter;
        let scale_jitter = 0.94 + hash_unit(art.seed, 700 + index as u64) * 0.12;
        let fig_h = (base_fig_h * scale_jitter).clamp(70.0, rect.height * 0.72);
        let scale = fig_h / 210.0;
        let feet_y = rect.y + rect.height * 0.93;
        let palette = seat_palette(character.seat);
        let mood = expression_mood(&character.expression, &character.action);
        let pose = action_pose(&character.action);
        let words = format!("{} {}", character.expression.to_lowercase(), character.action.to_lowercase());
        let draw = CharacterDraw {
            seat: character.seat,
            palette: &palette,
            pose,
            mood,
            words: &words,
            seed: art.seed,
            index,
        };

        writeln!(
            out,
            r##"    <g class="character" data-seat="{}" transform="translate({cx:.2} {feet_y:.2}) scale({scale:.3})">"##,
            character.seat
        )?;
        if pose.tilt.abs() > 0.01 {
            writeln!(out, r##"      <g transform="rotate({:.1})">"##, pose.tilt)?;
        }
        draw_character_body(out, &draw)?;
        if pose.tilt.abs() > 0.01 {
            writeln!(out, "      </g>")?;
        }
        writeln!(out, "    </g>")?;
        anchors.push(CharacterAnchor {
            seat: character.seat,
            head: Point {
                x: cx,
                y: feet_y - 166.0 * scale,
            },
        });
    }
    Ok(anchors)
}

fn draw_character_body(out: &mut String, draw: &CharacterDraw<'_>) -> Result<()> {
    let seat = draw.seat;
    let palette = draw.palette;
    let pose = draw.pose;
    writeln!(
        out,
        r##"        <ellipse cx="0" cy="2" rx="40" ry="8" fill="{INK}" opacity="0.22"/>"##
    )?;
    match seat % 4 {
        0 => {
            writeln!(
                out,
                r##"        <path d="M -32 -146 L -52 -12 Q 0 4 52 -12 L 32 -146 Z" fill="{}" stroke="{INK}" stroke-width="3.5"/>"##,
                palette.primary
            )?;
        }
        1 => {
            writeln!(
                out,
                r##"        <path d="M -28 -146 L -34 -8 L -10 -8 L 0 -60 L 10 -8 L 34 -8 L 28 -146 Z" fill="{}" stroke="{INK}" stroke-width="3.5"/>"##,
                palette.secondary
            )?;
        }
        2 => {
            writeln!(
                out,
                r##"        <path d="M -30 -146 L -44 -20 Q 0 -4 44 -20 L 30 -146 Z" fill="{}" stroke="{INK}" stroke-width="3.5"/>"##,
                palette.primary
            )?;
        }
        _ => {
            writeln!(
                out,
                r##"        <path d="M -30 -146 L -46 -6 Q 0 4 46 -6 L 30 -146 Z" fill="{}" stroke="{INK}" stroke-width="3.5"/>"##,
                palette.primary
            )?;
        }
    }

    draw_limb(
        out,
        Point { x: -12.0, y: -78.0 },
        Point { x: -16.0, y: -8.0 },
        palette.secondary,
        15.0,
    )?;
    draw_limb(
        out,
        Point { x: 12.0, y: -78.0 },
        Point { x: 16.0, y: -8.0 },
        palette.secondary,
        15.0,
    )?;
    writeln!(
        out,
        r##"        <ellipse cx="-18" cy="-4" rx="12" ry="6" fill="{}" stroke="{INK}" stroke-width="2.5"/>"##,
        palette.hair
    )?;
    writeln!(
        out,
        r##"        <ellipse cx="18" cy="-4" rx="12" ry="6" fill="{}" stroke="{INK}" stroke-width="2.5"/>"##,
        palette.hair
    )?;

    writeln!(
        out,
        r##"        <path d="M -30 -144 L -22 -70 L 22 -70 L 30 -144 Z" fill="{}" stroke="{INK}" stroke-width="3.5"/>"##,
        if seat % 4 == 1 { palette.primary } else { palette.secondary }
    )?;
    render_character_details(out, seat, palette)?;

    draw_arm(
        out,
        Point { x: -28.0, y: -134.0 },
        pose.left_hand,
        palette.primary,
        -12.0,
        11.0,
        palette.skin,
    )?;
    draw_arm(
        out,
        Point { x: 28.0, y: -134.0 },
        pose.right_hand,
        palette.primary,
        12.0,
        11.0,
        palette.skin,
    )?;
    if pose.casting {
        render_hand_energy(out, pose.right_hand, palette, draw.seed, draw.index)?;
    }
    if pose.slashing {
        let h = pose.right_hand;
        let d = format!(
            "M {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1}",
            h.x - 26.0,
            h.y + 20.0,
            h.x + 14.0,
            h.y - 40.0,
            h.x + 42.0,
            h.y - 56.0
        );
        writeln!(
            out,
            r##"        <path class="slash-arc" d="{d}" fill="none" stroke="{}" stroke-width="6" stroke-linecap="round" opacity="0.85"/>"##,
            palette.accent
        )?;
        writeln!(
            out,
            r##"        <path d="{d}" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" opacity="0.9"/>"##
        )?;
    }
    if pose.defending {
        writeln!(
            out,
            r##"        <path d="M -38 -128 Q 0 -108 38 -128" fill="none" stroke="{}" stroke-width="5" stroke-linecap="round" opacity="0.8"/>"##,
            palette.accent
        )?;
    }

    writeln!(
        out,
        r##"        <rect x="-7" y="-152" width="14" height="14" fill="{}" stroke="{INK}" stroke-width="2"/>"##,
        palette.skin
    )?;
    writeln!(
        out,
        r##"        <ellipse cx="0" cy="-166" rx="23" ry="26" fill="{}" stroke="{INK}" stroke-width="3.5"/>"##,
        palette.skin
    )?;
    render_hair(out, seat, palette)?;
    render_face(out, draw.mood, draw.words)?;
    Ok(())
}

fn render_character_details(out: &mut String, seat: usize, palette: &SeatPalette) -> Result<()> {
    match seat % 4 {
        0 => {
            writeln!(
                out,
                r##"        <circle cx="-30" cy="-140" r="12" fill="{}" stroke="{INK}" stroke-width="3"/>"##,
                palette.primary
            )?;
            writeln!(
                out,
                r##"        <circle cx="30" cy="-140" r="12" fill="{}" stroke="{INK}" stroke-width="3"/>"##,
                palette.primary
            )?;
            writeln!(
                out,
                r##"        <polygon points="0,-132 10,-116 0,-100 -10,-116" fill="{}" stroke="{INK}" stroke-width="2"/>"##,
                palette.accent
            )?;
        }
        1 => {
            writeln!(
                out,
                r##"        <polygon points="-24,-142 0,-118 -6,-104 -22,-124" fill="{}" stroke="{INK}" stroke-width="2"/>"##,
                palette.trim
            )?;
            writeln!(
                out,
                r##"        <polygon points="24,-142 0,-118 6,-104 22,-124" fill="{}" stroke="{INK}" stroke-width="2"/>"##,
                palette.trim
            )?;
            writeln!(
                out,
                r##"        <circle cx="0" cy="-118" r="7" fill="{}" stroke="{INK}" stroke-width="2"/>"##,
                palette.accent
            )?;
        }
        2 => {
            writeln!(
                out,
                r##"        <line x1="-18" y1="-112" x2="18" y2="-112" stroke="{INK}" stroke-width="2.5" opacity="0.55"/>"##
            )?;
            writeln!(
                out,
                r##"        <line x1="-16" y1="-94" x2="16" y2="-94" stroke="{INK}" stroke-width="2.5" opacity="0.55"/>"##
            )?;
            writeln!(
                out,
                r##"        <polygon points="0,-138 12,-122 0,-106 -12,-122" fill="{}" stroke="{INK}" stroke-width="2"/>"##,
                palette.accent
            )?;
        }
        _ => {
            writeln!(
                out,
                r##"        <polygon points="-28,-138 30,-98 26,-86 -30,-124" fill="{}" stroke="{INK}" stroke-width="2"/>"##,
                palette.secondary
            )?;
            writeln!(
                out,
                r##"        <circle cx="0" cy="-118" r="7" fill="{}" stroke="{INK}" stroke-width="2"/>"##,
                palette.accent
            )?;
        }
    }
    Ok(())
}

fn render_hand_energy(out: &mut String, hand: Point, palette: &SeatPalette, seed: u64, index: usize) -> Result<()> {
    let pulse = 0.85 + hash_unit(seed, 3000 + index as u64) * 0.2;
    writeln!(out, r##"        <g class="energy-orb">"##,)?;
    writeln!(
        out,
        r##"          <circle cx="{:.1}" cy="{:.1}" r="{:.1}" fill="{}" opacity="0.32"/>"##,
        hand.x,
        hand.y,
        18.0 * pulse,
        palette.accent
    )?;
    writeln!(
        out,
        r##"          <circle cx="{:.1}" cy="{:.1}" r="{:.1}" fill="{}" opacity="0.78"/>"##,
        hand.x,
        hand.y,
        10.0 * pulse,
        palette.accent
    )?;
    writeln!(
        out,
        r##"          <circle cx="{:.1}" cy="{:.1}" r="4" fill="#ffffff"/>"##,
        hand.x, hand.y
    )?;
    for ray in 0..4 {
        let angle = ray as f32 * FRAC_PI_2 + 0.4;
        let start_x = hand.x + angle.cos() * 12.0;
        let start_y = hand.y + angle.sin() * 12.0;
        let end_x = hand.x + angle.cos() * 22.0;
        let end_y = hand.y + angle.sin() * 22.0;
        writeln!(
            out,
            r##"          <line x1="{start_x:.1}" y1="{start_y:.1}" x2="{end_x:.1}" y2="{end_y:.1}" stroke="{}" stroke-width="2.5" stroke-linecap="round"/>"##,
            palette.accent
        )?;
    }
    writeln!(out, "        </g>")?;
    Ok(())
}

fn render_hair(out: &mut String, seat: usize, palette: &SeatPalette) -> Result<()> {
    match seat % 4 {
        0 => {
            writeln!(
                out,
                r##"        <path d="M -24 -168 L -30 -194 L -16 -184 L -8 -204 L 2 -186 L 12 -204 L 18 -182 L 30 -194 L 24 -166 Q 12 -180 0 -178 Q -12 -180 -24 -168 Z" fill="{}" stroke="{INK}" stroke-width="3"/>"##,
                palette.hair
            )?;
        }
        1 => {
            writeln!(
                out,
                r##"        <path d="M -24 -166 Q -27 -196 0 -196 Q 27 -196 24 -166 Q 14 -182 0 -180 Q -14 -182 -24 -166 Z" fill="{}" stroke="{INK}" stroke-width="3"/>"##,
                palette.hair
            )?;
        }
        2 => {
            writeln!(
                out,
                r##"        <path d="M -25 -166 Q -25 -198 0 -198 Q 25 -198 25 -166 L 18 -174 Q 10 -184 0 -184 Q -10 -184 -18 -174 Z" fill="{}" stroke="{INK}" stroke-width="3"/>"##,
                palette.hair
            )?;
            writeln!(
                out,
                r##"        <rect x="-23" y="-185" width="46" height="7" fill="{}" stroke="{INK}" stroke-width="1.5"/>"##,
                palette.primary
            )?;
        }
        _ => {
            writeln!(
                out,
                r##"        <path d="M -27 -160 Q -30 -202 0 -202 Q 30 -202 27 -160 L 20 -158 Q 18 -186 0 -188 Q -18 -186 -20 -158 Z" fill="{}" stroke="{INK}" stroke-width="3"/>"##,
                palette.hair
            )?;
        }
    }
    Ok(())
}

fn render_face(out: &mut String, mood: ExpressionMood, words: &str) -> Result<()> {
    writeln!(
        out,
        r##"        <path d="M 0 -160 L -2 -155 L 2 -155" fill="none" stroke="{INK}" stroke-width="1.4" opacity="0.6"/>"##
    )?;
    match mood {
        ExpressionMood::Fierce => {
            writeln!(
                out,
                r##"        <polygon points="-15,-170 -5,-167 -5,-171 -14,-173" fill="#ffffff" stroke="{INK}" stroke-width="1.6"/>"##
            )?;
            writeln!(
                out,
                r##"        <polygon points="15,-170 5,-167 5,-171 14,-173" fill="#ffffff" stroke="{INK}" stroke-width="1.6"/>"##
            )?;
            writeln!(
                out,
                r##"        <circle cx="-9" cy="-169" r="1.7" fill="{INK}"/><circle cx="9" cy="-169" r="1.7" fill="{INK}"/>"##
            )?;
            writeln!(
                out,
                r##"        <path d="M -16 -176 L -4 -171 M 16 -176 L 4 -171" stroke="{INK}" stroke-width="3.2" stroke-linecap="round" fill="none"/>"##
            )?;
            writeln!(
                out,
                r##"        <path d="M -10 -151 Q 0 -140 10 -151 Q 0 -146 -10 -151 Z" fill="#7a1f1f" stroke="{INK}" stroke-width="2"/>"##
            )?;
        }
        ExpressionMood::Shocked => {
            writeln!(
                out,
                r##"        <circle cx="-9" cy="-168" r="5.5" fill="#ffffff" stroke="{INK}" stroke-width="2"/>"##
            )?;
            writeln!(
                out,
                r##"        <circle cx="9" cy="-168" r="5.5" fill="#ffffff" stroke="{INK}" stroke-width="2"/>"##
            )?;
            writeln!(
                out,
                r##"        <circle cx="-9" cy="-168" r="1.6" fill="{INK}"/><circle cx="9" cy="-168" r="1.6" fill="{INK}"/>"##
            )?;
            writeln!(
                out,
                r##"        <path d="M -15 -177 Q -9 -183 -4 -177 M 15 -177 Q 9 -183 4 -177" fill="none" stroke="{INK}" stroke-width="2.4" stroke-linecap="round"/>"##
            )?;
            writeln!(
                out,
                r##"        <ellipse cx="0" cy="-149" rx="4.5" ry="6" fill="#5c1a1a" stroke="{INK}" stroke-width="2"/>"##
            )?;
        }
        ExpressionMood::Smug => {
            writeln!(
                out,
                r##"        <path d="M -14 -168 Q -9 -163 -4 -168" fill="none" stroke="{INK}" stroke-width="2.4" stroke-linecap="round"/>"##
            )?;
            writeln!(
                out,
                r##"        <ellipse cx="9" cy="-168" rx="5" ry="3.8" fill="#ffffff" stroke="{INK}" stroke-width="1.7"/>"##
            )?;
            writeln!(out, r##"        <circle cx="9" cy="-168" r="1.8" fill="{INK}"/>"##)?;
            writeln!(
                out,
                r##"        <path d="M -15 -176 Q -9 -180 -4 -176 M 4 -176 L 15 -175" fill="none" stroke="{INK}" stroke-width="2.4" stroke-linecap="round"/>"##
            )?;
            writeln!(
                out,
                r##"        <path d="M -8 -151 Q 2 -142 12 -151" fill="none" stroke="{INK}" stroke-width="2.4" stroke-linecap="round"/>"##
            )?;
        }
        ExpressionMood::Calm => {
            writeln!(
                out,
                r##"        <ellipse cx="-9" cy="-168" rx="4.6" ry="2.8" fill="#ffffff" stroke="{INK}" stroke-width="1.6"/>"##
            )?;
            writeln!(
                out,
                r##"        <ellipse cx="9" cy="-168" rx="4.6" ry="2.8" fill="#ffffff" stroke="{INK}" stroke-width="1.6"/>"##
            )?;
            writeln!(
                out,
                r##"        <circle cx="-9" cy="-168" r="1.5" fill="{INK}"/><circle cx="9" cy="-168" r="1.5" fill="{INK}"/>"##
            )?;
            writeln!(
                out,
                r##"        <path d="M -15 -175 Q -9 -177 -4 -175 M 15 -175 Q 9 -177 4 -175" fill="none" stroke="{INK}" stroke-width="2.2" stroke-linecap="round"/>"##
            )?;
            writeln!(
                out,
                r##"        <path d="M -6 -150 L 6 -150" fill="none" stroke="{INK}" stroke-width="2.2" stroke-linecap="round"/>"##
            )?;
        }
        ExpressionMood::Focused => {
            writeln!(
                out,
                r##"        <ellipse cx="-9" cy="-168" rx="5" ry="3.8" fill="#ffffff" stroke="{INK}" stroke-width="1.7"/>"##
            )?;
            writeln!(
                out,
                r##"        <ellipse cx="9" cy="-168" rx="5" ry="3.8" fill="#ffffff" stroke="{INK}" stroke-width="1.7"/>"##
            )?;
            writeln!(
                out,
                r##"        <circle cx="-8" cy="-168" r="1.8" fill="{INK}"/><circle cx="8" cy="-168" r="1.8" fill="{INK}"/>"##
            )?;
            writeln!(
                out,
                r##"        <path d="M -15 -176 L -5 -173.5 M 15 -176 L 5 -173.5" stroke="{INK}" stroke-width="2.6" stroke-linecap="round" fill="none"/>"##
            )?;
            if contains_any(words, &["speak", "talk", "shout", "yell", "cast", "spell"]) {
                writeln!(
                    out,
                    r##"        <ellipse cx="0" cy="-149" rx="4" ry="5" fill="#5c1a1a" stroke="{INK}" stroke-width="1.8"/>"##
                )?;
            } else {
                writeln!(
                    out,
                    r##"        <path d="M -6 -150 L 6 -150" fill="none" stroke="{INK}" stroke-width="2.2" stroke-linecap="round"/>"##
                )?;
            }
        }
    }
    Ok(())
}

fn render_card_props(out: &mut String, view: &CardDepictionView<'_>) -> Result<()> {
    let cards = &view.art.panel.cards_depicted;
    if cards.is_empty() {
        return Ok(());
    }
    let rect = view.art.shape.rect;
    let count = cards.len();
    let base_width = (rect.width * if count > 2 { 0.18 } else { 0.23 }).clamp(58.0, 150.0);
    for (index, depiction) in cards.iter().enumerate() {
        let reference = find_card_reference(view.art_bible, &depiction.card);
        let cw = base_width * (1.0 - 0.07 * index as f32).max(0.72);
        let ch = cw * 1.4;
        let cx = rect.x
            + rect.width * (0.80 - 0.12 * (index % 3) as f32)
            + (hash_unit(view.art.seed, 800 + index as u64) - 0.5) * rect.width * 0.04;
        let cy = rect.y
            + rect.height * (0.30 + 0.10 * (index % 2) as f32)
            + (hash_unit(view.art.seed, 900 + index as u64) - 0.5) * rect.height * 0.05;
        let angle = -12.0 + index as f32 * 7.0 + (hash_unit(view.art.seed, 1000 + index as u64) - 0.5) * 6.0;
        let accent = reference
            .map(|reference| card_colors(&reference.color_identity).frame)
            .unwrap_or("#ffd166");
        writeln!(
            out,
            r##"    <g class="card-prop" data-card="{}" transform="translate({cx:.2} {cy:.2}) rotate({angle:.1})">"##,
            escape_xml(&depiction.card)
        )?;
        writeln!(out, "      <g>")?;
        writeln!(
            out,
            r##"        <ellipse cx="0" cy="0" rx="{:.2}" ry="{:.2}" fill="{accent}" opacity="0.28"/>"##,
            cw * 0.92,
            ch * 0.72
        )?;
        writeln!(
            out,
            r##"        <ellipse cx="0" cy="0" rx="{:.2}" ry="{:.2}" fill="{accent}" opacity="0.18"/>"##,
            cw * 1.12,
            ch * 0.88
        )?;
        let card_seed = view.art.seed.wrapping_add(index as u64 * 17);
        match reference {
            Some(reference) => draw_reference_card(out, reference, &depiction.card, cw, ch, card_seed)?,
            None => draw_styled_card(
                out,
                &CardFrameSpec {
                    name: &depiction.card,
                    mana_cost: "",
                    type_line: "Card",
                    color_identity: &[],
                    art_href: None,
                    cw,
                    ch,
                    seed: card_seed,
                    class_name: "card-frame card-fallback",
                },
            )?,
        }
        writeln!(out, "      </g>")?;
        writeln!(out, "    </g>")?;
    }
    Ok(())
}

fn draw_reference_card(
    out: &mut String,
    reference: &CardArtReference,
    depicted_name: &str,
    cw: f32,
    ch: f32,
    seed: u64,
) -> Result<()> {
    let name = if reference.name.trim().is_empty() {
        depicted_name
    } else {
        reference.name.trim()
    };
    if let Some(uri) = reference.image_uri_normal.as_deref() {
        writeln!(
            out,
            r##"        <rect class="card-shadow" x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="8" fill="{INK}" opacity="0.7"/>"##,
            -cw * 0.5 - 3.0,
            -ch * 0.5 - 3.0,
            cw + 6.0,
            ch + 6.0
        )?;
        writeln!(
            out,
            r##"        <image class="card-image" href="{}" x="{:.2}" y="{:.2}" width="{cw:.2}" height="{ch:.2}" preserveAspectRatio="xMidYMid meet"/>"##,
            escape_xml(uri),
            -cw * 0.5,
            -ch * 0.5
        )?;
        writeln!(
            out,
            r##"        <rect x="{:.2}" y="{:.2}" width="{cw:.2}" height="{ch:.2}" rx="7" fill="none" stroke="#f8e7b0" stroke-width="1.5"/>"##,
            -cw * 0.5,
            -ch * 0.5
        )?;
    } else {
        let art_href = reference.image_uri_art_crop.as_deref();
        let class_name = if art_href.is_some() {
            "card-frame card-crop"
        } else {
            "card-frame card-vector"
        };
        draw_styled_card(
            out,
            &CardFrameSpec {
                name,
                mana_cost: reference.mana_cost.as_deref().unwrap_or(""),
                type_line: reference.type_line.as_deref().unwrap_or("Card"),
                color_identity: &reference.color_identity,
                art_href,
                cw,
                ch,
                seed,
                class_name,
            },
        )?;
    }
    draw_card_tag(out, reference, ch)?;
    Ok(())
}

fn draw_styled_card(out: &mut String, spec: &CardFrameSpec<'_>) -> Result<()> {
    let colors = card_colors(spec.color_identity);
    let cw = spec.cw;
    let ch = spec.ch;
    let x = -cw * 0.5;
    let y = -ch * 0.5;
    let radius = (cw * 0.06).clamp(4.0, 9.0);
    writeln!(out, r##"        <g class="{}">"##, spec.class_name)?;
    writeln!(
        out,
        r##"          <rect x="{:.2}" y="{:.2}" width="{cw:.2}" height="{ch:.2}" rx="{radius:.2}" fill="{}" stroke="{INK}" stroke-width="{:.1}"/>"##,
        x - 2.0,
        y - 2.0,
        colors.frame,
        (cw * 0.025).clamp(2.0, 3.5)
    )?;
    writeln!(
        out,
        r##"          <rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="{:.2}" fill="{}" stroke="{INK}" stroke-width="1.5"/>"##,
        x + 2.0,
        y + 2.0,
        cw - 4.0,
        ch - 4.0,
        radius * 0.7,
        colors.body
    )?;

    let inner_x = x + 5.0;
    let inner_w = cw - 10.0;
    let bar_y = y + 5.0;
    let bar_h = (ch * 0.105).max(10.0);
    let mana = spec.mana_cost.trim();
    let mana_w = if mana.is_empty() {
        0.0
    } else {
        (mana.chars().count() as f32 * 4.6).min(inner_w * 0.42)
    };
    let name_avail = (inner_w - 8.0 - mana_w).max(8.0);
    let name_chars = spec.name.chars().count().max(1) as f32;
    let name_font = (name_avail / (name_chars * 0.56)).clamp(4.5, 10.0).min(bar_h * 0.72);
    writeln!(
        out,
        r##"          <rect x="{inner_x:.2}" y="{bar_y:.2}" width="{inner_w:.2}" height="{bar_h:.2}" rx="3" fill="{INK}" opacity="0.74"/>"##
    )?;
    writeln!(
        out,
        r##"          <text x="{:.2}" y="{:.2}" font-family="{FONT_FAMILY}" font-size="{name_font:.2}" font-weight="bold" fill="#ffffff">{}</text>"##,
        inner_x + 4.0,
        bar_y + bar_h * 0.72,
        escape_xml(spec.name)
    )?;
    if !mana.is_empty() {
        let mana_font = (bar_h * 0.58).clamp(4.5, 8.5);
        writeln!(
            out,
            r##"          <text x="{:.2}" y="{:.2}" text-anchor="end" font-family="{FONT_FAMILY}" font-size="{mana_font:.2}" font-weight="bold" fill="#ffffff">{}</text>"##,
            inner_x + inner_w - 3.0,
            bar_y + bar_h * 0.72,
            escape_xml(mana)
        )?;
    }

    let type_y = bar_y + bar_h + 2.0;
    let type_h = (ch * 0.072).max(8.0);
    let type_avail = (inner_w - 8.0).max(8.0);
    let type_font = (type_avail / (spec.type_line.chars().count().max(1) as f32 * 0.56))
        .clamp(4.2, 8.5)
        .min(type_h * 0.72);
    writeln!(
        out,
        r##"          <rect x="{inner_x:.2}" y="{type_y:.2}" width="{inner_w:.2}" height="{type_h:.2}" rx="2" fill="{INK}" opacity="0.48"/>"##
    )?;
    writeln!(
        out,
        r##"          <text x="{:.2}" y="{:.2}" font-family="{FONT_FAMILY}" font-size="{type_font:.2}" fill="#ffffff">{}</text>"##,
        inner_x + 4.0,
        type_y + type_h * 0.72,
        escape_xml(spec.type_line)
    )?;

    let art_y = type_y + type_h + 3.0;
    let art_h = (ch * 0.42).max(8.0);
    writeln!(
        out,
        r##"          <rect x="{inner_x:.2}" y="{art_y:.2}" width="{inner_w:.2}" height="{art_h:.2}" fill="#e8e1cf" stroke="{INK}" stroke-width="1.4"/>"##
    )?;
    if let Some(href) = spec.art_href {
        writeln!(
            out,
            r##"          <image class="card-art-crop" href="{}" x="{inner_x:.2}" y="{art_y:.2}" width="{inner_w:.2}" height="{art_h:.2}" preserveAspectRatio="xMidYMid slice"/>"##,
            escape_xml(href)
        )?;
    } else {
        let sun_x = inner_x + inner_w * (0.24 + hash_unit(spec.seed, 2200) * 0.5);
        let sun_y = art_y + art_h * (0.26 + hash_unit(spec.seed, 2210) * 0.2);
        let sun_r = inner_w.min(art_h) * 0.17;
        writeln!(
            out,
            r##"          <circle cx="{sun_x:.2}" cy="{sun_y:.2}" r="{sun_r:.2}" fill="{}" opacity="0.85"/>"##,
            colors.light
        )?;
        let mid_y = art_y + art_h * 0.72;
        let mountain_a = vec![
            Point {
                x: inner_x,
                y: art_y + art_h,
            },
            Point {
                x: inner_x + inner_w * 0.36,
                y: mid_y,
            },
            Point {
                x: inner_x + inner_w * 0.55,
                y: art_y + art_h * 0.38,
            },
            Point {
                x: inner_x + inner_w * 0.72,
                y: mid_y,
            },
            Point {
                x: inner_x + inner_w,
                y: art_y + art_h,
            },
        ];
        writeln!(
            out,
            r##"          <polygon points="{}" fill="{}" opacity="0.75"/>"##,
            points_attr(&mountain_a),
            colors.frame
        )?;
        let mountain_b = vec![
            Point { x: inner_x, y: mid_y },
            Point {
                x: inner_x + inner_w * 0.18,
                y: art_y + art_h * 0.52,
            },
            Point {
                x: inner_x + inner_w * 0.38,
                y: mid_y,
            },
            Point {
                x: inner_x + inner_w * 0.58,
                y: art_y + art_h,
            },
            Point {
                x: inner_x,
                y: art_y + art_h,
            },
        ];
        writeln!(
            out,
            r##"          <polygon points="{}" fill="{}" opacity="0.6"/>"##,
            points_attr(&mountain_b),
            colors.frame
        )?;
        writeln!(
            out,
            r##"          <line x1="{inner_x:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="{INK}" stroke-width="1.5" opacity="0.35"/>"##,
            art_y + art_h * 0.85,
            inner_x + inner_w,
            art_y + art_h * 0.62
        )?;
    }

    let rules_y = art_y + art_h + 3.0;
    let rules_h = (y + ch - 5.0 - rules_y).max(6.0);
    writeln!(
        out,
        r##"          <rect x="{inner_x:.2}" y="{rules_y:.2}" width="{inner_w:.2}" height="{rules_h:.2}" fill="#f3ecda" stroke="{INK}" stroke-width="1.2"/>"##
    )?;
    let rule_gap = (rules_h / 4.0).max(4.0);
    for line in 1..3 {
        let line_y = rules_y + rule_gap * line as f32;
        if line_y < rules_y + rules_h - 2.0 {
            writeln!(
                out,
                r##"          <line x1="{:.2}" y1="{line_y:.2}" x2="{:.2}" y2="{line_y:.2}" stroke="{INK}" stroke-width="1" opacity="0.28"/>"##,
                inner_x + 4.0,
                inner_x + inner_w - 4.0
            )?;
        }
    }
    writeln!(out, "        </g>")?;
    Ok(())
}

fn draw_card_tag(out: &mut String, reference: &CardArtReference, ch: f32) -> Result<()> {
    let Some(tag) = card_tag(reference) else {
        return Ok(());
    };
    let font_size = 8.5;
    let pill_w = (tag.chars().count() as f32 * 5.5 + 12.0).max(34.0);
    let pill_h = 15.0;
    let pill_y = ch * 0.5 + 5.0;
    writeln!(out, r##"        <g class="card-tag">"##)?;
    writeln!(
        out,
        r##"          <rect x="{:.2}" y="{pill_y:.2}" width="{pill_w:.2}" height="{pill_h:.2}" rx="7" fill="{INK}" opacity="0.82"/>"##,
        -pill_w * 0.5
    )?;
    writeln!(
        out,
        r##"          <text x="0" y="{:.2}" text-anchor="middle" font-family="{FONT_FAMILY}" font-size="{font_size}" font-weight="bold" fill="#ffffff">{}</text>"##,
        pill_y + 10.6,
        escape_xml(&tag)
    )?;
    writeln!(out, "        </g>")?;
    Ok(())
}

struct PlacementContext<'a> {
    bounds: Rect,
    detail: Option<&'a DetailMap>,
    shape: &'a FrameShape,
    anchors: &'a [CharacterAnchor],
    seed: u64,
}

fn is_board_state_line(line: &DialogueLine) -> bool {
    line.evidence_refs
        .iter()
        .any(|entry| entry.starts_with("derived:board_state:"))
}

/// Shrink font until wrapped text fits the max height; truncate as a last resort.
fn fit_text_block(text: &str, wrap_width: f32, max_height: f32, initial_font: f32, min_font: f32) -> (Vec<String>, f32, f32) {
    let max_height = max_height.max(BOX_PADDING * 2.0 + line_height(min_font));
    let mut font = initial_font.max(min_font);
    loop {
        let wrapped = wrap_text(text, wrap_width.max(10.0), font);
        let height = BOX_PADDING * 2.0 + wrapped.len() as f32 * line_height(font);
        if height <= max_height || font <= min_font + f32::EPSILON {
            if height <= max_height {
                return (wrapped, font, height);
            }
            let max_lines = (((max_height - BOX_PADDING * 2.0) / line_height(font)).floor().max(1.0)) as usize;
            let mut truncated = wrapped[..wrapped.len().min(max_lines)].to_vec();
            if let Some(last) = truncated.last_mut() {
                last.push('…');
            }
            let height = BOX_PADDING * 2.0 + truncated.len() as f32 * line_height(font);
            return (truncated, font, height);
        }
        font = (font - 0.25).max(min_font);
    }
}

fn render_lettering(
    out: &mut String,
    panel: &MangaPanel,
    shape: &FrameShape,
    seed: u64,
    anchors: &[CharacterAnchor],
    art_bible: &ArtBible,
    detail: Option<&DetailMap>,
) -> Result<()> {
    let mut board_state: Vec<&DialogueLine> = Vec::new();
    let mut action_narration: Vec<&DialogueLine> = Vec::new();
    let mut balloons: Vec<(&DialogueLine, BalloonKind)> = Vec::new();
    let mut sfx: Vec<&DialogueLine> = Vec::new();
    for line in panel.narration.iter().chain(panel.dialogue.iter()).chain(panel.sfx.iter()) {
        match line.kind {
            DialogueKind::Narration => {
                if is_board_state_line(line) {
                    board_state.push(line);
                } else {
                    action_narration.push(line);
                }
            }
            DialogueKind::Quote | DialogueKind::DramatizedDialogue => {
                let kind = if is_shouted(&line.text) {
                    BalloonKind::Shout
                } else {
                    BalloonKind::Speech
                };
                balloons.push((line, kind));
            }
            DialogueKind::InnerMonologue => balloons.push((line, BalloonKind::Thought)),
            DialogueKind::Sfx => sfx.push(line),
        }
    }

    let safe = shape.safe;
    let sfx_zone_h = if sfx.is_empty() {
        0.0
    } else {
        (safe.height * 0.13).clamp(20.0, 56.0).min(safe.height * 0.20)
    };
    let sfx_gap = if sfx.is_empty() { 0.0 } else { 5.0 };
    let letter_bottom = safe.y + safe.height - sfx_zone_h - sfx_gap;
    let content = Rect {
        x: safe.x,
        y: safe.y,
        width: safe.width,
        height: (letter_bottom - safe.y).max(24.0),
    };
    let panel_scale = ((safe.height / 380.0).min(safe.width / 320.0)).clamp(0.58, 1.0);
    let readable_scale = panel_scale.max(0.72);

    // SFX go down before the captions so the white caption boxes cover any
    // burst spill instead of the other way around.
    if !sfx.is_empty() {
        let zone = Rect {
            x: safe.x,
            y: letter_bottom + sfx_gap,
            width: safe.width,
            height: sfx_zone_h.max(1.0),
        };
        render_sfx(out, &sfx, zone, seed, panel.weight)?;
    }

    let mut occupied: Vec<Rect> = Vec::new();
    let mut block_index = 0usize;
    let mut pack_bounds = content;

    // Caption strips own full-width bands at the top and bottom of the panel,
    // which keeps them off the art and guarantees bubbles have a clean middle.
    if !action_narration.is_empty() {
        let text = action_narration
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let (wrapped, font_size, height) = fit_text_block(
            &text,
            content.width - BOX_PADDING * 2.0 - 8.0,
            content.height * 0.22,
            NARRATION_FONT_SIZE * readable_scale,
            4.2,
        );
        let rect = Rect {
            x: content.x,
            y: content.y,
            width: content.width,
            height,
        };
        draw_narration_box(out, rect, &wrapped, font_size)?;
        occupied.push(rect);
        pack_bounds.y = rect.bottom() + 4.0;
        pack_bounds.height = (pack_bounds.height - height - 4.0).max(16.0);
        block_index += 1;
    }

    if !board_state.is_empty() {
        let text = board_state
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let (wrapped, font_size, height) = fit_text_block(
            &text,
            content.width - BOX_PADDING * 2.0 - 8.0,
            content.height * 0.24,
            BOARD_STATE_FONT_SIZE * readable_scale,
            3.6,
        );
        let rect = Rect {
            x: content.x,
            y: content.y + content.height - height,
            width: content.width,
            height,
        };
        draw_narration_box(out, rect, &wrapped, font_size)?;
        occupied.push(rect);
        pack_bounds.height = (rect.y - pack_bounds.y - 4.0).max(16.0);
        block_index += 1;
    }

    let placement = PlacementContext {
        bounds: pack_bounds,
        detail,
        shape,
        anchors,
        seed,
    };

    let balloon_w = (pack_bounds.width * 0.58).clamp(48.0, 220.0).min(pack_bounds.width * 0.85);
    for (index, (line, kind)) in balloons.iter().enumerate() {
        let has_speaker = line.speaker_seat.is_some();
        let speaker_font_size = SPEAKER_FONT_SIZE * readable_scale;
        let speaker_h = if has_speaker { speaker_font_size * 1.2 } else { 0.0 };
        let min_bubble_ratio = match kind {
            BalloonKind::Speech | BalloonKind::Thought => 0.34,
            BalloonKind::Shout => 0.50,
        };
        let text_wrap_width = balloon_w - BOX_PADDING * 2.0;
        let max_text_height = (pack_bounds.height * 0.42 - speaker_h).max(BOX_PADDING * 2.0 + line_height(4.6));
        let mut font = DIALOGUE_FONT_SIZE * readable_scale;
        let mut placed: Option<(Rect, Rect, Vec<String>, f32)> = None;
        loop {
            let (wrapped, font_size, text_height) = fit_text_block(&line.text, text_wrap_width, max_text_height, font, 4.6);
            let max_line_w = wrapped
                .iter()
                .map(|wrapped_line| line_width_estimate(wrapped_line, font_size))
                .fold(0.0_f32, f32::max);
            let min_bubble_w = balloon_w * min_bubble_ratio;
            let bubble_w = (max_line_w + BOX_PADDING * 2.0 + 8.0).clamp(min_bubble_w, balloon_w);
            let bubble_h = text_height + speaker_h;
            let (footprint_w, footprint_h) = bubble_footprint(*kind, bubble_w, bubble_h);
            if let Some(placed_rect) =
                try_place_clean(&placement, footprint_w, footprint_h, &occupied, block_index + index, false)
            {
                let bubble = bubble_inside(*kind, placed_rect, bubble_w, bubble_h);
                placed = Some((placed_rect, bubble, wrapped, font_size));
                break;
            }
            if font <= 4.8 {
                break;
            }
            font = (font - 0.5).max(4.8);
        }
        let (footprint, bubble, wrapped, font_size) = match placed {
            Some(found) => found,
            None => {
                let (wrapped, font_size, text_height) = fit_text_block(&line.text, text_wrap_width, max_text_height, 4.8, 4.6);
                let max_line_w = wrapped
                    .iter()
                    .map(|wrapped_line| line_width_estimate(wrapped_line, font_size))
                    .fold(0.0_f32, f32::max);
                let min_bubble_w = balloon_w * min_bubble_ratio;
                let bubble_w = (max_line_w + BOX_PADDING * 2.0 + 8.0).clamp(min_bubble_w, balloon_w);
                let bubble_h = text_height + speaker_h;
                let (footprint_w, footprint_h) = bubble_footprint(*kind, bubble_w, bubble_h);
                let footprint = place_text_box(&placement, footprint_w, footprint_h, &occupied, block_index + index, false);
                let bubble = bubble_inside(*kind, footprint, bubble_w, bubble_h);
                (footprint, bubble, wrapped, font_size)
            }
        };
        let target = balloon_target(anchors, line.speaker_seat, bubble.center(), shape.rect);
        let render = BalloonRender {
            line,
            kind: *kind,
            wrapped: &wrapped,
            font_size,
            speaker_h,
            speaker_font_size,
            bubble,
            target,
            bounds: shape.rect,
            seed,
            index,
        };
        draw_balloon(out, &render, art_bible)?;
        occupied.push(footprint);
        block_index += 1;
    }
    Ok(())
}

const PLACEMENT_GAP: f32 = 2.0;

fn expand_rect(rect: Rect, pad: f32) -> Rect {
    Rect {
        x: rect.x - pad,
        y: rect.y - pad,
        width: rect.width + pad * 2.0,
        height: rect.height + pad * 2.0,
    }
}

/// Footprint reserved on the page; shout balloons draw spikes outside their text rect.
fn bubble_footprint(kind: BalloonKind, bubble_w: f32, bubble_h: f32) -> (f32, f32) {
    match kind {
        BalloonKind::Shout => (bubble_w * 1.22 + 24.0, bubble_h * 1.30 + 24.0),
        BalloonKind::Speech | BalloonKind::Thought => (bubble_w, bubble_h),
    }
}

fn bubble_inside(kind: BalloonKind, footprint: Rect, bubble_w: f32, bubble_h: f32) -> Rect {
    match kind {
        BalloonKind::Shout => Rect {
            x: footprint.x + (footprint.width - bubble_w).max(0.0) * 0.5,
            y: footprint.y + (footprint.height - bubble_h).max(0.0) * 0.5,
            width: bubble_w.min(footprint.width),
            height: bubble_h.min(footprint.height),
        },
        BalloonKind::Speech | BalloonKind::Thought => Rect {
            width: bubble_w,
            height: bubble_h,
            ..footprint
        },
    }
}

fn place_with_clearance(
    placement: &PlacementContext<'_>,
    width: f32,
    height: f32,
    occupied: &[Rect],
    block_index: usize,
    prefer_top: bool,
    clean_only: bool,
) -> Option<Rect> {
    let bounds = placement.bounds;
    let box_w = width.min(bounds.width).max(8.0);
    let box_h = height.min(bounds.height).max(8.0);
    let max_x = (bounds.width - box_w).max(0.0);
    let max_y = (bounds.height - box_h).max(0.0);
    let mut xs: Vec<f32> = if max_x <= 0.5 {
        vec![0.0]
    } else {
        (0..=12).map(|index| max_x * index as f32 / 12.0).collect()
    };
    let mut ys: Vec<f32> = if max_y <= 0.5 {
        vec![0.0]
    } else {
        (0..=24).map(|index| max_y * index as f32 / 24.0).collect()
    };
    for used in occupied {
        for y in [
            used.y - bounds.y - box_h - PLACEMENT_GAP,
            used.bottom() - bounds.y + PLACEMENT_GAP,
        ] {
            if y >= -0.5 && y <= max_y + 0.5 {
                ys.push(y.clamp(0.0, max_y));
            }
        }
        for x in [
            used.x - bounds.x - box_w - PLACEMENT_GAP,
            used.right() - bounds.x + PLACEMENT_GAP,
        ] {
            if x >= -0.5 && x <= max_x + 0.5 {
                xs.push(x.clamp(0.0, max_x));
            }
        }
    }
    xs.sort_by(f32::total_cmp);
    xs.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    ys.sort_by(f32::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 0.5);
    let mut best_clean: Option<(f32, Rect)> = None;
    let mut best_overlap: Option<(f32, Rect)> = None;
    let area = (box_w * box_h).max(1.0);
    for (row_index, &ny) in ys.iter().enumerate() {
        let ty = if max_y > 0.0 { ny / max_y } else { 0.0 };
        for (col_index, &nx) in xs.iter().enumerate() {
            let rect = Rect {
                x: bounds.x + nx,
                y: bounds.y + ny,
                width: box_w,
                height: box_h,
            };
            let mut score = 0.0;
            let mut overlaps_existing = false;
            let cleared = expand_rect(rect, PLACEMENT_GAP);
            for used in occupied {
                let overlap = rect_overlap(cleared, *used);
                if overlap > 0.5 {
                    overlaps_existing = true;
                    score += 5000.0 + overlap / area * 400.0;
                }
            }
            if overlaps_existing && clean_only {
                continue;
            }
            if let Some(detail) = placement.detail {
                score += detail.rect_density(rect, placement.shape.rect) * 36.0;
            } else {
                let central = Rect {
                    x: bounds.x + bounds.width * 0.22,
                    y: bounds.y + bounds.height * 0.16,
                    width: bounds.width * 0.56,
                    height: bounds.height * 0.68,
                };
                score += rect_overlap(rect, central) / area * 18.0;
            }
            for anchor in placement.anchors {
                let expanded = Rect {
                    x: rect.x - 10.0,
                    y: rect.y - 10.0,
                    width: rect.width + 20.0,
                    height: rect.height + 20.0,
                };
                if point_in_rect(anchor.head, expanded) {
                    score += 32.0;
                }
            }
            score += ty * if prefer_top { 4.0 } else { 2.0 };
            score += hash_unit(
                placement.seed ^ (block_index as u64).wrapping_mul(7919),
                9100 + (row_index * 25 + col_index) as u64,
            ) * 0.35;
            let target = if overlaps_existing {
                &mut best_overlap
            } else {
                &mut best_clean
            };
            if target.as_ref().is_none_or(|(best_score, _)| score < *best_score) {
                *target = Some((score, rect));
            }
        }
    }
    best_clean.or(best_overlap).map(|(_, rect)| rect)
}

fn try_place_clean(
    placement: &PlacementContext<'_>,
    width: f32,
    height: f32,
    occupied: &[Rect],
    block_index: usize,
    prefer_top: bool,
) -> Option<Rect> {
    place_with_clearance(placement, width, height, occupied, block_index, prefer_top, true)
}

fn place_text_box(
    placement: &PlacementContext<'_>,
    width: f32,
    height: f32,
    occupied: &[Rect],
    block_index: usize,
    prefer_top: bool,
) -> Rect {
    let bounds = placement.bounds;
    place_with_clearance(placement, width, height, occupied, block_index, prefer_top, false).unwrap_or(Rect {
        x: bounds.x,
        y: bounds.y,
        width: width.min(bounds.width).max(8.0),
        height: height.min(bounds.height).max(8.0),
    })
}

fn rect_overlap(a: Rect, b: Rect) -> f32 {
    let width = (a.right().min(b.right()) - a.x.max(b.x)).max(0.0);
    let height = (a.bottom().min(b.bottom()) - a.y.max(b.y)).max(0.0);
    width * height
}

fn point_in_rect(point: Point, rect: Rect) -> bool {
    point.x >= rect.x && point.x <= rect.right() && point.y >= rect.y && point.y <= rect.bottom()
}

struct BalloonRender<'a> {
    line: &'a DialogueLine,
    kind: BalloonKind,
    wrapped: &'a [String],
    font_size: f32,
    speaker_h: f32,
    speaker_font_size: f32,
    bubble: Rect,
    target: Point,
    bounds: Rect,
    seed: u64,
    index: usize,
}

fn draw_balloon(out: &mut String, balloon: &BalloonRender<'_>, art_bible: &ArtBible) -> Result<()> {
    let bubble = balloon.bubble;
    match balloon.kind {
        BalloonKind::Speech => {
            if let Some(points) = tail_points(bubble, balloon.target, balloon.bounds) {
                writeln!(
                    out,
                    r##"    <polygon class="balloon-tail" points="{}" fill="#ffffff" stroke="{INK}" stroke-width="2.4" stroke-linejoin="round"/>"##,
                    points_attr(&points)
                )?;
            }
            writeln!(
                out,
                r##"    <rect class="balloon balloon-speech" x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="16" ry="16" fill="#ffffff" stroke="{INK}" stroke-width="2.4"/>"##,
                bubble.x, bubble.y, bubble.width, bubble.height
            )?;
        }
        BalloonKind::Shout => {
            let center = bubble.center();
            let spikes = 12 + (balloon.seed.wrapping_add(balloon.index as u64 * 3) % 5) as usize;
            let outer_rx = bubble.width * 0.5 * 1.22 + 6.0;
            let outer_ry = bubble.height * 0.5 * 1.30 + 6.0;
            let star = star_polygon(
                center,
                outer_rx,
                outer_ry,
                spikes,
                0.86,
                balloon.seed,
                4000 + balloon.index as u64 * 17,
            );
            writeln!(
                out,
                r##"    <polygon class="balloon balloon-shout" points="{}" fill="#ffffff" stroke="{INK}" stroke-width="2.4" stroke-linejoin="miter"/>"##,
                points_attr(&star)
            )?;
        }
        BalloonKind::Thought => {
            draw_thought_tails(out, bubble, balloon.target, balloon.bounds)?;
            writeln!(
                out,
                r##"    <rect class="balloon balloon-thought" x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" rx="22" ry="22" fill="#ffffff" stroke="{INK}" stroke-width="2.2" stroke-dasharray="7 4"/>"##,
                bubble.x, bubble.y, bubble.width, bubble.height
            )?;
        }
    }

    let mut line_top = bubble.y + BOX_PADDING;
    if let Some(seat) = balloon.line.speaker_seat {
        let palette = seat_palette(seat);
        // Player names are the only splash of color in the whole manga.
        let speaker_name = art_bible
            .characters
            .iter()
            .find(|character| character.seat == seat)
            .map(|character| character.player_name.clone())
            .unwrap_or_else(|| format!("SEAT {seat}"));
        writeln!(
            out,
            r##"    <text class="speaker-tag" x="{:.2}" y="{:.2}" font-family="{FONT_FAMILY}" font-size="{:.2}" font-weight="800" fill="{}">{}</text>"##,
            bubble.x + BOX_PADDING,
            line_top + balloon.speaker_font_size,
            balloon.speaker_font_size,
            palette.primary,
            escape_xml(&speaker_name)
        )?;
        line_top += balloon.speaker_h;
    }
    let style = match balloon.kind {
        BalloonKind::Speech => RichStyle {
            font_size: balloon.font_size,
            fill: "#111111",
            weight: 600,
            italic: false,
        },
        BalloonKind::Shout => RichStyle {
            font_size: balloon.font_size,
            fill: "#111111",
            weight: 800,
            italic: false,
        },
        BalloonKind::Thought => RichStyle {
            font_size: balloon.font_size,
            fill: "#141414",
            weight: 500,
            italic: true,
        },
    };
    for wrapped_line in balloon.wrapped {
        write_rich_line(out, wrapped_line, bubble.x + BOX_PADDING, line_top + balloon.font_size, style)?;
        line_top += line_height(balloon.font_size);
    }
    Ok(())
}

fn draw_thought_tails(out: &mut String, bubble: Rect, target: Point, bounds: Rect) -> Result<()> {
    let center = bubble.center();
    let dx = target.x - center.x;
    let dy = target.y - center.y;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1.0 {
        return Ok(());
    }
    let ux = dx / len;
    let uy = dy / len;
    let edge = ray_exit_distance(bubble, center, ux, uy);
    let base = Point {
        x: center.x + ux * edge,
        y: center.y + uy * edge,
    };
    let available = (len - edge).clamp(14.0, 46.0);
    let steps = [(0.28_f32, 7.0_f32), (0.56, 5.0), (0.80, 3.2)];
    for (fraction, radius) in steps {
        let p = Point {
            x: (base.x + ux * available * fraction).clamp(bounds.x + 4.0, bounds.right() - 4.0),
            y: (base.y + uy * available * fraction).clamp(bounds.y + 4.0, bounds.bottom() - 4.0),
        };
        writeln!(
            out,
            r##"    <circle class="thought-tail" cx="{:.2}" cy="{:.2}" r="{radius:.2}" fill="#ffffff" stroke="{INK}" stroke-width="2" stroke-dasharray="5 3"/>"##,
            p.x, p.y
        )?;
    }
    Ok(())
}

fn draw_narration_box(out: &mut String, boxed: Rect, wrapped: &[String], font_size: f32) -> Result<()> {
    let cut = (boxed.height.min(20.0) * 0.4).clamp(5.0, 10.0);
    let points = vec![
        Point { x: boxed.x, y: boxed.y },
        Point {
            x: boxed.right() - cut,
            y: boxed.y,
        },
        Point {
            x: boxed.right(),
            y: boxed.y + cut,
        },
        Point {
            x: boxed.right(),
            y: boxed.bottom(),
        },
        Point {
            x: boxed.x,
            y: boxed.bottom(),
        },
    ];
    writeln!(out, r##"    <g class="narration-box">"##)?;
    writeln!(
        out,
        r##"      <polygon points="{}" fill="#ffffff" stroke="{INK}" stroke-width="2.5" stroke-linejoin="miter"/>"##,
        points_attr(&points)
    )?;
    writeln!(
        out,
        r##"      <rect x="{:.2}" y="{:.2}" width="6" height="{:.2}" fill="{ACCENT}"/>"##,
        boxed.x + 1.5,
        boxed.y + 1.5,
        boxed.height - 3.0
    )?;
    let style = RichStyle {
        font_size,
        fill: "#111111",
        weight: 600,
        italic: false,
    };
    let mut line_top = boxed.y + BOX_PADDING;
    for wrapped_line in wrapped {
        write_rich_line(out, wrapped_line, boxed.x + BOX_PADDING + 8.0, line_top + font_size, style)?;
        line_top += line_height(font_size);
    }
    writeln!(out, "    </g>")?;
    Ok(())
}

fn render_sfx(out: &mut String, lines: &[&DialogueLine], zone: Rect, seed: u64, weight: PanelWeight) -> Result<()> {
    let count = lines.len();
    let slot_h = zone.height / count as f32;
    for (index, line) in lines.iter().enumerate() {
        let segments = sfx_segments(&line.text);
        let longest = segments.iter().map(|segment| segment.chars().count()).max().unwrap_or(1) as f32;
        let weight_boost = match weight {
            PanelWeight::Low => 0.82,
            PanelWeight::Normal => 0.90,
            PanelWeight::Climax => 0.98,
            PanelWeight::Splash => 1.05,
        };
        let font_by_width = zone.width * 0.82 / (longest * 0.62);
        let font_by_height = slot_h / (segments.len() as f32 * 1.15);
        let font_size = (font_by_width.min(font_by_height) * weight_boost).clamp(9.0, 26.0);
        let cx = zone.x + zone.width * if index % 2 == 0 { 0.64 } else { 0.36 };
        let cy = zone.y + slot_h * (index as f32 + 0.5);
        let sign = if index % 2 == 0 { -1.0 } else { 1.0 };
        let angle = sign * (4.0 + hash_unit(seed, 5000 + index as u64) * 6.0);
        let text_span = (longest * font_size * 0.62).min(zone.width * 0.72);
        let block_h = segments.len() as f32 * font_size * 0.98;
        let burst_rx = (text_span * 0.55 + 8.0).min(zone.width * 0.45).max(20.0);
        let burst_ry = (block_h * 0.52 + 6.0).min(zone.height * 0.92).max(14.0);
        let burst = star_polygon(
            Point { x: 0.0, y: 0.0 },
            burst_rx,
            burst_ry,
            14,
            0.56,
            seed,
            5100 + index as u64 * 29,
        );

        writeln!(
            out,
            r##"    <g class="sfx" transform="translate({cx:.2} {cy:.2}) rotate({angle:.1})">"##
        )?;
        writeln!(out, r##"      <g class="sfx-pulse">"##)?;
        writeln!(
            out,
            r##"        <polygon class="sfx-burst" points="{}" fill="{SFX_BURST}" stroke="{INK}" stroke-width="3" opacity="0.92"/>"##,
            points_attr(&burst)
        )?;
        let stroke_w = (font_size * 0.14).max(3.0);
        let first_baseline = -(segments.len() as f32 - 1.0) * font_size * 0.98 * 0.5 + font_size * 0.34;
        for (segment_index, segment) in segments.iter().enumerate() {
            let baseline = first_baseline + segment_index as f32 * font_size * 0.98;
            let x_offset = if segment_index % 2 == 0 {
                -font_size * 0.10
            } else {
                font_size * 0.16
            };
            let escaped = escape_xml(segment);
            writeln!(
                out,
                r##"        <text x="{:.2}" y="{:.2}" text-anchor="middle" font-family="{SFX_FONT_FAMILY}" font-size="{font_size:.2}" font-weight="900" font-style="italic" fill="{ACCENT}" transform="translate(4 4)">{escaped}</text>"##,
                x_offset, baseline
            )?;
            writeln!(
                out,
                r##"        <text class="sfx-text" x="{x_offset:.2}" y="{baseline:.2}" text-anchor="middle" font-family="{SFX_FONT_FAMILY}" font-size="{font_size:.2}" font-weight="900" font-style="italic" fill="#ffffff" stroke="{INK}" stroke-width="{stroke_w:.2}" paint-order="stroke" stroke-linejoin="round">{escaped}</text>"##
            )?;
        }
        writeln!(out, "      </g>")?;
        writeln!(out, "    </g>")?;
    }
    Ok(())
}

fn write_rich_line(out: &mut String, line: &str, x: f32, baseline: f32, style: RichStyle) -> Result<()> {
    let italic_attr = if style.italic { r##" font-style="italic""## } else { "" };
    let font_size = style.font_size;
    let weight = style.weight;
    let fill = style.fill;
    writeln!(
        out,
        r##"    <text x="{x:.2}" y="{baseline:.2}" font-family="{FONT_FAMILY}" font-size="{font_size:.2}" font-weight="{weight}" fill="{fill}"{italic_attr} xml:space="preserve">"##
    )?;
    let mut chars = line.chars().peekable();
    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            let mut spaces = String::new();
            while let Some(&next) = chars.peek() {
                if next.is_whitespace() {
                    spaces.push(next);
                    chars.next();
                } else {
                    break;
                }
            }
            write!(out, "{}", escape_xml(&spaces))?;
        } else {
            let mut word = String::new();
            while let Some(&next) = chars.peek() {
                if next.is_whitespace() {
                    break;
                }
                word.push(next);
                chars.next();
            }
            let escaped = escape_xml(&word);
            if is_emphasis_word(&word) {
                let emphasis_size = font_size * 1.12;
                write!(
                    out,
                    r##"<tspan font-weight="900" font-style="italic" font-size="{emphasis_size:.2}" fill="{ACCENT}">{escaped}</tspan>"##
                )?;
            } else {
                write!(out, "<tspan>{escaped}</tspan>")?;
            }
        }
    }
    writeln!(out, "</text>")?;
    Ok(())
}

fn tail_points(bubble: Rect, target: Point, bounds: Rect) -> Option<Vec<Point>> {
    let center = bubble.center();
    let dx = target.x - center.x;
    let dy = target.y - center.y;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1.0 {
        return None;
    }
    let ux = dx / len;
    let uy = dy / len;
    let edge_t = ray_exit_distance(bubble, center, ux, uy);
    let base = Point {
        x: center.x + ux * edge_t,
        y: center.y + uy * edge_t,
    };
    let perp_x = -uy;
    let perp_y = ux;
    let spread = 11.0_f32.min(bubble.width * 0.2).min(bubble.height * 0.28);
    let tip_len = (len - edge_t).clamp(10.0, 52.0);
    let tip = Point {
        x: (base.x + ux * tip_len).clamp(bounds.x + 4.0, bounds.right() - 4.0),
        y: (base.y + uy * tip_len).clamp(bounds.y + 4.0, bounds.bottom() - 4.0),
    };
    Some(vec![
        Point {
            x: base.x + perp_x * spread,
            y: base.y + perp_y * spread,
        },
        Point {
            x: base.x - perp_x * spread,
            y: base.y - perp_y * spread,
        },
        tip,
    ])
}

fn ray_exit_distance(rect: Rect, origin: Point, ux: f32, uy: f32) -> f32 {
    let half_w = rect.width * 0.5;
    let half_h = rect.height * 0.5;
    let tx = if ux.abs() > 1e-4 { half_w / ux.abs() } else { f32::INFINITY };
    let ty = if uy.abs() > 1e-4 { half_h / uy.abs() } else { f32::INFINITY };
    let t = tx.min(ty);
    let _ = origin;
    t
}

fn balloon_target(anchors: &[CharacterAnchor], speaker_seat: Option<usize>, bubble_center: Point, bounds: Rect) -> Point {
    if let Some(seat) = speaker_seat
        && let Some(anchor) = anchors.iter().find(|anchor| anchor.seat == seat)
    {
        return anchor.head;
    }
    if let Some(anchor) = anchors.iter().min_by(|a, b| {
        let da = (a.head.x - bubble_center.x).powi(2) + (a.head.y - bubble_center.y).powi(2);
        let db = (b.head.x - bubble_center.x).powi(2) + (b.head.y - bubble_center.y).powi(2);
        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
    }) {
        return anchor.head;
    }
    Point {
        x: bubble_center.x.clamp(bounds.x + 20.0, bounds.right() - 20.0),
        y: bounds.bottom() - 12.0,
    }
}

fn render_index_html(storyboard: &Storyboard, page_paths: &[String]) -> String {
    let title = escape_xml(&storyboard.title);
    let images = storyboard
        .pages
        .iter()
        .zip(page_paths)
        .map(|(page, path)| {
            format!(
                "  <figure>\n    <img src=\"{}\" alt=\"Page {}\">\n    <figcaption>Page {}</figcaption>\n  </figure>\n",
                escape_xml(path),
                page.page_number,
                page.page_number
            )
        })
        .collect::<String>();
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>{title}</title>\n<style>{INDEX_STYLE}</style>\n</head>\n<body>\n<h1>{title}</h1>\n<main>\n{images}</main>\n</body>\n</html>\n"
    )
}

fn escape_xml(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

fn points_attr(points: &[Point]) -> String {
    let mut out = String::new();
    for (index, point) in points.iter().enumerate() {
        if index > 0 {
            out.push(' ');
        }
        let _ = write!(out, "{:.2},{:.2}", point.x, point.y);
    }
    out
}

fn hash_str(text: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn hash_unit(seed: u64, salt: u64) -> f32 {
    let mut mixed = seed ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    let value = mixed ^ (mixed >> 31);
    (value % 10_000) as f32 / 10_000.0
}

fn panel_seed(panel: &MangaPanel, index: usize) -> u64 {
    hash_str(&panel.panel_id)
        ^ (index as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ u64::from(weight_rank(panel.weight)).wrapping_mul(0xbf58_476d_1ce4_e5b9)
}

fn weight_rank(weight: PanelWeight) -> u8 {
    match weight {
        PanelWeight::Low => 0,
        PanelWeight::Normal => 1,
        PanelWeight::Climax => 2,
        PanelWeight::Splash => 3,
    }
}

fn sanitize_id(text: &str) -> String {
    text.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect()
}

fn panel_descriptor(panel: &MangaPanel) -> String {
    let mut text = String::new();
    text.push_str(&panel.setting);
    text.push(' ');
    for character in &panel.characters {
        text.push_str(&character.expression);
        text.push(' ');
        text.push_str(&character.action);
        text.push(' ');
    }
    for depiction in &panel.cards_depicted {
        text.push_str(&depiction.card);
        text.push(' ');
    }
    text.to_lowercase()
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool { needles.iter().any(|needle| haystack.contains(needle)) }

fn mood_paper(descriptor: &str, seed: u64) -> &'static str {
    if contains_any(descriptor, &["rain", "storm", "roof", "sky", "lightning"]) {
        "#e8eef4"
    } else if contains_any(descriptor, &["war room", "table", "room", "throne", "council", "hall"]) {
        "#f4e9d8"
    } else if contains_any(descriptor, &["arena", "market", "street", "plaza", "courtyard"]) {
        "#f6eedb"
    } else if contains_any(descriptor, &["dungeon", "cell", "ruin", "tower", "crypt", "cave"]) {
        "#e4e0ea"
    } else {
        const PALETTES: [&str; 3] = [PAPER, "#eef0f3", "#f6edda"];
        PALETTES[(seed % PALETTES.len() as u64) as usize]
    }
}

fn panel_focus(shape: &FrameShape, seed: u64) -> Point {
    let rect = shape.rect;
    Point {
        x: rect.x + rect.width * (0.40 + 0.20 * hash_unit(seed, 11)),
        y: rect.y + rect.height * (0.36 + 0.16 * hash_unit(seed, 12)),
    }
}

fn star_polygon(center: Point, rx: f32, ry: f32, spikes: usize, inner_ratio: f32, seed: u64, salt: u64) -> Vec<Point> {
    let total = spikes * 2;
    let mut points = Vec::with_capacity(total);
    for i in 0..total {
        let angle = TAU * i as f32 / total as f32 - FRAC_PI_2;
        let outer = i % 2 == 0;
        let jitter = if outer {
            0.94 + hash_unit(seed, salt + i as u64) * 0.12
        } else {
            0.96 + hash_unit(seed, salt + 100 + i as u64) * 0.08
        };
        let scale = if outer { jitter } else { inner_ratio * jitter };
        points.push(Point {
            x: center.x + angle.cos() * rx * scale,
            y: center.y + angle.sin() * ry * scale,
        });
    }
    points
}

fn seat_palette(seat: usize) -> SeatPalette {
    match seat {
        0 => SeatPalette {
            primary: "#c0392b",
            secondary: "#e67e22",
            accent: "#ffd23f",
            hair: "#2b1a14",
            skin: "#f0c8a0",
            trim: "#f6e7c8",
        },
        1 => SeatPalette {
            primary: "#d4a017",
            secondary: "#1f1f1f",
            accent: "#f7e08a",
            hair: "#1b1b1b",
            skin: "#e8bf98",
            trim: "#f9e9b0",
        },
        2 => SeatPalette {
            primary: "#2b6cb0",
            secondary: "#f4f7fb",
            accent: "#7cc4ff",
            hair: "#e9eef5",
            skin: "#f2cfb0",
            trim: "#dbe7f5",
        },
        3 => SeatPalette {
            primary: "#6b3fa0",
            secondary: "#2f9e44",
            accent: "#9dff7a",
            hair: "#2a1b3a",
            skin: "#e9c1a4",
            trim: "#d9c2f0",
        },
        _ => {
            const FALLBACKS: [SeatPalette; 4] = [
                SeatPalette {
                    primary: "#1f7a7a",
                    secondary: "#f2f2f2",
                    accent: "#7ff0e0",
                    hair: "#22333b",
                    skin: "#ecc7a5",
                    trim: "#d6f3ef",
                },
                SeatPalette {
                    primary: "#9c2f6b",
                    secondary: "#2b2b3a",
                    accent: "#ff9ad5",
                    hair: "#301b2a",
                    skin: "#f0cbae",
                    trim: "#f5d9e9",
                },
                SeatPalette {
                    primary: "#8a6d1f",
                    secondary: "#4a4a2a",
                    accent: "#ffe066",
                    hair: "#2f2614",
                    skin: "#e2bb93",
                    trim: "#efe2b8",
                },
                SeatPalette {
                    primary: "#46628a",
                    secondary: "#d6dbe4",
                    accent: "#a8d4ff",
                    hair: "#212a36",
                    skin: "#e6c2a2",
                    trim: "#e4ebf7",
                },
            ];
            FALLBACKS[seat % FALLBACKS.len()]
        }
    }
}

fn expression_mood(expression: &str, action: &str) -> ExpressionMood {
    let text = format!("{} {}", expression.to_lowercase(), action.to_lowercase());
    if contains_any(&text, &["shock", "stagger", "surpris", "alarm", "terrif", "startl"]) {
        ExpressionMood::Shocked
    } else if contains_any(&text, &["angry", "fierce", "rage", "furious", "battle", "attack", "fight"]) {
        ExpressionMood::Fierce
    } else if contains_any(&text, &["grin", "smug", "smile", "happy", "confident", "amused"]) {
        ExpressionMood::Smug
    } else if contains_any(&text, &["calm", "composed", "settled", "watchful", "serene", "neutral"]) {
        ExpressionMood::Calm
    } else {
        ExpressionMood::Focused
    }
}

fn action_pose(action: &str) -> ActionPose {
    let action = action.to_lowercase();
    if contains_any(&action, &["cast", "spell", "summon", "channel"]) {
        ActionPose {
            left_hand: Point { x: -34.0, y: -88.0 },
            right_hand: Point { x: 32.0, y: -192.0 },
            tilt: 0.0,
            casting: true,
            slashing: false,
            defending: false,
        }
    } else if contains_any(&action, &["attack", "fight", "swing", "strike", "slash", "charge", "lunge"]) {
        ActionPose {
            left_hand: Point { x: -40.0, y: -98.0 },
            right_hand: Point { x: 62.0, y: -128.0 },
            tilt: 0.0,
            casting: false,
            slashing: true,
            defending: false,
        }
    } else if contains_any(&action, &["defend", "block", "guard", "brace", "shield"]) {
        ActionPose {
            left_hand: Point { x: -10.0, y: -112.0 },
            right_hand: Point { x: 10.0, y: -112.0 },
            tilt: 0.0,
            casting: false,
            slashing: false,
            defending: true,
        }
    } else if contains_any(&action, &["collapse", "stagger", "fall", "drop", "kneel"]) {
        ActionPose {
            left_hand: Point { x: -50.0, y: -72.0 },
            right_hand: Point { x: 48.0, y: -72.0 },
            tilt: 13.0,
            casting: false,
            slashing: false,
            defending: false,
        }
    } else if contains_any(&action, &["flee", "run", "dash", "retreat"]) {
        ActionPose {
            left_hand: Point { x: -52.0, y: -104.0 },
            right_hand: Point { x: 48.0, y: -120.0 },
            tilt: -9.0,
            casting: false,
            slashing: false,
            defending: false,
        }
    } else if contains_any(&action, &["point", "accuse", "aim", "direct"]) {
        ActionPose {
            left_hand: Point { x: -34.0, y: -88.0 },
            right_hand: Point { x: 64.0, y: -138.0 },
            tilt: 0.0,
            casting: false,
            slashing: false,
            defending: false,
        }
    } else if contains_any(&action, &["sit", "seat", "prepare", "speak", "talk", "table", "wait"]) {
        ActionPose {
            left_hand: Point { x: -18.0, y: -92.0 },
            right_hand: Point { x: 18.0, y: -92.0 },
            tilt: 0.0,
            casting: false,
            slashing: false,
            defending: false,
        }
    } else {
        ActionPose {
            left_hand: Point { x: -36.0, y: -82.0 },
            right_hand: Point { x: 36.0, y: -82.0 },
            tilt: 0.0,
            casting: false,
            slashing: false,
            defending: false,
        }
    }
}

fn draw_limb(out: &mut String, start: Point, end: Point, color: &str, width: f32) -> Result<()> {
    let d = format!("M {:.1} {:.1} L {:.1} {:.1}", start.x, start.y, end.x, end.y);
    let outer = width + 6.0;
    writeln!(
        out,
        r##"        <path d="{d}" fill="none" stroke="{INK}" stroke-width="{outer:.1}" stroke-linecap="round"/>"##
    )?;
    writeln!(
        out,
        r##"        <path d="{d}" fill="none" stroke="{color}" stroke-width="{width:.1}" stroke-linecap="round"/>"##
    )?;
    Ok(())
}

fn draw_arm(out: &mut String, shoulder: Point, hand: Point, color: &str, bend: f32, width: f32, skin: &str) -> Result<()> {
    let dx = hand.x - shoulder.x;
    let dy = hand.y - shoulder.y;
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let nx = -dy / len;
    let ny = dx / len;
    let elbow = Point {
        x: (shoulder.x + hand.x) * 0.5 + nx * bend,
        y: (shoulder.y + hand.y) * 0.5 + ny * bend,
    };
    let d = format!(
        "M {:.1} {:.1} Q {:.1} {:.1} {:.1} {:.1}",
        shoulder.x, shoulder.y, elbow.x, elbow.y, hand.x, hand.y
    );
    let outer = width + 6.0;
    writeln!(
        out,
        r##"        <path d="{d}" fill="none" stroke="{INK}" stroke-width="{outer:.1}" stroke-linecap="round"/>"##
    )?;
    writeln!(
        out,
        r##"        <path d="{d}" fill="none" stroke="{color}" stroke-width="{width:.1}" stroke-linecap="round"/>"##
    )?;
    writeln!(
        out,
        r##"        <circle cx="{:.1}" cy="{:.1}" r="6.5" fill="{skin}" stroke="{INK}" stroke-width="2.2"/>"##,
        hand.x, hand.y
    )?;
    Ok(())
}

fn find_card_reference<'a>(art_bible: &'a ArtBible, card_name: &str) -> Option<&'a CardArtReference> {
    let wanted = normalize_card_name(card_name);
    art_bible
        .card_references
        .iter()
        .find(|reference| normalize_card_name(&reference.name) == wanted)
}

fn normalize_card_name(name: &str) -> String {
    name.split("//")
        .next()
        .unwrap_or(name)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn mana_color(letter: &str) -> Option<CardColors> {
    match letter.trim().to_ascii_uppercase().as_str() {
        "W" => Some(CardColors {
            body: "#f3ead0",
            frame: "#c9b982",
            light: "#fffbe8",
        }),
        "U" => Some(CardColors {
            body: "#2e6fb2",
            frame: "#9cc3e6",
            light: "#d7ecff",
        }),
        "B" => Some(CardColors {
            body: "#3b3040",
            frame: "#8a7a91",
            light: "#cfc3d8",
        }),
        "R" => Some(CardColors {
            body: "#c94b36",
            frame: "#f0a58f",
            light: "#ffd9cd",
        }),
        "G" => Some(CardColors {
            body: "#3f7a4f",
            frame: "#9fd0a8",
            light: "#d9f2df",
        }),
        _ => None,
    }
}

fn card_colors(color_identity: &[String]) -> CardColors {
    let mut colors = color_identity.iter().filter_map(|letter| mana_color(letter));
    let first = colors.next();
    let second = colors.next();
    match (first, second) {
        (None, _) => CardColors {
            body: "#b9bdc4",
            frame: "#727983",
            light: "#eef0f3",
        },
        (Some(first), None) => first,
        (Some(first), Some(second)) => CardColors {
            body: first.body,
            frame: second.frame,
            light: first.light,
        },
    }
}

fn card_tag(reference: &CardArtReference) -> Option<String> {
    let trimmed_set = reference.set.trim();
    let trimmed_set_name = reference.set_name.trim();
    let code = if trimmed_set.is_empty() {
        trimmed_set_name
    } else {
        trimmed_set
    };
    let code = code.to_ascii_uppercase();
    match (reference.in_universe, code.is_empty()) {
        (true, true) => Some("IN-UNIVERSE".to_owned()),
        (true, false) => Some(format!("IN-UNIVERSE · {code}")),
        (false, false) => Some(code),
        (false, true) => None,
    }
}

fn is_shouted(text: &str) -> bool {
    if text.contains('!') {
        return true;
    }
    let letters: Vec<char> = text.chars().filter(|ch| ch.is_alphabetic()).collect();
    letters.len() >= 2 && letters.iter().all(|ch| ch.is_uppercase())
}

fn is_emphasis_word(word: &str) -> bool {
    if word.contains('!') || word.contains('?') {
        return true;
    }
    let letters: Vec<char> = word.chars().filter(|ch| ch.is_alphabetic()).collect();
    letters.len() >= 2 && letters.iter().all(|ch| ch.is_uppercase())
}

fn sfx_segments(text: &str) -> Vec<String> {
    let mut segments = Vec::new();
    for word in text.split_whitespace() {
        let mut current = String::new();
        for ch in word.chars() {
            current.push(ch);
            if ch == '-' {
                segments.push(std::mem::take(&mut current));
            }
        }
        if !current.is_empty() {
            segments.push(current);
        }
    }
    if segments.is_empty() {
        segments.push(text.to_owned());
    }
    segments
}

fn line_height(font_size: f32) -> f32 { font_size * 1.28 }

fn char_width(font_size: f32) -> f32 { font_size * 0.56 }

fn glyph_width_ratio(ch: char) -> f32 {
    match ch {
        ' ' => 0.28,
        'i' | 'l' | 'I' | 'j' | '!' | '.' | ',' | ':' | ';' | '\'' | '"' | '|' | '(' | ')' | '[' | ']' => 0.30,
        'f' | 't' | 'r' | 'J' | '1' => 0.38,
        'm' | 'w' | 'M' | 'W' => 0.86,
        'A'..='Z' => 0.66,
        '0'..='9' => 0.56,
        _ => 0.52,
    }
}

fn measure_word(word: &str, font_size: f32) -> f32 {
    let emphasis = if is_emphasis_word(word) { 1.12 } else { 1.0 };
    word.chars().map(glyph_width_ratio).sum::<f32>() * font_size * emphasis
}

fn line_width_estimate(line: &str, font_size: f32) -> f32 {
    let mut width = 0.0;
    let mut word_count = 0;
    for word in line.split_whitespace() {
        width += measure_word(word, font_size);
        word_count += 1;
    }
    if word_count > 1 {
        width += (word_count - 1) as f32 * char_width(font_size);
    }
    width
}

fn wrap_text(text: &str, max_width: f32, font_size: f32) -> Vec<String> {
    let max_width = max_width.max(char_width(font_size) * 2.0);
    let mut lines = Vec::new();

    for paragraph in text.split('\n') {
        if paragraph.trim().is_empty() {
            lines.push(String::new());
            continue;
        }

        let words: Vec<&str> = paragraph.split_whitespace().collect();
        let mut current = String::new();
        let mut current_width = 0.0_f32;
        let space_width = char_width(font_size);
        for word in words {
            let word_width = measure_word(word, font_size);
            if word_width > max_width {
                if !current.is_empty() {
                    lines.push(std::mem::take(&mut current));
                    current_width = 0.0;
                }
                let chunk_capacity = ((max_width / char_width(font_size)).floor() as usize).max(1);
                let mut chunk = String::new();
                let mut count = 0usize;
                for ch in word.chars() {
                    if count == chunk_capacity {
                        lines.push(std::mem::take(&mut chunk));
                        count = 0;
                    }
                    chunk.push(ch);
                    count += 1;
                }
                if !chunk.is_empty() {
                    current_width = chunk.chars().count() as f32 * char_width(font_size);
                    current = chunk;
                }
                continue;
            }
            if current.is_empty() {
                current.push_str(word);
                current_width = word_width;
            } else if current_width + space_width + word_width <= max_width {
                current.push(' ');
                current.push_str(word);
                current_width += space_width + word_width;
            } else {
                lines.push(std::mem::take(&mut current));
                current.push_str(word);
                current_width = word_width;
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }

    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

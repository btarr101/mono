//! Deterministic, dependency-free comic preview renderer.
//!
//! Turns a validated storyboard + manga script + panel prompts into standalone
//! SVG pages (placeholder art only), an `index.html` gallery, and a render
//! manifest. No external image backend, no randomness, no timestamps.

use std::{collections::HashMap, fmt::Write as _, fs, path::Path};

use agent_knights_artifacts::{
    DialogueKind, MangaPanel, MangaScript, PanelPrompt, PanelPrompts, RenderManifest, RenderedPanel, SCHEMA_VERSION, Storyboard,
    StoryboardFrame, StoryboardPage,
};
use anyhow::{Context, Result};

const PAGE_WIDTH: f32 = 1000.0;
const PAGE_HEIGHT: f32 = 1400.0;
const PAGE_MARGIN: f32 = 40.0;
const FRAME_PADDING: f32 = 10.0;
const BOX_PADDING: f32 = 10.0;
const BLOCK_GAP: f32 = 8.0;
const NARRATION_FONT_SIZE: f32 = 15.0;
const DIALOGUE_FONT_SIZE: f32 = 16.0;
const SPEAKER_FONT_SIZE: f32 = 11.0;
const SFX_FONT_SIZE: f32 = 30.0;
const PLACEHOLDER_FONT_SIZE: f32 = 12.0;
const FONT_FAMILY: &str = "sans-serif";
const INDEX_STYLE: &str = r##"
body {
  margin: 0;
  padding: 24px;
  background: #1b1b1b;
  color: #f5f5f5;
  font-family: sans-serif;
}
h1 {
  font-size: 20px;
  font-weight: 600;
  margin: 0 0 24px;
}
main {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 24px;
}
img {
  display: block;
  width: min(900px, 100%);
  height: auto;
  background: #ffffff;
  box-shadow: 0 8px 24px rgba(0, 0, 0, 0.45);
}
"##;

/// Result of a comic preview render: the manifest plus each written page's
/// relative path (e.g. `pages/page-01.svg`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComicRenderOutput {
    pub render_manifest: RenderManifest,
    pub page_paths: Vec<String>,
}

#[derive(Clone, Copy)]
enum BalloonStyle {
    Speech,
    InnerMonologue,
}

/// Render a mock SVG preview of the storyboard into `out_dir`.
///
/// Writes `pages/page-NN.svg` per storyboard page, `index.html`, and
/// `render-manifest.json`. Output is byte-for-byte deterministic for the same
/// inputs.
pub fn render_preview(
    storyboard: &Storyboard,
    script: &MangaScript,
    prompts: &PanelPrompts,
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
    fs::create_dir_all(&pages_dir).with_context(|| format!("create pages directory {}", pages_dir.display()))?;

    let mut page_paths = Vec::with_capacity(storyboard.pages.len());
    let mut panel_page_paths: HashMap<String, String> = HashMap::new();

    for page in &storyboard.pages {
        let file_name = format!("page-{:02}.svg", page.page_number);
        let relative_path = format!("pages/{file_name}");
        let svg = render_page_svg(page, &panels_by_id)?;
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

    let render_manifest = RenderManifest {
        schema: format!("ak.render_manifest.v{SCHEMA_VERSION}"),
        game_id: storyboard.game_id.clone(),
        backend: "mock-svg-preview".to_owned(),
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

fn render_page_svg(page: &StoryboardPage, panels_by_id: &HashMap<&str, &MangaPanel>) -> Result<String> {
    let mut svg = String::new();
    writeln!(svg, r#"<?xml version="1.0" encoding="UTF-8"?>"#)?;
    writeln!(
        svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {PAGE_WIDTH} {PAGE_HEIGHT}" width="{PAGE_WIDTH}" height="{PAGE_HEIGHT}">"##
    )?;
    writeln!(
        svg,
        r##"  <defs>
    <linearGradient id="placeholder-bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0%" stop-color="#f2f2f2"/>
      <stop offset="100%" stop-color="#d8d8d8"/>
    </linearGradient>
  </defs>"##
    )?;
    writeln!(
        svg,
        r##"  <rect x="0" y="0" width="{PAGE_WIDTH}" height="{PAGE_HEIGHT}" fill="#ffffff"/>"##
    )?;

    for frame in &page.frames {
        let panel = panels_by_id
            .get(frame.panel_id.as_str())
            .with_context(|| format!("storyboard references unknown panel `{}`", frame.panel_id))?;
        render_frame(&mut svg, frame, panel)?;
    }

    writeln!(svg, "</svg>")?;
    Ok(svg)
}

fn render_frame(out: &mut String, frame: &StoryboardFrame, panel: &MangaPanel) -> Result<()> {
    let content_width = PAGE_WIDTH - PAGE_MARGIN * 2.0;
    let content_height = PAGE_HEIGHT - PAGE_MARGIN * 2.0;
    let x = PAGE_MARGIN + frame.x * content_width;
    let y = PAGE_MARGIN + frame.y * content_height;
    let width = frame.width * content_width;
    let height = frame.height * content_height;
    let inner_width = (width - FRAME_PADDING * 2.0).max(1.0);
    let frame_top = y + FRAME_PADDING;
    let frame_bottom = y + height - FRAME_PADDING;

    writeln!(
        out,
        r##"  <rect x="{x:.2}" y="{y:.2}" width="{width:.2}" height="{height:.2}" fill="url(#placeholder-bg)" stroke="#1a1a1a" stroke-width="4"/>"##
    )?;

    let placeholder_label = format!("{} · {}", panel.panel_id, panel.setting);
    let label_lines = wrap_text(&placeholder_label, max_chars_for_width(inner_width, PLACEHOLDER_FONT_SIZE));
    let label_step = line_height(PLACEHOLDER_FONT_SIZE);
    let first_baseline = frame_bottom - (label_lines.len().saturating_sub(1) as f32) * label_step;
    for (index, line) in label_lines.iter().enumerate() {
        let baseline = first_baseline + index as f32 * label_step;
        writeln!(
            out,
            r##"  <text x="{:.2}" y="{:.2}" font-family="{FONT_FAMILY}" font-size="{PLACEHOLDER_FONT_SIZE}" fill="#8a8a8a">{}</text>"##,
            x + FRAME_PADDING,
            baseline,
            escape_xml(line)
        )?;
    }

    let mut narration_lines = Vec::new();
    let mut balloons = Vec::new();
    let mut sfx_lines = Vec::new();
    for line in panel.narration.iter().chain(panel.dialogue.iter()).chain(panel.sfx.iter()) {
        match line.kind {
            DialogueKind::Narration => narration_lines.push(line),
            DialogueKind::Quote | DialogueKind::DramatizedDialogue => {
                balloons.push((line, BalloonStyle::Speech));
            }
            DialogueKind::InnerMonologue => {
                balloons.push((line, BalloonStyle::InnerMonologue));
            }
            DialogueKind::Sfx => sfx_lines.push(line),
        }
    }

    let mut cursor_y = frame_top;
    for line in &narration_lines {
        let text_width = (inner_width - BOX_PADDING * 2.0).max(1.0);
        let wrapped = wrap_text(&line.text, max_chars_for_width(text_width, NARRATION_FONT_SIZE));
        let text_step = line_height(NARRATION_FONT_SIZE);
        let box_height = BOX_PADDING * 2.0 + wrapped.len() as f32 * text_step;
        let box_y = cursor_y.min(frame_bottom - box_height).max(frame_top);

        writeln!(
            out,
            r##"  <rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" fill="#ffffff" stroke="#1a1a1a" stroke-width="2"/>"##,
            x + FRAME_PADDING,
            box_y,
            inner_width,
            box_height
        )?;
        for (index, wrapped_line) in wrapped.iter().enumerate() {
            let baseline = box_y + BOX_PADDING + NARRATION_FONT_SIZE + index as f32 * text_step;
            writeln!(
                out,
                r##"  <text x="{:.2}" y="{:.2}" font-family="{FONT_FAMILY}" font-size="{NARRATION_FONT_SIZE}" fill="#111111">{}</text>"##,
                x + FRAME_PADDING + BOX_PADDING,
                baseline,
                escape_xml(wrapped_line)
            )?;
        }
        cursor_y = box_y + box_height + BLOCK_GAP;
    }

    let bubble_width = (inner_width * 0.72).max(1.0);
    for (index, &(line, style)) in balloons.iter().enumerate() {
        let (bubble_fill, stroke_dash, font_style) = match style {
            BalloonStyle::Speech => ("#ffffff", "", ""),
            BalloonStyle::InnerMonologue => ("#f7f7f7", r##" stroke-dasharray="6 4""##, r##" font-style="italic""##),
        };
        let speaker_label = line.speaker_seat.map(|seat| format!("Seat {seat}"));
        let text_width = (bubble_width - BOX_PADDING * 2.0).max(1.0);
        let wrapped = wrap_text(&line.text, max_chars_for_width(text_width, DIALOGUE_FONT_SIZE));
        let speaker_height = if speaker_label.is_some() {
            line_height(SPEAKER_FONT_SIZE)
        } else {
            0.0
        };
        let text_step = line_height(DIALOGUE_FONT_SIZE);
        let bubble_height = BOX_PADDING * 2.0 + speaker_height + wrapped.len() as f32 * text_step;
        let bubble_x = if index % 2 == 0 {
            x + FRAME_PADDING
        } else {
            x + width - FRAME_PADDING - bubble_width
        };
        let bubble_y = cursor_y.min(frame_bottom - bubble_height).max(frame_top);

        writeln!(
            out,
            r##"  <rect x="{bubble_x:.2}" y="{bubble_y:.2}" width="{bubble_width:.2}" height="{bubble_height:.2}" rx="14" ry="14" fill="{bubble_fill}" stroke="#1a1a1a" stroke-width="2"{stroke_dash}/>"##
        )?;

        let mut line_top = bubble_y + BOX_PADDING;
        if let Some(speaker_label) = &speaker_label {
            writeln!(
                out,
                r##"  <text x="{:.2}" y="{:.2}" font-family="{FONT_FAMILY}" font-size="{SPEAKER_FONT_SIZE}" font-weight="bold" fill="#444444">{}</text>"##,
                bubble_x + BOX_PADDING,
                line_top + SPEAKER_FONT_SIZE,
                escape_xml(speaker_label)
            )?;
            line_top += line_height(SPEAKER_FONT_SIZE);
        }
        for wrapped_line in &wrapped {
            writeln!(
                out,
                r##"  <text x="{:.2}" y="{:.2}" font-family="{FONT_FAMILY}" font-size="{DIALOGUE_FONT_SIZE}" fill="#111111"{font_style}>{}</text>"##,
                bubble_x + BOX_PADDING,
                line_top + DIALOGUE_FONT_SIZE,
                escape_xml(wrapped_line)
            )?;
            line_top += text_step;
        }
        cursor_y = bubble_y + bubble_height + BLOCK_GAP;
    }

    let mut sfx_bottom = frame_bottom;
    let sfx_step = line_height(SFX_FONT_SIZE);
    let sfx_max_chars = max_chars_for_width(inner_width, SFX_FONT_SIZE);
    for line in &sfx_lines {
        let wrapped = wrap_text(&line.text, sfx_max_chars);
        let block_height = wrapped.len() as f32 * sfx_step;
        let block_top = (sfx_bottom - block_height).max(frame_top);
        for (index, wrapped_line) in wrapped.iter().enumerate() {
            let baseline = block_top + SFX_FONT_SIZE + index as f32 * sfx_step;
            writeln!(
                out,
                r##"  <text x="{:.2}" y="{:.2}" text-anchor="end" font-family="{FONT_FAMILY}" font-size="{SFX_FONT_SIZE}" font-weight="bold" fill="#111111">{}</text>"##,
                x + width - FRAME_PADDING,
                baseline,
                escape_xml(wrapped_line)
            )?;
        }
        sfx_bottom = block_top - BLOCK_GAP;
    }

    Ok(())
}

fn render_index_html(storyboard: &Storyboard, page_paths: &[String]) -> String {
    let title = escape_xml(&storyboard.title);
    let images = storyboard
        .pages
        .iter()
        .zip(page_paths)
        .map(|(page, path)| format!("    <img src=\"{}\" alt=\"Page {}\">\n", escape_xml(path), page.page_number))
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

fn line_height(font_size: f32) -> f32 { font_size * 1.3 }

fn max_chars_for_width(width: f32, font_size: f32) -> usize {
    let approx_char_width = font_size * 0.55;
    ((width / approx_char_width).floor() as usize).max(1)
}

fn wrap_text(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(1);
    let mut lines = Vec::new();

    for paragraph in text.split('\n') {
        if paragraph.trim().is_empty() {
            lines.push(String::new());
            continue;
        }

        let mut current = String::new();
        let mut current_len = 0usize;
        for word in paragraph.split_whitespace() {
            let word_len = word.chars().count();
            if word_len > max_chars {
                if current_len > 0 {
                    lines.push(std::mem::take(&mut current));
                    current_len = 0;
                }
                let mut chunk = String::new();
                let mut chunk_len = 0usize;
                for ch in word.chars() {
                    chunk.push(ch);
                    chunk_len += 1;
                    if chunk_len == max_chars {
                        lines.push(std::mem::take(&mut chunk));
                        chunk_len = 0;
                    }
                }
                if chunk_len > 0 {
                    lines.push(chunk);
                }
                continue;
            }

            if current_len == 0 {
                current.push_str(word);
                current_len = word_len;
            } else if current_len + 1 + word_len <= max_chars {
                current.push(' ');
                current.push_str(word);
                current_len += 1 + word_len;
            } else {
                lines.push(std::mem::take(&mut current));
                current.push_str(word);
                current_len = word_len;
            }
        }
        if current_len > 0 {
            lines.push(current);
        }
    }

    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

use agent_knights_artifacts::{
    MangaPanel, MangaScript, PanelWeight, SCHEMA_VERSION, Storyboard, StoryboardFrame, StoryboardPage,
};

const PAGE_MARGIN: f32 = 0.07;
const PAGE_USABLE: f32 = 0.86;
const GUTTER: f32 = 0.04;
const MAX_PANELS_PER_PAGE: usize = 9;

#[derive(Clone, Copy)]
struct FrameRect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

pub fn build_storyboard(script: &MangaScript) -> Storyboard {
    let panels: Vec<&MangaPanel> = script.scenes.iter().flat_map(|scene| scene.panels.iter()).collect();

    let pages = pack_pages(&panels)
        .into_iter()
        .enumerate()
        .map(|(index, page_panels)| build_page(index as u32 + 1, &page_panels))
        .collect();

    Storyboard {
        schema: format!("ak.storyboard.v{SCHEMA_VERSION}"),
        game_id: script.game_id.clone(),
        title: script.title.clone(),
        pages,
    }
}

fn pack_pages<'a>(panels: &[&'a MangaPanel]) -> Vec<Vec<&'a MangaPanel>> {
    let mut pages = Vec::new();
    let mut run = Vec::new();

    for panel in panels {
        match panel.weight {
            PanelWeight::Splash => {
                pack_run(&mut run, &mut pages);
                pages.push(vec![*panel]);
            }
            PanelWeight::Low | PanelWeight::Normal | PanelWeight::Climax => run.push(*panel),
        }
    }
    pack_run(&mut run, &mut pages);
    pages
}

fn pack_run<'a>(run: &mut Vec<&'a MangaPanel>, pages: &mut Vec<Vec<&'a MangaPanel>>) {
    let mut index = 0;
    while index < run.len() {
        let remaining = run.len() - index;
        let target = match run[index].weight {
            PanelWeight::Climax => 6,
            PanelWeight::Low | PanelWeight::Normal => 9,
            // Splash beams never land in a run; pack_pages peels them off first.
            PanelWeight::Splash => 1,
        };
        let mut take = target.min(remaining);
        // A trailing 1-panel page looks like a glitch; borrow one from this
        // page so the tail is at least two panels.
        if remaining - take == 1 && take > 2 {
            take -= 1;
        }
        pages.push(run[index..index + take].to_vec());
        index += take;
    }
    run.clear();
}

fn build_page(page_number: u32, panels: &[&MangaPanel]) -> StoryboardPage {
    let rects = match panels.len() {
        0 => Vec::new(),
        1 => single_layout(),
        2 => two_layout(page_number, panels),
        3 => three_layout(page_number, panels),
        4 => four_layout(page_number),
        5..=9 => dense_layout(page_number, panels.len()),
        other => unreachable!("pack_pages caps pages at {MAX_PANELS_PER_PAGE} panels, got {other}"),
    };

    let frames = panels
        .iter()
        .zip(rects)
        .enumerate()
        .map(|(index, (panel, rect))| StoryboardFrame {
            panel_id: panel.panel_id.clone(),
            reading_order: index as u32 + 1,
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
        })
        .collect();

    StoryboardPage { page_number, frames }
}

fn single_layout() -> Vec<FrameRect> {
    vec![FrameRect {
        x: PAGE_MARGIN,
        y: PAGE_MARGIN,
        width: PAGE_USABLE,
        height: PAGE_USABLE,
    }]
}

fn two_layout(page_number: u32, panels: &[&MangaPanel]) -> Vec<FrameRect> {
    let first_dominant = dominant_index(panels) == 0;

    if page_number.is_multiple_of(2) {
        let (first_width, second_width) = split_dominant(PAGE_USABLE - GUTTER, first_dominant, 0.58);
        vec![
            // Manga reads right-to-left, so the earlier panel owns the right column.
            FrameRect {
                x: PAGE_MARGIN + second_width + GUTTER,
                y: PAGE_MARGIN,
                width: first_width,
                height: PAGE_USABLE,
            },
            FrameRect {
                x: PAGE_MARGIN,
                y: PAGE_MARGIN,
                width: second_width,
                height: PAGE_USABLE,
            },
        ]
    } else {
        let (first_height, second_height) = split_dominant(PAGE_USABLE - GUTTER, first_dominant, 0.60);
        vec![
            FrameRect {
                x: PAGE_MARGIN,
                y: PAGE_MARGIN,
                width: PAGE_USABLE,
                height: first_height,
            },
            FrameRect {
                x: PAGE_MARGIN,
                y: PAGE_MARGIN + first_height + GUTTER,
                width: PAGE_USABLE,
                height: second_height,
            },
        ]
    }
}

fn three_layout(page_number: u32, panels: &[&MangaPanel]) -> Vec<FrameRect> {
    let pair_earlier_dominant = earlier_dominant(panels[1].weight, panels[2].weight);
    let content_height = PAGE_USABLE - GUTTER;
    let content_width = PAGE_USABLE - GUTTER;

    if !page_number.is_multiple_of(2) {
        let top_height = content_height * 0.55;
        let bottom_height = content_height - top_height;
        let (bottom_first_width, bottom_second_width) = split_dominant(content_width, pair_earlier_dominant, 0.55);
        let bottom_y = PAGE_MARGIN + top_height + GUTTER;
        vec![
            FrameRect {
                x: PAGE_MARGIN,
                y: PAGE_MARGIN,
                width: PAGE_USABLE,
                height: top_height,
            },
            FrameRect {
                x: PAGE_MARGIN + bottom_second_width + GUTTER,
                y: bottom_y,
                width: bottom_first_width,
                height: bottom_height,
            },
            FrameRect {
                x: PAGE_MARGIN,
                y: bottom_y,
                width: bottom_second_width,
                height: bottom_height,
            },
        ]
    } else {
        let large_width = content_width * 0.55;
        let small_width = content_width - large_width;
        let (top_height, bottom_height) = split_dominant(content_height, pair_earlier_dominant, 0.55);
        vec![
            FrameRect {
                x: PAGE_MARGIN + small_width + GUTTER,
                y: PAGE_MARGIN,
                width: large_width,
                height: PAGE_USABLE,
            },
            FrameRect {
                x: PAGE_MARGIN,
                y: PAGE_MARGIN,
                width: small_width,
                height: top_height,
            },
            FrameRect {
                x: PAGE_MARGIN,
                y: PAGE_MARGIN + top_height + GUTTER,
                width: small_width,
                height: bottom_height,
            },
        ]
    }
}

fn four_layout(page_number: u32) -> Vec<FrameRect> {
    let content_height = PAGE_USABLE - GUTTER;
    let content_width = PAGE_USABLE - GUTTER;
    let (row_ratio, column_ratio) = if page_number.is_multiple_of(2) {
        (0.58, 0.60)
    } else {
        (0.60, 0.58)
    };
    let top_height = content_height * row_ratio;
    let bottom_height = content_height - top_height;
    let right_width = content_width * column_ratio;
    let left_width = content_width - right_width;
    let bottom_y = PAGE_MARGIN + top_height + GUTTER;
    let right_x = PAGE_MARGIN + left_width + GUTTER;
    vec![
        FrameRect {
            x: right_x,
            y: PAGE_MARGIN,
            width: right_width,
            height: top_height,
        },
        FrameRect {
            x: PAGE_MARGIN,
            y: PAGE_MARGIN,
            width: left_width,
            height: top_height,
        },
        FrameRect {
            x: right_x,
            y: bottom_y,
            width: right_width,
            height: bottom_height,
        },
        FrameRect {
            x: PAGE_MARGIN,
            y: bottom_y,
            width: left_width,
            height: bottom_height,
        },
    ]
}

fn dense_layout(page_number: u32, count: usize) -> Vec<FrameRect> {
    let rows = dense_row_counts(count);
    let row_weights = dense_row_weights(page_number, rows.len());
    let total_gutters = GUTTER * (rows.len().saturating_sub(1)) as f32;
    let usable_height = PAGE_USABLE - total_gutters;
    let row_weight_sum: f32 = row_weights.iter().sum();
    let mut frames = Vec::with_capacity(count);
    let mut y = PAGE_MARGIN;
    for (row_index, &cols) in rows.iter().enumerate() {
        let row_height = usable_height * row_weights[row_index] / row_weight_sum;
        let col_weights = dense_col_weights(page_number, row_index, cols);
        let usable_width = PAGE_USABLE - GUTTER * (cols.saturating_sub(1)) as f32;
        let col_weight_sum: f32 = col_weights.iter().sum();
        let mut right = PAGE_MARGIN + PAGE_USABLE;
        for &weight in &col_weights {
            let width = usable_width * weight / col_weight_sum;
            let x = right - width;
            frames.push(FrameRect {
                x,
                y,
                width,
                height: row_height,
            });
            right = x - GUTTER;
        }
        y += row_height + GUTTER;
    }
    frames
}

fn dense_row_counts(count: usize) -> Vec<usize> {
    match count {
        5 => vec![3, 2],
        6 => vec![3, 3],
        7 => vec![3, 2, 2],
        8 => vec![3, 3, 2],
        9 => vec![3, 3, 3],
        other => vec![other],
    }
}

fn dense_row_weights(page_number: u32, row_count: usize) -> Vec<f32> {
    let even = page_number.is_multiple_of(2);
    match row_count {
        2 if even => vec![0.56, 0.44],
        2 => vec![0.46, 0.54],
        3 if even => vec![0.38, 0.33, 0.29],
        3 => vec![0.30, 0.34, 0.36],
        _ => vec![1.0; row_count],
    }
}

fn dense_col_weights(page_number: u32, row_index: usize, cols: usize) -> Vec<f32> {
    let shift = (page_number as usize + row_index) % 3;
    match cols {
        1 => vec![1.0],
        2 if shift.is_multiple_of(2) => vec![0.58, 0.42],
        2 => vec![0.44, 0.56],
        3 => match shift {
            0 => vec![0.38, 0.32, 0.30],
            1 => vec![0.30, 0.38, 0.32],
            _ => vec![0.32, 0.30, 0.38],
        },
        other => vec![1.0; other],
    }
}

fn split_dominant(extent: f32, first_dominant: bool, dominant_share: f32) -> (f32, f32) {
    let dominant = extent * dominant_share;
    let other = extent - dominant;
    if first_dominant {
        (dominant, other)
    } else {
        (other, dominant)
    }
}

fn earlier_dominant(earlier: PanelWeight, later: PanelWeight) -> bool { weight_rank(earlier) >= weight_rank(later) }

fn dominant_index(panels: &[&MangaPanel]) -> usize {
    panels.iter().enumerate().skip(1).fold(0, |best, (index, panel)| {
        if weight_rank(panel.weight) > weight_rank(panels[best].weight) {
            index
        } else {
            best
        }
    })
}

fn weight_rank(weight: PanelWeight) -> u8 {
    match weight {
        PanelWeight::Low => 0,
        PanelWeight::Normal => 1,
        PanelWeight::Climax => 2,
        PanelWeight::Splash => 3,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::{BTreeSet, HashMap},
        path::Path,
    };

    use agent_knights_artifacts::MangaScene;

    use super::*;
    use crate::{
        canon::{self, CanonOptions},
        story,
    };

    fn panel(id: &str, weight: PanelWeight) -> MangaPanel {
        MangaPanel {
            panel_id: id.to_owned(),
            scene_id: "s1".to_owned(),
            beat_refs: vec!["b1".to_owned()],
            weight,
            setting: "Commander table".to_owned(),
            characters: Vec::new(),
            cards_depicted: Vec::new(),
            narration: Vec::new(),
            dialogue: Vec::new(),
            sfx: Vec::new(),
            visual_notes: None,
            dramatized: Vec::new(),
        }
    }

    fn script_with(panels: Vec<MangaPanel>) -> MangaScript {
        MangaScript {
            schema: "ak.script.v1".to_owned(),
            game_id: "game-1".to_owned(),
            title: "Storyboard Test".to_owned(),
            scenes: vec![MangaScene {
                id: "s1".to_owned(),
                title: "Scene".to_owned(),
                summary: String::new(),
                beat_ids: vec!["b1".to_owned()],
                panels,
            }],
        }
    }

    fn target_script() -> MangaScript {
        let archive = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/history/game-warlord-broker-sentinel-instigator");
        let canon = canon::load_archive_canon(&archive, &CanonOptions { directors_cut: false }).unwrap();
        let treatment = story::build_treatment(&canon, 16);
        story::build_manga_script(&canon, &treatment)
    }

    fn area(frame: &StoryboardFrame) -> f32 { frame.width * frame.height }

    fn assert_frame_bounds(frame: &StoryboardFrame) {
        assert!(frame.x >= 0.0 && frame.y >= 0.0, "frame origin negative");
        assert!(frame.width > 0.0 && frame.height > 0.0, "frame has no area");
        assert!(frame.x + frame.width <= 1.0 + 1e-6, "frame overflows x");
        assert!(frame.y + frame.height <= 1.0 + 1e-6, "frame overflows y");
    }

    fn assert_no_overlap(page: &StoryboardPage) {
        for (index, first) in page.frames.iter().enumerate() {
            for second in page.frames.iter().skip(index + 1) {
                let overlap = first.x < second.x + second.width
                    && first.x + first.width > second.x
                    && first.y < second.y + second.height
                    && first.y + first.height > second.y;
                assert!(!overlap, "frames overlap on page {}", page.page_number);
            }
        }
    }

    #[test]
    fn single_panel_uses_full_page_frame() {
        let script = script_with(vec![panel("p1", PanelWeight::Normal)]);
        let storyboard = build_storyboard(&script);

        assert_eq!(storyboard.schema, "ak.storyboard.v1");
        assert_eq!(storyboard.game_id, "game-1");
        assert_eq!(storyboard.title, "Storyboard Test");
        assert_eq!(storyboard.pages.len(), 1);

        let page = &storyboard.pages[0];
        assert_eq!(page.page_number, 1);
        assert_eq!(page.frames.len(), 1);
        let frame = &page.frames[0];
        assert_eq!(frame.panel_id, "p1");
        assert_eq!(frame.reading_order, 1);
        assert_eq!(
            (frame.x, frame.y, frame.width, frame.height),
            (PAGE_MARGIN, PAGE_MARGIN, PAGE_USABLE, PAGE_USABLE)
        );
    }

    #[test]
    fn places_every_panel_once_with_valid_non_overlapping_frames() {
        let script = script_with(vec![
            panel("p1", PanelWeight::Normal),
            panel("p2", PanelWeight::Normal),
            panel("p3", PanelWeight::Splash),
            panel("p4", PanelWeight::Low),
            panel("p5", PanelWeight::Climax),
        ]);
        let storyboard = build_storyboard(&script);

        assert_eq!(storyboard.pages.len(), 3);

        let mut placed = Vec::new();
        for (index, page) in storyboard.pages.iter().enumerate() {
            assert_eq!(page.page_number, index as u32 + 1);
            assert!(!page.frames.is_empty());

            let mut orders = Vec::new();
            for frame in &page.frames {
                assert_frame_bounds(frame);
                assert!(frame.reading_order > 0);
                orders.push(frame.reading_order);
                placed.push(frame.panel_id.clone());
            }
            orders.sort_unstable();
            assert_eq!(orders, (1..=page.frames.len() as u32).collect::<Vec<_>>());
            assert_no_overlap(page);
        }

        assert_eq!(placed, ["p1", "p2", "p3", "p4", "p5"]);
        assert_eq!(storyboard.pages[0].frames.len(), 2);
        assert_eq!(storyboard.pages[1].frames.len(), 1);
        assert_eq!(storyboard.pages[2].frames.len(), 2);
    }

    #[test]
    fn splash_gets_its_own_page_even_between_panels() {
        let script = script_with(vec![
            panel("p1", PanelWeight::Normal),
            panel("p2", PanelWeight::Splash),
            panel("p3", PanelWeight::Normal),
        ]);
        let storyboard = build_storyboard(&script);

        assert_eq!(storyboard.pages.len(), 3);
        assert_eq!(storyboard.pages[0].frames.len(), 1);
        assert_eq!(storyboard.pages[0].frames[0].panel_id, "p1");
        assert_eq!(storyboard.pages[1].frames.len(), 1);
        assert_eq!(storyboard.pages[1].frames[0].panel_id, "p2");
        assert_eq!(storyboard.pages[2].frames.len(), 1);
        assert_eq!(storyboard.pages[2].frames[0].panel_id, "p3");
    }

    #[test]
    fn build_is_deterministic() {
        let script = script_with(vec![
            panel("p1", PanelWeight::Normal),
            panel("p2", PanelWeight::Climax),
            panel("p3", PanelWeight::Splash),
        ]);
        assert_eq!(build_storyboard(&script), build_storyboard(&script));
    }

    #[test]
    fn target_script_packs_dynamic_multi_panel_pages_with_one_splash() {
        let script = target_script();
        let storyboard = build_storyboard(&script);
        let weights = script
            .scenes
            .iter()
            .flat_map(|scene| scene.panels.iter())
            .map(|panel| (panel.panel_id.as_str(), panel.weight))
            .collect::<HashMap<_, _>>();
        let splash_count = weights.values().filter(|weight| **weight == PanelWeight::Splash).count();
        assert_eq!(splash_count, 1);

        assert!(
            (6..=12).contains(&storyboard.pages.len()),
            "expected 6-12 pages, got {}",
            storyboard.pages.len()
        );
        let mut placed = 0usize;
        for page in &storyboard.pages {
            placed += page.frames.len();
            if page.frames.len() == 1 {
                let panel_id = page.frames[0].panel_id.as_str();
                assert_eq!(
                    weights.get(panel_id).copied(),
                    Some(PanelWeight::Splash),
                    "non-splash panel {panel_id} stranded alone on page {}",
                    page.page_number
                );
            } else {
                assert!(
                    (2..=MAX_PANELS_PER_PAGE).contains(&page.frames.len()),
                    "page {} has {} panels",
                    page.page_number,
                    page.frames.len()
                );
                for frame in &page.frames {
                    assert_ne!(weights.get(frame.panel_id.as_str()).copied(), Some(PanelWeight::Splash));
                }
            }
            for (index, frame) in page.frames.iter().enumerate() {
                assert_frame_bounds(frame);
                assert_eq!(frame.reading_order, index as u32 + 1);
            }
            assert_no_overlap(page);
        }
        assert_eq!(placed, weights.len());
        let page_sizes = storyboard.pages.iter().map(|page| page.frames.len()).collect::<Vec<_>>();
        assert!(
            page_sizes.iter().any(|&count| count >= 6),
            "expected dense pages, got {page_sizes:?}"
        );
        assert_eq!(storyboard, build_storyboard(&script));
    }

    #[test]
    fn frames_are_asymmetric_and_templates_vary_by_page_and_weight() {
        let heavier_second = build_storyboard(&script_with(vec![
            panel("p1", PanelWeight::Normal),
            panel("p2", PanelWeight::Climax),
        ]));
        let frames = &heavier_second.pages[0].frames;
        assert!(
            area(&frames[1]) > area(&frames[0]),
            "heavier second panel should get more space"
        );

        let tie = build_storyboard(&script_with(vec![
            panel("p1", PanelWeight::Normal),
            panel("p2", PanelWeight::Normal),
        ]));
        let frames = &tie.pages[0].frames;
        assert!(
            area(&frames[0]) > area(&frames[1]),
            "equal weights should favor the earlier panel"
        );

        let three = build_storyboard(&script_with(vec![
            panel("p1", PanelWeight::Normal),
            panel("p2", PanelWeight::Normal),
            panel("p3", PanelWeight::Normal),
        ]));
        assert_eq!(three.pages.len(), 1);
        let page = &three.pages[0];
        assert_eq!(page.frames.len(), 3);
        assert!(area(&page.frames[0]) > area(&page.frames[1]));
        assert!(area(&page.frames[0]) > area(&page.frames[2]));
        assert!(area(&page.frames[1]) > area(&page.frames[2]));

        let four = build_storyboard(&script_with(vec![
            panel("p1", PanelWeight::Normal),
            panel("p2", PanelWeight::Normal),
            panel("p3", PanelWeight::Normal),
            panel("p4", PanelWeight::Normal),
        ]));
        assert_eq!(four.pages.len(), 1);
        let page = &four.pages[0];
        assert_eq!(page.frames.len(), 4);
        assert_ne!(page.frames[0].height, page.frames[2].height, "rows should not be uniform");
        assert_ne!(page.frames[0].width, page.frames[1].width, "columns should not be uniform");

        let six = build_storyboard(&script_with(vec![
            panel("p1", PanelWeight::Normal),
            panel("p2", PanelWeight::Normal),
            panel("p3", PanelWeight::Normal),
            panel("p4", PanelWeight::Normal),
            panel("p5", PanelWeight::Normal),
            panel("p6", PanelWeight::Normal),
        ]));
        assert_eq!(six.pages.len(), 1);
        assert_eq!(six.pages[0].frames.len(), 6);
        assert_no_overlap(&six.pages[0]);
        assert!(
            six.pages[0]
                .frames
                .iter()
                .map(|frame| frame.width.to_bits())
                .collect::<BTreeSet<_>>()
                .len()
                > 1
        );
        assert!(
            six.pages[0]
                .frames
                .iter()
                .map(|frame| frame.height.to_bits())
                .collect::<BTreeSet<_>>()
                .len()
                > 1
        );

        let five = build_storyboard(&script_with(vec![
            panel("p1", PanelWeight::Normal),
            panel("p2", PanelWeight::Normal),
            panel("p3", PanelWeight::Normal),
            panel("p4", PanelWeight::Normal),
            panel("p5", PanelWeight::Normal),
        ]));
        assert_eq!(five.pages.len(), 1);
        assert_eq!(five.pages[0].frames.len(), 5);
        assert_no_overlap(&five.pages[0]);
        for frame in &five.pages[0].frames {
            assert_frame_bounds(frame);
        }

        let nine = build_storyboard(&script_with(vec![
            panel("p1", PanelWeight::Normal),
            panel("p2", PanelWeight::Normal),
            panel("p3", PanelWeight::Normal),
            panel("p4", PanelWeight::Normal),
            panel("p5", PanelWeight::Normal),
            panel("p6", PanelWeight::Normal),
            panel("p7", PanelWeight::Normal),
            panel("p8", PanelWeight::Normal),
            panel("p9", PanelWeight::Normal),
        ]));
        assert_eq!(nine.pages.len(), 1);
        assert_eq!(nine.pages[0].frames.len(), 9);
        assert_no_overlap(&nine.pages[0]);
        for frame in &nine.pages[0].frames {
            assert_frame_bounds(frame);
        }
    }
}

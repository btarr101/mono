use agent_knights_artifacts::{
    MangaPanel, MangaScript, PanelWeight, SCHEMA_VERSION, Storyboard, StoryboardFrame, StoryboardPage,
};

const MAX_PANELS_PER_PAGE: usize = 2;
const PAGE_MARGIN: f32 = 0.04;
const PAGE_USABLE: f32 = 0.92;
const TWO_PANEL_HEIGHT: f32 = 0.44;

const SINGLE_FRAME: [(f32, f32, f32, f32); 1] = [(PAGE_MARGIN, PAGE_MARGIN, PAGE_USABLE, PAGE_USABLE)];
const TWO_FRAMES: [(f32, f32, f32, f32); 2] = [
    (PAGE_MARGIN, PAGE_MARGIN, PAGE_USABLE, TWO_PANEL_HEIGHT),
    (
        PAGE_MARGIN,
        PAGE_MARGIN + TWO_PANEL_HEIGHT + PAGE_MARGIN,
        PAGE_USABLE,
        TWO_PANEL_HEIGHT,
    ),
];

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
    let mut current = Vec::new();

    for panel in panels {
        match panel.weight {
            PanelWeight::Splash => {
                if !current.is_empty() {
                    pages.push(std::mem::take(&mut current));
                }
                pages.push(vec![*panel]);
            }
            PanelWeight::Low | PanelWeight::Normal | PanelWeight::Climax => {
                if current.len() >= MAX_PANELS_PER_PAGE {
                    pages.push(std::mem::take(&mut current));
                }
                current.push(*panel);
                if current.len() >= MAX_PANELS_PER_PAGE {
                    pages.push(std::mem::take(&mut current));
                }
            }
        }
    }

    if !current.is_empty() {
        pages.push(current);
    }
    pages
}

fn build_page(page_number: u32, panels: &[&MangaPanel]) -> StoryboardPage {
    let layout: &[(f32, f32, f32, f32)] = match panels.len() {
        1 => &SINGLE_FRAME,
        2 => &TWO_FRAMES,
        // pack_pages never emits a page with more than two panels.
        _ => &[],
    };

    let frames = panels
        .iter()
        .zip(layout.iter())
        .enumerate()
        .map(|(index, (panel, &(x, y, width, height)))| StoryboardFrame {
            panel_id: panel.panel_id.clone(),
            reading_order: index as u32 + 1,
            x,
            y,
            width,
            height,
        })
        .collect();

    StoryboardPage { page_number, frames }
}

#[cfg(test)]
mod tests {
    use agent_knights_artifacts::MangaScene;

    use super::*;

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

    fn assert_frame_bounds(frame: &StoryboardFrame) {
        assert!(frame.x >= 0.0 && frame.y >= 0.0, "frame origin negative");
        assert!(frame.width > 0.0 && frame.height > 0.0, "frame has no area");
        assert!(frame.x + frame.width <= 1.0 + 1e-6, "frame overflows x");
        assert!(frame.y + frame.height <= 1.0 + 1e-6, "frame overflows y");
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
        assert_eq!((frame.x, frame.y, frame.width, frame.height), (0.04, 0.04, 0.92, 0.92));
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

            for (i, first) in page.frames.iter().enumerate() {
                for second in page.frames.iter().skip(i + 1) {
                    let overlap = first.x < second.x + second.width
                        && first.x + first.width > second.x
                        && first.y < second.y + second.height
                        && first.y + first.height > second.y;
                    assert!(!overlap, "frames overlap on page {}", page.page_number);
                }
            }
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
}

use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use agent_knights_artifacts::{
    DialogueKind, DialogueLine, MangaPanel, MangaScene, MangaScript, PanelPrompt, PanelPrompts, PanelWeight, RenderManifest,
    Storyboard, StoryboardFrame, StoryboardPage,
};
use agent_knights_renderer::render_preview;

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(0);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("agent-knights-comic-{label}-{}-{id}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path { &self.0 }
}

impl Drop for TempDir {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

fn line(id: &str, kind: DialogueKind, text: &str, speaker_seat: Option<usize>) -> DialogueLine {
    DialogueLine {
        id: id.to_owned(),
        speaker_seat,
        kind,
        text: text.to_owned(),
        message_ref: None,
        beat_refs: Vec::new(),
        evidence_refs: Vec::new(),
    }
}

fn fixture() -> (Storyboard, MangaScript, PanelPrompts) {
    let panel_one = MangaPanel {
        panel_id: "panel-1".to_owned(),
        scene_id: "scene-1".to_owned(),
        beat_refs: vec!["beat-1".to_owned()],
        weight: PanelWeight::Splash,
        setting: "Rooftop in the rain".to_owned(),
        characters: Vec::new(),
        cards_depicted: Vec::new(),
        narration: vec![line(
            "line-n1",
            DialogueKind::Narration,
            "Rain hammered the roof & lightning split the \"sky\".",
            None,
        )],
        dialogue: vec![line("line-d1", DialogueKind::Quote, "You think that's enough?", Some(2))],
        sfx: vec![line("line-s1", DialogueKind::Sfx, "KRAKOOM!", None)],
        visual_notes: None,
        dramatized: Vec::new(),
    };
    let panel_two = MangaPanel {
        panel_id: "panel-2".to_owned(),
        scene_id: "scene-1".to_owned(),
        beat_refs: Vec::new(),
        weight: PanelWeight::Normal,
        setting: "War room".to_owned(),
        characters: Vec::new(),
        cards_depicted: Vec::new(),
        narration: Vec::new(),
        dialogue: vec![
            line("line-d2", DialogueKind::DramatizedDialogue, "Hold the line <now>!", Some(1)),
            line("line-d3", DialogueKind::InnerMonologue, "We cannot win this...", Some(3)),
        ],
        sfx: Vec::new(),
        visual_notes: None,
        dramatized: Vec::new(),
    };

    let script = MangaScript {
        schema: "ak.manga_script.v1".to_owned(),
        game_id: "game-comic-test".to_owned(),
        title: "Test & Chaos".to_owned(),
        scenes: vec![MangaScene {
            id: "scene-1".to_owned(),
            title: "The Storm".to_owned(),
            summary: "A duel begins.".to_owned(),
            beat_ids: vec!["beat-1".to_owned()],
            panels: vec![panel_one, panel_two],
        }],
    };

    let storyboard = Storyboard {
        schema: "ak.storyboard.v1".to_owned(),
        game_id: "game-comic-test".to_owned(),
        title: "Test & Chaos".to_owned(),
        pages: vec![
            StoryboardPage {
                page_number: 1,
                frames: vec![StoryboardFrame {
                    panel_id: "panel-1".to_owned(),
                    reading_order: 1,
                    x: 0.05,
                    y: 0.05,
                    width: 0.9,
                    height: 0.9,
                }],
            },
            StoryboardPage {
                page_number: 2,
                frames: vec![StoryboardFrame {
                    panel_id: "panel-2".to_owned(),
                    reading_order: 1,
                    x: 0.05,
                    y: 0.05,
                    width: 0.9,
                    height: 0.55,
                }],
            },
        ],
    };

    let prompts = PanelPrompts {
        schema: "ak.panel_prompts.v1".to_owned(),
        game_id: "game-comic-test".to_owned(),
        style: "ink".to_owned(),
        panels: vec![
            PanelPrompt {
                panel_id: "panel-1".to_owned(),
                positive: "VISUAL_ONLY_PROMPT purple lightning".to_owned(),
                negative: "text, watermark".to_owned(),
                seed: 101,
                aspect_ratio: "3:4".to_owned(),
                references: Vec::new(),
                prompt_hash: "hash-panel-1".to_owned(),
            },
            PanelPrompt {
                panel_id: "panel-2".to_owned(),
                positive: "VISUAL_ONLY_PROMPT war table".to_owned(),
                negative: "text, watermark".to_owned(),
                seed: 202,
                aspect_ratio: "3:4".to_owned(),
                references: Vec::new(),
                prompt_hash: "hash-panel-2".to_owned(),
            },
        ],
    };

    (storyboard, script, prompts)
}

#[test]
fn renders_deterministic_svg_pages_index_and_manifest() {
    let (storyboard, script, prompts) = fixture();
    let output_dir = TempDir::new("first");
    let output = render_preview(&storyboard, &script, &prompts, output_dir.path()).unwrap();

    assert_eq!(output.page_paths, vec!["pages/page-01.svg", "pages/page-02.svg"]);
    for relative in ["pages/page-01.svg", "pages/page-02.svg", "index.html", "render-manifest.json"] {
        assert!(output_dir.path().join(relative).is_file(), "missing {relative}");
    }

    let page_one = fs::read_to_string(output_dir.path().join("pages/page-01.svg")).unwrap();
    assert!(page_one.contains("viewBox=\"0 0 1000 1400\""));
    assert!(page_one.contains("panel-1 · Rooftop in the rain"));
    assert!(page_one.contains("Rain hammered the roof &amp; lightning split the &quot;sky&quot;."));
    assert!(page_one.contains("You think that&apos;s enough?"));
    assert!(page_one.contains("KRAKOOM!"));
    assert!(!page_one.contains("VISUAL_ONLY_PROMPT"));

    let page_two = fs::read_to_string(output_dir.path().join("pages/page-02.svg")).unwrap();
    assert!(page_two.contains("panel-2 · War room"));
    assert!(page_two.contains("Hold the line &lt;now&gt;!"));
    assert!(page_two.contains("We cannot win this..."));
    assert!(page_two.contains("stroke-dasharray=\"6 4\""));
    assert!(!page_two.contains("VISUAL_ONLY_PROMPT"));

    let index = fs::read_to_string(output_dir.path().join("index.html")).unwrap();
    assert!(index.contains("<title>Test &amp; Chaos</title>"));
    assert!(index.contains("src=\"pages/page-01.svg\""));
    assert!(index.contains("src=\"pages/page-02.svg\""));

    let manifest_text = fs::read_to_string(output_dir.path().join("render-manifest.json")).unwrap();
    let manifest: RenderManifest = serde_json::from_str(&manifest_text).unwrap();
    assert_eq!(manifest, output.render_manifest);
    assert_eq!(manifest.schema, "ak.render_manifest.v1");
    assert_eq!(manifest.game_id, "game-comic-test");
    assert_eq!(manifest.backend, "mock-svg-preview");
    assert_eq!(manifest.panels.len(), 2);
    assert_eq!(manifest.panels[0].panel_id, "panel-1");
    assert_eq!(manifest.panels[0].path, "pages/page-01.svg");
    assert_eq!(manifest.panels[0].prompt_hash.as_deref(), Some("hash-panel-1"));
    assert_eq!(manifest.panels[0].seed, Some(101));
    assert_eq!(manifest.panels[1].panel_id, "panel-2");
    assert_eq!(manifest.panels[1].path, "pages/page-02.svg");
    assert_eq!(manifest.panels[1].prompt_hash.as_deref(), Some("hash-panel-2"));
    assert_eq!(manifest.panels[1].seed, Some(202));

    let second_dir = TempDir::new("second");
    let second = render_preview(&storyboard, &script, &prompts, second_dir.path()).unwrap();
    assert_eq!(output, second);
    for relative in ["pages/page-01.svg", "pages/page-02.svg", "index.html", "render-manifest.json"] {
        assert_eq!(
            fs::read(output_dir.path().join(relative)).unwrap(),
            fs::read(second_dir.path().join(relative)).unwrap(),
            "{relative} differs between renders"
        );
    }
}

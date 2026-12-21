use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use agent_knights_artifacts::{
    ArtBible, CardArtReference, CardDepiction, CharacterBible, DialogueKind, DialogueLine, MangaPanel, MangaScene, MangaScript,
    PanelCharacter, PanelImage, PanelImages, PanelPrompt, PanelPrompts, PanelWeight, RenderManifest, Storyboard, StoryboardFrame,
    StoryboardPage,
};
use agent_knights_renderer::{render_high_res_pages, render_preview, render_preview_with_plates};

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

fn character(seat: usize, expression: &str, action: &str) -> PanelCharacter {
    PanelCharacter {
        seat,
        expression: expression.to_owned(),
        action: action.to_owned(),
    }
}

fn card(card: &str, role: &str) -> CardDepiction {
    CardDepiction {
        card: card.to_owned(),
        role: role.to_owned(),
    }
}

fn frame(panel_id: &str, reading_order: u32, x: f32, y: f32, width: f32, height: f32) -> StoryboardFrame {
    StoryboardFrame {
        panel_id: panel_id.to_owned(),
        reading_order,
        x,
        y,
        width,
        height,
    }
}

fn panel(panel_id: &str, weight: PanelWeight, setting: &str) -> MangaPanel {
    MangaPanel {
        panel_id: panel_id.to_owned(),
        scene_id: "scene-1".to_owned(),
        beat_refs: vec!["beat-1".to_owned()],
        weight,
        setting: setting.to_owned(),
        characters: Vec::new(),
        cards_depicted: Vec::new(),
        narration: Vec::new(),
        dialogue: Vec::new(),
        sfx: Vec::new(),
        visual_notes: None,
        dramatized: Vec::new(),
    }
}

fn fixture() -> (Storyboard, MangaScript, PanelPrompts, ArtBible) {
    let panel_one = MangaPanel {
        characters: vec![character(0, "fierce", "Kael swings a blade")],
        cards_depicted: vec![card("lightning bolt", "spell_on_stack")],
        narration: vec![line(
            "line-n1",
            DialogueKind::Narration,
            "Rain hammered the roof & lightning split the \"sky\".",
            None,
        )],
        dialogue: vec![line("line-d1", DialogueKind::Quote, "You think that's enough?", Some(2))],
        sfx: vec![line("line-s1", DialogueKind::Sfx, "KRAKA-BOOM!", None)],
        ..panel("panel-1", PanelWeight::Splash, "Rooftop in the rain")
    };
    let panel_two = MangaPanel {
        characters: vec![
            character(1, "smug", "Vex casts a spell"),
            character(3, "shock", "Mira staggers"),
        ],
        cards_depicted: vec![card("Sol Ring // Backup", "target")],
        dialogue: vec![
            line("line-d2", DialogueKind::DramatizedDialogue, "Hold the line <now>!", Some(1)),
            line("line-d3", DialogueKind::InnerMonologue, "We cannot win this...", Some(3)),
        ],
        sfx: vec![line("line-s2", DialogueKind::Sfx, "FWOOSH!", None)],
        ..panel("panel-2", PanelWeight::Climax, "War room")
    };
    let panel_three = MangaPanel {
        characters: vec![character(2, "calm", "Sena sits")],
        cards_depicted: vec![card("Mystery Card", "attacker")],
        narration: vec![line("line-n3", DialogueKind::Narration, "The STORM breaks! Who DARES?", None)],
        dialogue: vec![line("line-d4", DialogueKind::Quote, "Steady.", Some(2))],
        ..panel("panel-3", PanelWeight::Low, "Arena floor")
    };
    let panel_four = MangaPanel {
        characters: vec![character(0, "angry", "Kael defends")],
        dialogue: vec![line("line-d5", DialogueKind::Quote, "Back off!", Some(0))],
        sfx: vec![line("line-s4", DialogueKind::Sfx, "SLASH!", None)],
        ..panel("panel-4", PanelWeight::Normal, "Throne room")
    };
    let panel_five = MangaPanel {
        characters: vec![character(1, "grin", "Vex points")],
        narration: vec![line("line-n5", DialogueKind::Narration, "A quiet moment passes.", None)],
        dialogue: vec![line("line-d6", DialogueKind::Quote, "That's the one.", Some(1))],
        ..panel("panel-5", PanelWeight::Normal, "Market street")
    };
    let panel_six = MangaPanel {
        characters: vec![character(2, "focused", "Sena casts")],
        dialogue: vec![line(
            "line-d7",
            DialogueKind::InnerMonologue,
            "Stay calm. STAY CALM.",
            Some(2),
        )],
        sfx: vec![line("line-s6", DialogueKind::Sfx, "K.O.!!", None)],
        ..panel("panel-6", PanelWeight::Low, "Dungeon cell")
    };
    let panel_seven = MangaPanel {
        characters: vec![character(3, "shock", "Mira collapses")],
        narration: vec![line("line-n7", DialogueKind::Narration, "Everything went BLACK.", None)],
        sfx: vec![line("line-s7", DialogueKind::Sfx, "GAAAH!", None)],
        ..panel("panel-7", PanelWeight::Normal, "Ruined tower")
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
            panels: vec![
                panel_one,
                panel_two,
                panel_three,
                panel_four,
                panel_five,
                panel_six,
                panel_seven,
            ],
        }],
    };

    let storyboard = Storyboard {
        schema: "ak.storyboard.v1".to_owned(),
        game_id: "game-comic-test".to_owned(),
        title: "Test & Chaos".to_owned(),
        pages: vec![
            StoryboardPage {
                page_number: 1,
                frames: vec![frame("panel-1", 1, 0.05, 0.05, 0.90, 0.90)],
            },
            StoryboardPage {
                page_number: 2,
                frames: vec![
                    frame("panel-2", 1, 0.04, 0.04, 0.92, 0.46),
                    frame("panel-3", 2, 0.04, 0.53, 0.92, 0.43),
                ],
            },
            StoryboardPage {
                page_number: 3,
                frames: vec![
                    frame("panel-4", 1, 0.52, 0.04, 0.44, 0.46),
                    frame("panel-5", 2, 0.04, 0.04, 0.45, 0.46),
                    frame("panel-6", 3, 0.52, 0.53, 0.44, 0.43),
                    frame("panel-7", 4, 0.04, 0.53, 0.45, 0.43),
                ],
            },
        ],
    };

    let prompts = PanelPrompts {
        schema: "ak.panel_prompts.v1".to_owned(),
        game_id: "game-comic-test".to_owned(),
        style: "ink".to_owned(),
        panels: (1..=7)
            .map(|index| PanelPrompt {
                panel_id: format!("panel-{index}"),
                positive: format!("VISUAL_ONLY_PROMPT panel {index}"),
                negative: "text, watermark".to_owned(),
                seed: 100 + index,
                aspect_ratio: "3:4".to_owned(),
                references: Vec::new(),
                prompt_hash: format!("hash-panel-{index}"),
            })
            .collect(),
    };

    let art_bible = ArtBible {
        schema: "ak.art_bible.v1".to_owned(),
        game_id: "game-comic-test".to_owned(),
        style: "black-and-white manga screentone".to_owned(),
        palette: vec![
            "ink black".to_owned(),
            "paper white".to_owned(),
            "screentone grey".to_owned(),
            "accent crimson".to_owned(),
        ],
        characters: vec![
            CharacterBible {
                seat: 0,
                player_name: "Kael".to_owned(),
                design: "Warlord in red and orange".to_owned(),
                palette: vec!["crimson accent".to_owned()],
                motifs: Vec::new(),
            },
            CharacterBible {
                seat: 1,
                player_name: "Vex".to_owned(),
                design: "Broker in gold and black".to_owned(),
                palette: vec!["cobalt accent".to_owned()],
                motifs: Vec::new(),
            },
        ],
        card_references: vec![
            CardArtReference {
                name: "Lightning Bolt".to_owned(),
                oracle_id: Some("oracle-lightning-bolt".to_owned()),
                set: "ecl".to_owned(),
                set_name: "Eclipsed".to_owned(),
                collector_number: Some("123".to_owned()),
                released_at: None,
                artist: Some("Test Artist".to_owned()),
                mana_cost: Some("{R}".to_owned()),
                type_line: Some("Instant".to_owned()),
                color_identity: vec!["R".to_owned()],
                image_uri_normal: Some("https://cards.example.test/lightning-bolt-normal.jpg".to_owned()),
                image_uri_art_crop: Some("https://cards.example.test/lightning-bolt-art.jpg".to_owned()),
                in_universe: true,
            },
            CardArtReference {
                name: "Sol Ring".to_owned(),
                oracle_id: None,
                set: "ltc".to_owned(),
                set_name: "Tales of Middle-earth".to_owned(),
                collector_number: Some("42".to_owned()),
                released_at: None,
                artist: None,
                mana_cost: Some("{1}".to_owned()),
                type_line: Some("Artifact".to_owned()),
                color_identity: Vec::new(),
                image_uri_normal: None,
                image_uri_art_crop: Some("https://cards.example.test/sol-ring-art.jpg".to_owned()),
                in_universe: false,
            },
        ],
    };

    (storyboard, script, prompts, art_bible)
}

fn visible_text(svg: &str) -> String {
    let mut without_tags = String::new();
    let mut inside_tag = false;
    for ch in svg.chars() {
        match ch {
            '<' => inside_tag = true,
            '>' => inside_tag = false,
            _ if !inside_tag => without_tags.push(ch),
            _ => {}
        }
    }
    let unescaped = without_tags
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&");
    unescaped.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn count_occurrences(haystack: &str, needle: &str) -> usize { haystack.matches(needle).count() }

fn clip_polygon_points(svg: &str) -> Vec<String> {
    svg.lines()
        .filter(|line| line.contains("<clipPath"))
        .filter_map(|line| {
            let start = line.find("points=\"")? + "points=\"".len();
            let rest = &line[start..];
            let end = rest.find('"')?;
            Some(rest[..end].to_owned())
        })
        .collect()
}

#[test]
fn renders_deterministic_svg_pages_index_and_manifest() {
    let (storyboard, script, prompts, art_bible) = fixture();
    let output_dir = TempDir::new("first");
    let output = render_preview(&storyboard, &script, &prompts, &art_bible, output_dir.path()).unwrap();

    assert_eq!(
        output.page_paths,
        vec!["pages/page-01.svg", "pages/page-02.svg", "pages/page-03.svg"]
    );
    for relative in [
        "pages/page-01.svg",
        "pages/page-02.svg",
        "pages/page-03.svg",
        "index.html",
        "render-manifest.json",
    ] {
        assert!(output_dir.path().join(relative).is_file(), "missing {relative}");
    }

    let page_one = fs::read_to_string(output_dir.path().join("pages/page-01.svg")).unwrap();
    assert!(page_one.contains("viewBox=\"0 0 1000 1400\""));
    assert!(!page_one.contains("panel-1 · Rooftop in the rain"));
    assert!(!page_one.contains("VISUAL_ONLY_PROMPT"));
    assert!(visible_text(&page_one).contains("Rain hammered the roof & lightning split the \"sky\"."));
    assert!(visible_text(&page_one).contains("You think that's enough?"));

    let index = fs::read_to_string(output_dir.path().join("index.html")).unwrap();
    assert!(index.contains("<title>Test &amp; Chaos</title>"));
    assert!(index.contains("src=\"pages/page-01.svg\""));
    assert!(index.contains("src=\"pages/page-02.svg\""));
    assert!(index.contains("src=\"pages/page-03.svg\""));
    assert!(!index.contains("VISUAL_ONLY_PROMPT"));

    let manifest_text = fs::read_to_string(output_dir.path().join("render-manifest.json")).unwrap();
    let manifest: RenderManifest = serde_json::from_str(&manifest_text).unwrap();
    assert_eq!(manifest, output.render_manifest);
    assert_eq!(manifest.schema, "ak.render_manifest.v1");
    assert_eq!(manifest.game_id, "game-comic-test");
    assert_eq!(manifest.backend, "mock-illustrated-svg-preview");
    assert_eq!(
        manifest.panels.len(),
        script.scenes.iter().map(|s| s.panels.len()).sum::<usize>()
    );
    assert_eq!(manifest.panels[0].panel_id, "panel-1");
    assert_eq!(manifest.panels[0].path, "pages/page-01.svg");
    assert_eq!(manifest.panels[0].prompt_hash.as_deref(), Some("hash-panel-1"));
    assert_eq!(manifest.panels[0].seed, Some(101));
    assert_eq!(manifest.panels[5].panel_id, "panel-6");
    assert_eq!(manifest.panels[5].path, "pages/page-03.svg");
    assert_eq!(manifest.panels[5].prompt_hash.as_deref(), Some("hash-panel-6"));
    assert_eq!(manifest.panels[5].seed, Some(106));

    let second_dir = TempDir::new("second");
    let second = render_preview(&storyboard, &script, &prompts, &art_bible, second_dir.path()).unwrap();
    assert_eq!(output, second);
    for relative in [
        "pages/page-01.svg",
        "pages/page-02.svg",
        "pages/page-03.svg",
        "index.html",
        "render-manifest.json",
    ] {
        assert_eq!(
            fs::read(output_dir.path().join(relative)).unwrap(),
            fs::read(second_dir.path().join(relative)).unwrap(),
            "{relative} differs between renders"
        );
    }
}

#[test]
fn panels_use_clipped_slanted_shapes_and_page_decor() {
    let (storyboard, script, prompts, art_bible) = fixture();
    let output_dir = TempDir::new("shapes");
    render_preview(&storyboard, &script, &prompts, &art_bible, output_dir.path()).unwrap();
    let page_three = fs::read_to_string(output_dir.path().join("pages/page-03.svg")).unwrap();

    assert_eq!(count_occurrences(&page_three, "<clipPath id="), 4);
    assert_eq!(count_occurrences(&page_three, "class=\"panel-art\""), 4);
    assert_eq!(count_occurrences(&page_three, "class=\"panel-border\""), 4);
    assert!(count_occurrences(&page_three, "clip-path=\"url(#clip-") == 4);

    let polygons = clip_polygon_points(&page_three);
    assert_eq!(polygons.len(), 4);
    assert!(
        polygons.iter().any(|polygon| polygon.split(' ').count() >= 5),
        "expected a cut-corner polygon, got {polygons:?}"
    );
    let distinct = polygons.iter().collect::<std::collections::BTreeSet<_>>();
    assert!(distinct.len() >= 2, "panel shapes should vary across the page: {polygons:?}");

    assert!(page_three.contains("class=\"ink-slash\""));
    assert!(page_three.contains("class=\"halftone-corner\""));
    assert!(page_three.contains("id=\"halftone-page\""));
    assert!(page_three.contains("class=\"page-number\""));
    assert!(page_three.contains(">PAGE 3</text>"));
    assert!(!page_three.contains(" · Throne room"));
}

#[test]
fn panels_include_illustrated_art_and_characters() {
    let (storyboard, script, prompts, art_bible) = fixture();
    let output_dir = TempDir::new("art");
    render_preview(&storyboard, &script, &prompts, &art_bible, output_dir.path()).unwrap();

    let page_one = fs::read_to_string(output_dir.path().join("pages/page-01.svg")).unwrap();
    assert!(page_one.contains("class=\"panel-art\""));
    assert!(page_one.contains("filter=\"url(#monochrome)\""));
    assert!(page_one.contains("id=\"monochrome\""));
    assert!(page_one.contains("class=\"character\" data-seat=\"0\""));
    assert!(page_one.contains("class=\"setting-weather\""));
    assert!(page_one.contains("class=\"lightning\""));
    assert!(page_one.contains("class=\"speed-lines\""));
    assert!(page_one.contains("class=\"energy\""));
    assert!(page_one.contains("class=\"ink-splatter\""));
    assert!(page_one.contains("class=\"impact-flash\""));
    assert!(page_one.contains("class=\"slash-arc\""));
    assert!(page_one.contains("fill=\"url(#halftone-page)\""));
    assert!(page_one.contains("class=\"vignette\""));
    assert!(!page_one.contains("placeholder-bg"));

    let page_two = fs::read_to_string(output_dir.path().join("pages/page-02.svg")).unwrap();
    assert_eq!(count_occurrences(&page_two, "class=\"character\""), 3);
    assert!(page_two.contains("data-seat=\"1\""));
    assert!(page_two.contains("data-seat=\"2\""));
    assert!(page_two.contains("data-seat=\"3\""));
    assert!(page_two.contains("class=\"energy-orb\""));
}

#[test]
fn card_props_use_reference_art_with_fallbacks() {
    let (storyboard, script, prompts, art_bible) = fixture();
    let output_dir = TempDir::new("cards");
    render_preview(&storyboard, &script, &prompts, &art_bible, output_dir.path()).unwrap();

    let page_one = fs::read_to_string(output_dir.path().join("pages/page-01.svg")).unwrap();
    assert!(page_one.contains("class=\"card-prop\""));
    assert!(page_one.contains("data-card=\"lightning bolt\""));
    assert!(page_one.contains("class=\"card-image\""));
    assert!(page_one.contains("href=\"https://cards.example.test/lightning-bolt-normal.jpg\""));
    assert!(page_one.contains("class=\"card-tag\""));
    assert!(page_one.contains("IN-UNIVERSE · ECL"));
    assert!(!page_one.contains("<animate"));

    let page_two = fs::read_to_string(output_dir.path().join("pages/page-02.svg")).unwrap();
    assert!(page_two.contains("data-card=\"Sol Ring // Backup\""));
    assert!(page_two.contains("class=\"card-frame card-crop\""));
    assert!(page_two.contains("class=\"card-art-crop\""));
    assert!(page_two.contains("href=\"https://cards.example.test/sol-ring-art.jpg\""));
    assert!(page_two.contains("Sol Ring"));
    assert!(page_two.contains("Artifact"));
    assert!(page_two.contains(">LTC</text>"));
    assert!(page_two.contains("class=\"card-frame card-fallback\""));
    assert!(page_two.contains("Mystery Card"));
    assert!(page_two.contains(">Card</text>"));
}

#[test]
fn lettering_uses_shout_thought_and_speech_balloons_with_emphasis() {
    let (storyboard, script, prompts, art_bible) = fixture();
    let output_dir = TempDir::new("lettering");
    render_preview(&storyboard, &script, &prompts, &art_bible, output_dir.path()).unwrap();

    let page_one = fs::read_to_string(output_dir.path().join("pages/page-01.svg")).unwrap();
    assert!(page_one.contains("class=\"balloon balloon-speech\""));
    assert!(page_one.contains("class=\"balloon-tail\""));
    assert!(!page_one.contains("class=\"balloon balloon-shout\""));
    assert!(page_one.contains(">SEAT 2</text>"));

    let page_two = fs::read_to_string(output_dir.path().join("pages/page-02.svg")).unwrap();
    assert!(page_two.contains("class=\"balloon balloon-shout\""));
    assert!(page_two.contains("class=\"balloon balloon-thought\""));
    assert!(page_two.contains("stroke-dasharray=\"7 4\""));
    assert!(page_two.contains("class=\"thought-tail\""));
    assert!(page_two.contains("class=\"narration-box\""));
    assert!(page_two.contains("class=\"speaker-tag\""));
    assert!(page_two.contains(">STORM</tspan>"));
    assert!(page_two.contains(">DARES?</tspan>"));
    assert!(page_two.contains(">breaks!</tspan>"));
    assert!(page_two.contains(">The</tspan>"));
    assert!(page_two.contains("<tspan font-weight=\"900\" font-style=\"italic\""));

    let text_two = visible_text(&page_two);
    assert!(text_two.contains("Hold the line <now>!"));
    assert!(text_two.contains("We cannot win this..."));
    assert!(text_two.contains("The STORM breaks! Who DARES?"));
}

#[test]
fn sfx_is_bold_split_escaped_and_expressive_without_smil() {
    let (storyboard, script, prompts, art_bible) = fixture();
    let output_dir = TempDir::new("sfx");
    render_preview(&storyboard, &script, &prompts, &art_bible, output_dir.path()).unwrap();

    let page_one = fs::read_to_string(output_dir.path().join("pages/page-01.svg")).unwrap();
    assert!(page_one.contains("class=\"sfx\""));
    assert!(page_one.contains("class=\"sfx-pulse\""));
    assert!(page_one.contains("class=\"sfx-burst\""));
    assert!(page_one.contains("class=\"sfx-text\""));
    assert!(page_one.contains("paint-order=\"stroke\""));
    assert!(page_one.contains("stroke-linejoin=\"round\""));
    assert!(!page_one.contains("<animate"));
    assert!(!page_one.contains("@keyframes"));
    assert!(count_occurrences(&page_one, "class=\"sfx-text\"") >= 2);
    assert!(page_one.contains(">KRAKA-</text>"));
    assert!(page_one.contains(">BOOM!</text>"));
    assert!(page_one.contains("fill=\"#141414\" transform=\"translate(4 4)\""));

    let page_three = fs::read_to_string(output_dir.path().join("pages/page-03.svg")).unwrap();
    assert!(page_three.contains(">K.O.!!</text>"));
    assert!(page_three.contains(">GAAAH!</text>"));
    assert!(page_three.contains(">SLASH!</text>"));
}

#[test]
fn dense_four_panel_page_renders_all_panels_and_preserves_text() {
    let (storyboard, script, prompts, art_bible) = fixture();
    let output_dir = TempDir::new("dense");
    render_preview(&storyboard, &script, &prompts, &art_bible, output_dir.path()).unwrap();
    let page_three = fs::read_to_string(output_dir.path().join("pages/page-03.svg")).unwrap();

    assert_eq!(count_occurrences(&page_three, "<clipPath id="), 4);
    assert_eq!(count_occurrences(&page_three, "class=\"character\""), 4);
    assert_eq!(count_occurrences(&page_three, "class=\"panel-art\""), 4);
    assert_eq!(count_occurrences(&page_three, "class=\"panel-border\""), 4);

    let clip_ids = page_three
        .lines()
        .filter(|line| line.contains("<clipPath"))
        .filter_map(|line| {
            let start = line.find("id=\"")? + 4;
            let rest = &line[start..];
            let end = rest.find('"')?;
            Some(&rest[..end])
        })
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(clip_ids.len(), 4);

    let text = visible_text(&page_three);
    for expected in [
        "Back off!",
        "That's the one.",
        "A quiet moment passes.",
        "Stay calm. STAY CALM.",
        "Everything went BLACK.",
        "K.O.!!",
        "GAAAH!",
        "SLASH!",
    ] {
        assert!(text.contains(expected), "missing text `{expected}` in {text}");
    }
    assert!(page_three.contains(">STAY</tspan>"));
    assert!(page_three.contains(">CALM.</tspan>"));
    assert!(page_three.contains(">BLACK.</tspan>"));
}

#[test]
fn every_script_panel_and_prompt_is_accounted_for_without_prompt_leakage() {
    let (storyboard, script, prompts, art_bible) = fixture();
    let output_dir = TempDir::new("coverage");
    let output = render_preview(&storyboard, &script, &prompts, &art_bible, output_dir.path()).unwrap();

    let placed: std::collections::BTreeSet<&str> = storyboard
        .pages
        .iter()
        .flat_map(|page| page.frames.iter())
        .map(|frame| frame.panel_id.as_str())
        .collect();
    for scene in &script.scenes {
        for script_panel in &scene.panels {
            assert!(
                placed.contains(script_panel.panel_id.as_str()),
                "{} not placed",
                script_panel.panel_id
            );
            assert!(
                output
                    .render_manifest
                    .panels
                    .iter()
                    .any(|rendered| rendered.panel_id == script_panel.panel_id),
                "{} missing from manifest",
                script_panel.panel_id
            );
        }
    }
    assert_eq!(output.render_manifest.panels.len(), 7);

    for page_path in &output.page_paths {
        let svg = fs::read_to_string(output_dir.path().join(page_path)).unwrap();
        assert!(!svg.contains("VISUAL_ONLY_PROMPT"));
        assert!(!svg.contains("text, watermark"));
    }
    let index = fs::read_to_string(output_dir.path().join("index.html")).unwrap();
    assert!(!index.contains("VISUAL_ONLY_PROMPT"));
    let manifest = fs::read_to_string(output_dir.path().join("render-manifest.json")).unwrap();
    assert!(!manifest.contains("VISUAL_ONLY_PROMPT"));
    assert!(manifest.contains("hash-panel-7"));
}

#[test]
fn composed_preview_embeds_model_plates_and_falls_back_for_missing_panels() {
    let (storyboard, script, prompts, art_bible) = fixture();
    let root = TempDir::new("plates");
    fs::create_dir_all(root.path().join("art/panels")).unwrap();
    fs::write(
        root.path().join("art/panels/panel-1.png"),
        [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3, 4],
    )
    .unwrap();
    let panel_images = PanelImages {
        schema: "ak.panel_images.v1".to_owned(),
        game_id: "game-comic-test".to_owned(),
        backend: "fake:test-model".to_owned(),
        panels: vec![PanelImage {
            panel_id: "panel-1".to_owned(),
            image_path: "art/panels/panel-1.png".to_owned(),
            prompt_hash: "hash-panel-1".to_owned(),
            seed: Some(101),
            reference_ids: vec!["style".to_owned()],
            model: Some("test-model".to_owned()),
        }],
    };
    let preview_dir = root.path().join("preview");

    let output = render_preview_with_plates(
        &storyboard,
        &script,
        &prompts,
        &art_bible,
        &panel_images,
        root.path(),
        &preview_dir,
    )
    .unwrap();
    assert_eq!(output.render_manifest.backend, "model-panel-plates-svg-lettering");
    assert_eq!(output.page_paths.len(), 3);

    let page_one = fs::read_to_string(preview_dir.join("pages/page-01.svg")).unwrap();
    assert!(page_one.contains("class=\"panel-plate\""));
    assert!(page_one.contains("preserveAspectRatio=\"xMidYMid slice\""));
    assert!(page_one.contains("href=\"data:image/png;base64,iVBORw0KGgo"));
    assert!(!page_one.contains("class=\"character\""));
    assert!(page_one.contains("class=\"panel-border\""));
    assert!(page_one.contains("class=\"balloon balloon-speech\""));
    assert!(page_one.contains("class=\"sfx\""));
    assert!(visible_text(&page_one).contains("You think that's enough?"));

    let page_two = fs::read_to_string(preview_dir.join("pages/page-02.svg")).unwrap();
    assert!(!page_two.contains("class=\"panel-plate\""));
    assert!(page_two.contains("class=\"character\""));

    let missing = PanelImages {
        schema: "ak.panel_images.v1".to_owned(),
        game_id: "game-comic-test".to_owned(),
        backend: "fake:test-model".to_owned(),
        panels: vec![PanelImage {
            panel_id: "panel-1".to_owned(),
            image_path: "art/panels/missing.png".to_owned(),
            prompt_hash: "hash-panel-1".to_owned(),
            seed: Some(101),
            reference_ids: Vec::new(),
            model: Some("test-model".to_owned()),
        }],
    };
    assert!(
        render_preview_with_plates(
            &storyboard,
            &script,
            &prompts,
            &art_bible,
            &missing,
            root.path(),
            &preview_dir,
        )
        .is_err()
    );
}

#[test]
fn exports_high_res_png_pages_with_rsvg_convert() {
    if std::process::Command::new("rsvg-convert").arg("--version").output().is_err() {
        return;
    }
    let (storyboard, script, prompts, art_bible) = fixture();
    let output_dir = TempDir::new("highres");
    let rendered = render_preview(&storyboard, &script, &prompts, &art_bible, output_dir.path()).unwrap();
    let pages = render_high_res_pages(&rendered.page_paths, output_dir.path(), 200, 280).unwrap();
    assert_eq!(pages, vec!["final/page-01.png", "final/page-02.png", "final/page-03.png"]);
    for relative in &pages {
        let bytes = fs::read(output_dir.path().join(relative)).unwrap();
        assert!(
            bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]),
            "{relative} is not a PNG"
        );
    }
}

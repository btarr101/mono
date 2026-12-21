//! Versioned artifact schemas shared across simulator, producer, and renderer
//! (recordings, canon ledgers, episode scripts, stories/panels, render plans).
//!
//! This crate must not depend on subsystem crates.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub const SCHEMA_VERSION: &str = "1";

/// How a fact is known. Only `Observed`/`Derived` may be asserted as objective
/// game truth; `Reported` always carries attribution, `Unknown` is never
/// invented, and `Editorial` is dramatization.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FactClass {
    Observed,
    Derived,
    Reported,
    Editorial,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VisibilityChannel {
    Public,
    PrivateCommentary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CutMode {
    Table,
    DirectorsCut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BeatKind {
    Opening,
    Spell,
    Combat,
    Elimination,
    Talk,
    Setup,
    Background,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fact {
    pub id: String,
    pub class: FactClass,
    pub statement: String,
    #[serde(default)]
    pub evidence: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<VisibilityChannel>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Beat {
    pub id: String,
    pub kind: BeatKind,
    pub title: String,
    pub summary: String,
    pub round: u32,
    pub turn: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    pub seq_start: u64,
    pub seq_end: u64,
    #[serde(default)]
    pub actors: Vec<usize>,
    #[serde(default)]
    pub cards: Vec<String>,
    #[serde(default)]
    pub facts: Vec<Fact>,
    #[serde(default)]
    pub message_ids: Vec<u64>,
    pub visibility: VisibilityChannel,
    pub significance: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifeTotal {
    pub seat: usize,
    pub life: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatInfo {
    pub seat: usize,
    pub player_name: String,
    pub deck_name: String,
    pub commander: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub personality: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceCapabilities {
    pub has_committed_actions: bool,
    pub has_life_amounts: bool,
    pub has_snapshots: bool,
    pub has_targets: bool,
    pub has_full_zone_changes: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuoteMessage {
    pub message_id: u64,
    pub seat: usize,
    pub player_name: String,
    pub round: u32,
    pub turn: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>,
    pub text: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonStats {
    pub public_events: u64,
    pub seat_events: u64,
    pub thoughts: u64,
    pub hidden_draws: u64,
    pub messages: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CanonLedger {
    pub schema: String,
    pub game_id: String,
    pub cut: CutMode,
    pub source: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub winner: Option<usize>,
    #[serde(default)]
    pub final_lives: Vec<LifeTotal>,
    pub seats: Vec<SeatInfo>,
    #[serde(default)]
    pub capabilities: SourceCapabilities,
    #[serde(default)]
    pub stats: CanonStats,
    pub beats: Vec<Beat>,
    #[serde(default)]
    pub messages: Vec<QuoteMessage>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreatmentChapter {
    pub id: String,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub beat_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoryTreatment {
    pub schema: String,
    pub game_id: String,
    pub title: String,
    pub logline: String,
    pub page_budget: u32,
    pub chapters: Vec<TreatmentChapter>,
    #[serde(default)]
    pub selected_beat_ids: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelWeight {
    Low,
    Normal,
    Climax,
    Splash,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelCharacter {
    pub seat: usize,
    pub expression: String,
    pub action: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardDepiction {
    pub card: String,
    pub role: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DialogueKind {
    Quote,
    DramatizedDialogue,
    Narration,
    InnerMonologue,
    Sfx,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DialogueLine {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker_seat: Option<usize>,
    pub kind: DialogueKind,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_ref: Option<u64>,
    #[serde(default)]
    pub beat_refs: Vec<String>,
    #[serde(default)]
    pub evidence_refs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MangaPanel {
    pub panel_id: String,
    pub scene_id: String,
    #[serde(default)]
    pub beat_refs: Vec<String>,
    pub weight: PanelWeight,
    pub setting: String,
    #[serde(default)]
    pub characters: Vec<PanelCharacter>,
    #[serde(default)]
    pub cards_depicted: Vec<CardDepiction>,
    #[serde(default)]
    pub narration: Vec<DialogueLine>,
    #[serde(default)]
    pub dialogue: Vec<DialogueLine>,
    #[serde(default)]
    pub sfx: Vec<DialogueLine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visual_notes: Option<String>,
    #[serde(default)]
    pub dramatized: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MangaScene {
    pub id: String,
    pub title: String,
    pub summary: String,
    #[serde(default)]
    pub beat_ids: Vec<String>,
    pub panels: Vec<MangaPanel>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MangaScript {
    pub schema: String,
    pub game_id: String,
    pub title: String,
    /// Shared scene/dialogue spine; the manga route adds panels over it.
    pub scenes: Vec<MangaScene>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoryboardFrame {
    pub panel_id: String,
    pub reading_order: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StoryboardPage {
    pub page_number: u32,
    pub frames: Vec<StoryboardFrame>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Storyboard {
    pub schema: String,
    pub game_id: String,
    pub title: String,
    pub pages: Vec<StoryboardPage>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CharacterBible {
    pub seat: usize,
    pub player_name: String,
    pub design: String,
    #[serde(default)]
    pub palette: Vec<String>,
    #[serde(default)]
    pub motifs: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CardArtReference {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oracle_id: Option<String>,
    pub set: String,
    pub set_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collector_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_cost: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_line: Option<String>,
    #[serde(default)]
    pub color_identity: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_uri_normal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_uri_art_crop: Option<String>,
    /// True when chosen from in-universe printing data (prefers `-is:ub`
    /// Scryfall printings when available, otherwise non-promo/non-Secret-Lair).
    pub in_universe: bool,
}

/// Reference image request/output for model-backed production stages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReferenceKind {
    Character,
    Style,
    Card,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReferenceImage {
    pub reference_id: String,
    pub kind: ReferenceKind,
    pub subject: String,
    pub prompt: String,
    #[serde(default)]
    pub negative_prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_uri: Option<String>,
    #[serde(default)]
    pub source_refs: Vec<String>,
    pub prompt_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtReferenceSet {
    pub schema: String,
    pub game_id: String,
    pub style: String,
    #[serde(default)]
    pub card_references: Vec<CardArtReference>,
    #[serde(default)]
    pub images: Vec<ReferenceImage>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelImage {
    pub panel_id: String,
    pub image_path: String,
    pub prompt_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    #[serde(default)]
    pub reference_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelImages {
    pub schema: String,
    pub game_id: String,
    pub backend: String,
    pub panels: Vec<PanelImage>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtBible {
    pub schema: String,
    pub game_id: String,
    pub style: String,
    #[serde(default)]
    pub palette: Vec<String>,
    pub characters: Vec<CharacterBible>,
    #[serde(default)]
    pub card_references: Vec<CardArtReference>,
}

/// Typed conditioning reference for a panel prompt. Serializes to the legacy
/// colon-delimited wire strings (`seat:0:Warlord`, `card_art:https://...`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PanelReference {
    Seat {
        seat: usize,
        player_name: String,
    },
    Card {
        card: String,
    },
    CardRef {
        set: String,
        collector_number: String,
        in_universe: bool,
    },
    CardArt {
        uri: String,
    },
    CardImage {
        uri: String,
    },
}

impl PanelReference {
    pub fn parse_wire(text: &str) -> Option<Self> {
        if let Some(rest) = text.strip_prefix("seat:") {
            let (seat, player_name) = rest.split_once(':')?;
            return Some(PanelReference::Seat {
                seat: seat.parse().ok()?,
                player_name: player_name.to_owned(),
            });
        }
        if let Some(card) = text.strip_prefix("card:") {
            return Some(PanelReference::Card { card: card.to_owned() });
        }
        if let Some(rest) = text.strip_prefix("card_ref:") {
            let (set, rest) = rest.split_once(':')?;
            let (collector_number, in_universe) = rest.split_once(':')?;
            let in_universe = match in_universe {
                "true" => true,
                "false" => false,
                _ => return None,
            };
            return Some(PanelReference::CardRef {
                set: set.to_owned(),
                collector_number: collector_number.to_owned(),
                in_universe,
            });
        }
        if let Some(uri) = text.strip_prefix("card_art:") {
            return Some(PanelReference::CardArt { uri: uri.to_owned() });
        }
        if let Some(uri) = text.strip_prefix("card_image:") {
            return Some(PanelReference::CardImage { uri: uri.to_owned() });
        }
        None
    }
}

impl fmt::Display for PanelReference {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PanelReference::Seat { seat, player_name } => write!(formatter, "seat:{seat}:{player_name}"),
            PanelReference::Card { card } => write!(formatter, "card:{card}"),
            PanelReference::CardRef {
                set,
                collector_number,
                in_universe,
            } => write!(formatter, "card_ref:{set}:{collector_number}:{in_universe}"),
            PanelReference::CardArt { uri } => write!(formatter, "card_art:{uri}"),
            PanelReference::CardImage { uri } => write!(formatter, "card_image:{uri}"),
        }
    }
}

impl Serialize for PanelReference {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> { serializer.collect_str(self) }
}

impl<'de> Deserialize<'de> for PanelReference {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        PanelReference::parse_wire(&text).ok_or_else(|| serde::de::Error::custom(format!("invalid panel reference `{text}`")))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelPrompt {
    pub panel_id: String,
    pub positive: String,
    pub negative: String,
    pub seed: u64,
    pub aspect_ratio: String,
    #[serde(default)]
    pub references: Vec<PanelReference>,
    pub prompt_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelPrompts {
    pub schema: String,
    pub game_id: String,
    pub style: String,
    pub panels: Vec<PanelPrompt>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderedPanel {
    pub panel_id: String,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderManifest {
    pub schema: String,
    pub game_id: String,
    pub backend: String,
    pub panels: Vec<RenderedPanel>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QaCheck {
    pub id: String,
    pub passed: bool,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QaReport {
    pub schema: String,
    pub game_id: String,
    pub passed: bool,
    pub checks: Vec<QaCheck>,
}

/// Best-effort image MIME sniff from magic bytes, shared by provider and renderer.
pub fn sniff_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else {
        None
    }
}

/// File extension for a supported image MIME type.
pub fn image_extension_for_mime(mime_type: &str) -> &'static str {
    match mime_type {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        _ => "png",
    }
}

impl QaReport {
    pub fn from_checks(game_id: impl Into<String>, checks: Vec<QaCheck>) -> Self {
        let passed = checks.iter().all(|check| check.passed);
        Self {
            schema: format!("ak.qa.v{SCHEMA_VERSION}"),
            game_id: game_id.into(),
            passed,
            checks,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canon_ledger_round_trips_through_json() {
        let ledger = CanonLedger {
            schema: format!("ak.canon.v{SCHEMA_VERSION}"),
            game_id: "game-1".to_owned(),
            cut: CutMode::Table,
            source: "fixture".to_owned(),
            title: "Test".to_owned(),
            winner: Some(1),
            final_lives: vec![LifeTotal { seat: 1, life: 51 }],
            seats: vec![SeatInfo {
                seat: 1,
                player_name: "Broker".to_owned(),
                deck_name: "Shilgengar".to_owned(),
                commander: "Shilgengar, Sire of Famine".to_owned(),
                personality: None,
            }],
            capabilities: SourceCapabilities::default(),
            stats: CanonStats::default(),
            beats: vec![Beat {
                id: "b1".to_owned(),
                kind: BeatKind::Spell,
                title: "Blasphemous Act".to_owned(),
                summary: "Board wipe".to_owned(),
                round: 4,
                turn: 4,
                phase: Some("first main phase".to_owned()),
                seq_start: 649,
                seq_end: 661,
                actors: vec![3],
                cards: vec!["Blasphemous Act".to_owned()],
                facts: vec![Fact {
                    id: "f1".to_owned(),
                    class: FactClass::Observed,
                    statement: "Instigator casts Blasphemous Act.".to_owned(),
                    evidence: vec!["event:649".to_owned()],
                    channel: None,
                }],
                message_ids: vec![76],
                visibility: VisibilityChannel::Public,
                significance: 90,
            }],
            messages: Vec::new(),
        };
        let json = serde_json::to_string(&ledger).unwrap();
        let decoded: CanonLedger = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, ledger);
    }

    #[test]
    fn panel_reference_round_trips_legacy_wire_strings() {
        let references = [
            PanelReference::Seat {
                seat: 2,
                player_name: "Sentinel".to_owned(),
            },
            PanelReference::Card {
                card: "Delney, Streetwise Lookout".to_owned(),
            },
            PanelReference::CardRef {
                set: "mkm".to_owned(),
                collector_number: "12".to_owned(),
                in_universe: true,
            },
            PanelReference::CardArt {
                uri: "https://cards.scryfall.io/art.jpg".to_owned(),
            },
            PanelReference::CardImage {
                uri: "https://cards.scryfall.io/normal.jpg".to_owned(),
            },
        ];
        let wires = [
            "seat:2:Sentinel",
            "card:Delney, Streetwise Lookout",
            "card_ref:mkm:12:true",
            "card_art:https://cards.scryfall.io/art.jpg",
            "card_image:https://cards.scryfall.io/normal.jpg",
        ];
        for (reference, wire) in references.iter().zip(wires) {
            assert_eq!(reference.to_string(), wire);
            assert_eq!(PanelReference::parse_wire(wire).as_ref(), Some(reference));
            let json = serde_json::to_string(reference).unwrap();
            assert_eq!(json, format!("\"{wire}\""));
            let decoded: PanelReference = serde_json::from_str(&json).unwrap();
            assert_eq!(decoded, *reference);
        }
        assert_eq!(PanelReference::parse_wire("bogus"), None);
        assert!(serde_json::from_str::<PanelReference>("\"bogus\"").is_err());
    }

    #[test]
    fn qa_report_fails_when_any_check_fails() {
        let report = QaReport::from_checks(
            "game-1",
            vec![
                QaCheck {
                    id: "a".to_owned(),
                    passed: true,
                    message: "ok".to_owned(),
                },
                QaCheck {
                    id: "b".to_owned(),
                    passed: false,
                    message: "nope".to_owned(),
                },
            ],
        );
        assert!(!report.passed);
    }
}

use std::{num::ParseIntError, path::PathBuf};

use agent_knights_core::{ActionRejection, CoreError, GameActionKind, SeatId, SimulatorRevision};
use thiserror::Error;

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum InvalidActionReason {
    #[error("priority action requires a priority context")]
    MissingPriorityContext,
    #[error("priority action index {0} is out of range")]
    PriorityActionOutOfRange(usize),
    #[error("pass_until requires a priority context")]
    MissingPassUntilContext,
    #[error("unknown color '{0}'")]
    UnknownColor(String),
    #[error("counter allocation requires a counters context")]
    MissingCountersContext,
    #[error("counter index {0} is out of range")]
    CounterIndexOutOfRange(usize),
    #[error("mana payment requires a mana payment context")]
    MissingManaPaymentContext,
    #[error("mana payment plan is not payable")]
    ManaPaymentNotPayable,
    #[error("activate mana payment requires source and ability_index")]
    MissingManaActivation,
    #[error("seat {0} exceeds engine player range")]
    SeatOutOfRange(usize),
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum DeckLineParseError {
    #[error("invalid card count: {0}")]
    InvalidCardCount(#[from] ParseIntError),
    #[error("card count must be positive")]
    ZeroCardCount,
    #[error("empty card name")]
    EmptyCardName,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum DeckParseError {
    #[error("line {line}: {reason}")]
    Line { line: usize, reason: DeckLineParseError },
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum DeckValidationError {
    #[error("Commander deck needs 1 or 2 commanders, found {found}")]
    CommanderCount { found: usize },
    #[error("Commander main deck must contain {expected} cards, found {found}")]
    MainboardCount { expected: usize, found: usize },
    #[error("Commander sideboards are not supported")]
    SideboardsUnsupported,
    #[error("unknown or unsupported cards: {}", .0.join(", "))]
    UnknownCards(Vec<String>),
    #[error("unknown or unsupported card: {0}")]
    UnknownCard(String),
    #[error("{card} is not a supported Commander (legendary creature, Vehicle, Spacecraft with power/toughness, or \"can be your commander\" required)")]
    UnsupportedCommander { card: String },
    #[error("{card} is outside the commander's color identity")]
    OutsideColorIdentity { card: String },
    #[error("{card} appears {count} times (maximum {maximum})")]
    CopyLimitExceeded { card: String, count: u32, maximum: u32 },
    #[error("{card} appears {count} times (singleton rule)")]
    SingletonExceeded { card: String, count: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum CardCompilationReason {
    #[error("card has no compilable faces")]
    NoCompilableFaces,
    #[error(transparent)]
    Compile(#[from] ironsmith_registry::CompilerIntegrationError),
    #[error("compiler panicked")]
    CompilerPanicked,
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum InvalidSetupReason {
    #[error("seat {0} exceeds engine player range")]
    SeatExceedsEnginePlayerRange(usize),
    #[error("lazy priority seats require a simulator revision with auto passes")]
    LazySeatsRequireAutoPasses,
    #[error("lazy priority seat {index} is out of range for {seat_count} seats")]
    LazyPrioritySeatOutOfRange { index: usize, seat_count: usize },
    #[error("lazy priority seats require replay actions on a simulator revision with auto passes")]
    LazySeatsReplayRequireAutoPasses,
}

#[derive(Debug, Error)]
pub enum CatalogError {
    #[error("card load lock poisoned")]
    LoadLockPoisoned,
    #[error("card catalog lock poisoned")]
    StateLockPoisoned,
    #[error("spawn card compile worker: {0}")]
    CompileWorkerSpawn(#[source] std::io::Error),
    #[error("card compile worker panicked")]
    CompileWorkerPanicked,
    #[error("card compile worker exited early")]
    CompileWorkerExitedEarly,
    #[error("open card catalog {}: {source}", .path.display())]
    Open {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("parse card catalog {}: {source}", .path.display())]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("build Scryfall HTTP client: {0}")]
    BuildScryfallClient(#[source] reqwest::Error),
    #[error("request Scryfall bulk-data list: {0}")]
    RequestScryfallBulkData(#[source] reqwest::Error),
    #[error("fetch Scryfall bulk-data list: {0}")]
    FetchScryfallBulkData(#[source] reqwest::Error),
    #[error("parse Scryfall bulk-data list: {0}")]
    ParseScryfallBulkData(#[source] reqwest::Error),
    #[error("Scryfall bulk-data list has no oracle_cards entry")]
    MissingOracleCardsEntry,
    #[error("Scryfall oracle_cards entry has no download URI")]
    MissingOracleCardsDownloadUri,
    #[error("parse Scryfall card line {line}: {source}")]
    ParseScryfallCardLine {
        line: usize,
        #[source]
        source: serde_json::Error,
    },
    #[error("serialize Scryfall card: {0}")]
    SerializeScryfallCard(#[source] serde_json::Error),
    #[error("parse Scryfall card array: {0}")]
    ParseScryfallCardArray(#[source] serde_json::Error),
}

#[derive(Debug, Error)]
pub enum IoError {
    #[error("read {}: {source}", .path.display())]
    ReadFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("create card catalog directory {}: {source}", .path.display())]
    CreateCatalogDirectory {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("card catalog conversion task failed: {0}")]
    ConversionTask(#[source] tokio::task::JoinError),
    #[error("replace card catalog {}: {source}", .path.display())]
    ReplaceCatalog {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("request Scryfall bulk data {url}: {source}")]
    RequestScryfallBulkData {
        url: String,
        #[source]
        source: reqwest::Error,
    },
    #[error("fetch Scryfall bulk data {url}: {source}")]
    FetchScryfallBulkData {
        url: String,
        #[source]
        source: reqwest::Error,
    },
    #[error("create temp download {}: {source}", .path.display())]
    CreateTempDownload {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("download Scryfall bulk data {url}: {source}")]
    DownloadScryfallBulkData {
        url: String,
        #[source]
        source: reqwest::Error,
    },
    #[error("write temp card download: {0}")]
    WriteTempDownload(#[source] std::io::Error),
    #[error("flush temp card download: {0}")]
    FlushTempDownload(#[source] std::io::Error),
    #[error("open {}: {source}", .path.display())]
    OpenFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("create {}: {source}", .path.display())]
    CreateFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("write {}: {source}", .path.display())]
    WriteFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("write {}: {source}", .path.display())]
    WriteCatalogJson {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("read Scryfall JSONL: {0}")]
    ReadJsonl(#[source] std::io::Error),
    #[error("flush {}: {source}", .path.display())]
    FlushFile {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

#[derive(Debug, Error)]
pub enum DeckImportError {
    #[error("build deck importer client: {0}")]
    BuildClient(#[source] reqwest::Error),
    #[error("deck file {} exceeds {max_bytes} bytes", .path.display())]
    FileTooLarge { path: PathBuf, max_bytes: u64 },
    /// `url::ParseError` is not nameable without a direct `url` dependency, so keep its rendered text.
    #[error("parse deck URL {url}: {reason}")]
    ParseUrl { url: String, reason: String },
    #[error("could not find a deck id in URL: {url}")]
    MissingDeckId { url: String },
    #[error("request {url}: {source}")]
    Request {
        url: String,
        #[source]
        source: reqwest::Error,
    },
    #[error("fetch {url}: {source}")]
    Fetch {
        url: String,
        #[source]
        source: reqwest::Error,
    },
    #[error("parse JSON from {url}: {source}")]
    ParseJson {
        url: String,
        #[source]
        source: reqwest::Error,
    },
    #[error("Moxfield deck has no Commander board")]
    MoxfieldNoCommanderBoard,
    #[error("Moxfield deck has no mainboard cards")]
    MoxfieldNoMainboard,
    #[error("Archidekt payload has no cards array")]
    ArchidektNoCardsArray,
    #[error("Archidekt deck has no Commander category")]
    ArchidektNoCommanderCategory,
    #[error("Archidekt deck has no mainboard cards")]
    ArchidektNoMainboard,
}

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("spawn engine thread: {0}")]
    SpawnThread(#[source] std::io::Error),
    #[error("spawn fake engine thread: {0}")]
    SpawnFakeThread(#[source] std::io::Error),
    #[error("deck setup task failed: {0}")]
    SetupTask(#[source] tokio::task::JoinError),
}

#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum ReplayDivergenceReason {
    #[error("recorded seat {recorded} does not match decision seat {expected}")]
    SeatMismatch { recorded: SeatId, expected: SeatId },
    #[error("recorded seat {recorded} does not match decision seat {expected} under simulator revision {revision}")]
    SeatMismatchUnderRevision {
        recorded: SeatId,
        expected: SeatId,
        revision: SimulatorRevision,
    },
    #[error("{0}")]
    Rejected(ActionRejection),
    #[error("invalid action: {0}")]
    InvalidAction(InvalidActionReason),
    #[error("{0}")]
    InvalidSubmission(CoreError),
}

#[derive(Debug, Error)]
pub enum MtgError {
    #[error("card catalog error: {0}")]
    Catalog(#[from] CatalogError),
    #[error("compiling card {name} failed: {reason}")]
    CardCompilation {
        name: String,
        #[source]
        reason: CardCompilationReason,
    },
    #[error("unknown or unsupported cards: {}", .0.join(", "))]
    UnknownCards(Vec<String>),
    #[error("deck parse error: {0}")]
    DeckParse(#[from] DeckParseError),
    #[error("deck import error: {0}")]
    DeckImport(#[from] DeckImportError),
    #[error("unsupported deck source: {host}")]
    UnsupportedDeckSource { host: String },
    #[error("invalid deck: {}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    InvalidDeck(Vec<DeckValidationError>),
    #[error("invalid game setup: {0}")]
    InvalidSetup(#[from] InvalidSetupReason),
    #[error("engine error: {0}")]
    Engine(#[from] EngineError),
    #[error("invalid action: {0}")]
    InvalidAction(#[from] InvalidActionReason),
    #[error("action kind mismatch: expected {expected:?}, got {actual:?}")]
    ActionKindMismatch {
        expected: GameActionKind,
        actual: GameActionKind,
    },
    #[error("engine session closed")]
    EngineClosed,
    #[error("replay divergence at action {index}: {reason}")]
    ReplayDivergence { index: usize, reason: ReplayDivergenceReason },
    #[error("replay log has {remaining} unused action(s)")]
    ReplayUnusedActions { remaining: usize },
    #[error("I/O error: {0}")]
    Io(#[from] IoError),
    #[error(transparent)]
    Core(#[from] CoreError),
}

pub type MtgResult<T> = Result<T, MtgError>;

#[cfg(test)]
mod tests {
    use std::{error::Error as _, io, path::PathBuf};

    use super::*;

    #[test]
    fn catalog_and_io_errors_preserve_messages_and_sources() {
        let io_error = io::Error::new(io::ErrorKind::NotFound, "missing catalog");
        let error = MtgError::Catalog(CatalogError::Open {
            path: PathBuf::from("cards.json"),
            source: io_error,
        });
        assert_eq!(
            error.to_string(),
            "card catalog error: open card catalog cards.json: missing catalog"
        );
        assert!(error.source().is_some());

        let io_error = io::Error::new(io::ErrorKind::PermissionDenied, "nope");
        let error = MtgError::Io(IoError::ReadFile {
            path: PathBuf::from("deck.txt"),
            source: io_error,
        });
        assert_eq!(error.to_string(), "I/O error: read deck.txt: nope");
        assert!(error.source().is_some());
    }

    #[test]
    fn deck_parse_errors_convert_from_line_reasons() {
        let error = DeckParseError::Line {
            line: 3,
            reason: DeckLineParseError::ZeroCardCount,
        };
        assert_eq!(error.to_string(), "line 3: card count must be positive");

        let parse_error = "nope".parse::<u32>().unwrap_err();
        let error: MtgError = DeckParseError::Line {
            line: 1,
            reason: DeckLineParseError::InvalidCardCount(parse_error),
        }
        .into();
        assert!(
            error
                .to_string()
                .starts_with("deck parse error: line 1: invalid card count: ")
        );
    }

    #[test]
    fn deck_import_and_setup_errors_display_typed_reasons() {
        let error = MtgError::DeckImport(DeckImportError::FileTooLarge {
            path: PathBuf::from("big.txt"),
            max_bytes: 1_000_000,
        });
        assert_eq!(
            error.to_string(),
            "deck import error: deck file big.txt exceeds 1000000 bytes"
        );

        let error = MtgError::DeckImport(DeckImportError::MoxfieldNoCommanderBoard);
        assert_eq!(error.to_string(), "deck import error: Moxfield deck has no Commander board");

        let error = MtgError::UnsupportedDeckSource {
            host: "example.com".to_owned(),
        };
        assert_eq!(error.to_string(), "unsupported deck source: example.com");

        let error = MtgError::InvalidSetup(InvalidSetupReason::SeatExceedsEnginePlayerRange(256));
        assert_eq!(error.to_string(), "invalid game setup: seat 256 exceeds engine player range");
    }

    #[test]
    fn invalid_deck_joins_typed_validation_errors() {
        let error = MtgError::InvalidDeck(vec![
            DeckValidationError::UnknownCards(vec!["Sol Ring".to_owned(), "Forest".to_owned()]),
            DeckValidationError::SingletonExceeded {
                card: "Sol Ring".to_owned(),
                count: 2,
            },
        ]);
        assert_eq!(
            error.to_string(),
            "invalid deck: unknown or unsupported cards: Sol Ring, Forest; Sol Ring appears 2 times (singleton rule)"
        );
    }

    #[test]
    fn engine_errors_wrap_spawn_failures() {
        let io_error = io::Error::other("no threads");
        let error = MtgError::Engine(EngineError::SpawnFakeThread(io_error));
        assert_eq!(error.to_string(), "engine error: spawn fake engine thread: no threads");
    }

    #[test]
    fn replay_divergence_reasons_display_like_the_old_strings() {
        let seat_mismatch = MtgError::ReplayDivergence {
            index: 2,
            reason: ReplayDivergenceReason::SeatMismatch {
                recorded: SeatId::from_index(1),
                expected: SeatId::from_index(0),
            },
        };
        assert_eq!(
            seat_mismatch.to_string(),
            "replay divergence at action 2: recorded seat 1 does not match decision seat 0"
        );

        let revision_mismatch = MtgError::ReplayDivergence {
            index: 4,
            reason: ReplayDivergenceReason::SeatMismatchUnderRevision {
                recorded: SeatId::from_index(1),
                expected: SeatId::from_index(0),
                revision: SimulatorRevision::PacingV1,
            },
        };
        assert_eq!(
            revision_mismatch.to_string(),
            "replay divergence at action 4: recorded seat 1 does not match decision seat 0 under simulator revision pacing_v1"
        );

        let rejected = MtgError::ReplayDivergence {
            index: 0,
            reason: ReplayDivergenceReason::Rejected(ActionRejection::WrongResponseType),
        };
        assert_eq!(
            rejected.to_string(),
            "replay divergence at action 0: response type does not match the pending decision"
        );

        let invalid_action = MtgError::ReplayDivergence {
            index: 1,
            reason: ReplayDivergenceReason::InvalidAction(InvalidActionReason::UnknownColor("purple".to_owned())),
        };
        assert_eq!(
            invalid_action.to_string(),
            "replay divergence at action 1: invalid action: unknown color 'purple'"
        );

        let invalid_submission = MtgError::ReplayDivergence {
            index: 3,
            reason: ReplayDivergenceReason::InvalidSubmission(CoreError::InvalidGameAction {
                reason: "bad choice".to_owned(),
            }),
        };
        assert_eq!(
            invalid_submission.to_string(),
            "replay divergence at action 3: invalid game action: bad choice"
        );
    }

    #[test]
    fn typed_reasons_convert_to_mtg_error_display() {
        let error: MtgError = InvalidActionReason::UnknownColor("purple".to_owned()).into();
        assert_eq!(error.to_string(), "invalid action: unknown color 'purple'");

        assert_eq!(
            CardCompilationReason::NoCompilableFaces.to_string(),
            "card has no compilable faces"
        );
        let error = MtgError::CardCompilation {
            name: "Mystery".to_owned(),
            reason: CardCompilationReason::CompilerPanicked,
        };
        assert_eq!(error.to_string(), "compiling card Mystery failed: compiler panicked");
    }
}

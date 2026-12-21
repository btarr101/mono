# agent-knights-artifacts

> Versioned artifact schemas shared across Agent Knights subsystems.

Defines recording, episode script, snapshot, render, and manga pipeline schemas with explicit visibility flags so simulator, producer, and renderer communicate through versioned artifacts. Every schema carries a `schema` string of the form `ak.<name>.v<SCHEMA_VERSION>`.

## Schemas

- **Canon**: `CanonLedger`, `Beat`, `Fact`, `FactClass`, `VisibilityChannel`, `CutMode`, `BeatKind`, `SeatInfo`, `LifeTotal`, `QuoteMessage`, `CanonStats`, `SourceCapabilities`.
- **Treatment**: `StoryTreatment`, `TreatmentChapter`.
- **Manga script**: `MangaScript`, `MangaScene`, `MangaPanel`, `DialogueLine`, `DialogueKind`, `PanelWeight`, `PanelCharacter`, `CardDepiction`.
- **Storyboard**: `Storyboard`, `StoryboardPage`, `StoryboardFrame`.
- **Art**: `ArtBible`, `CharacterBible`, `CardArtReference` (actual Magic card set/collector/artist/image URIs + in-universe flag), `PanelPrompts`, `PanelPrompt`.
- **Reference/panel images (model stages)**: `ReferenceKind`, `ReferenceImage`, `ArtReferenceSet`, `PanelImage`, `PanelImages`.
- **Render**: `RenderManifest`, `RenderedPanel`.
- **QA**: `QaReport`, `QaCheck`.

## Boundaries

- Must not depend on subsystem crates.
- Producer and renderer consume artifacts instead of live simulator state.

## Status

POC status: artifact schemas for the manga production pipeline are implemented and round-trip tested. Animation timeline schemas and JSON Schema emission remain follow-ups. See `docs/history/manga-production-pipeline.md`.

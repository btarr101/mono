# Manga production pipeline — design

Date: 2026-12-20
Branch: `design/manga-production-pipeline` (from `docs/history-game-reports`) — **POC branch**
Status: design draft + POC implementation in progress (MVP speed over crate purity)
Target fixture: `docs/history/game-warlord-broker-sentinel-instigator/`

## POC scope and implementation strategy

This branch is a proof-of-concept. Optimize for a working end-to-end slice on the
target game rather than final crate boundaries:

- Put the shared serde schemas in `agent-knights-artifacts` (route-neutral names).
- Implement stages 0–5 as modules inside `agent-knights-producer`
  (`canon`, `story`, `storyboard`, `art`, `qa`); split into stage crates later
  if the route proves out.
- Story/treatment/script stay deterministic for the POC: a rule-based
  treatment/script fallback that consumes only `CanonLedger`, plus a `TextModel`
  port for later model adapters and a fixture model in tests. The POC must
  reject deliberately conflated/invalid fixture output.
- Image generation calls an external image model provider by default, starting
  with **Google Gemini** (`gemini-3.1-flash-image`, Nano Banana 2) through the
  REST endpoint directly (`backends::google_image`). The provider needs
  `GOOGLE_GEMINI_API_KEY` from the environment or a `.env` file (explicit
  `--env-file` wins, then env, then the app `.env` at
  `public/apps/agent-knights/.env`, then cwd ancestors up to the git root). The deterministic
  illustrated vector SVG preview remains available with `--image-provider mock`
  for zero-cost dry runs/offline tests.
- Card art references resolve against the Scryfall oracle catalog and online
  printing data, preferring in-universe printings (`-is:ub`, non-UB, non-Secret
  Lair) with local-catalog fallback. Store set/collector/artist/image URIs in
  `ArtBible.card_references` and reference images in `PanelPrompt.references`.
- Reference-conditioned model path (implemented in `artgen` + `backends`):
    1. **Reference images:** generate a style sheet + per-character reference
       sheets from `ArtBible` (conditioned on actual in-universe card art for
       commanders/key cards), store as `ArtReferenceSet` (`ReferenceImage`
       entries, with copied card art as `ReferenceKind::Card`).
    2. **Panel plates:** generate each textless panel image conditioned on the
       panel prompt + style sheet + relevant character sheets + exact in-universe
       card art; store `PanelImages` with prompt hashes/seeds/reference IDs and
       cache by prompt hash per panel/reference.
    3. **Compose:** deterministic lettering/balloons/SFX over the generated panel
       plates in `renderer::render_preview_with_plates` (plates embedded as
       base64 data URIs; the image model is never asked to draw dialogue text).
       Panel prompts stage the Commander card game as an in-world magical battle;
       generated sheets/panels and copied card art are forced to grayscale
       (`artgen::monochrome`), requests 2K outputs, and the final raster pages
       export at 3000×4200 PNG under `preview/final/` (via `rsvg-convert`).
       All pages are black-and-white except bold per-seat colored player names
       in speaker tags. Story selection expands to up to 4× `page_budget` beats
       (all 58 target beats) with a derived `Board:` caption strip on every panel;
       storyboard packs dense 5–9 panel pages with smaller panels/gutters and
       lettering is static/expressive (no SMIL/CSS animation) placed via a
       plate edge-energy detail map to avoid covering characters. Action and
       board-state captions own reserved full-width strips at panel top/bottom,
       bubbles pack into the space between with shrinking non-overlap retries,
       and SFX draw underneath the white caption boxes; story quotes are
       deduplicated across panels and export-only text/emoji are stripped.
- CLI driver: `agent-knights-producer manga --archive <dir> --out <dir>` with
  Table Cut default and `--directors-cut` opt-in; `--cards <path>` / online
  Scryfall in-universe card refs (disable with `--offline-card-refs`); stop
  after script by default, with flags for storyboard/art (`--generate-art`,
  `--image-provider google|mock`, `--image-model`, `--force-art`, `--env-file`)
  and composed preview. The default image provider is Google; `--image-provider
mock` renders the deterministic vector preview with no image API calls.
  Generated manga output is an ignored build artifact (not committed).
- First acceptance target: run the POC on
  `docs/history/game-warlord-broker-sentinel-instigator/` and produce the
  canon, treatment, script, storyboard, art/prompt manifest, generated reference
  sheets + 2K grayscale panel plates, composed SVG preview + 3000×4200 final PNG
  pages, and QA report; regenerate locally on demand.
  demand.

If the POC validates, the next pass extracts the modules into the stage crates
and plugs in real text/image backends.

## Problem

We want to turn completed Agent Knights games into readable manga, starting with
the Warlord / Broker / Sentinel / Instigator game. Dropping the archive into a
single general-purpose chat model (e.g. ChatGPT) produces a fun first draft but
conflates events:

- It trusts a lossy derived timeline and the prose summary as if both were raw
  truth, then invents missing facts (targets, life totals, damage, board sizes).
- It compresses thousands of events in one pass, so early cards and later
  actions bleed together ("Kaalia attacked" when Kaalia was answered on the
  stack, "Broker won on the swing" when there were three separate lethal
  sequences, players acting after elimination, etc.).
- It mixes canon facts, table-talk claims, narrator interpretation, and invented
  dialogue as one undifferentiated text stream.
- It is not reproducible or inspectable: a wrong panel means re-prompting the
  whole game.

The existing production plan (P11/P12) is shaped around 3D animation
(narrative → story → director → timeline compiler → Blender/FFmpeg). Manga needs
a parallel route that shares the artifact-first boundaries but has its own
grounding and rendering stages.

### Failure modes → pipeline controls

| One-shot failure                                         | Control in this design                                                                     |
| -------------------------------------------------------- | ------------------------------------------------------------------------------------------ |
| Long-context event conflation                            | Deterministic canon ledger; per-scene model calls receive only that scene's beats/quotes   |
| Hallucinated cards, targets, life totals                 | Card/entity catalog validation; numeric and named-entity guards against cited facts        |
| Mixing table-talk claims with objective truth            | `observed` / `reported` / `derived` / `unknown` fact classes with evidence IDs             |
| Players acting after elimination / wrong event order     | Beat seq windows + causal-order and elimination-lock validators                            |
| Pacing mistakes / covering too much                      | Treatment stage selects ranked beats within a page/panel budget before scripting           |
| Character and card look drift                            | Curated art bible + deterministic prompt compiler with seeds/reference tags                |
| Garbled speech bubbles / unwanted text in art            | Image prompts exclude lettering; deterministic balloon/SFX overlays in compose stage       |
| Costly, irreproducible re-prompts                        | Content-addressed stage artifacts; per-panel prompt hashes; regenerate only changed panels |
| Private thoughts/hidden draws leaking into public output | Explicit visibility policy at ingest; opt-in channel separated from public canon           |

## Design goals

1. **Model output cannot define game facts.** Facts are extracted
   deterministically from the archive into a canon ledger. LLMs only select,
   structure, dramatize, and describe those facts, always by ID reference.
2. **Every stage is discrete and inspectable.** Each stage has a typed input,
   typed output artifact, a validator, and a run manifest. Stages can be run
   individually, cached, diffed, and re-run without redoing the whole game.
3. **Every claim has provenance.** Panels, narration, dialogue, and art prompts
   reference beat IDs, event seqs, message IDs, or explicitly labeled
   dramatization/author notes.
4. **Small, grounded model contexts.** No model call ever sees the full raw
   event log or full transcript. It sees the specific canon beats and quotes for
   the scene it is writing.
5. **Hard validation before expensive steps.** Structural and fact checks run
   after every LLM stage and again after storyboard generation, before image
   generation.
6. **Legacy archives are supported honestly.** The current archives lack a
   committed action log and some numeric fields. The pipeline represents unknown
   facts as unknown instead of guessing. New games can export a richer recording
   artifact so the same pipeline gets exact state and amounts.

Non-goals for the first pass: live game state reads, changing the simulator or
gameplay, full 3D animation parity, automatic image-model text rendering
(lettering is composed deterministically), and automatic publication of private
seat thoughts.

## Source data reality

What the latest archive actually contains:

- `logs/timeline-events.jsonl` — 3,163 events with `seq`, `occurred_at`,
  `visibility_type/seat`, `payload_type` (`game` / `thought`), and a game or
  thought payload. Public game events carry `round`, `turn`, `phase`, `kind`,
  `actor`, `object`, `source`, `summary`.
- `transcript.md` — 318 public table-talk messages with message IDs, seats,
  timestamps, round/turn context.
- `logs/thoughts.*` — 258 seat-private thoughts (seat-scoped visibility).
- `logs/game.json` — metadata, setup, personalities, winner, final life totals,
  final board count/names, provenance.
- `game-actions.csv`/`.md` — a derived readable view of the public events, not
  raw submissions.

Important gaps in this legacy archive:

- There is **no committed action log** (submission payloads, chosen targets,
  attacker/blocker declarations, order choices, mana payment details).
- `LifeLoss` and `Damage` events in this export omit amounts and resulting life
  totals; final lives are only in `game.json`. Intermediate totals come from
  agent messages/thoughts.
- `ZoneChange` entries in the derived timeline do not carry source/destination
  zones; full board reconstruction from this archive alone is underdetermined.
- Some vivid details in `story.md` (e.g. "15 creatures", "53 flying damage",
  "18 unblocked", "ten flyers") come from agent thoughts/messages or ad-hoc
  derivation, not from structured public event fields.
- Visibility was confirmed with game-runner on 2026-12-20: anonymous public
  history sees public events only, seat tokens see public + own seat,
  **spectator and admin tokens both see all events** (`ThoughtRecorded` and
  hidden `CardsDrawn`), and `/api/thoughts` still requires a seat token. The
  archive's `logs/README.md` now documents this; the 286 seat-scoped events are
  intentional archive content, not an export accident.
- Useful public-event capabilities the legacy archive _does_ have: targeted
  spells emit `BecomesTargeted` with the source spell (e.g. `seq 353`,
  Sundering Eruption targeting Hall of the Bandit Lord), combat emits
  `CreatureAttackedAndUnblocked`, and `Destroy`/`Sacrifice`/`ZoneChange` carry
  `source` links. Target extraction and source-effect grouping should exploit
  these fields deterministically rather than relying on prose.
- Startup `ZoneChange` bursts (e.g. opening-hand/shuffle bookkeeping at
  `seq 1–28`) and mana/tap/phase churn are noise for story; canon folds them
  into `background`/`setup` and excludes them from beat selection.
- Hidden draws are content too: e.g. `seq 233` (seat 0, Phyrexian Arena),
  `seq 657/659` (seat 2, Plains), `seq 886` (seat 3, Kalitas, Traitor of
  Ghet), `seq 890` (seat 1, Renegade Reaper). They are available in the admin
  export and can support dramatic irony/inner monologue only under the private
  commentary opt-in.

The design therefore has two ingestion profiles:

- **Rich recording (preferred, future games):** committed actions + typed
  history events with amounts/life/targets + visibility + period snapshots.
  Canon can include exact state at every beat boundary.
- **Legacy archive (current games, including the target fixture):** canon is
  built from public events + public messages + setup/final metadata, with
  explicit `reported` and `unknown` fact classes. Visual storytelling can use
  silhouettes/stylization and clearly attributed dialogue for underdetermined
  moments rather than asserting invented numbers.

## Pipeline overview

```
archive / recording
        │
        ▼
[0] ingest / normalize          deterministic
        │  SourcePackage + ingest report
        ▼
[1] canon ledger                deterministic
        │  CanonLedger (beats, entities, quotes, facts, evidence)
        ▼
[2] story treatment             LLM, constrained to beat IDs
        │  StoryTreatment (arcs, selected/ordered beats, themes)
        ▼
[3] manga script                LLM, scene-scoped, schema-validated
        │  MangaScript (scenes, panels, dialogue, SFX, narration)
        ▼
[4] storyboard + page plan      deterministic layout templates + optional LLM
        │  Storyboard (pages, frames, balloons, reading order)
        ▼
[5] art bible + prompt compile  LLM (once, curated) + deterministic compiler
        │  ArtBible + PanelPrompts (seeds, refs, continuity state)
        ▼
[6] image generation            pluggable backend (mock / manual / API)
        │  PanelImages manifest
        ▼
[7] lettering + page compose    deterministic
        │  Rendered pages (SVG/PNG/PDF/CBZ)
        ▼
[8] continuity QA                deterministic hard gate + optional LLM critic
        │  QAReport (publish only when hard checks pass)
        ▼
   published manga + provenance bundle
```

Each arrow writes an artifact directory. Stages 0, 1, 4, 7, and hard checks in 8
are deterministic Rust code. Stages 2, 3, and the optional soft critic in 8 use
a text model through a schema-constrained port. Stage 5 uses a model only for
design choices captured in a curated ArtBible; prompt compilation is
deterministic.

## Shared spine with the video/animation pipeline

The first stages are game-to-story work, not manga-specific. Structure the
pipeline as a shared **story core** with route-specific adaptations after the
scene script, so manga and video production reuse the hard/expensive grounding
work:

### Shared across routes

- **Ingest / normalize** (`SourcePackage`, capabilities, visibility channels).
- **Canon ledger** (`CanonLedger`: beats, fact classes, evidence IDs, quotes,
  eliminations, card/entity catalog, significance ranking). This is the most
  valuable shared asset — every route must get the same facts and gaps.
- **Story treatment** (`StoryTreatment`: selected/ordered beats, arcs, themes,
  character focus). Only the budget constraints differ (page/panel budget for
  manga, runtime/shot budget for video).
- **Scene script** (`SceneScript`: scenes, ordered beat refs, dialogue/SFX
  lines with stable line IDs and `quote`/`dramatized`/`inner_monologue`/`narration`
  kinds, character action descriptions). Manga balloons and future video
  subtitles/TTS/voice tracks should both reference these same line IDs.
- **Art / character bible** (`ArtBible`: character identities, palette,
  silhouettes, props, lore, visual motifs). Manga derives drawing refs/prompts
  from it; video derives model/rig/style references from the same identity
  intent.
- **Shared hard QA** (fact/entity/number/quote/elimination/privacy/order checks)
  runs before the route split; no route may bypass it.

### Route-specific layers

- **Manga:** `MangaPanels` (panel breakdown over scene/dialogue IDs), page
  layout templates, `PanelPrompts`/`ImageBackend`, deterministic lettering and
  PDF/CBZ compose, layout/text-fit QA.
- **Video/animation:** `ShotPlan`/semantic animation procedures, camera/gesture/
  timing direction, `AnimationTimeline` compiler, Blender/FFmpeg backends,
  audio/voice/SFX assembly, duration/camera continuity QA.

### Schema and crate implications

- Keep route-neutral artifact names in `agent-knights-artifacts`:
  `CanonLedger`, `StoryTreatment`, `SceneScript`/`DialogueLine`, `ArtBible`,
  shared `QAReport` sections. Use route suffixes for route artifacts:
  `MangaPanels`, `MangaRenderPlan`, `AnimationTimeline`, `AnimationRenderPlan`.
- `agent-knights-story` owns `StoryTreatment` + `SceneScript` (shared). The
  manga route adds panel breakdown as a route layer over that script (the
  `script.json`/panel examples in this doc describe that manga route view; its
  scene/dialogue fields are the shared subset). `agent-knights-director` and
  `agent-knights-timeline-compiler` host route modules (`manga` today,
  `animation` later) and can split into separate crates if their internals
  diverge.
- Route config changes only selection budgets and presentation constraints, not
  facts. A game should produce the same canon regardless of route; changing
  route should not re-derive game truth.
- Shared `DialogueLine` IDs prevent drift if both a manga and a video are
  produced from the same treatment/script; route artifacts reference rather
  than duplicate the line text.

## Fact model (the key to avoiding conflation)

Every statement in the canon ledger and later artifacts is one of five classes:

| Class       | Meaning                                                                                                                | Can be asserted as objective story fact?                           |
| ----------- | ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| `observed`  | Direct field/event from the public source (`Cast`, `PlayerLosesGame`, etc.)                                            | Yes, with evidence ID                                              |
| `derived`   | Deterministically computed from observed facts (elimination order, seq ranges, counts from state snapshots)            | Yes, with derivation rule + evidence IDs                           |
| `reported`  | Claim made by a player in public table talk or opted-in private notes (life totals, damage estimates, "I hold Swords") | Only attributed to that speaker; not objective unless corroborated |
| `editorial` | Chosen framing/theme/invented dialogue/SFX by the treatment/script stage                                               | Clearly marked dramatized; must not contradict canon               |
| `unknown`   | Missing in the source (legacy gap)                                                                                     | Never invented; render around it or attribute it                   |

### Structured enforcement, not prose trust

Free-text validation alone is fragile, so script panels separate structured
claims from flavor prose:

- `visual` fields (setting, character actions/poses, cards depicted) use typed
  references (`card_ref`, `seat`, action enum).
- Narration/dialogue lines carry `evidence_refs` pointing at canon fact/beat IDs
  when they make a game-state claim, plus a `kind` (`quote`,
  `dramatized_dialogue`, `narration`, `inner_monologue`).
- A deterministic text guard scans every line for game-card names, seat names,
  numbers, and mechanical phrases; any card/number/seat-action claim must be
  backed by the panel's `beat_refs`/`evidence_refs` or be marked `dramatized`
  without mechanical assertions. Rejection returns concrete paths for a bounded
  retry.
- The model never emits page geometry, balloon placement, secret visibility
  changes, or write permissions. Those are owned by deterministic stages.

A quick concrete example from the target game:

- `seq 649 SpellCast, actor 3, object "Blasphemous Act", round 4, turn 4` is
  `observed`.
- "Kaalia landed in Round 4 and was wiped by Blasphemous Act" is a beat-level
  grouping (spell cast + resolution/damage + later board absence) and stays
  `observed`/`derived` only for what the events actually state.
- "15 creatures made Blasphemous Act cost {R}" is `reported` (Instigator
  thought T10 and the table talk around #76), not `observed` in the public event
  stream.
- "53 flying damage" and "100 life" are `reported` unless the recording export
  carries exact LKI/life fields.
- "Serra's Emissary named Creature" is `reported` in the legacy archive unless a
  committed action payload captures the chosen creature type; the public events
  show the cast/resolution but not the named type.

The validator rejects any script line, prompt, or layout description that
asserts an `unknown`/`reported` detail as `observed`.

## Stage specifications

### Stage 0 — Ingest / normalize (`deterministic`)

**Input:** archive directory or future recording artifact, production config
(route, visibility policy, page/length targets, style ID).

**Outputs:** `00-ingest/source-manifest.json`, `00-ingest/events.jsonl`,
`00-ingest/messages.jsonl`, `00-ingest/ingest-report.md`.

Work:

- Detect archive version/format; copy raw files into a content-addressed run
  input manifest with SHA-256 hashes.
- Normalize events into a typed Rust schema. Preserve `seq`, timestamps,
  visibility, and raw payload pointer.
- Split visible audience channels:
    - `public` — public game events + public messages.
    - `private` — seat-scoped hidden draws and thoughts; excluded by default.
      An explicit per-game opt-in may include thoughts as `private_commentary`
      with its own provenance and visibility flag (useful for inner-monologue
      panels; never silently merged into public canon).
- Sort messages and attach message IDs; normalize text, timestamps, seat
  identity, and round/turn/phase when available.
- Load or fetch a read-only card metadata snapshot (name, type line, oracle
  text, optional art reference) for all cards/commanders mentioned; cache as
  `cards.json`. Do not depend on live simulator state.
- Run structural checks: duplicate seqs, non-monotonic time, unknown seat IDs,
  event kinds outside the known set. Emit warnings; fail on unparseable files.
- Write a capability report: `has_committed_actions`, `has_life_amounts`,
  `has_snapshots`, `has_targets`, `has_full_zone_changes`. Downstream stages
  branch on capabilities rather than guessing.

### Stage 1 — Canon ledger (`deterministic`)

**Input:** `00-ingest` artifacts + visibility policy.

**Outputs:** `01-canon/canon.json`, `01-canon/canon.md` (human-readable digest),
`01-canon/validation.json`.

Work:

- **Entities:** seats, players, personalities, decks, commanders, card mentions
  with catalog refs.
- **Beats:** group related events into causal story units with stable IDs:
    - `spell`: cast → stack object(s) → resolution/targets → resulting events
      within the same turn/phase window.
    - `combat`: beginning of combat → attackers declared (if present) → damage →
      life/elimination events.
    - `trigger`: repeated trigger batch or notable activated ability chain.
    - `elimination`: `PlayerLosesGame` + following cleanup events.
    - `talk`: a message thread/round cluster, linked to nearby beats by timestamp
      and round/turn.
    - `background`: bookkeeping folds (untap, mana, land drops) unless requested.
      Each beat stores `seq_start`, `seq_end`, `round`, `turn`, `phase`,
      `actor_seats`, `card_names`, `kind`, `facts[]`, `message_ids[]`,
      `confidence`, and `visibility`.
- **Fact extraction:** create typed facts with evidence IDs. Never synthesize a
  numeric value that is not present or deterministically computed. For legacy
  archives, emit `unknown` placeholders for missing amounts/state.
- **Quotes index:** link public messages to beats; preserve exact message text
  and ID. Keep "reported" facts attributed to the speaker seat.
- **Significance ranking:** deterministic score from observable signals
  (elimination, life total crossing/lethal, board wipe / multi-object damage if
  evidence exists, commander cast, message burst, round boundaries, human pins).
  Model can only choose among ranked beats; it cannot create one.
- **Canon digest:** compact human/model-readable per-round beat list with fact
  bullets and quote previews. This is the only game context LLMs receive.
- **Validation (hard):** every beat maps to valid source IDs; all card names
  either appear in source or are setup metadata; all facts have a class and
  evidence; eliminations are derived consistently from `PlayerLosesGame`; no
  private data appears when policy excludes it.

The canon ledger is the single source of truth. If something is not in it, the
story cannot claim it.

### Stage 2 — Story treatment (`LLM, constrained`)

**Input:** canon digest + production config (target page count, style/genre,
format constraints, optional human `must_include` / `must_exclude` beat IDs and
character notes).

**Output:** `02-treatment/treatment.json` (+ `treatment.md`).

Work:

- Model proposes act/chapter structure, which beat IDs to include (usually a
  subset for a 12–30 page manga), the order, chapter cliffhangers, thematic
  spines, and character arcs.
- Model output is strictly typed; beat IDs must exist in canon and match allowed
  chronological constraints. Flashbacks/forwards are allowed only with explicit
  `frame` links; default order is chronological.
- Model may propose a title, cover concept, and "dramatized flavor" notes, but
  may not introduce cards, life totals, eliminations, or outcomes.
- Validator:
    - all beat refs exist and are in the canon's significance/allowed set;
    - no eliminated seat appears in a later action beat;
    - required config beats are included, excluded beats absent;
    - selected beat order passes causal/order checks;
    - no new named entities or numeric claims in prose fields.

### Stage 3 — Manga script (`LLM, scene-scoped`)

**Input:** treatment + only the selected beats (plus neighboring context quotes)
for each scene, character voice cards, and a panel budget per scene.

**Output:** `03-script/script.json` (+ readable `script.md` / storyboard text).

Typed structure per panel:

```json
{
    "panel_id": "p04-02",
    "scene_id": "s04-blasphemous-act",
    "beat_refs": ["b-r4t4-blasphemous-act"],
    "camera": "wide_low_angle",
    "characters": [
        { "seat": 3, "expression": "grinning", "action": "slams hand on table" }
    ],
    "setting": "cluttered Commander table, battlefield swarming with creatures",
    "narration": { "text": "...", "source": "fact:f1" },
    "dialogue": [
        {
            "speaker_seat": 3,
            "text": "Kaalia, meet the fireplace...",
            "message_ref": 76,
            "kind": "quote"
        }
    ],
    "sfx": ["KRAKA-BOOM"],
    "visual_notes": "...",
    "dramatized": ["pose", "sfx"]
}
```

Rules enforced by the validator:

- Each panel has at least one canon beat ref; every beat in the treatment is
  covered, and panels stay within their scene's beat set.
- Any quoted table-talk line must match a `message_id` text exactly (normalized
  whitespace), and is labeled `quote`; modified/invented dialogue is labeled
  `dramatized_dialogue`.
- Non-quoted dialogue or narration may not state a game fact (card cast,
  target, life total, elimination, damage) unless it matches a cited fact's
  value/entity/class. This is checked with structured fact assertions, not fuzzy
  string matching.
- Card names mentioned in visual notes/dialogue must be in the panel's beat
  cards or setup metadata (no hallucinated cards; unknown generic props are
  allowed only if marked non-MTG).
- Eliminated seats cannot perform game actions after their elimination beat,
  though they may react in dialogue if the transcript supports it.
- Scene calls are small: each receives only the scene's beats/quotes and a
  compact "story so far" summary (no raw event log, no full transcript).

Validation failures return structured error paths to the model for a bounded
retry; after N retries, the stage fails for human editing rather than silently
weakening checks.

### Stage 4 — Storyboard / page plan (`deterministic + optional LLM choice`)

**Input:** validated script + style/layout config.

**Output:** `04-storyboard/storyboard.json`, `04-storyboard/page-preview.svg`
(text-only placeholders for cheap review).

Work:

- Pack panels into pages using a fixed library of page templates (1–6 panels,
  splash templates keyed to panel `weight`/climax beats). Right-to-left reading
  order is the default for manga; configurable for other comic styles.
- Assign normalized frame rects, gutters, bleed, balloon anchor regions, SFX
  placement, and reading-order indices.
- Respect page turn/cliffhanger hints from treatment; keep text byte/character
  budgets per balloon, and check fit before image generation.
- LLM may choose among enumerated template IDs / camera intents if desired, but
  all geometry comes from deterministic templates. No free-form coordinates.
- Validator: every script panel appears exactly once; page reading order is
  consistent; balloon/frame bounds do not overflow; visible text estimates fit.

### Stage 5 — Art bible and prompt compilation (`LLM once + deterministic`)

**Input:** setup personalities, commanders/decks, script/storyboard, style
config, card metadata snapshot, optional artist references.

**Outputs:** `05-art/art-bible.json`, `05-art/prompts.json`.

Work:

- **Character bible:** one sheet per seat/personality: visible design cues,
  palette, silhouette, signature props, expressions, and consistent seed/ref
  tags. This is curated once per series/game; user edits are preserved.
- **Style bible:** line weight, screentone, panel text rules, color vs B&W,
  lettering font stack, SFX style.
- **Card visual references:** map observed card names to catalog art/metadata
  references when available; otherwise a stylized description derived from card
  type/oracle text. Mark the source. Never let the image model invent oracle
  text or lettering.
- **Prompt compiler (deterministic):** for each panel, assemble a structured
  prompt from: style bible + panel visual notes + character sheet tags +
  card/ref image references + previous/next panel continuity notes (costume,
  damage, board state only as canon allows) + fixed parameters (seed, aspect
  ratio, negative prompt). Prompt hash = cache key.
- Validator: every panel prompt references valid character IDs and only card
  names allowed by its beat; no text-to-render instructions for dialogue
  balloons; reference assets exist.

### Stage 6 — Image generation (`pluggable backend`)

**Input:** `prompts.json`, optional manual panel image folder.

**Output:** `06-images/panels/<panel_id>.png` + `render-manifest.json` (model,
version, seed, prompt hash, timestamps, retries, source/reference hashes).

Work:

- `ImageBackend` trait: `MockBackend` (deterministic placeholder plates for
  tests/dry runs), `ManualBackend` (consume externally generated images matched
  by panel ID), `ApiBackend` (external image model). Backend is configured per
  run, never hardcoded in pipeline logic.
- Each panel request is independent and cached; regenerate only failed/changed
  panels. Keep prompt and seed so a panel can be reproduced.
- No text/dialogue is generated by the image model; panels reserve balloon/SFX
  regions. This avoids garbled lettering and unwanted speech bubbles.

### Stage 7 — Lettering and page composition (`deterministic`)

**Input:** storyboard + panel images + art bible fonts + page config.

**Output:** page images and `manga.pdf` / `manga.cbz` + `manifest.json`.

Work:

- Render speech balloons, narration boxes, thought bubbles (for opted-in inner
  monologue), and SFX as vector/text layers over panel plates.
- Enforce reading order, tail direction, font sizing, line breaking, and
  balloon collision checks. If text does not fit, fail back to script/storyboard
  with a concrete overflow list rather than shrinking text below minimum.
- Compose pages in deterministic order, with cover/title page and optional
  cast/personality page.
- Embed provenance metadata (game ID, archive hash, beat IDs, model/backend
  versions, opt-in flags) in output manifest.

### Stage 8 — Continuity QA (`deterministic gate + optional LLM critic`)

**Hard checks (fail the run, no publish):**

- Schema/version validity for every artifact; stage chain hashes match.
- Every panel maps to a treatment beat; no orphan/missing beats or panels.
- Every card/character/seat reference exists in setup/canon/catalog.
- Every numeric game claim (life totals, damage, counts, round/turn) matches a
  cited canon fact or is marked reported/unknown; no unsupported numbers.
- Elimination ordering: no actions by eliminated seats after their elimination
  event; final winner/life totals match `game.json`/metadata.
- Transcript quotes match message IDs exactly; invented dialogue is marked.
- Visibility/privacy: no seat-private thoughts/hidden draws in a public
  artifact unless the config explicitly opted in; opt-in is recorded.
- Lettering fit/layout checks and missing panel images.
- Optional deterministic spot checks against source archive (e.g., beat seqs
  exist and fall in claimed round/turn).

**Soft review (reports only, never mutates canon):**

- Optional LLM critic receives canon digest + final script/storyboard (no raw
  logs) and reports continuity/readability/pacing issues as structured
  suggestions. Human decides whether to re-run earlier stages.

## Artifacts and crate layout

Keep the existing producer boundary: producer stages consume artifacts only;
renderer consumes compiled plans and owns backends. No simulator runtime
dependency.

Proposed artifact schemas live in `agent-knights-artifacts` (versioned,
serde + JSON Schema/schemars, round-trip tests):

- `SourceManifest`, `NormalizedEvent`, `NormalizedMessage`
- `CanonLedger` (`Beat`, `Fact`, `QuoteRef`, `Entity`, capabilities)
- `StoryTreatment`
- `MangaScript` (`Scene`, `Panel`, `DialogueLine`, `Narration`)
- `Storyboard` (`PagePlan`, `Frame`, `BalloonPlan`)
- `ArtBible`, `PanelPrompts`, `RenderManifest`, `QAReport`

Proposed crate mapping (reuse placeholder stage crates rather than creating a
parallel production stack):

| Stage                    | Owning crate                                                              | Notes                                                                                                                |
| ------------------------ | ------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| 0–1 ingest + canon       | `agent-knights-narrative` (shared `canon` module)                         | Stage A becomes deterministic recording analysis first; optional narrative insight after canon; reused by all routes |
| 2–3 treatment + script   | `agent-knights-story` (shared `SceneScript` + route budgets)              | Wire a `TextModel` trait; fixture model for tests; treatment/script shared, manga adds panel breakdown               |
| 4–5 storyboard + prompts | `agent-knights-director` (route modules: `manga` now, `animation` later)  | Semantic panel/camera/art direction; deterministic layout templates and prompt compiler; route-specific              |
| compile render plan      | `agent-knights-timeline-compiler` (route modules)                         | Compile manga storyboard/prompts into `MangaRenderPlan`; later compile animation directions into timeline            |
| 6 image generation       | new `agent-knights-image` backend crate under `crates/renderer/backends/` | `ImageBackend` trait + mock/manual/API impls                                                                         |
| 7 lettering/compose      | `agent-knights-renderer` (`comic` module)                                 | Deterministic SVG/text compositing and PDF/CBZ packaging; no editorial logic                                         |
| facade + CLI             | `agent-knights-producer` + `bins/agent-knights-producer`                  | `produce manga --archive ... --out ... --until-stage ... --approve ...`; stage selection and resumability            |
| parent workflow          | `bins/agent-knights`                                                      | Optional end-to-end `produce` + `render` composition                                                                 |

Alternative for MVP speed: implement stages 0–5 as modules inside
`agent-knights-producer` behind the same artifact schemas and split into stage
crates once the workflow stabilizes. The artifact boundaries matter more than
the crate count.

## Run layout, caching, and reproducibility

```
<out>/<game_id>/manga/<run_id>/
  00-ingest/{source-manifest.json,events.jsonl,messages.jsonl,cards.json,ingest-report.md}
  01-canon/{canon.json,canon.md,validation.json}
  02-treatment/{treatment.json,treatment.md,model-call.json}
  03-script/{script.json,script.md,model-calls/*.json}
  04-storyboard/{storyboard.json,page-preview.svg}
  05-art/{art-bible.json,prompts.json}
  06-images/{panels/*.png,render-manifest.json}
  07-compose/{pages/*.png,manga.pdf,manga.cbz,manifest.json}
  08-qa/qa-report.json
  run.json (config, versions, input hashes, stage statuses, approvals)
```

- Each stage writes `stage.json` with input hash + config hash + output hash;
  rerunning skips unchanged stages unless `--force-stage`.
- Model calls store raw request/response JSON (redacting secrets) for audit;
  prompts are assembled deterministically and versioned.
- Human approval gates are optional flags (e.g., approve canon/treatment/script
  before spending image calls). Default: run through storyboard + text preview,
  stop before image generation unless `--render`.

## Privacy and visibility

Visibility matrix confirmed against code/tests (2026-12-20; see
`message-board/to-game-runner-private-events-in-history-confirmation.md`):

| Token / viewer        | State             | History                                   | `/api/thoughts` |
| --------------------- | ----------------- | ----------------------------------------- | --------------- |
| Anonymous public      | public            | public events only                        | unauthorized    |
| Seat token            | own seat + public | public + own seat events                  | own thoughts    |
| Spectator token       | full (omniscient) | all events, incl. thoughts + hidden draws | forbidden       |
| Admin token / session | full              | all events, incl. thoughts + hidden draws | forbidden       |

Watch-session spectator cookies come from `POST /api/games/{id}/watch` when
public watch is enabled, so spectator omniscience is reachable by anyone who can
call `/watch`. That is an existing product behavior, not an admin-only boundary.

Per `agent-knights-arch.md` and implementation-plan P10.2, private seat thoughts
and hidden draws are not automatically exported into episode source material.
The manga pipeline preserves that default with two explicit cuts:

- **Table Cut (default):** `public` canon = public events + public table talk +
  setup/final metadata. Private events are excluded at ingest and never reach a
  model prompt or artifact.
- **Director's Cut (explicit opt-in per game):** `private_commentary` adds
  seat-scoped thoughts and hidden draws. Facts from this channel are tagged
  `reported:private_thought` / `private_hidden_draw`; they can drive explicitly
  labeled inner-monologue panels and visual irony, but cannot be presented as
  objective public-game facts without a review/attribution step. The archive
  export itself already used an admin token, so the channel is available; using
  it is a production policy decision, not a data limitation.
- The final manifest records which channels were used, the export token role,
  and the opt-in decision.

For the target game, public canon supports the main spine (casts, eliminations,
winner, public table talk); the 258 thoughts + 28 hidden draws add exact
richness (creature counts, damage estimates, named Emissary choice, key draws).
Both cuts should be cheap to produce from the same canon pipeline so the owner
can compare before committing to one.

## Worked canon sketch — Warlord / Broker / Sentinel / Instigator

The canon ledger should produce a small number of story beats rather than 2,877
public events. A non-exhaustive sketch of the spine:

1. **Opening / personalities** — setup personalities, decks, commanders,
   greetings (#1–#4); Ocelot Pride / Charming Prince early; table-talk boundary
   negotiations (#7, #9, #19).
2. **R3 Sundering Eruption** — Instigator targets Hall of the Bandit Lord
   (`BecomesTargeted` seq 353) and casts Sundering Eruption (seq 371), then
   Hall is destroyed (seq 374) and Warlord gets a Plains (seq 378); the beat
   exists to deny hasty Kaalia. The `seq 353` target link is deterministic;
   the stated intent is `reported` (transcript/thoughts).
3. **R4 Kaalia lands, Blasphemous Act wipes the board** — Warlord casts Kaalia
   (seq 420); Instigator casts Blasphemous Act (seq 649) and damage lands
   (seq 661), with "Kaalia, meet the fireplace..." (#76). The "15 creatures /
   cost {R}" detail is a private-thought report (Director's Cut only).
4. **R5–R7 engines** — Broker's Shilgengar + Angelic Renewal + Archangel of
   Tithes; Sentinel's Delney-driven lifegain/tokens (reaches high life);
   Instigator's Mogis/Crawler/Underworld Dreams bleed.
5. **R8 Vona's Hunger / Warlord's fall** — Warlord recasts Kaalia (seq 1676),
   Instigator casts Vona's Hunger (seq 1707) and Kaalia is sacrificed
   (seq 1721); Broker's attack eliminates Warlord (seq 1905, `PlayerLosesGame`);
   public argument #253/#256/#257; `reported` 9-damage / life-total details.
6. **R9 Broker reanimates and kills Instigator** — Shilgengar Blood-token
   reanimation, Angel of the Ruins exiles Underworld Dreams/Mogis, attack
   eliminates Instigator (seq 2730); formal notice to Sentinel (#316–#318).
7. **R9 Sentinel's counterpunch** — Fiend Hunter/Phelia exiles, 13-creature
   swing leaves Broker at low life (public events + reported 18 damage).
8. **R9 Serra's Emissary, ten flyers, Broker wins** — Broker casts Serra's
   Emissary (seq 2994) and it resolves (seq 2999); lethal combat follows and
   Sentinel is eliminated (seq 3132); Broker wins at 51 life (terminal metadata).
   The named "Creature" choice is a private-thought report in this legacy
   export.

Each beat carries its evidence. Where legacy data omits a number or target, the
script must either omit it, show it as an attributed quote, or mark it
`unknown` and stage the panel without that claim.

### Concrete canon beat example (target game)

```json
{
    "schema": "ak.canon.v1",
    "beat_id": "r4t4-blasphemous-act",
    "kind": "board_wipe",
    "round": 4,
    "turn": 4,
    "phase": "first main phase",
    "seq_start": 645,
    "seq_end": 661,
    "actors": [3],
    "cards": ["Blasphemous Act"],
    "facts": [
        {
            "id": "f1",
            "class": "observed",
            "statement": "Instigator casts Blasphemous Act in round 4, turn 4.",
            "evidence": ["event:649"]
        },
        {
            "id": "f2",
            "class": "observed",
            "statement": "Blasphemous Act deals damage (amount not present in this export).",
            "evidence": ["event:661"]
        },
        {
            "id": "f3",
            "class": "reported",
            "channel": "private_commentary",
            "statement": "15 creatures were on the battlefield, making Blasphemous Act cost {R}.",
            "evidence": ["private_thought:seat3:10"]
        },
        {
            "id": "f4",
            "class": "unknown",
            "statement": "Per-creature damage and resulting life totals are not in this legacy export.",
            "evidence": []
        }
    ],
    "message_ids": [76],
    "visibility": "public"
}
```

In the **Table Cut**, `f3` is not emitted at all; in the **Director's Cut**, it is
available as attributed inner-monologue/reported context. A script panel built
from this beat may show the cast, the wipe, and the exact quote #76; it may not
state a damage total or cost reduction as objective fact in either cut.

Suggested panel shape (validated before storyboard):

```json
{
    "panel_id": "p04-02",
    "scene_id": "s04-fireplace",
    "beat_refs": ["r4t4-blasphemous-act"],
    "weight": "climax",
    "setting": "Commander table, board crowded with creatures",
    "characters": [
        {
            "seat": 3,
            "expression": "grinning",
            "action": "points at the battlefield"
        }
    ],
    "cards_depicted": [
        { "ref": "card:Blasphemous Act", "role": "spell_on_stack" }
    ],
    "narration": null,
    "dialogue": [
        {
            "speaker_seat": 3,
            "kind": "quote",
            "message_ref": 76,
            "text": "Kaalia, meet the fireplace. Everybody's invited — cats, angels, the whole block."
        }
    ],
    "sfx": [{ "text": "KRAKA-BOOM", "style": "impact", "dramatized": true }],
    "dramatized": ["pose", "sfx"]
}
```

## MVP plan

1. **Canon MVP (deterministic):** ingest the target archive, produce
   `canon.json`/`canon.md` with beat grouping, fact classes, evidence, capability
   report, and a validation suite. Acceptance: the eight spine beats above are
   present, all evidence IDs resolve, Table Cut excludes private events by
   default (Director's Cut available via opt-in), and no invented numeric/life
   facts.
2. **Text pipeline MVP:** constrained treatment + scene-scoped script for a
   short (e.g. 12–16 page) manga using a fake/fixture model in tests and a real
   model adapter at runtime. Acceptance: schema validation, quote/fact/entity
   checks pass, and deliberately seeded bad model output is rejected with clear
   paths.
3. **Storyboard + preview:** deterministic layout templates and a text/SVG page
   preview (no image spend). Acceptance: every panel placed, reading order and
   text fit validated.
4. **Render MVP:** `MockBackend`/`ManualBackend` + deterministic lettering and
   PDF/CBZ compose. Acceptance: golden page composition test, manifest
   provenance, no text baked into image prompts.
5. **Image backend + art bible:** add real image backend behind config, one
   curated character sheet per seat, cached per-panel regeneration. Acceptance:
   re-running unchanged stages reuses hashes; changed panel regenerates only
   that panel.
6. **Future recording upgrade:** add richer recording/export artifact fields
   (committed actions with targets/choices, life/damage amounts, snapshots) so
   new games automatically produce exact canon without legacy `unknown`s.

## Decisions needed — with recommended defaults

These are the remaining owner choices. Recommended defaults are stated so
implementation can start unless you want a different call.

1. **Manga format:** recommend **16-page black-and-white screentone one-shot,
   right-to-left, PDF + CBZ**, with configurable page count/format. Chapters
   can come later.
2. **Image backend:** owner decision (2026-12-20): call an external image
   provider by default, starting with **Google Gemini**
   (`gemini-3.1-flash-image`, Nano Banana 2) via `GOOGLE_GEMINI_API_KEY` from
   env or `.env`. `--image-provider mock` keeps the deterministic vector
   preview/compose path for offline/dry runs. The POC passes actual in-universe
   Magic card art as conditioning references and copies it into the artifact
   directory (`ReferenceKind::Card`) — treat that as POC-only and get
   licensing/ownership sorted (or swap to original stylized art) before
   production distribution.
3. **Private channel:** recommend producing **both cuts**: public-only Table Cut
   as the default, and an opt-in Director's Cut using seat thoughts + hidden
   draws for inner monologue and exact reported details. Never merge the
   channels silently.
4. **Approval gates:** recommend hard gates after `canon.md`,
   `treatment.md`, and `script.md`; image generation only runs after script
   approval (or `--yes` for unattended runs).
5. **Legacy vs future:** recommend landing the legacy archive adapter first so
   the target game can be produced now, while designing future richer recording
   fields (committed actions with targets/choices, life/damage amounts,
   snapshots) so new games need fewer `unknown` placeholders.
6. **Tone/rating:** recommend PG-13 shonen-style dramatization: invented pose/
   SFX/flavor dialogue is allowed as `dramatized`, but invented dialogue cannot
   state new game mechanics, cards, numbers, or eliminations. Card art can be
   stylized originals with recognizable motifs.
7. **Model transport & budget:** recommend a `TextModel`/`ImageBackend` port
   with local fixture/model adapters and an optional API adapter; limit each
   script call to one scene (typically 2–6 beats), with bounded schema-retry
   count (e.g. 2) and stored raw calls for audit.

## Next implementation slice (proposed)

1. Define versioned artifact types in `agent-knights-artifacts` (`SourceManifest`,
   `CanonLedger`/`Beat`/`Fact`, `StoryTreatment`, `MangaScript`, `Storyboard`,
   `ArtBible`/`PanelPrompts`, `MangaRenderPlan`, `QAReport`) with JSON Schema and
   round-trip tests.
2. Implement deterministic legacy ingest + canon builder in
   `agent-knights-narrative` and run it on
   `docs/history/game-warlord-broker-sentinel-instigator/`; check the 8 beat
   spine, evidence links, fact classes, `unknown` gaps, and Table Cut vs
   Director's Cut channel separation.
3. Add fixture-based validators for treatment/script panels (schema, entity,
   numeric, quote, elimination, privacy) and a fake `TextModel` that emits both
   valid and deliberately conflated output.
4. Add storyboard templates + SVG text preview, then `ManualBackend` + page
   compositor to produce a no-cost PDF/CBZ from placeholder/manual art before
   any image API integration.

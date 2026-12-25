# Table-talk voices (TTS narration)

Status: implementation-ready design. B1 is client-only and ready to implement; B2
(server TTS) and B3 (renderer) are scoped behind the same seams.

## Scope decisions

- **TTS narration only.** "Dictation" usually means speech-to-text input; this workstream
  gives each agent voice output. **Speech-to-text input is deferred** and is not part of
  B1/B2/B3; the audio module leaves room for a later capture stack.
- **B1 first (browser Web Speech API, no backend).** It gets per-agent voices into the
  table UI fastest; quality is OS/browser voice and not the final target. B2 replaces the
  playback source behind the same UI controls and falls back to browser voices when the
  server provider is off or unavailable.
- **Voice is a property of the message author, not the viewer:** seats 0..3 get stable
  per-seat voices; admin posts (from the admin table-talk plan, `author_kind = 'admin'`)
  get a dedicated admin voice slot when present. Existing seat-only messages behave
  unchanged.
- **No audio before a user gesture; no old history spoken on page load** (seeded
  greetings included).
- **No third-party/hosted TTS in v1.** Local model or browser only, so table-talk text
  never leaves the box unless a future explicit opt-in provider is configured.
- **Cached server clips are keyed by content + voice, not message id**, so replays and
  rendered episodes reuse them.

## Current state (grounded)

- `GameMessage` (`crates/shared/agent-knights-core/src/messaging.rs`): `message_id`,
  `game_id`, `seat`, `player_name`, `text`, `round`, `turn`, `phase`, `created_at`.
  Messages are public table talk: every viewer role can read them.
- HTTP: `GET /api/games/{game_id}/messages` → `MessagePageDto`
  (`crates/simulator/adapters/agent-knights-wire/src/responses.rs`); live SSE
  `GET /api/games/{game_id}/events` pushes `GameEventUpdate`, whose `messages` field is
  the full `MessagePage` (`client/src/hooks/useGameLive.ts`). `GamePage` keeps
  `live.snapshot.messages.messages`.
- Rendering: `components/MessageList.tsx` is used by `game/StoryPanel.tsx` (desktop
  Talk tab) and `game/GameSheets.tsx` (mobile sheet). `game/GameHeader.tsx` already hosts
  the Thoughts on/off toggle (the pattern to copy for Voice).
- No audio/TTS code exists. `GameMessage` has no author-kind field yet. The client
  `package.json` has no test runner.
- Server config is env-driven (`AK_WEB_*` in `WebConfig::from_env`,
  `crates/simulator/adapters/agent-knights-web/src/server.rs`). Store traits live in
  `crates/shared/agent-knights-core/src/storage.rs` (`MessageStore`), implemented by
  `MemoryStore`/`SqliteStore`/`PostgresStore`; migrations are
  `crates/shared/agent-knights-store/migrations/0001..0004_*.sql` plus the mirrored
  `migrations/postgres/` set.
- `agent-knights-producer` / `agent-knights-renderer` are placeholder facades; the
  FFmpeg backend is the eventual audio/video assembler.

## B1 — browser TTS MVP (client-only)

No server changes, no new network calls; works on the existing `MessagePage` + SSE flow.

### B1.1 Voice profiles — `client/src/audio/voices.ts`

```ts
export interface SeatVoiceProfile {
  voiceURI: string | null // null = let the browser pick a default voice
  lang: string
  pitch: number
  rate: number
}

export function availableVoices(): SpeechSynthesisVoice[]
export function voiceProfileForAuthor(
  author: { seat: number; kind?: 'seat' | 'admin' },
  voices: SpeechSynthesisVoice[],
): SeatVoiceProfile | null
```

Rules (pure functions so they are testable without a browser):

- `availableVoices()` reads `speechSynthesis.getVoices()`, keeps voices whose `lang`
  starts with `en` when any exist (otherwise all), and sorts by `localService`
  (true first), then `lang`, then `name`, then `voiceURI`.
- Author slot: `seat` for seats; a distinct admin slot for admin posts (slot `4` until
  the admin plan defines an author field).
- `voice = voices[slot % voices.length]`, `rate = 1`, and `pitch` from
  `PITCH_LADDER = [0.85, 1.0, 1.15, 1.3]` indexed by `slot % 4`. When there are fewer
  voices than slots, seats share a voice but keep distinct pitch so agents stay
  distinguishable.
- Empty voice list → `null` (caller treats narration as unsupported).
- Listen for `voiceschanged` once (Chrome populates voices asynchronously); recompute
  profiles when it fires, with a 2s timeout before declaring no voices.

### B1.2 Settings & persistence

`localStorage` keys, read once at init inside try/catch (private mode falls back to
defaults):

| key | default | notes |
| --- | --- | --- |
| `ak.voice.enabled` | `false` | master switch (header toggle) |
| `ak.voice.autoplay` | `false` | speak new messages automatically |
| `ak.voice.rate` | `1.0` | clamped 0.5..2.0 |
| `ak.voice.volume` | `1.0` | clamped 0..1 |

Write-through on change. No server-side preference storage.

### B1.3 Narration controller — `client/src/audio/NarrationContext.tsx` (+ pure `client/src/audio/queue.ts`)

`NarrationProvider` wraps the game route in `GamePage`, receives `messages` from
`useGameLive`, and exposes `useNarration()`:

```ts
interface NarrationApi {
  supported: boolean
  enabled: boolean; setEnabled(v: boolean): void
  autoplay: boolean; setAutoplay(v: boolean): void
  rate: number; setRate(v: number): void
  volume: number; setVolume(v: number): void
  speakingMessageId: number | null
  play(message: GameMessage): void // play now / restart
  stop(): void // cancel current + clear queue
}
```

Behaviour:

- **Watermark:** on the first non-empty `messages` snapshot set
  `lastAnnouncedId = max(message_id)` without speaking, so seeded greetings, reconnects
  and page refreshes never replay history. Any message with `message_id > lastAnnouncedId`
  is new. The watermark advances even while muted or disabled.
- **Autoplay gate:** `gestureUnlocked` starts false and flips on the first
  `pointerdown`/`keydown` anywhere in the document (one-shot listener). Autoplay queues a
  new message only when `enabled && autoplay && gestureUnlocked && supported`. Manual
  play works after the click that invoked it (that click also counts as the gesture).
- **Queue (`queue.ts`, pure):** FIFO by ascending `message_id`, deduped by
  `message_id`, capped at `MAX_PENDING = 6` (oldest unspoken dropped when full).
  Only one `SpeechSynthesisUtterance` speaks at a time.
- **Speaking:** build from `voiceProfileForAuthor`, set `text` to a normalized plain
  version (trim, collapse whitespace, truncate at a word boundary to
  `MAX_SPEAK_CHARS = 600`), plus `lang`, `pitch`, `rate`, `volume`. `onend`/`onerror`
  clear the current item and speak the next. Cancel uses a monotonic `generation`
  counter: call `cancel()` and ignore events from stale utterances (Chrome does not
  reliably emit `onend` after `cancel()`).
- **Cleanup:** `useEffect` cleanup on `gameId` change/unmount stops speech and clears
  the queue; `document.visibilitychange` resumes the synth if the browser auto-paused it.
- **No-support path:** `supported = false` when `speechSynthesis` /
  `SpeechSynthesisUtterance` are missing or the voice list stays empty after the 2s
  timeout. Controls are disabled and no audio path is touched.

### B1.4 UI changes

- `components/MessageList.tsx`: add a per-message `ActionIcon` in each row with
  `aria-label` ("Play {player_name}'s message in voice" / "Stop voice for {player_name}"),
  `aria-pressed`, 44×44 target, visible when `supported && enabled`. The playing state
  shows a stop icon and highlights the bubble. Uses `useNarration()` so there is no prop
  drilling through `StoryPanel`/`GameSheets`.
- `game/GameHeader.tsx`: add a "Voice on/off" toggle next to "Thoughts on/off",
  `aria-pressed={enabled}`; alongside it (or in a Mantine `Menu`) an Auto-play switch and
  a rate slider. Disabled with title "Voice narration isn't available in this browser"
  when `!supported`.
- `pages/GamePage.tsx`: wrap page content in `NarrationProvider` with `messages`.
- `styles/app.css`: `.msg-voice-button` / `.msg-speaking` states using existing design
  tokens; respecting reduced motion for any pulse indicator.
- No changes to `api/`, `guards.ts`, SSE or the server.

### B1.5 Files

Add:

- `client/src/audio/voices.ts`
- `client/src/audio/queue.ts`
- `client/src/audio/NarrationContext.tsx`

Modify:

- `client/src/components/MessageList.tsx`
- `client/src/game/GameHeader.tsx`
- `client/src/pages/GamePage.tsx`
- `client/src/styles/app.css`

Tests (add `vitest` as a devDependency and a `test` script; no runner exists today):

- `client/src/audio/voices.test.ts` — deterministic mapping for 4 seats / 5 seats /
  fewer voices than seats; no voices → null; pitch ladder.
- `client/src/audio/queue.test.ts` — FIFO order, dedupe, backlog cap drops the oldest,
  ignores `message_id <= watermark`, restart semantics.

Manual QA matrix (Chrome desktop, Chrome Android/WebView, Firefox, Safari): toggle on →
play a message; autoplay needs the first gesture and never fires on load/reload; rapid
messages queue in order; change rate/volume mid-play; route back/forward stops speech;
keyboard focus reaches every control; missing-voice fallback; no-support fallback
disables controls; seeded greetings are not spoken.

### B1.6 Acceptance criteria

- With narration enabled, each seat's messages are spoken with a distinct, stable
  voice/pitch; admin posts use the admin slot when present.
- No speech before a user gesture; loading/reloading a game never speaks existing
  history.
- Turning Voice off or leaving the game stops speech immediately.
- Unsupported browsers keep the text-only UI and show disabled controls.
- Client builds (`pnpm build`) and lints (`pnpm lint`) in the client directory.

## B2 — server TTS provider (cached audio)

Replaces the playback source when configured; B1 remains the fallback.

### B2.1 Core types — `crates/shared/agent-knights-core/src/tts.rs`

```rust
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceProfile {
    pub provider: String,
    pub voice_id: String,
    pub model: Option<String>,
    pub rate: Option<u32>,  // per-mille, stays Eq/serializable
    pub pitch: Option<i32>,
}

#[derive(Clone, Debug)]
pub struct TtsAudio {
    pub bytes: Vec<u8>,
    pub content_type: &'static str,
    pub cache_key: String,
}

#[derive(Debug)]
pub enum TtsError {
    Unavailable,
    UnsupportedVoice,
    TextTooLong,
    Timeout,
    Failed(String),
}

#[async_trait::async_trait]
pub trait TtsProvider: Send + Sync {
    fn pool(&self) -> &[String]; // voice ids in stable order
    fn profile_for_slot(&self, slot: usize) -> VoiceProfile; // pool[slot % pool.len()]
    async fn synthesize(&self, profile: &VoiceProfile, text: &str) -> Result<TtsAudio, TtsError>;
}
```

- Cache key: `sha256(provider \0 voice_id \0 model \0 rate \0 pitch \0 normalized_text)`
  as hex (reuse the existing `sha2` dependency; normalization = trim, collapse
  whitespace, the same 600-char word-boundary truncation as B1).
- The message author slot is the seat index; the admin slot is `pool.len()` (or a
  configured admin slot). Profiles are derived deterministically from the provider pool
  so web, replay and renderer agree without storing per-game profiles.

### B2.2 Store

- Migration `crates/shared/agent-knights-store/migrations/0005_message_audio.sql`
  (mirrored in `migrations/postgres/0005_message_audio.sql`):
  `message_audio(cache_key TEXT PRIMARY KEY, content_type TEXT NOT NULL, bytes BLOB/BYTEA NOT NULL, created_at ..., last_used_at ...)`.
- New trait `MessageAudioStore` in `crates/shared/agent-knights-core/src/storage.rs`:
  `load_audio(cache_key) -> Option<CachedAudio>` and
  `store_audio(cache_key, content_type, bytes)`. Implement for `MemoryStore` (bounded,
  e.g. 64-entry LRU), `SqliteStore`, `PostgresStore`.
- Keys are content-addressed so identical text in two games shares a row; authorization
  always checks the message first and never trusts the cache key alone.

### B2.3 Provider implementation — new crate `crates/shared/agent-knights-tts`

- `CommandTtsProvider` for local **Piper** (default) or **Kokoro ONNX**: spawn with
  structured args (never a shell string), send text on stdin, read WAV from stdout or a
  temp file, 30s tokio timeout, `spawn_blocking` plus a `Semaphore(1)` concurrency cap
  (2 vCPU / 4 GB droplet). Binary + model paths come from config.
- No hosted provider in v1; the trait is the seam. If one is added later it must be
  explicit opt-in (its own `AK_TTS_PROVIDER` value), documented in the README with its
  privacy/cost note.
- Provider errors map to a generic 503/502 body; stderr, paths and keys never leave the
  server and are never logged verbatim.

### B2.4 Web endpoint & config

- Config in `WebConfig::from_env` (same pattern as `AK_WEB_*`):
  `AK_TTS_ENABLED` (default false), `AK_TTS_PROVIDER` (`piper` | `kokoro` | `off`),
  `AK_TTS_PROGRAM`, `AK_TTS_MODEL`, `AK_TTS_VOICES` (comma-separated voice ids in seat
  order), `AK_TTS_ADMIN_VOICE`, `AK_TTS_MAX_CHARS` (default 600),
  `AK_TTS_TIMEOUT_MS` (default 30000), `AK_TTS_CACHE` (default on).
- Route: `GET /api/games/{game_id}/messages/{message_id}/audio`
  1. Resolve the viewer exactly like `get_messages` (`resolve_viewer_token`; same
     cookie/query/header precedence). Same message read visibility as text — no widening.
  2. Look up the message (new `viewer.message(id)` over in-memory + persisted messages);
     404 when absent or unreadable.
  3. 503 `{"error":"tts_unavailable"}` when TTS is off/unavailable — before any cache
     access.
  4. Build the author's profile and cache key; on a cache hit return the bytes.
  5. On a miss: coalesce concurrent identical keys (in-flight map), synthesize, store,
     return.
  6. Response: `Content-Type` from the clip (`audio/wav`), `ETag: "<cache_key>"`,
     `Cache-Control: private, max-age=86400`, `X-Content-Type-Options: nosniff`; `304`
     on matching `If-None-Match`; never echo tokens or raw provider errors. Only stored
     message text is ever synthesized (no arbitrary text input).
- Capability in the DTO: add `tts: { enabled: bool }` to `MessagePageDto` (wire DTO +
  `client/src/api/types.ts` + `api/guards.ts`) so the client picks server clips vs
  browser voices without probing. Existing message-page shape tests must be updated.
- Client B2: when `tts.enabled`, `play(message)` uses
  `new Audio(apiUrl('games/{gameId}/messages/{id}/audio'))` (same-origin cookies); queue,
  gesture unlock and watermark rules from B1 are unchanged; on playback error fall back to
  browser speech. Autoplay still requires the gesture unlock.

### B2.5 Tests (Rust)

- `crates/simulator/adapters/agent-knights-web/tests/p9_web.rs`: 200 with ETag and
  content type; 304; 404 for unknown message; 503 when disabled; same access for
  public/seat/spectator/admin viewers and never for a wrong game id; provider mock called
  once across cache hits; once across concurrent duplicate requests; text truncated at a
  word boundary; no cache read before message authorization; responses contain no tokens,
  paths or raw provider errors.
- `crates/shared/agent-knights-store/tests/p5_store.rs`: `MessageAudioStore` round-trip
  in memory/SQLite/Postgres, migration presence/idempotency, cache-key determinism (same
  text + voice → same key; changing voice/model/rate/pitch/text changes it).
- `agent-knights-core` unit tests: `profile_for_slot` with 3 voices / 4 seats / admin
  slot; cache-key normalization (whitespace/truncation).
- Manual: with a local Piper/Kokoro model on the droplet, table talk plays from the
  server; turning the provider off falls back to browser voices.

### B2.6 Acceptance criteria

- `AK_TTS_ENABLED=false` (default) leaves B1 behavior unchanged.
- With TTS enabled, the same message plays the same cached clip across reloads; the
  second request for the same text + voice hits cache without spawning the model.
- No new public surface beyond the audio route and the `tts` capability flag; message
  visibility is unchanged; no token or provider detail leaks.

## B3 — renderer / episode audio (later)

- The producer timeline compiler emits per-message audio cues
  `{ message_id, start_ms, duration_ms, profile }`; the renderer resolves each cue via
  `TtsProvider` + `MessageAudioStore` (same cache key), writes WAVs, and
  `agent-knights-ffmpeg` lays them onto the episode timeline (no-op when TTS is
  unconfigured). No B3 work before B2 ships.

## Proposed PRs

1. **B1 — browser voices MVP** (client only, files above, vitest + manual QA). Ready to
   implement now.
2. **B2 — server TTS**: core types + store migration + command provider crate + audio
   route + `tts` capability + client switchover (falls back to B1).
3. **B3 — renderer audio artifacts** (after B2).

## Open questions for the human

- Confirm **speech-to-text input is deferred** (this plan is TTS output only). Say if
  voice input should be its own workstream.
- Is **browser-voice quality acceptable for B1**, or should we go straight to the server
  provider?
- If B2: is a **local Piper/Kokoro model** acceptable on the 2 vCPU / 4 GB droplet
  (CPU synth latency), or do you want hosted TTS later (cost/privacy tradeoff)?
- Admin voice: speak admin posts with a dedicated voice (default) or an opt-out toggle?

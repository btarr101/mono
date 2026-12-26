# Table-talk voices: TTS adapters, cache, and playback

Status: implemented on the stacked PR (`feat/tts-adapters`) on top of the
table-talk voices plan (`docs/history/table-talk-admin-voices-and-action-log.md`).

## What this settles

- **Adapter-based synthesis.** `crates/simulator/adapters/agent-knights-web/src/tts/`
  owns a `TtsAdapter` trait (`name`, `content_type`, `profile_for_slot`,
  `synthesize`) and a closed `TtsAdapterKind` selected by `AGENT_KNIGHTS_TTS_ADAPTER`:
  `openai` (`gpt-4o-mini-tts`, supports delivery `instructions`) and `elevenlabs`
  (`eleven_v4`, voice settings only). Adding a provider = new adapter module +
  one enum variant; the cache, route, and client stay untouched.
- **Instructions, never text edits.** `TtsRequest` carries `{ profile, text,
  instructions, speed }`. `instructions` defaults to a wildly animated,
  scenery-chewing direction (`AGENT_KNIGHTS_TTS_INSTRUCTIONS` overrides or `off` clears);
  speed defaults to 1.6× (`AGENT_KNIGHTS_TTS_SPEED`, 0.25–4.0). The message text itself is
  normalized (whitespace collapse, 600-char word-boundary cut) but never
  reworded or re-punctuated.
- **Cache is content-addressed and expiring.** `MessageAudioStore` (memory,
  SQLite, Postgres; migration 0005) stores clips keyed by
  `sha256(adapter, voice_id, model, instructions, speed, normalized_text)`.
  TTL defaults to 10 minutes (`AGENT_KNIGHTS_TTS_CACHE_TTL_MINUTES`, `0` = forever):
  expired clips are re-synthesized cold and overwrite the row. Concurrent misses
  for the same key are coalesced. Store failures degrade to a warning.
- **Route.** `GET /api/games/{game_id}/messages/{message_id}/audio` uses the
  same viewer/message visibility as the message page, serves `audio/mpeg` with
  ETag/304 and private cache headers, maps provider rate limits to 429 and
  failures to 503 without leaking provider detail. Message pages and SSE
  payloads include `tts_enabled`.
- **Browser Web Speech removed.** The client only plays server clips through a
  single-channel FIFO queue (`NarrationProvider`): one clip at a time so seats
  never talk over each other, manual play interrupts + clears the queue,
  autoplay is a persisted toggle (default on) gated on first user gesture, and
  existing history is never spoken on load. Without a configured adapter the
  Voice controls are hidden.
- **No stale pop-ups.** `useTimedBubbles` primes its per-seat baseline the
  first time a live feed (or the Thoughts toggle) is enabled, so the most recent
  existing thoughts/messages do not pop on page open — only items arriving
  afterwards do.

## Rejected / deferred

- Hosted voice cloning of real public figures (consent/deepfake concerns) and
  small CPU narrators (Piper/Kokoro — not enough emotion for character play).
- Per-seat `voice` / `persona` overrides stored on game setup/metadata: the
  current adapter maps seats to `AGENT_KNIGHTS_TTS_VOICES` in order; a per-seat voice +
  instructions field is the natural follow-up once games want mixed casts.
- Renderer audio artifacts (B3).

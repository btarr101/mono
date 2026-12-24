# Table-talk voices (TTS narration)

Status: draft plan (no implementation yet). Part of the table-talk follow-up workstreams.

## Problem and interpretation

The request was "Dictation for the table talk — giving each of the agents voices (how
good could we get this — screen reader probably isn't enough)". "Dictation" usually
means speech-to-text input, while "giving each agent voices" is text-to-speech output.
**Open question for the human: is speech-to-text input also in scope, or explicitly
deferred?** This plan covers TTS narration of table-talk messages with a distinct
voice per agent/seat; voice input can reuse the same audio stack later.

## Current state

- No audio/TTS code exists in the workspace. `MessageList`/bubbles are text-only.
- Table-talk messages arrive live over SSE (`useGameLive`) and are persisted in the
  message store.
- `agent-knights-producer`/`agent-knights-renderer` are placeholders that expect
  timeline/audio artifacts; the FFmpeg backend is for final audio/video assembly.

## Options

| Option | Quality | Consistency | Cost / ops | Reusable by renderer? |
| --- | --- | --- | --- | --- |
| Browser Web Speech API (`speechSynthesis`) | OS/browser voice quality ("screen reader-ish" on many setups), no SSML | Varies by OS/browser; voices may be missing | Zero backend, free | No |
| Server local TTS (Kokoro ONNX / Piper) | Good with a tuned model; consistent | Deterministic voice ids | Model weight + CPU on the 2 vCPU/4 GB droplet; cache clips | Yes |
| Hosted TTS (ElevenLabs/OpenAI/etc.) | Best voices/voice design | Provider-defined | API key, per-character cost, network latency, third-party data sharing | Yes, with caching |

## Proposed architecture

- **Voice profiles**: deterministic default mapping from seat index/player name to a
  voice profile `(provider, voice_id, model, rate, pitch)`; optionally overridable in
  game setup or server config; a distinct admin profile. Keep profiles as data so the
  renderer can reuse them.
- **B1 browser MVP**: `speechSynthesis` mapping with a deterministic fallback when the
  OS/browser exposes fewer/different voices (stable seat->voice assignment over the
  available list) and an explicit no-voice/no-support path that hides or disables
  playback controls. Web Speech gotcha: `speechSynthesis.getVoices()` is async and
  often returns an empty list until `voiceschanged` fires — listen/re-resolve voices
  before mapping, and use a stable ordering (e.g. sorted by `voiceURI`/name/lang) for
  the fallback assignment so the same seat maps to the same voice across loads.
  Per-message play button, auto-play toggle for new messages, mute/rate; unlock audio
  on first user gesture; skip old history on load; cancel on route change; no autoplay
  on initial page load.
- **B2 server TTS provider**: provider trait; synthesize on demand and cache by
  provider + voice profile (voice id, model, rate/pitch) + normalized text hash in the
  store/artifact layer. Web endpoint
  `GET /api/games/{id}/messages/{message_id}/audio` (or synthesize POST) with the same
  message read visibility as the text (no widening), bounded text, never echoing
  tokens. Hosted providers introduce third-party data sharing/privacy and
  per-character cost, so they stay optional behind the trait.
- **B3 renderer**: reuse the same voice profiles and cached audio clips when producing
  episode audio.

## Proposed PRs

1. **B1** — Browser voices MVP: voice mapping, play buttons, autoplay/mute controls,
   new-message queue (client-only, no backend).
2. **B2** — Server TTS provider: config-gated provider (Kokoro/Piper local first or
   hosted optional), cached audio endpoint, game voice profiles, B1 control
   integration.
3. **B3** — Renderer audio artifacts (later).

## Testing / verification

- Manual browser QA: play/pause per message, autoplay gesture requirement, queue
  ordering under rapid messages, mute/rate persistence, missing-voice fallback,
  no-Web-Speech fallback, route-change cancellation.
- B2: Rust route auth/visibility (matches message read auth), cache hit/miss key
  determinism, text bound/leak checks; endpoint never returns tokens.

## Decisions needed

- Is browser-voice quality acceptable for B1, or should we go straight to a server TTS
  provider (B2)?
- If server TTS: local model (Kokoro/Piper) vs hosted provider; any budget/privacy
  constraints on hosted TTS?
- Is speech-to-text input in scope or deferred?

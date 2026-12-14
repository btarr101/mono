---
name: comment-voice
description: Use when writing or editing code comments. Covers this repository's informal, human comment voice, including irreverent or profane humor, while keeping the technical explanation accurate.
---

# Comment Voice

Comments in this repo should sound like a person wrote them for the next person, not like a
release note. Keep the voice informal, direct, and occasionally irreverent. Profanity is allowed
when it fits the moment. The project owner explicitly prefers this over sanitized, corporate
comments.

## Rules

- Comments explain _why_, never _what_. Good code names and structures itself so the reader already
  knows what it does. If a comment just restates the code or names a field, delete it — it's noise
  that makes the code longer for nothing. Only write a comment when there's a non-obvious reason,
  constraint, or gotcha to record.
- Public API and engine/engine-state items are the exception: keep their doc comments even when they
  mostly summarize what the item is — those are the contract, and a different beast from internal
  code. Apply the why-only rule to private/internal code.
- For internal code, if a comment exists only to explain a vaguely-named function or field, rename
  it and drop the comment. Don't use comments to compensate for a bad name.
- Explain the _why_: constraints, history, tradeoffs, and the thing that will bite the next
  reader. The non-obvious part is the reason the comment exists.
- Informal, angry, or profane comments are welcome when they fit. Don't force them into every
  comment; a calm comment is also fine.
- Keep the technical claim accurate. A joke must not replace the explanation. "This is a hack
  because wgpu requires the copy size to be aligned" is good; a bare "fucking hell" is not.
- Profanity is fine; cruelty is not. No slurs, no comments that target or mock contributors, and
  no comments that would make someone feel unsafe reviewing the code.
- Keep it short. One or two lines beats a paragraph.
- The existing comments in `libs/clockwork/src/graphics/context/buffer.rs` (the alignment-padding
  note) and `apps/grappl/src/grappl_application/util/letterbox.rs` (the conversion rant) are
  examples of the intended tone: the technical point is there, and it sounds human.

## When editing existing comments

- Do not sanitize profanity or rough edges unless asked.
- Do fix comments that are now technically wrong (for example, a comment that claims a glyph is
  reusing triangle arrows when the code uses a stop square).
- If you remove a joke, replace it with the missing technical explanation.

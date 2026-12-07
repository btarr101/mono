---
name: simple-first
description: For quick implementation requests in existing code, prefer the smallest direct change that satisfies the request without extra abstractions or defensive additions unless explicitly requested.
---

# Simple First

Use this skill when the user asks for a quick, straightforward code change and signals they want minimalism.

## Rules

1. Implement the smallest possible change that solves exactly what was asked.
2. Do not add extra APIs, optional features, validation, assertions, abstractions, or refactors unless requested.
3. Reuse existing fields/dependencies already present in the type/module before adding new parameters.
4. Keep public method signatures short and ergonomic.
5. If there are multiple valid options, choose the one with the fewest moving parts.
6. Preserve current behavior outside the requested change scope.
7. Keep explanations brief and direct.

## Output style

- Apply the patch.
- Report changed file(s).
- Report validation run (if any).
- No extra design discussion unless asked.

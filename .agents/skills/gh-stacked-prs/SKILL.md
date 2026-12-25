---
name: gh-stacked-prs
description: Use when the user asks to create, convert, link, rebase, sync, merge, or verify a real GitHub stacked PR using the official gh-stack extension. Covers branch ordering, PR base chaining, remote stack creation, and local stack tracking.
---

# GitHub Stacked PRs

Use the official `gh-stack` extension for real GitHub stacked PRs. A stack is a
GitHub-native object (visible at `https://github.com/<owner>/<repo>/stack/<n>`),
not just a PR whose base branch is another feature branch.

## Setup

- Check: `gh extension list`
- Install if missing: `gh extension install github/gh-stack`
- Extension docs: https://gh.io/stacks

## Create or link a stack

Order arguments bottom to top: the bottom PR targets the trunk (usually `main`),
and each higher PR targets the branch below it.

- Existing PRs or branches: `gh stack link <bottom> <next> ...`
  - Accepts PR numbers, PR URLs, or branch names.
  - Branch arguments are pushed atomically; existing open PRs are reused and
    branches without PRs get new ones chained to the right base.
  - Example: `gh stack link 134 135` creates a stack with #134 on `main` and
    #135 on #134's branch.
- New stack from branches:
  - `gh stack init <branch1> <branch2> ...` adopts/creates branches and tracks
    them locally.
  - `gh stack submit --auto` pushes branches, creates/updates PRs, and creates
    the GitHub stack. Use interactive `gh stack submit` (or `--open`) when PR
    titles/descriptions need review; `--auto` creates new PRs as drafts.
- If you already opened a PR with `gh pr create`, do not stop at
  `gh pr edit --base`; run `gh stack link` so GitHub records the stack metadata.

## Import local tracking and verify

`gh stack link` creates the remote stack but does not track it locally.

```bash
gh stack checkout <stack-number-or-pr-number>
gh stack view --json
```

`gh stack view --json` should show the expected `trunk`, branches in order, and
each branch's PR with the correct parent base.

## Maintain

- Push new commits on the current branch: `git push` or `gh stack push`.
- Sync/import remote stack changes and cascade rebase: `gh stack sync`.
- Rebase stack branches after trunk/parent changes: `gh stack rebase`; resolve
  conflicts with `gh stack rebase --continue` or `--abort`.
- Merge the whole stack atomically: `gh stack merge` (or `gh stack merge <n>`).
- Avoid manually changing base branches or rebasing after linking; prefer
  `gh stack` commands so the remote stack object stays consistent.

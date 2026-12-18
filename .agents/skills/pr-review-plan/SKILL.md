---
name: pr-review-plan
description: Use when given a GitHub PR link or number and asked to turn review comments into an implementation plan. Fetches PR review threads with gh, reads the relevant code on the PR branch, and writes a temporary markdown plan without modifying code or committing/pushing.
---

# PR review comment → plan markdown

When the user gives a GitHub PR URL or number and asks how to address review
comments, produce a planning markdown file. Do **not** modify source code,
commit, or push unless the user explicitly asks after seeing the plan.

## 1. Resolve the PR and target repository

- Parse `<owner>/<repo>` and `<number>` from the URL. If only a number is given,
  resolve the repo from `git remote -v` (or `gh repo view --json nameWithOwner`).
- If the PR belongs to a submodule/other checkout (e.g. `mono-private` while the
  workspace root is `mono`), locate the matching local checkout using
  `git remote -v` / `git submodule status`, and write the temp file there.
- The local checkout may be on a different branch. Inspect the PR head safely
  with `git show <headRef>:<path>` rather than switching branches.

## 2. Fetch comments

Fetch all review comments, and separate threads that are resolved/outdated from
active ones. Use `gh api` with literal values:

```sh
gh api repos/<owner>/<repo>/pulls/<number>/comments --paginate \
  --jq '.[] | {id, path, line, original_line, body, user: .user.login, diff_hunk}'
gh api repos/<owner>/<repo>/pulls/<number>/reviews --paginate
gh pr view <number> --repo <owner>/<repo> --json title,body,comments,reviews
```

For resolution state, use GraphQL `reviewThreads { nodes { isResolved isOutdated
path comments { nodes { databaseId body line originalLine author { login } } } }
}` and skip resolved/outdated threads unless they add context.

Handle comment chains carefully: multiple comments at the same location often
supersede each other. The **last** comment in the chain is the requirement;
summarize the progression if useful (e.g. “initially asked to remove; final
comment says keep and mark temporary”).

## 3. Read the code the comments point at

For each active comment, read the relevant file(s) on the PR head (`git show
<headRef>:<path>`) and any related definitions/call sites needed to judge the
change. Check both the PR base and the next PR in a stack if the change
propagates.

## 4. Write the temporary markdown

Default path: `<repo-root>/pr-<number>-review-plan.md` (or the exact path the
user names). Make clear in the reply that this file is untracked/temporary and
has not been committed.

Use this structure:

```markdown
# PR #<n> review-comment plan

PR: <url>
Branch: `<head>`

Planning only — no code changes committed yet.

## Comment summary

| Comment | Location | Review note | Planned response |
| --- | --- | --- | --- |
| [#1](<comment URL>) | `path:line` | short quote | one-line plan |

## Detailed plan

### 1. <comment topic>
- What currently exists and why the comment applies.
- Exact intended change (with snippets when helpful).
- Any constraint/tradeoff the reviewer should know.

## Open questions
- Only decisions that genuinely need the user's input.

## Validation after implementation
- Concrete `cargo check` / test commands and any restack/follow-up PR work.
```

Guidelines for the plan:

- Answer “is X needed?” questions with evidence from the code (call sites, type
  requirements, existing accessors) and either a concrete removal proposal or a
  short justification for keeping it.
- Call out derive-vs-manual-impl limitations explicitly (e.g. deriving `Debug`
  requires the inner type to implement `Debug`).
- Plan changes that affect a stacked PR as part of the same section.
- Include validation commands appropriate to the changed area, but don’t run
  destructive commands or push.

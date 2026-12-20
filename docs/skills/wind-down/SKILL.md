---
name: wind-down
description: Inspect root's live session and the project, then write a tailored wind-down message and send it directly to root's thread with T3 Code tools.
disable-model-invocation: true
---

# Write a wind-down message for root

Inspect root's session and `/home/fetch/projects/openttd-rust`, then send root a tailored message via `t3_thread_send`. Stay read-only apart from that send.

Input: $ARGUMENTS (trigger or scope; explicit scope changes action allowance, not merge checks or automatic rollback). Flag mismatched PR names/numbers with likely matches. Read `AGENTS.md` and `docs/roadmap.md` first.

Attribution: `Agent: /root/wind-down` per [AGENTS.md](../../../AGENTS.md#every-agent).

## 1. Read root's live session

- T3 Code: `t3_thread_list` (`includeSubagents: true`); root is newest top-level `start-development` thread, subagents share `parentThreadId`. Read with `t3_thread_read`.
- Outside T3 Code: `python3 docs/skills/steer/transcript.py` (`--codex`).
- Record each running subagent's step, dirty files and active edit/review.

## 2. Survey

- `git fetch`, `gh run list --branch rust-migration` (red/running).
- `git worktree list` (dirty, unpushed, merged).
- Open PRs: head, checks, latest review/reviewed head, head's `native` run ([checks](../../workflow.md#checks)), merge-queue status and status comment (`Full validation` on a PR is not a run — [merge queue](../../ci.md#merge-queue)).
- Map running cmake/ninja/cargo/openttd/`tools/*.py` jobs to worktrees.

## 3. Classify in-flight work

Assign each item: **leave queued**, **finish current action**, **hand off** (next action), **recover** ([automatic rollback](../../root-workflow.md#automatic-rollback-and-wind-down) target), or **leave alone** (paused/idle PRs). Cancel clean, pushed workers and note heads.

## 4. Write the message

One ASCII code block in three parts:

1. Open with "The user asks you to wind down" (now/on trigger), explicit scope, and attribution.
2. Quote verbatim from base after `git fetch`:

   ```sh
   git show origin/rust-migration:docs/root-workflow.md | perl -00 -ne \
     'if (/^## Automatic rollback and wind-down/) { $f = 1; next } $f = 0 if /^## /; print if $f'
   ```

   Confirm it includes rollback rules, wind-down rules and `### Rollback procedure`; else quote defining blocks. Wrap between `--- docs/root-workflow.md at <short SHA>: Automatic rollback and wind-down ---` and `--- end ---`.
3. 1–2 lines per item (applying, not repeating, the rules):
   - current actions/handoffs; upcoming items as "do not start it; stop it if already started";
   - merge-queue PRs (or none) and rollback target;
   - one docs-only roadmap commit: update "Where the fork stands" (no merge list); replace checkpoint with status table under "Paused at the user's request" naming no issue (`issues.py` flags "paused" lines as exclusions) — draft, head, next action, running jobs/CI; keep other sections;
   - final report of merges/rollbacks, available metrics, remaining work/next actions and CI state (pending/unknown), launching no new measurements.

## 5. Send

1. Reread root's latest items; adjust for new activity.
2. If user asked to review first, show and wait. Else `t3_thread_send` without fence (`threadId`, `mode: "auto"`, stable `clientRequestId` e.g. `wind-down-YYYYMMDD-HHMM`). On failure/ambiguity, print message to paste.
3. Reply with sent message (code block), `[title](t3-thread://v1/<threadId>)`, delivery status, check time and tweaks to consider. Corrections use a new `clientRequestId`.

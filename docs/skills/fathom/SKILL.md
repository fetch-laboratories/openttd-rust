---
name: fathom
description: Use when a failure, stall or rework in running the OpenTTD-Rust migration recurs or survives a correction. Finds its cause, proves a fix and lands it.
---

# Fathom one problem

Find the cause of one migration-process problem, fix it there and prove it. One problem a run.

Problem: $ARGUMENTS (Codex: text with `$fathom`), a case issue or description. If holding other work (root, steering, navigation), write step 1, launch [fathom](../../team.md#spawning) and resume. Other agents report to root.

Attribution: `Agent: /fathom-<case issue>` per [AGENTS.md](../../../AGENTS.md#every-agent).

Work in `.local/worktrees/`; no wall-clock timings during another build. Never wake an idle root; send the commit (`t3_thread_send`, mode `queue`) only if `t3_thread_list` shows root running and a pushed rule affects its in-flight work.

## 1. Write the case

Open an issue and add it to #1067's checklist:

- **Problem** (countable): what happens, to which agent/tool/rule/PR.
- **Cost** over a window (hours, runs, changed lines) + counting command/query.
- **Tried**: prior corrections (commits/issues).
- **Must hold**: `may change: user` ADRs and user instructions bounding the fix.

A case stands if it recurs (or costs more once than its fix), still occurs recently, and isn't covered by an open issue/tool (unused existing tool = discovery problem). Close others with that verdict.

Done when a reader can recount the problem from the issue.

## 2. Find the cause

- **All instances** + nearby non-occurrences: `gh pr view`, `git log`, `python3 tools/retrospective.py stocktake|found-by`, `python3 tools/ci.py failures`, reviews. Delegate pattern counts to scripts/routine subagents, open reading to stronger ones; verify what you act on.
- **Source**: prompt/docs read in order, rule text, tool/CI code and logs, or selection rule/figures.
- **History**: why the rule existed (`git log -S`, ADRs, introducing commit) and why prior fixes missed.
- **Claim**: mechanism (what, given what, produces it) and evidence ruling out alternatives.

Session text is private: quote only session IDs and counts; keep digests/excerpts out of Git, issues, fixtures and CI artifacts.

Done when the cause separates failing from passing instances with all counted.

## 3. Fix it at the cause

- Fix the class, not the instance.
- Prefer: remove/relax the rule; have a tool do/refuse/show it; give agents a way to do what's asked; add a rule.
- Adding a brief task must drop/replace another (constant review time). Gates name miss actions: fix round, not deferral.
- Escalate `may change: user` ADRs or paid CI increases to the user with evidence, cost and recommendation ([ADRs](../../adr/README.md#changing-a-decision)); fix what fits meanwhile.

## 4. Prove it

- Write cases (including held-out), expected outcomes and pass bar before running.
- Re-run the changed agent/tool/check with production model/settings, or recompute from history. Check thresholds vs. noise, fix cost, and that prior passes still pass.
- Repeat noisy runs until difference exceeds variation (state run count). Size proof below one stocktake interval's problem cost (or justify).
- Miss -> report and return to step 2. Un-runnable -> state why and land provisional on step 5's number.

## 5. Land it and name the number

- Docs/briefs: [docs-only](../../workflow.md#change-types) commit on `rust-migration`. Tool/CI: own PR ([PR lifecycle](../../workflow.md#pr-lifecycle), outside [slots](../../team.md#slots)). Game code: issue for root.
- User-invoked [skills](../../team.md#skills): send proposed edit + proof to the user.
- Rules live once in owning doc ([routing](../../../AGENTS.md#routing)); real decisions in ADRs.
- Leave case open with one comment: cause, proof figures, commit/PR, and **number to watch** (command, current value, failure value). Steering checks next review.
- Thread report: cause first, proof, change, number.

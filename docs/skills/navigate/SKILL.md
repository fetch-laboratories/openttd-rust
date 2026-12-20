---
name: navigate
description: "Macro review of the OpenTTD-Rust migration: judges the goal, phases, rules, metrics and skills against the project's destination and resets the course. Run before /steer."
disable-model-invocation: true
---

# Navigate the OpenTTD-Rust migration

Judge the course against this fixed destination:

OpenTTD as a Rust program: every original C++ line retired, the game behaving as the original does, and root's agents getting there on their own.

Everything else (`AGENTS.md`'s goal included) is reviewable. Work at area/phase/kLoC/week scale; leave transcripts, PRs, CI and single ports to `/steer`. Judge yourself (a subagent may count). Act without waiting on the user except `may change: user` ADRs ([ADRs](../../adr/README.md#changing-a-decision)).

Attribution: `Agent: /root/navigation` per [AGENTS.md](../../../AGENTS.md#every-agent).

## 1. Fix the position

- Count original C++ retired vs. compiled (no comments/blank/preprocessor) fork-wide and by area: simulation logic, simulation storage (classes, pools, map accessors), save/load, script API, network, NewGRF, support, GUI/drawing, platform, vendored. Use `python3 tools/port-metrics.py --whole-fork`; count the rest.
- State source/target scope; count omitted tooling/generated C++ separately from reference-only oracle support. Recount past endpoints with the same metric (`--head`), separating inventory fixes from retirement.
- Measure retired lines/running hour ([cadences](../../root-workflow.md#cadences)) over history and recent steering periods (`git log --format='%h %ad %s' | grep -i 'Doc: .*Steer'`). Flag periods spanning the `2026-11-23` [hardware](../../rust-migration.md#hardware) upgrade.
- Prior navigation: [docs/history/navigation.md](../../history/navigation.md) (`git log --format='%h %ad %s' | grep 'Doc: Navigate'`).

Done when one table shows done/remaining per area and rate, with deltas.

## 2. Read the course

Read as a newcomer knowing only destination and position: `AGENTS.md`, routed docs, `docs/adr/`, `docs/design/`, `.github/PULL_REQUEST_TEMPLATE.md` and `docs/skills/*`.

## 3. Judge the course

- **Goal**: `AGENTS.md` and restatements in roadmap, skills and briefs.
- **Plan**: C++ left after planned items/phases; trigger before work runs dry.
- **Rules**: exclusions/rules retaining C++, misdirecting selection or replacing judgment.
- **Metrics**: whether every tracked figure measures distance.
- **Rate**: shifts/causes from merged PRs (not candidates); judge cleanup on its own pace.
- **Autonomy**: waits, parked work and decisions the destination answers.
- **Steering and fathoms**: whether steering and closed [fathom](../fathom/SKILL.md) numbers held; recurring problems; open #1067 cases by cost.

Done when every part has a verdict and failures cite `file:line`.

## 4. Reset the course

- Fix at source (`AGENTS.md`, [goal and phases](../../planning.md#goal-and-phases), roadmap "Phases", owning docs, skills); rewrite/remove rather than adding counter-rules. Real decisions go in ADRs ([ADRs](../../adr/README.md)).
- Send inconclusive failures to steering or [fathom](../../team.md#spawning) (history + settling test). Tool/metric changes: issue atop the work order.
- Prepend delta, rate history, 7-part verdict and steering handoff to [docs/history/navigation.md](../../history/navigation.md). Keep roadmap "Phases" lean: census table, phase-order table, root's first actions.
- One docs-only commit (`Doc: Navigate toward <correction> [skip ci]` or `Doc: Navigate, course holds [skip ci]`); push.

## 5. Report

Position table, verdict, changes, issue links and commit hash concisely.

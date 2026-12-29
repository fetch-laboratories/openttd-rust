---
name: steer
description: Steering review of root's autonomous migration work since the last steering commit; surveys, ranks problems by cost, corrects course, opens fathom cases, and can restart root.
disable-model-invocation: true
---

# Steer the OpenTTD-Rust migration

Review root's work since the last steering commit; fix roadmap order, issues and PR comments. Causal diagnosis goes to [fathom](../fathom/SKILL.md), code to root's PRs. Stay within [navigate](../navigate/SKILL.md)'s goal and "Phases".

Focus: $ARGUMENTS (Codex: text with `$steer`). Answer focused questions first, to cause. A focus sets what comes first, never what is left out: steps 1 to 5 then run in full, and an earlier review the same day does not stand in for them. Before calling the review finished, check each numbered item below; the report names every one not done.

Attribution: `Agent: /root/steering` per [AGENTS.md](../../../AGENTS.md#every-agent).

## While root runs

Edit only in `.local/worktrees/` via `git -C`; no wall-clock timings while root builds.

- Start: `t3_thread_send` root (mode `steer`): steering underway; keep in-flight work; hold orchestration skills, ADRs, work order and "Latest steering actions".
- Before step 4: ask root to push pending docs, hold docs pushes, and reply with its last docs commit; edit on that tip.
- After pushing: send commit hash to fetch/apply; skip step 6.

## 1. Load the last steering

1. Read the latest [docs/history/steering.md](../../history/steering.md) entry (`git log --format='%h %ad %s' --date=short | grep -i 'Doc: .*Steer'`) and roadmap "Latest steering actions".
2. Read root's sessions since then (`/start-development` or `$start-development`): `python3 docs/skills/steer/transcript.py` (`--codex`, `<id>`, `--tools`). Note user messages and endings.
3. Read `AGENTS.md`, routed docs, `docs/adr/`, `docs/design/` and `.github/PULL_REQUEST_TEMPLATE.md`. Prior user messages (wind-downs included) bind only their session; verify premises against code.

Done when every standing correction and tracking issue/ADR is listed.

## 2. Survey

1. `git fetch`; inspect `git log`, `git diff <steer>..origin/rust-migration -- AGENTS.md docs/ .github/` and the roadmap.
2. Check `gh run list --branch rust-migration`, cancelled runs, open PRs (checks, reviews) and open issues.
3. `python3 tools/port-metrics.py --whole-fork` (fork C++ fall; retired original C++ = ports' share, [cost](../../planning.md#cost-decisions)) and `python3 tools/code-standards-inventory.py`.
4. Check `git worktree list`, disk use and `python3 docs/skills/steer/issues.py` (unplaced issues; exclusions without return condition).
5. Post a brief status line and continue.
6. Judge standing corrections (last 2 reviews) and non-steering rule edits (applied/slipped/reinterpreted/harmful, cost vs. catch, recurrence). For each rule loosened or deleted, find the user's words or the measurement behind it, and check that a deleted decision still stands in a current doc.
7. Check #1067: run each landed fix's command; close if held, send back with figures if failed.
8. Trace problems to rule, roadmap or user message; route harmful `may change: user` ADRs to user ([ADRs](../../adr/README.md#changing-a-decision)).

Watch for:
- **Wheel-spinning**: process outgrowing retired logic.
- **Sediment**: roadmap/docs becoming logs.
- **Slippage**: corrections pushed behind other work.
- **Template drift**: one boundary pattern spreading.
- **WIP creep**: stacked/conflicting branches churning.
- **Finite prompts**: root stopping after listed work.
- **Artificial hurdles**: gates/deferrals not catching defects.
- **Shell workarounds**: `cd <wt> &&`, manual worktrees, `sleep`, polling, env prefixes.
- **Running dry**: shrinking items while an area lacks queued work.
- **Debt recurrence**: missing original types/constants/comments/arg structs or rising stream inventories (step 4 case).
- **Test rot & lying checks**: a scenario that adds nothing, a promise that a world no longer keeps for a good reason, skipped checks, an unjustified budget raise (legitimate Phase 5 window-coverage budget updates are not test rot), new evidence of a lower kind than [porting's order](../../porting.md#evidence) allows.

Done when every standing correction and landed fix has a verdict.

## 3. Audit independently

1. Launch fresh read-only audits as Opus subagents (`claude-opus-5-6`; the user's instruction, not the review row of the role table) against root's worktrees/branches/`.local/`, giving each `AGENTS.md` and the roadmap. Cover at least: root's sessions and slot time; rule changes; CI, reviews and past fixes; code debt; test quality and real-gameplay signal (checking whether scenarios exercise the paths they claim, runtime bloat, duplicate/idle checks, and real AI/GameScript/NewGRF/save coverage); open drafts, queue and roadmap; speed.
2. Target highest cost/risk (blockers, process vs. port time, review vs. code, speed).
3. **Fidelity audit** (line-by-line vs. [fidelity](../../porting.md#fidelity), [boundary](../../porting.md#boundary), [standards](../../porting.md#code-standards)) only when: (a) review rules/model/work kind changed (1–2 passes); (b) a phase's first 3 ports merged (provisional); (c) divergence hit `rust-migration` (touching passes). Report misses per 1k lines vs. prior.
4. **What the suite notices** ([planted faults](../../rust-migration.md#planted-faults)), at each phase's first steering and after a change to the harness: about 400 faults with a new `--seed`. Read each missed one: harmless, or a wrong game that a player could meet. Send each of the latter to the first place in [porting's order](../../porting.md#evidence) that could notice it. Remember `planted_faults.py` samples only a small fraction of mutable Rust expressions and skips C++ (`src/`), table data, `openttd-crypto` and `-vnull` visual/pixel/blitter output: **never** delete scenarios covering still-C++ code, visual/pixel/blitter output (`draw-*`, `gui-*`), OS-specific paths, or rare deterministic edge cases solely from `planted_faults.py` reach or sampling; only after checking those limits, take out scenarios that genuinely notice nothing the others miss (reaching the same sites is not enough if only one observes a changed result). Record the figures beside the last ones; never make them a target or a gate, since whoever is paid for a number plants the faults that raise it.
5. Speed: callgrind counts (`.local/valgrind`) on play saves and `generate-tgp-256-1`, attributed by port; remeasure speed-parked PRs at head. Pair wall-clock medians with `ps -eo pid,pcpu,comm,args` and 1m load.
6. Tag findings `REACHABLE-DIVERGENCE`, `UNREACHABLE`, `RULE-VIOLATION`, `COVERAGE-GAP`, `PERF` or `HURDLE` with Rust/original `file:line`; verify before acting.

## 4. Correct course

Rank by cost (hours, runs, lines):

- **Direct fixes** (no diagnosis): work order, wrong figures, issue placement, PR comments (blocking vs. follow-up), pruning. Drop rules agents follow anyway, rules tools enforce, or rules costing more than they catch.
- **Cases** (new/changed rule, brief, tool or CI step): open via [1. Write the case](../fathom/SKILL.md#1-write-the-case); start [fathom](../../team.md#spawning) for the 1–2 costliest, leave the rest on #1067.
- Standing rules live once in their owning doc ([routing](../../../AGENTS.md#routing)); decisions in ADRs; new work in `roadmap` issues; coverage gaps on #156.
- Update "Where the fork stands" (HEAD only) and work order; replace "Latest steering actions" (active + provisional); prepend findings, verdicts and closed-stage snapshots to [docs/history/steering.md](../../history/steering.md). Prune completed rows and move per-PR plans out.
- One docs-only commit (`Doc: Steer migration toward <corrections> [skip ci]`), including step 5; push.

## 5. Check /start-development

Edit `docs/skills/start-development/SKILL.md` only for early stops, misreadings or missing standing steps; keep it open-ended.

## 6. Report and hand off

1. Report what was not done, track, audit figures, changes (issues/ADRs/commit), cases (opened/started/judged), user ADRs returned and user-only needs.
2. If restarting: once `origin/rust-migration` has the commit, `t3_thread_launch` with previous root's `modelSelection` ([team](../../team.md#roles-and-models), plus user overrides), `workspaceStrategy: {type: "root"}`, title, stable `clientRequestId`, and `/start-development` (`$start-development`) + focus scope. Confirm via `t3_thread_read`; share `link`.
3. Else ask user to run `start-development`; note if the prompt changed.

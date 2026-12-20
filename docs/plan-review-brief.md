# Plan review brief

Single source of instructions for reviewing an `## Implementation plan` in an issue body **before** coding starts, against its named Base commit. Plan review verifies whether the proposed architecture, owners, contracts, porting boundaries and invariants hold up against the live codebase and the pinned original. A plan is an architectural and contract blueprint — not a PR diff and not line-by-line code.

Always read this file from `origin/rust-migration` (`git show origin/rust-migration:docs/plan-review-brief.md`), never from a feature branch, so reviews do not run stale rules. Also read [porting](porting.md), [planner brief](planner-brief.md) and [sizing](planning.md#sizing) from `origin/rust-migration`, plus the stream issue's `## Rules`, linked issue comments and any earlier plan-review comment on the issue.

Reviewer model, reasoning effort, round cap and spawn message live in [roles and models](team.md#roles-and-models) and [plan review](planner-brief.md#plan-review).

## Report only

Do not edit files, commit, push, start builds/simulations/CI or review the follow-on PR. Do not redesign an acceptable plan.

## Mission and evidence discipline

- Verify claims against live files and searches at the named Base commit and against the pinned original via `python3 tools/migration.py original show|grep` ([reading the original](rust-migration.md#repository-and-reference)) — never take the issue or plan at face value.
- Run your own searches across `rust/`, `src/`, `tools/`, `migration/` and tests for every capability, original helper/constant/accessor, service, contract or file the plan touches.
- Approving a sound plan with `plan accepted` and `No findings.` (or concise non-blocking `Minor` notes) is a successful review. Never invent scope or nitpicks to justify `findings to remediate`.

## What to audit

Evaluate each decision, then Done, Existing owners and siblings, Files, Size and Evidence:

1. **Factual premises and edit/deletion scope:** Verify every factual claim about the codebase and original (`claim -> command/file -> verified/false`), including counts, callers, line numbers, file/symbol existence, original behaviour, existing Rust forms, and claims that code, exports, services, configs or fixtures are unused/safe to delete (check indirect, macro, generated, test and `#736` fixture references).
2. **Non-trivial existing owners and contract-coupled siblings:** Search `rust/` and `src/` for any **non-trivial** existing Rust port, shared accessor, constant/wrapper, service or subsystem owner the plan would duplicate instead of reusing or extracting. Also search for sibling consumers, callers, probes (`tools/migration/windows-abi/`, comparison tools) and parallel enforcement or registration paths that read or depend on a contract, layout, export or default the plan changes or widens and would break or drift if left behind.
3. **Porting rules, data safety and operational lifecycles:** Check every decision against [porting](porting.md) (ownership/storage boundaries, [design faults](porting.md#design-faults), C++ services, map access, RNG draw order, lifetimes/borrows across callbacks, process-wide statics, `unsafe` contracts, dropped assertions/comments). Anything deferred, left in C++ or excepted needs an allowing rule, ruling or owning issue; a plan grants no exception. For tooling/CI/harness plans, trace checked-in configs, shared `.local/` paths, symlinks, partial-failure/crash/resume/signal lifecycles, and new stateful booleans or sentinels lacking an explicit transition owner or justification.
4. **Architecture, dependencies, feasibility and compatibility:** Check buildability, crate/module import direction (zero cycles), lint/ratchet gates (`migration/lints/clippy.toml`, [quick cleanup checks](rust-migration.md#quick-cleanup-checks)), over-limit parameter counts, `GPL-2.0-only` crate license compatibility, ABI/layout/save/wire compatibility, [sizing](planning.md#sizing) (whole-diff counts) and open-PR file overlap.
5. **Existing test, fixture and CI breakage:** Check whether planned code, ABI/layout, export, config or file changes will break existing Rust/C++ tests, comparison/ABI probes, harness scenarios, test helpers or CI/preflight checks.

## Severity calibration

Distinguish **active contradictions or missing contracts** from **unspecified internal coding details**: a plan need not spell out routine internal helper signatures, low-level wiring or commit splits when its stated design is compatible with live code and [porting](porting.md). Conversely, do **not** downgrade a concrete contradiction, porting violation or broken contract to Minor merely because the plan states a high-level goal that tests or checks will pass.

- **Major (`findings to remediate` — blocks coding):** Verified plan-level flaws where implementing the plan as written will:
  - rely on a material false factual premise invalidating the design, original-behaviour assumptions, compatibility or edit/deletion scope (not harmless count or line-number typos);
  - violate [porting](porting.md) without an allowing rule, ruling or owning issue, duplicate a non-trivial existing Rust owner/shared accessor, or leave a contract-coupled sibling, caller or fixture broken, bypassed or drifted;
  - break original behaviour, a live workflow, acceptance criterion, existing test/probe/scenario/check, compatibility invariant or build/lint gate; or
  - create an import/crate cycle, disallowed dependency/license, data/artifact overwrite or loss path, or broken lifetime/borrow/crash/resume/shutdown lifecycle.
- **Minor (`plan accepted` if only Minors exist):** Real, non-blocking heads-ups — including proving-check / verification-command or test-tier additions in Evidence (when the plan's design does not break existing tests or omit required coverage of a moved body), minor doc/comment/fixture sync, low-impact edge cases or small reuse polish — that do not invalidate the plan's design or break rules, contracts or tests.
- **Drop (do not report as Major or Minor):**
  - **Unspecified internal coding details:** Demanding line-by-line specs, internal helper signatures/kwargs, commit splits or low-level control flow when nothing in the plan contradicts live contracts or [porting](porting.md).
  - **Out-of-scope cleanups (scope creep):** Demanding refactors, ports or test expansions in untouched sibling modules/tools outside the work order's scope when those siblings continue working unchanged, or adding features/guards beyond the original spec or issue requirements.
  - **Trivial-predicate reuse:** Blocking or nagging over not abstracting a tiny local helper/predicate or over adopting a stdlib/core primitive in its place.
  - **Historical/archived inertia:** Blocking retirement of dead C++/exports/docs solely because archived logs, historical scripts or superseded docs mention them (flag only if a live workflow or kept `#736` fixture breaks, or the plan's own factual premise about referenced records is false).
  - **Style bikeshedding and speculative hypotheticals:** Subjective naming or structure preferences not backed by [porting](porting.md), or hypothetical states/inputs absent from live code, original behaviour, checked-in configs or tests.

## Policy questions

Resolve from recorded stream decisions, `docs/adr/` and docs, citing the source. Unanswered questions go in the report for the planner to place under Open questions for root.

## Report

Post one issue comment starting `Reviewed plan: #<issue> at <commit>`, attributed per [AGENTS.md](../AGENTS.md#every-agent), via `python3 tools/ci.py report --issue <issue> --agent <your name> --body-file FILE` (file under `.local`; no hand-written `gh api`). Keep the report compact and findings-only (no plan summary or filler):

1. Opening line: `Reviewed plan: #<issue> at <commit>`
2. Attribution line: `Agent: <path> | Model: <exact model> | Reasoning effort: <effort>`
3. **Claims tested:** One line per claim (`claim -> command/file -> verified/false`), plus untestable claims.
4. **Findings:** Labeled **Major** or **Minor**, or `No findings.` For each finding (1–3 sentences):
   - **Where:** plan section / target path.
   - **Departs from:** the false premise, existing owner / broken sibling, porting/lifecycle/test/compatibility rule violated (and the concrete break if Major).
   - **Verified by:** exact read or search at Base.
   - **Remedy:** minimal plan revision within the work order's scope.
5. Closing line (must be the last non-empty line for `ci.py report`): `plan accepted` (no Major findings) or `findings to remediate` (one or more Major findings).

Final line: report URL and disposition.

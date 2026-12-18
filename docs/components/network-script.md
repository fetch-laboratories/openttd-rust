# Network and script

<!-- Add a new entry at the end of this file. -->

## Authentication and maintained cryptographic constructions

- Rust owns: Single and combined authentication handlers, method selection and fallback, X25519 sessions, key derivation, packet encryption streams, UID/file hashing and plugin signature verification. Pinned maintained crates supply X25519, BLAKE2b, ChaCha20, Poly1305 and SHA-512; Rust composes Monocypher 4 incremental rekeying and cofactored Ed25519 verification.
- C++ keeps: Native virtual facades, password/authorized-key providers and UI callbacks, file reads, UID clock/formatting and secret-key string validation. Packet operations use the integrated Rust packet owner directly.
- Checks: Rust known-answer tests from the pinned original, the `auth::evidence_tests` Rust test over the original-only `auth/endpoints-oracle.txt`, the `packet::comparison_tests` Rust tests and the packet section of `python3 tools/core-boundary-comparison.py`.
- Limits: Mixed multiplayer modes are opt-in diagnostics; default public-endpoint comparisons cover the selected authentication paths. The default `admin-protocol` scenario observes the admin port's plain login and RCON over a live connection, and its secure login up to the authentication requests and failed responses; a successful secure admin login, RCON after it, and plugin-manifest file integration remain coverage gaps in #156. Original packet short-source preconditions remain in #41. Cryptographic security and complete secret erasure are not established by these checks.
- PRs: #43, #52, #57, #61, #642.

## Paired Script Admin conversion

- Rust owns: Both Script Admin VM/JSON conversion directions and their control flow.
- C++ keeps: `ScriptAdminMakeJSON` and `ScriptEventAdminPort::GetObject` interfaces, VM, JSON objects, network framing and exception cleanup.
- Checks: `python3 tools/admin-conversion-comparison.py`, and the `admin-protocol` scenario's Game Script step, which sends two JSON tables through the admin port and receives them back from a Game Script's `GSAdmin.Send`.
- Limits: Game-log storage, arbitrary depths and complete script equivalence are outside the comparison.
- PRs: #45.

## ScriptList storage and iteration

- Rust owns: ScriptList indexes, sorting, iteration, mutation accounting, filters and list algebra. Rank arithmetic and modification tokens wrap (#260).
- C++ keeps: Script identity/bindings, pool enumeration, VM/error/operation charging and save/load adapters.
- Checks: `python3 tools/script-list-comparison.py` and the token-wrap unit test.
- Limits: Callbacks that invalidate iterators while evading the modification check remain outside the checks.
- PRs: #46.

## ScriptList VM control

- Rust owns: `Valuate`, VM-filtered `FillList`, `SaveObject`, `LoadObject`, `_get`, `_set` and `_nexti` control.
- C++ keeps: VM actions, live pool reads, diagnostics and command/operation-limiter scopes.
- Checks: `python3 tools/script-list-comparison.py` and generated AI/GameScript/template bindings.
- Limits: Original failed-getter undefined values (#67), unrepresentable conversions, signed overflow and invalidated iterators remain outside defined behavior. The comparison fixture uses four typed items; only the game regressions cover production pools and the CPU limit.
- PRs: #70.

## Packet storage, framing and serialization

- Rust owns: Packet byte allocations, growth, copy and destruction, limit and cursor, typed binary and string send/receive, validation, length prefixes, framing and transfer planning/commit. The shared record is generated from Rust; native code reads its fields in place. Rust network callers use the typed packet API directly.
- C++ keeps: The Packet facade, socket and queue shells, result string/vector allocations and callable transfer frames. Native virtual encryption implementations retain their exception frames; Rust streams are resolved through a native metadata accessor and called directly.
- Checks: the `auth::evidence_tests` Rust test over the original-only `auth/endpoints-oracle.txt`, scripted regressions, the `packet::comparison_tests` Rust tests over the original-only `packet/comparison-oracle.txt`, and the `CORE_BOUNDARY_PACKET` section of `python3 tools/core-boundary-comparison.py` for the native transfer, encryption-handler and move glue.
- Limits: The original nonempty-short-source `Recv_bytes` precondition remains deferred in #41. Allocation failure is environmental.
- PRs: #60, #645.

## Script host lifecycle, command context and events

- Rust owns: Per-instance host state in a generated shared record (started, dead, paused, shutdown and save-data flags, suspension and pending callback, controller tick, companies, modes, command delay, costs, last result, error and result bytes, callback variables), the process-wide active instance, the pending command bytes and the event FIFO. `GameLoop`, `Continue`, `SetCompany`, `DoCommandPrep`, `DoCommandProcessResult` and `DoCommandCallback` decisions run in Rust.
- C++ keeps: The Squirrel VM, allocator, registration and object handles; VM `Initialize`, constructor, `Load`, `Start` and `Resume`, stored callbacks and every `Script_Suspend`, `SQInteger` and `Script_FatalError` throw and catch on their native frames; `Debug` output, error mapping and event release leaves; save/load traversal; AI and Game core host functions.
- Checks: `script-host-generated` and `script-host-reload` simulation scenarios.
- Limits: The network command path and branches listed on #156 remain source-compared.
- PRs: #651.

## Content metadata, dependencies and download control

- Rust owns: Content metadata and dependency/request bookkeeping, packet dispatch, request/cancel/completion decisions and download-state transitions. Network frame and content owners use one shared TCP clock and prepared-packet enqueue operation.
- C++ keeps: Native facades, GUI callbacks and formatting, socket/connect, HTTP, file, scanner and decompression operations. These leaves retain their platform and presentation owners.
- Checks: The controlled local content-protocol scenario observes packets, dependencies, malformed-input decisions, cancellation and TCP/HTTP completion without the live content service; native fixtures exercise the shared TCP operations.
- Limits: Original equal-key ordering and null-parent preconditions, normalized stream/callback ordering and arbitrary threaded completion schedules remain on #156. These observations do not establish whole-network equivalence.
- PRs: #706.

## Script discovery, info records, configurations, randomizers and the AI and Game cores

- Rust owns: Each script's info payload (`ScriptInfo` with `AIInfo`, `GameInfo`, `AILibrary` and `GameLibrary`) as one shared record with its config items and labels; each scanner's registry of scripts, with registration, the case-insensitive name lists, the unique list and developer filter, `FindInfo`, `FindLibrary`, `SelectRandomAI`, the console lists and the content check by short name and checksum; `AddSetting`'s and `AddLabels`' rules after each walk step; the per-owner script randomizers; every script configuration (`ScriptConfig`, `AIConfig`, `GameConfig`) as a record in a Rust slot: the new-game and current-game slots and each running AI's, with `Change`, the settings and their strings, the anchoring and resets, `GetConfig`, the slot copy of `MakeNewgameSettingsLive` and both `ResetConfig` bodies; the AI and Game cores (`ai.rs`, `game.rs`): both tick counters, the scanner shells, each running instance's host and info (the original's `Company::ai_instance`, `Company::ai_info`, `Game::instance` and `Game::info`), and every body of `ai_core.cpp` and `game_core.cpp` that decides something, with their company backups; the events' guards and queueing; `ScriptError`'s two maps and `StringToError`; `ScriptLog::Log` and each instance's log lines.
- C++ keeps: The info and scanner shells that hold the records, their VM constructor frames and `AddSetting`/`AddLabels` table walks, `GetSettings`, the directory scan and engine reset, the file checksum of a script's files; `ScriptConfig`, `AIConfig` and `GameConfig` as member-less views of the record with `GetTextfile` and the delete of a configuration's load data; the instance shells and their VM frames, which the cores reach through `script_instance.rs`'s table and which raise into the caller's exception slot (phase 6); one-line `AI::` and `Game::` facades for the console, GUIs, content, savegame and startup callers; the GUIs, the `IniFile` walks of the configurations (phase 4) and `ai_sl.cpp` and `game_sl.cpp` (#1201's third PR, which calls `ai::save` and `game::save`).
- Checks: `script-discovery`, `script-discovery-reload`, `script-host-generated` (with a print cut at its newline) and `script-host-reload` simulation scenarios, the installed libraries of `content-protocol`, and the `script_info`, `script_scanner`, `script_config`, `ai_config`, `script_object`, `ai`, `game`, `script_error` and `script_log` Rust tests.
- Limits: The Windows case-insensitive main-script comparison, `FindMainScript` through the content text file window, Game Script content checks, label texts as the GUI shows them, and the settings windows' `SetSetting`, `ResetEditableSettings` and move buttons remain on #156.
- PRs: #1194's first PR, #1253, #1264.

## Infrastructure script command wrappers and getters

- Rust owns: The bodies of the 45 rail, road, tile, marine, bridge and tunnel command wrappers and the four bridge and tunnel road pieces: the company-mode check, the preconditions, the arguments and the callback variables, written to a command plan (`OpenTTDScriptCommandPlan`) that packs the command's argument tuple. `ScriptInfrastructure`'s counts and costs, `ScriptTile`'s cargo and town queries, `ScriptRoad::GetRoadTramType` and `GetMaintenanceCostFactor`, and the station, cargo and industry-type validity predicates.
- C++ keeps: One `ScriptObject::DoPlanned<cmd>` statement per wrapper, which decodes the plan and calls `Command<cmd>::Do` in a native frame so `Script_Suspend`, `SQInteger` and `Script_FatalError` never cross Rust; the four road-piece continuations; `BuildNewGRFRailStation`'s two-command tail; the registered static methods; `GetName`, the tile-list constructors and `ScriptRail::GetMaintenanceCostFactor`.
- Checks: `script-infrastructure-tile`, `-arctic` and `-tropic` simulation scenarios, with the checker's required records; the command packing tests of the eight command modules and the `script_bridge`, `script_tunnel` and `script_rail` Rust tests.
- Limits: A NewGRF station from callback 18, the network command path through the driver, and a command resumed after an opcode-budget suspension remain on #156 and #1041.
- PRs: #1251.

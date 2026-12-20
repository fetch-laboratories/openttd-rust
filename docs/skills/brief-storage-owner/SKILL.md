---
name: brief-storage-owner
description: Prepare an OpenTTD-Rust storage-owner brief or assess its checkpoint when root commissions a selected pool/map ownership port or hands it off for implementation or review. Excludes selecting the next owner, ordinary algorithm ports, and unrelated storage advice.
---

# Brief a selected storage owner

Start from root's selection in the [roadmap](../../roadmap.md). Apply [world-state design](../../design/world-state.md), [storage ports](../../porting.md#storage-ports), [boundary rules](../../porting.md#boundary) and [component notes](../../components/README.md); do not select new work or add a new design framework.

Trace constructors, allocation, consumers (including GUI/drawing, save/load/fixups, scripts, NewGRF, networking) and destruction/reset paths in original and candidate. Build a compact table: **record/allocation | owner now → after | Rust/C++ readers/writers | acquisition, invalidation & destruction order**. Name remaining C++ fields/shells/owners and the migration releasing each. Note that IDs do not guarantee liveness after reuse; state pointer/descriptor validity across growth, mutation, reentry, load/reset and destruction.

Reuse [ABI macros](../../../rust/openttd-kernels/src/abi.rs) and [generator](../../../tools/generate-abi.py).

Return an executable brief or assessment: scope and C++ retirements, inventory table, ownership delivered vs. remaining, focused production-path evidence, and next checkpoint with remaining C++ owner. Add no extra build or review gate.

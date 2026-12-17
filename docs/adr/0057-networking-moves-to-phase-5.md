---
status: accepted
may change: user
---
# Work order: cleanup, readers, storage, support, then the interface with networking

The plan has six numbered phases ([docs/planning.md](../planning.md)). [ADR 0003](0003-work-order-cleanup-readers-storage.md) set their order in November 2026: first clean up the existing Rust code, then phase 3, which ports the code that reads game state, then phase 2, which moves the storage of game objects into Rust, then phases 4, 5 and 6. That order stands, and so do its reasons. Each reader already in Rust is one less piece of C++ that a storage move has to rewrite, and the save and load code for each kind of game object moves with that object's storage.

One part changes. Networking was among phase 3's readers, beside save files, scripts and NewGRF mods. It now belongs to phase 5, with the multiplayer windows and the platform's connection code, which were there already. Only the vendored libraries of phase 6 come after it. Until then multiplayer runs on the existing C++ code, its tests keep running, and other work must not break it.

The decision is the user's. On 2026-12-17, as phase 3 began and before any network work had started, they asked: "can we save all of the networking until the end? is that an option? i think it's the most complicated/hardest to test and least important to me." An agent looked at what depends on networking, proposed phase 5 with the cost below, and the user replied "yes, move networking to phase 5".

Little depends on it. Outside the network code, only a company's list of allowed players and the script API's list of connected clients wait for its records. The three planned network owners (#730, #1199 and #668) are 5,521 lines of original C++ and would have removed 2,970 to 3,595 lines net, about two fifths of what was planned for phase 3's first wave.

The cost is that the network code stays in C++ while the things it reads move. It looks up game objects in about 30 places, nearly all of them companies, and it reads and builds the list of NewGRF mods. Those places need C++ access to records that Rust owns until phase 5, and the access is then deleted. The reviewed plans of the three owners will be older when they are used, and must be read again at their new base. Problems in this area will also be found later.

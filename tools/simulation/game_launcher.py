#!/usr/bin/env python3
"""Run a harness game with its original synchronous thread-failure fallback."""

import _thread
import os
import signal
import sys
import uuid

# A sanitized game's stack: ASan's redzones and kept frames deepen it.
SANITIZED_STACK = 1 << 30
# The largest file a game may write; twelve years of commands take 330 MB. The harness
# reads each log into memory: a game that logged 22 GB took the whole session down (#1624).
LARGEST_FILE = 1 << 29


def main() -> None:
    if sys.platform != "linux":
        sys.exit("deterministic simulation requires Linux RLIMIT_NPROC")

    import resource

    # This process immediately execs the game; the parent and other scenarios
    # retain their limits. Linux counts threads against the user's process limit.
    resource.setrlimit(resource.RLIMIT_NPROC, (0, 0))
    try:
        _thread.start_new_thread(lambda: None, ())
    except RuntimeError:
        pass
    else:
        # Root and privileged capabilities can bypass this limit. Never silently
        # run threaded jobs and reintroduce wall-time-dependent pause iterations.
        sys.exit("RLIMIT_NPROC did not prevent threads; run as an unprivileged user")
    _, hard = resource.getrlimit(resource.RLIMIT_FSIZE)
    largest = (
        LARGEST_FILE if hard == resource.RLIM_INFINITY else min(LARGEST_FILE, hard)
    )
    resource.setrlimit(resource.RLIMIT_FSIZE, (largest, largest))
    # Python ignores this signal and the game would inherit that: it would play on with
    # a log cut short. By default the signal ends the game, which fails its scenario.
    signal.signal(signal.SIGXFSZ, signal.SIG_DFL)
    if "ASAN_OPTIONS" in os.environ:
        # A limit sets no behaviour: every sanitized game gets the same one, or
        # the hard limit where that is lower.
        _, hard = resource.getrlimit(resource.RLIMIT_STACK)
        stack = (
            SANITIZED_STACK
            if hard == resource.RLIM_INFINITY
            else min(SANITIZED_STACK, hard)
        )
        resource.setrlimit(resource.RLIMIT_STACK, (stack, hard))
    if prefix := os.environ.get("OPENTTD_COVERAGE_PREFIX"):
        # As `game.coverage_environment`.
        os.environ["GCOV_PREFIX"] = os.path.join(prefix, uuid.uuid4().hex)
        os.makedirs(os.environ["GCOV_PREFIX"])
        os.environ["GCOV_PREFIX_STRIP"] = "0"
        os.environ["GCOV_EXIT_AT_ERROR"] = "1"
    # Set only here: this program must not itself run with the game's libraries.
    if preload := os.environ.pop("OPENTTD_HARNESS_PRELOAD", None):
        os.environ["LD_PRELOAD"] = preload
    os.execvpe(sys.argv[1], sys.argv[1:], os.environ)


if __name__ == "__main__":
    main()

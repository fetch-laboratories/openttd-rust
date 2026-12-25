"""Results of slow reads of one text, kept on disk for every run and worktree.

A key must cover everything a result depends on. A store that cannot be read or
written costs time, never a result.
"""

import contextlib
import json
import sqlite3
import time
from collections.abc import Callable
from pathlib import Path
from typing import Generic, TypeGuard, TypeVar

Value = TypeVar("Value")


class Store(Generic[Value]):
    """JSON values by key in one SQLite file.

    A run reads only the results it asks for, runs that overlap keep each
    other's, and a run that a time limit kills keeps what it computed up to a
    second before. One JSON file written at exit did none of these.
    """

    # Seconds between commits, and that a run waits for another run's commit.
    INTERVAL = 1.0
    WAIT = 5.0

    def __init__(self, path: Path, check: Callable[[object], TypeGuard[Value]]) -> None:
        self.path = path
        self.check = check
        self.added: dict[str, Value] = {}
        self._connection: sqlite3.Connection | None = None
        self._broken = False
        self._saved = time.monotonic()

    def connection(self) -> sqlite3.Connection:
        """The open store, made on first use."""
        if self._connection is None:
            self.path.parent.mkdir(parents=True, exist_ok=True)
            opened = sqlite3.connect(
                self.path, timeout=self.WAIT, check_same_thread=False
            )
            # Readers and a writer do not wait for each other.
            opened.execute("PRAGMA journal_mode=WAL")
            opened.execute("PRAGMA synchronous=NORMAL")
            opened.execute(
                "CREATE TABLE IF NOT EXISTS results"
                " (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID"
            )
            self._connection = opened
        return self._connection

    def get(self, key: str) -> Value | None:
        """The result of an earlier call or run, or None when there is none or
        the check refuses it."""
        if key in self.added:
            return self.added[key]
        if self._broken:
            return None
        try:
            row = (
                self.connection()
                .execute("SELECT value FROM results WHERE key = ?", (key,))
                .fetchone()
            )
        except (OSError, sqlite3.Error) as error:
            self.failed(error)
            return None
        try:
            value = json.loads(row[0]) if row else None
        except (TypeError, ValueError):
            return None
        return value if self.check(value) else None

    def put(self, key: str, value: Value) -> None:
        self.added[key] = value
        if time.monotonic() - self._saved >= self.INTERVAL:
            self.save()

    def save(self) -> None:
        """Commit this run's new results; they stay for the next save while
        another run holds the store."""
        self._saved = time.monotonic()
        if self.added and not self._broken:
            rows = [(key, json.dumps(value)) for key, value in self.added.items()]
            try:
                with self.connection() as opened:
                    opened.executemany(
                        "INSERT OR REPLACE INTO results VALUES (?, ?)", rows
                    )
            except (OSError, sqlite3.Error) as error:
                self.failed(error)
                if not self._broken:
                    return
        self.added = {}

    def failed(self, error: Exception) -> None:
        """Go on without the store after an error other than a busy one, and
        remove a file that is not a store, so that the next run starts one."""
        if isinstance(error, sqlite3.OperationalError) and "locked" in str(error):
            return
        self._broken = True
        # Its subclasses report other faults; a damaged file raises the class itself.
        if type(error) is sqlite3.DatabaseError:
            for suffix in ("", "-wal", "-shm"):
                with contextlib.suppress(OSError):
                    self.path.with_name(self.path.name + suffix).unlink()

    def close(self) -> None:
        self.save()
        if self._connection is not None:
            with contextlib.suppress(sqlite3.Error):
                self._connection.close()
            self._connection = None

"""Shared simulation scenario, game and result records."""

from collections.abc import Callable, Mapping
from pathlib import Path
from typing import TYPE_CHECKING, Any, Literal, NotRequired, TypedDict, cast

if TYPE_CHECKING:
    from .instructions import StocktakeRecord

ROOT = Path(__file__).resolve().parents[2]

RUNTIME_DIRECTORIES = ("lang", "baseset", "ai", "game", "regression")

TICKS_PER_DAY = 74
SNAPSHOT_TICKS = 32 * TICKS_PER_DAY

Kind = Literal["generate", "save", "regression", "title"]
Role = Literal["reference", "candidate"]
Mode = Literal["snapshots", "plain"]
ROLES: tuple[Role, Role] = ("reference", "candidate")


class Scenario(TypedDict):
    """Keys core reads; each family's record extends it with its own keys."""

    name: str
    kind: Kind
    ticks: int
    # Another host has compared the console with the original's settings tables.
    console_checked: NotRequired[bool]
    seed: NotRequired[int]
    map_log2: NotRequired[int]
    map_log2_y: NotRequired[int]
    land_generator: NotRequired[int]
    # How far the `snapshots` mode goes, when that is less than `ticks`.
    checked_ticks: NotRequired[int]
    settings: NotRequired[Mapping[str, Mapping[str, int | bool | str]]]
    console: NotRequired[list[str]]
    save: NotRequired[str]
    test: NotRequired[str]
    sound_driver: NotRequired[str]
    video: NotRequired[str]
    stdin: NotRequired[bytes]
    save_config: NotRequired[bool]
    short_checkpoint: NotRequired[bool]
    snapshot_minimum: NotRequired[int]
    # Whether `prepare()` already ran and compared all observations for this scenario.
    prepare_only: NotRequired[bool]
    # Whether the original ends without an exit save.
    saveless: NotRequired[bool]
    # Whether it ends before there is a game, which then logs no command.
    gameless: NotRequired[bool]
    witnesses: NotRequired[bool]
    executables: NotRequired[dict[str, Path]]
    role_inputs: NotRequired[dict[str, dict[str, Any]]]
    scenario_ai: NotRequired[str]


class Plan(TypedDict):
    """A prepared launch (prepare_game) that execute_game runs."""

    dir: Path
    command: list[str]
    env: dict[str, str]
    build: Path
    timeout: int
    isolate: bool
    instructions: "StocktakeRecord | None"
    native_threads: bool
    stdin: NotRequired[bytes]


class Executed(TypedDict):
    """One finished game (execute_game)."""

    dir: Path
    exit: int | Literal["timeout"]
    seconds: float
    command: list[str]
    instructions: "StocktakeRecord | None"


class Run(Executed):
    """A finished game with its decoded output (read_game)."""

    snapshots: list[Path]
    log: list[str]
    trace: list[str]
    stdout: bytes
    sanitizer: Any


class Difference(TypedDict):
    snapshot: str
    chunk: str
    element: str
    field: str
    reference: str
    candidate: str


class Stats(TypedDict):
    chunks: int
    elements: int
    masked: dict[str, int]


def empty_stats() -> Stats:
    return {"chunks": 0, "elements": 0, "masked": {}}


class SpeedSample(TypedDict):
    reference_seconds: float
    candidate_seconds: float
    candidate_reference_ratio: float | None
    same_end: bool


class PlainSpeed(TypedDict):
    samples: list[SpeedSample]
    median_candidate_reference_ratio: float | None
    budget: NotRequired[Any]


# Set in the environment of a reference stop's second pass, which runs the
# candidate in both roles (#1241): its adapters link the candidate tree and its
# candidate role keeps its branch counters, though the binaries are equal.
CANDIDATE_BOTH = "OPENTTD_HARNESS_CANDIDATE_BOTH"


class ExitStatus(TypedDict):
    """`exit-status.json` in an executed game's folder: its exit, None while
    the launch has not completed, and the build of the role it ran for."""

    exit: int | Literal["timeout"] | None
    build: str


class StopRecord(TypedDict):
    """A result's reference stop: the original's site and why it stops."""

    site: str
    reason: str


class AloneRecord(TypedDict):
    """What a scenario's candidate did when it ran alone (`candidate_alone.py`)."""

    failures: list[str]
    # Cache warnings in the command log; the pair tells whether the original warns too.
    warnings: list[str]
    # Why the preparation with the candidate in both roles did not finish.
    unprepared: list[str]
    reports: list[str]


class Result(TypedDict):
    """One scenario's report entry. Mode-, role- and family-specific keys go
    through findings(); a TypedDict names only literal keys."""

    scenario: str
    plain_speed: PlainSpeed
    differences: list[Difference]
    problems: list[str]
    notes: list[str]
    snapshots: int
    stats: Stats
    requested_ticks: NotRequired[int]
    instruction_speed: NotRequired[Any]
    plain_commands: NotRequired[dict[Role, list[str]]]
    sanitizer: NotRequired[dict[str, Any]]
    # A sanitized scenario whose reference its own memory error stops (#1241).
    reference_stop: NotRequired[StopRecord]
    # Set by `--candidate-alone`; a pair ran too if anything is in it (#1533).
    candidate_alone: NotRequired[AloneRecord]
    passed: NotRequired[bool]
    seconds: NotRequired[float]


def findings(result: Result) -> dict[str, Any]:
    """The result as an open record, for keys built from a mode, role or family."""
    return cast(dict[str, Any], result)


Install = Callable[[Scenario, Path], None]
GameArgs = Callable[[Scenario], list[str]]
GameEnvironment = Callable[[Scenario], Mapping[str, str]]
Check = Callable[[Scenario, Run, Mode, Role, Result], None]

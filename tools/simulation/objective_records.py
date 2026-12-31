"""Goals, story pages and league tables that a game script would have added to a save, for the
`gui-*` scenarios of the windows that show them (`gui.py`, #1515).
"""

import struct
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from typing import NamedTuple

from . import savegame

EVERYONE = 0xFF  # `CompanyID::Invalid()`.
NO_DATE = 0xFFFFFFFF  # `CalendarTime::INVALID_DATE`.
# `GoalType` and `LinkType`, which number these alike but for the last two.
NOWHERE, TILE, INDUSTRY, TOWN, COMPANY, STORY_PAGE = range(6)
# `StoryPageElementType`.
TEXT, LOCATION, GOAL, PUSH, CHOOSE_TILE, CHOOSE_VEHICLE = range(6)
# `StoryPageButtonFlags`, some of `StoryPageButtonCursor` and of `VehicleType`.
LEFT, RIGHT = 1, 2
QUERY, CLONE_TRAIN, DEMOLISH = 3, 46, 50
TRAIN, ANY_VEHICLE = 0, 0xFF


def text(contents: str) -> bytes:
    encoded = contents.encode()
    return savegame.gamma(len(encoded)) + encoded


class Goal(NamedTuple):
    company: int
    text: str
    type: int = NOWHERE
    destination: int = 0
    progress: str = ""
    completed: bool = False

    def element(self) -> bytes:
        return b"".join(
            (
                struct.pack(">HHI", self.company, self.type, self.destination),
                text(self.text),
                text(self.progress),
                bytes((self.completed,)),
            )
        )


class Page(NamedTuple):
    company: int
    title: str
    order: int = 0
    date: int = 0

    def element(self) -> bytes:
        return struct.pack(">IIB", self.order, self.date, self.company) + text(
            self.title
        )


class PageElement(NamedTuple):
    page: int
    type: int
    text: str = ""
    reference: int = 0
    order: int = 0

    def element(self) -> bytes:
        fields = (self.order, self.page, self.type, self.reference)
        return struct.pack(">IHBI", *fields) + text(self.text)


class Table(NamedTuple):
    title: str
    header: str = ""
    footer: str = ""

    def element(self) -> bytes:
        return text(self.title) + text(self.header) + text(self.footer)


class Row(NamedTuple):
    table: int
    rating: int
    company: int
    text: str
    score: str
    link: int = NOWHERE
    target: int = 0

    def element(self) -> bytes:
        return b"".join(
            (
                struct.pack(">BqB", self.table, self.rating, self.company),
                text(self.text),
                text(self.score),
                struct.pack(">BI", self.link, self.target),
            )
        )


def button(
    colour: int, flags: int = 0, cursor: int = 0, vehicle: int = ANY_VEHICLE
) -> int:
    """What `StoryPageButtonData` packs into an element's reference."""
    return colour | cursor << 8 | vehicle << 16 | flags << 24


@dataclass(frozen=True)
class Records:
    """The rows of the chunks by index. An index left out is a record that was removed."""

    goals: Mapping[int, Goal] | Sequence[Goal] = ()
    pages: Mapping[int, Page] | Sequence[Page] = ()
    elements: Mapping[int, PageElement] | Sequence[PageElement] = ()
    tables: Mapping[int, Table] | Sequence[Table] = ()
    rows: Mapping[int, Row] | Sequence[Row] = ()


HEADERS: dict[str, list[savegame.Field]] = {
    "GOAL": [
        {"type": 4, "key": "company"},
        {"type": 4, "key": "type"},
        {"type": 6, "key": "dst"},
        {"type": 26, "key": "text"},
        {"type": 26, "key": "progress"},
        {"type": 1, "key": "completed"},
    ],
    "STPA": [
        {"type": 6, "key": "sort_value"},
        {"type": 6, "key": "date"},
        {"type": 2, "key": "company"},
        {"type": 26, "key": "title"},
    ],
    "STPE": [
        {"type": 6, "key": "sort_value"},
        {"type": 4, "key": "page"},
        {"type": 2, "key": "type"},
        {"type": 6, "key": "referenced_id"},
        {"type": 26, "key": "text"},
    ],
    "LEAT": [{"type": 26, "key": key} for key in ("title", "header", "footer")],
    "LEAE": [
        {"type": 2, "key": "table"},
        {"type": 7, "key": "rating"},
        {"type": 2, "key": "company"},
        {"type": 26, "key": "text"},
        {"type": 26, "key": "score"},
        {"type": 2, "key": "link.type"},
        {"type": 6, "key": "link.target"},
    ],
}


def add(data: bytes, records: Records) -> bytes:
    """The bytes of a save that has none of them, with these records."""
    for chunk, listed in (
        ("GOAL", records.goals),
        ("STPA", records.pages),
        ("STPE", records.elements),
        ("LEAT", records.tables),
        ("LEAE", records.rows),
    ):
        numbered = listed if isinstance(listed, Mapping) else dict(enumerate(listed))
        if numbered:
            elements = {index: row.element() for index, row in numbered.items()}
            data = savegame.set_elements(data, chunk, HEADERS[chunk], elements)
    return data

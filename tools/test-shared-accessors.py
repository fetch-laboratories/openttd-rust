#!/usr/bin/env python3
"""Run the real shared-accessors CLI for every seeded category, upstream scope and ratchet."""

import importlib.util
import json
import random
import re
import subprocess
import tempfile
from pathlib import Path

SCRIPT = Path(__file__).with_name("shared-accessors.py")
EXPRESSIONS = (
    "v->owner|s->index.base()|b->owner|c->money|_settings_game.vehicle.plane_speed|"
    "_settings_client.sound.disaster|TimerGameCalendar::date|TimerGameEconomy::date|"
    "TimerGameTick::counter|_game_mode == GM_EDITOR|_current_company.base()|Map::Size()|"
    "Canonical(v)|to_underlying(Canonical(v))|static_cast<Vehicle *>(context)->owner|"
    "Company::Get(id)->money"
).split("|")
SPEC = importlib.util.spec_from_file_location("accessors", SCRIPT)
assert SPEC and SPEC.loader
ACCESSORS = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(ACCESSORS)


def test_heads_are_the_whole_file_patterns_matches() -> None:
    """The stretches heads() searches lose and add no match (seeded texts)."""
    pieces = "f ns::g if ( ) [ ] [a] [] [b{1}] { } ; , const noexcept mutable -> int = \n".split(
        " "
    )
    chance = random.Random(1)
    found = 0
    for _ in range(4000):
        text = " ".join(chance.choices(pieces, k=chance.randrange(1, 40)))
        expected = [m.span() for m in ACCESSORS.HEADER.finditer(text)]
        assert [m.span() for m in ACCESSORS.heads(text)] == expected, text
        found += len(expected)
    assert found > 500, found


def test_digit_separators_hide_no_definition() -> None:
    """An odd number of separators once opened a mask to the next apostrophe."""
    source = (
        "int Big() { return 1'000 + 0x1'FFp3 + u8'a'; }\n"
        "char Quote() { return '}'; }\n"
        "int Owner(Vehicle *v) { return v->owner; }\n"
    )
    found = [(header, line) for header, _, line in ACCESSORS.definitions(source)]
    assert found == [
        ("Big()", 1),
        ("Quote()", 2),
        ("Owner(Vehicle *v)", 3),
    ], found


test_heads_are_the_whole_file_patterns_matches()
test_digit_separators_hide_no_definition()
with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    for name in ["src/rust", "tools", "migration"]:
        (root / name).mkdir(parents=True)

    def git(*args: str) -> str:
        return subprocess.check_output(["git", *args], cwd=root, text=True).strip()

    git("init", "-q")
    git("config", "user.name", "Accessor regression")
    git("config", "user.email", "accessors@example.invalid")
    port = root / "src/port.cpp"
    original = "int Inherited(Vehicle *v) { return v->owner; }"
    port.write_text(original)
    git("add", ".")
    git("commit", "-qm", "Add: Reference fixture")
    (root / "migration/baseline.json").write_text(
        '{"commit":"%s"}' % git("rev-parse", "HEAD")
    )
    (root / "tools/shared-accessors.py").write_text(SCRIPT.read_text())
    for module in ["stacked_base.py", "vcs.py"]:
        (root / "tools" / module).write_text(SCRIPT.with_name(module).read_text())
    canonical = "int Canonical(Vehicle *v) { return v->owner; }"
    for shared in ["services.h", "engine_services.h", "presentation_services.h"]:
        (root / "src/rust" / shared).write_text(canonical)
    baseline = root / "tools/shared-accessor-baseline.txt"
    baseline.write_text("")
    git("add", ".")
    git("commit", "-qm", "Add: Empty duplicate baseline")
    base = git("rev-parse", "HEAD")

    def check() -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["python3", "tools/shared-accessors.py", "--base-ref", base],
            cwd=root,
            capture_output=True,
            text=True,
        )

    assert check().returncode == 0
    for expression in EXPRESSIONS:
        for prefix in ["int Renamed", "[]"]:
            port.write_text(
                original
                + f"{prefix}(const Vehicle *const v, Station *s, BaseStation *b, Company *c) noexcept {{ return {expression}; }}"
            )
            if prefix == "[]" and expression == "Map::Size()":
                port.write_text(original + "[] { return Map::Size(); }")
            result = check()
            assert result.returncode == 1 and "new shared accessor:" in result.stdout
    fingerprint = result.stdout.split("new shared accessor: ")[1].splitlines()[0]
    baseline.write_text(fingerprint + "\n")
    assert "addition forbidden" in check().stdout and check().returncode == 1
    git("commit", "-qam", "Change: Grandfather fixture fingerprint")
    base = git("rev-parse", "HEAD")
    assert check().returncode == 0
    copy = port.read_text()[len(original) :]
    for changed in [original + copy * 2, original + copy.replace("money", "owner")]:
        port.write_text(changed)
        assert "new shared accessor:" in check().stdout and check().returncode == 1
    # A changed body may replace its own row: same path, header and row count.
    grandfathered = baseline.read_text()
    port.write_text(original + copy.replace("money", "owner"))
    rehashed = re.findall(r"new shared accessor: (.*)", check().stdout)
    assert len(rehashed) == 1
    baseline.write_text(rehashed[0] + "\n")
    assert check().returncode == 0, check().stdout
    # A second row of that accessor grows its count.
    port.write_text(
        original + copy.replace("money", "owner") + copy.replace("money", "index")
    )
    rows = re.findall(r"new shared accessor: (.*)", check().stdout)
    baseline.write_text("\n".join([rehashed[0], *rows]) + "\n")
    assert "addition forbidden" in check().stdout and check().returncode == 1
    # A genuinely new accessor cannot take the place of a removed one.
    fresh = "\nint Fresh(Vehicle *v) { return v->owner; }"
    port.write_text(original + fresh)
    rows = re.findall(r"new shared accessor: (.*)", check().stdout)
    assert len(rows) == 1
    baseline.write_text(rows[0] + "\n")
    assert "addition forbidden" in check().stdout and check().returncode == 1
    # A pre-existing body newly classified takes a retired row's place.
    wide = "\nint Wide(Vehicle *v) { return v->owner + v->index; }"
    baseline.write_text(grandfathered)
    port.write_text(original + copy + wide)
    git("commit", "-qam", "Add: Two-field consumer")
    base = git("rev-parse", "HEAD")
    assert check().returncode == 0, check().stdout
    narrow = "\nint Wide(Vehicle *v) { return v->owner; }"
    port.write_text(original + narrow)
    rows = re.findall(r"new shared accessor: (.*)", check().stdout)
    assert len(rows) == 1
    baseline.write_text(rows[0] + "\n")
    result = check()
    assert result.returncode == 0, result.stdout
    assert "reclassified pre-existing accessor: " + rows[0] in result.stdout
    # Retired rows cannot exempt additional occurrences of an existing header.
    wide_base = base
    spare = "\nint Spare(Vehicle *v) { return v->owner; }"
    lambda_wide = "\n[](Vehicle *v) { return v->owner + v->index; }"
    lambda_read = "\n[](Vehicle *v) { return v->owner; }"
    port.write_text(original + copy + lambda_wide + spare)
    baseline.write_text(grandfathered)
    spare_rows = re.findall(r"new shared accessor: (.*)", check().stdout)
    baseline.write_text(grandfathered + "\n".join(spare_rows) + "\n")
    git("commit", "-qam", "Add: Second retired accessor fixture")
    base = git("rev-parse", "HEAD")
    assert check().returncode == 0, check().stdout
    for second in [lambda_read, "\n[](Vehicle *v) { v->owner = 1; }"]:
        port.write_text(original + lambda_read + second)
        baseline.write_text("")
        duplicate_rows = re.findall(r"new shared accessor: (.*)", check().stdout)
        assert len(duplicate_rows) == 2
        baseline.write_text("\n".join(duplicate_rows) + "\n")
        result = check()
        assert "addition forbidden" in result.stdout and result.returncode == 1
    base = wide_base
    # Total growth stays forbidden even for a pre-existing body.
    port.write_text(original + copy + narrow)
    baseline.write_text(grandfathered + rows[0] + "\n")
    assert "addition forbidden" in check().stdout and check().returncode == 1
    baseline.write_text(grandfathered)
    port.write_text(original)
    assert "remove retired" in check().stdout
    baseline.write_text("")
    assert check().returncode == 0
    owner = root / "src/owner.rs"
    owner.write_text('#[unsafe(no_mangle)] pub extern "C" fn openttd_rust_dead() {}')
    caller = root / "tools/caller.py"
    caller.write_text("")
    include_caller = root / "tools/caller.inc"
    include_caller.write_text("")
    git("add", ".")
    assert "orphan | openttd_rust_dead" in check().stdout
    for declaration in ["void", 'extern "C" void']:
        port.write_text(original + f"\n{declaration} openttd_rust_dead();\n")
        assert "orphan | openttd_rust_dead" in check().stdout
    for target, call, orphan in [
        (port, "void Call() { openttd_rust_dead(); }", False),
        (owner, "fn call() { openttd_rust_dead(); }", False),
        (caller, "source = 'openttd_rust_dead();'", False),
        (include_caller, "void FixtureCall() { openttd_rust_dead(); }", False),
        (include_caller, "// openttd_rust_dead()", True),
        (port, "void Call() {\n    openttd_rust_dead();\n}", False),
        (port, "void Call() {\n    openttd_rust_dead(\n        1);\n}", False),
        (port, "// openttd_rust_dead\n/* openttd_rust_dead */", True),
        (owner, "// openttd_rust_dead", True),
        (caller, "x = 1  # openttd_rust_dead()", True),
    ]:
        before = target.read_text()
        target.write_text(before + "\n" + call + "\n")
        result = check()
        assert ("orphan |" in result.stdout) == orphan == bool(result.returncode)
        target.write_text(before)
    caller.write_text("source = 'openttd_rust_dead();'")
    shared_source = root / "src/rust/services.h"
    shared_source.write_text(canonical + "\nvoid SharedCallback() noexcept {}\n")
    shared_bindings = (
        "\nOpenTTDFixtureServices shared_one{.a = SharedCallback,\n};\n"
        "OpenTTDFixtureServices shared_two{.b = SharedCallback,\n};\n"
    )
    port.write_text(port.read_text() + shared_bindings)
    assert check().returncode == 0, check().stdout
    before = port.read_text()
    port.write_text(before + "\nstatic void SharedCallback() noexcept {}\n")
    assert "binding | SharedCallback | 2" in check().stdout
    # A value-initialized table opens no list: the call argument and the real
    # table after it are not one table body, so Single is bound once.
    value_initialized = (
        "\nvoid Single() noexcept {}\nvoid Use() { OpenTTDFixtureServices empty{};\n"
        "Run({.a = Single,});\n}\nOpenTTDFixtureServices real{.a = Single,\n};\n"
    )
    port.write_text(before + value_initialized)
    assert "binding | Single" not in check().stdout, check().stdout
    port.write_text(before)
    duplicate = "\nvoid Callback() noexcept {}\nOpenTTDFixtureServices one{.a = Callback,\n};\nOpenTTDFixtureServices two{.b = Callback,\n};\n"
    write = "\nvoid Write(uint8_t value) { _current_company = value; }\n"
    port.write_text(port.read_text() + duplicate + write)
    result = check()
    assert "binding | Callback | 2" in result.stdout and "write |" in result.stdout
    fingerprints = re.findall(r"new shared accessor: (.*)", result.stdout)
    baseline.write_text("\n".join(fingerprints) + "\n")
    assert "addition forbidden" in check().stdout
    baseline.write_text("")
    extra = "\nOpenTTDFixtureServices extra{.c = Callback,\n};\n"
    port.write_text(port.read_text() + extra)
    git("commit", "-qam", "Add: Actual boundary seed source")
    base = git("rev-parse", "HEAD")
    port.write_text(port.read_text().removesuffix(extra))
    baseline.write_text("\n".join(fingerprints) + "\n")
    assert check().returncode == 0, check().stdout
    baseline.write_text(baseline.read_text() + "binding | Invented | 2\n")
    assert "addition forbidden" in check().stdout
    baseline.write_text("\n".join(fingerprints) + "\n")
    git("commit", "-qam", "Add: Boundary baseline")
    base = git("rev-parse", "HEAD")
    port.write_text(port.read_text() + extra)
    result = check()
    assert "new shared accessor:" in result.stdout
    added = result.stdout.split("new shared accessor: ")[1].splitlines()[0]
    baseline.write_text(baseline.read_text() + added + "\n")
    assert "addition forbidden" in check().stdout
    port.write_text(original)
    owner.write_text("")
    assert "remove retired" in check().stdout
    baseline.write_text("")
    assert check().returncode == 0
    seed = "\nint First(Vehicle *v) noexcept { return NativeLeaf(v, EVENT_A); }\nOpenTTDFixtureServices first{.a = First,\n};\n"
    port.write_text(original + seed)
    git("commit", "-qam", "Add: Single native callee fixture")
    base = git("rev-parse", "HEAD")
    call = "return NativeLeaf(v, EVENT_A);"
    variants = [
        (call, "noexcept", True),
        (
            "Vehicle *p = static_cast<Vehicle *>(v.shell); "
            "return NativeLeaf(p, EVENT_A);",
            "noexcept",
            True,
        ),
        (call.replace("EVENT_A", "EVENT_B"), "noexcept", False),
        ("Notify(v); " + call, "noexcept", False),
        (call.replace("(v,", "(v->owner + v->index,"), "noexcept", False),
        (call, "", False),
    ]
    for body, qualifier, copied in variants:
        for prefix in ["int Second", "[]"]:
            definition = f"{prefix}(Vehicle *v) {qualifier} {{ {body} }}"
            binding = "Second" if prefix != "[]" else definition
            source = definition if prefix != "[]" else ""
            port.write_text(
                original
                + seed
                + source
                + f"\nOpenTTDFixtureServices second{{.b = {binding},\n}};\n"
            )
            result = check()
            assert ("callee | NativeLeaf(arg0,EVENT_A)" in result.stdout) == copied
            assert bool(result.returncode) == copied, result.stdout
    for kind, copied in [("auto", True), ("uint8_t", False)]:
        port.write_text(
            original
            + seed.replace("Vehicle *v", "Vehicle *v, uint32_t mode").replace(
                "EVENT_A", "mode"
            )
            + f"int Second(Vehicle *v, uint32_t mode) noexcept {{ {kind} value = mode; "
            "return NativeLeaf(v, value); }\nOpenTTDFixtureServices second{.b = Second,\n};\n"
        )
        result = check()
        assert ("callee |" in result.stdout) == copied, result.stdout
        assert bool(result.returncode) == copied, result.stdout
    port.write_text(
        original
        + seed
        + "int Second(Vehicle *v) noexcept { "
        + call
        + " }\nOpenTTDFixtureServices second{.b = Second,\n};\n"
    )
    git("commit", "-qam", "Add: Existing callee copies fixture")
    base = git("rev-parse", "HEAD")
    assert check().returncode == 0, check().stdout
    port.write_text(
        port.read_text()
        + "int Third(Vehicle *v) noexcept { return NativeLeaf(v, EVENT_A); }\nOpenTTDFixtureServices third{.c = Third,\n};\n"
    )
    result = check()
    assert "callee |" in result.stdout and result.returncode == 1, result.stdout
    fingerprint = result.stdout.split("new shared accessor: ")[1].splitlines()[0]
    baseline.write_text(fingerprint + "\n")
    assert "addition forbidden" in check().stdout
    port.write_text(original + seed)
    baseline.write_text("")
    assert check().returncode == 0, check().stdout
    # Identical member spellings on unrelated storage types are different callees.
    for first_type, second_type, member, copied in [
        ("std::string", "EncodedString", "empty()", False),
        ("std::string", "std::string", "empty()", True),
        ("std::string", "std::string const", "empty()", True),
        ("ContentVector", "VehicleList", "push_back(item)", False),
        ("ContentVector", "ContentVector", "push_back(item)", True),
    ]:
        for cast_receiver in (False, True):
            first = f"value->{member}"
            second = (
                f"static_cast<{second_type} *>(value)->{member}"
                if cast_receiver
                else f"value->{member}"
            )
            param = "void" if cast_receiver else second_type
            qualifier = "const " if member == "empty()" else ""
            port.write_text(
                original
                + f"void First({qualifier}{first_type} *value, void *item) noexcept {{ {first}; }}\n"
                + f"void Second({param} *value, void *item) noexcept {{ {second}; }}\n"
                + "OpenTTDFixtureServices first{.a = First,\n};\n"
                + "OpenTTDFixtureServices second{.b = Second,\n};\n"
            )
            result = check()
            assert ("callee |" in result.stdout) == copied, result.stdout
            assert bool(result.returncode) == copied, result.stdout
    port.write_text(original + seed)
    messages = [
        ("tile substitute {}", "industry substitute {}", False),
        ("tile substitute {}", "tile substitute {}", True),
        ("id", "other", False),
        ("id", "id", True),
        (
            'braces {}, semicolon; quote " and comma,',
            'braces {}, semicolon; quote " and comma,',
            True,
        ),
        ('braces {}, semicolon; quote " and comma,', "different", False),
    ]
    for first, second, copied in messages:
        for named in (True, False):
            leaf = (
                "(uint32_t other) noexcept { "
                f"GrfMsg(2, {json.dumps(second)}, other); }}"
            )
            binding = "Second" if named else "[]" + leaf
            port.write_text(
                original
                + f"void First(uint32_t id) noexcept {{ GrfMsg(2, {json.dumps(first)}, id); }}\n"
                + ("void Second" + leaf if named else "")
                + "\nOpenTTDFixtureServices first{.a = First,\n};\n"
                + f"OpenTTDFixtureServices second{{.b = {binding},\n}};\n"
            )
            result = check()
            assert ("callee | GrfMsg(" in result.stdout) == copied, result.stdout
            assert bool(result.returncode) == copied, result.stdout
    port.write_text(original + seed)
    assert check().returncode == 0, check().stdout
    # Compiled `.inc` table fragments are native glue; a base that already had a hit
    # under these rules may record it, but a new hit still may not.
    fragment = root / "src/rust/fragment.inc"
    fragment.write_text(
        "OpenTTDFixtureServices f{.a = [](const Vehicle *v) noexcept { return v->owner; },\n};\n"
    )
    git("add", ".")
    result = check()
    assert "new shared accessor: src/rust/fragment.inc |" in result.stdout, (
        result.stdout
    )
    git("commit", "-qm", "Add: Existing fragment copy")
    base = git("rev-parse", "HEAD")
    row = result.stdout.split("new shared accessor: ")[1].splitlines()[0]
    baseline.write_text(row + "\n")
    assert check().returncode == 0, check().stdout
    fragment.write_text(
        fragment.read_text()
        + "OpenTTDFixtureServices g{.b = [](const Company *c) noexcept { return c->money; },\n};\n"
    )
    result = check()
    assert "new shared accessor: src/rust/fragment.inc |" in result.stdout, (
        result.stdout
    )
    added = result.stdout.split("new shared accessor: ")[1].splitlines()[0]
    baseline.write_text(row + "\n" + added + "\n")
    assert "addition forbidden: " + added in check().stdout
    baseline.unlink()
    assert check().returncode != 0
    # Batch blob loading omits missing paths and non-blob tree entries; renames
    # and Python string-vs-comment hits stay identical under the pre-filter.
    import importlib.util
    import sys
    from unittest.mock import patch

    sys.path.insert(0, str(root / "tools"))
    spec = importlib.util.spec_from_file_location(
        "shared_accessors", root / "tools/shared-accessors.py"
    )
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    baseline.write_text("")
    renamed = root / "src/moved_port.cpp"
    git("mv", "src/port.cpp", "src/moved_port.cpp")
    git("commit", "-qm", "Move: Rename port fixture")
    with patch.object(module, "ROOT", root):
        blobs = module._git_blobs(
            "HEAD", ["src/moved_port.cpp", "src/missing.cpp", "src"]
        )
        assert set(blobs) == {"src/moved_port.cpp"}
        rev_sources = module.sources("HEAD")
        assert "src/moved_port.cpp" in rev_sources
        assert "src/port.cpp" not in rev_sources
        # Pre-filter keeps Python string references, ignores Python comments,
        # and ignores files without `openttd_rust_`.
        sample = {
            "src/a.rs": '#[unsafe(no_mangle)] pub extern "C" fn openttd_rust_s() {}\n'
            '#[unsafe(no_mangle)] pub extern "C" fn openttd_rust_c() {}',
            "tools/ref.py": 'REF = "openttd_rust_s"\n# openttd_rust_c\n',
            "tools/unrelated.py": "def f(): return 1  # no export here\n",
            "src/unrelated.cpp": "/* header comment */\nint x = 1;\n",
        }
        assert module.boundary_hits(sample, {}, {}) == {"orphan | openttd_rust_c": 1}
        # Clean tree matching base skips duplicate callee_copies(); dirty tree runs it.
        real_callees = module.callee_copies
        calls: list[int] = []

        def spy(files: dict[str, str]) -> dict[str, int]:
            calls.append(len(files))
            return real_callees(files)

        pinned = json.loads((root / "migration/baseline.json").read_text())["commit"]
        baseline.write_text("\n".join(sorted(module.scan(pinned))) + "\n")
        git("add", ".")
        git("commit", "-qm", "Add: Baseline for renamed fixture")
        with (
            patch.object(module, "callee_copies", side_effect=spy),
            patch.object(sys, "argv", ["shared-accessors.py", "--base-ref", "HEAD"]),
        ):
            assert not module.main()
        assert len(calls) == 1
        calls.clear()
        caller.write_text(caller.read_text() + "\n# dirty\n")
        with (
            patch.object(module, "callee_copies", side_effect=spy),
            patch.object(sys, "argv", ["shared-accessors.py", "--base-ref", "HEAD"]),
        ):
            assert not module.main()
        assert len(calls) == 2

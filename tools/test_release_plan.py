#!/usr/bin/env python3
"""Checks for tools/release_plan.py: how PR titles bump the version, and what the notes credit."""
import sys

sys.path.insert(0, __import__("os").path.dirname(__file__))
from release_plan import bump_kind, in_app_notes, next_version, notes, parse  # noqa: E402


def pr(number, title, author="frsty", body=""):
    return {"number": number, "title": title, "author": author, "body": body}


def test_parse():
    assert parse("feat(chat): spoiler veil") == ("feat", "chat", "spoiler veil", False)
    assert parse("fix!: drop the old cache")[3]
    assert parse("refactor: tidy", "BREAKING CHANGE: prefs moved")[3]
    assert parse("Merge branch main")[0] == "other"


def test_bump():
    assert bump_kind([pr(1, "chore: deps"), pr(2, "docs: readme")]) is None
    assert bump_kind([pr(1, "fix: a"), pr(2, "chore: b")]) == "patch"
    assert bump_kind([pr(1, "fix: a"), pr(2, "feat: b")]) == "minor"
    assert bump_kind([pr(1, "feat!: a")]) == "major"
    assert bump_kind([]) is None


def test_next_version():
    assert next_version("0.35.0", "patch") == "0.35.1"
    assert next_version("0.35.4", "minor") == "0.36.0"
    assert next_version("0.35.4", "major") == "0.36.0"  # 0.x: breaking is a minor
    assert next_version("1.2.3", "major") == "2.0.0"


def test_notes():
    prs = [pr(5, "feat(voice): drag tick", "frsty"), pr(6, "fix: overflow", "ana"), pr(7, "chore: bump", "dependabot[bot]"), pr(8, "fix(ui): corner", "ana")]
    md = notes(prs, {"ana"}, "v0.35.0", "v0.36.0", "o/r")
    assert "## Features\n- **voice:** drag tick by @frsty in #5" in md
    assert "- overflow by @ana in #6" in md
    assert "## Other changes\n- bump by @dependabot[bot] in #7" in md
    assert "Thanks to @ana, @frsty for this release." in md
    assert md.count("@ana made their first contribution") == 1 and "in #6" in md.split("## New contributors")[1]
    assert md.rstrip().endswith("https://github.com/o/r/compare/v0.35.0...v0.36.0")


def test_in_app_notes():
    prs = [pr(9, "fix: overflow"), pr(5, "feat(voice): drag tick"), pr(7, "chore: bump"), pr(8, "perf: idle cpu")]
    assert in_app_notes(prs, "0.36.0") == "# 0.36.0\n\n## New Features\n- Drag tick\n\n## Fixes\n- Overflow\n\n## Improvements\n- Idle cpu\n"
    assert in_app_notes([pr(1, "chore: deps")], "0.36.1") == "# 0.36.1\n"


if __name__ == "__main__":
    for name, fn in list(globals().items()):
        if name.startswith("test_"):
            fn()
    print("test_release_plan: ok")

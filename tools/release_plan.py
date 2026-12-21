#!/usr/bin/env python3
"""The nightly release's plan: from the PRs merged into main since the last `v*` tag, the next version and the
release notes. PR titles are Conventional Commits (checked on every PR by .github/workflows/pr-title.yml):

- a breaking change (`feat!:` or `BREAKING CHANGE` in the PR body) bumps the minor while Waffle is 0.x, the major after;
- `feat` bumps the minor; `fix`, `perf` and `revert` the patch;
- anything else (`chore`, `docs`, `ci`, `refactor`, `test`, `build`, `style`) is listed in the notes but releases nothing
  on its own, so a night of only those ships no release.

Run in CI as `python3 tools/release_plan.py --repo owner/name --notes notes.md`; it prints `tag=v…` (empty when there's
nothing to release) to $GITHUB_OUTPUT. `--apply` also writes the version into Cargo.toml and Cargo.lock, and the
app's own notes into assets/whats-new.md (the What's New dialog shows them once, on the first launch of that version).
"""
import argparse
import json
import os
import re
import subprocess
import sys

TITLE = re.compile(r"^(?P<type>[a-z]+)(?:\((?P<scope>[^)]*)\))?(?P<bang>!)?: (?P<subject>.+)$")
RELEASING = {"feat": "minor", "fix": "patch", "perf": "patch", "revert": "patch"}
SECTIONS = [("feat", "Features"), ("fix", "Fixes"), ("perf", "Performance"), ("revert", "Reverts")]
RANK = {"patch": 1, "minor": 2, "major": 3}
# The What's New dialog's sections, in Discord's changelog words; other types aren't news to someone using Waffle.
IN_APP = [("feat", "New Features"), ("fix", "Fixes"), ("perf", "Improvements")]
WHATS_NEW = "assets/whats-new.md"


def parse(title, body=""):
    """A PR title as (type, scope, subject, breaking); a title that isn't conventional is type `other`."""
    m = TITLE.match(title.strip())
    if not m:
        return "other", None, title.strip(), False
    breaking = bool(m["bang"]) or "BREAKING CHANGE" in (body or "")
    return m["type"], m["scope"], m["subject"], breaking


def bump_kind(prs):
    """The largest bump the PRs call for, or None when none of them releases anything."""
    best = None
    for pr in prs:
        kind, _, _, breaking = parse(pr["title"], pr.get("body", ""))
        level = "major" if breaking else RELEASING.get(kind)
        if level and (best is None or RANK[level] > RANK[best]):
            best = level
    return best


def next_version(version, kind):
    major, minor, patch = (int(p) for p in version.split("."))
    # Before 1.0, a breaking change is a minor: 0.x promises nothing across minors.
    if kind == "major" and major == 0:
        kind = "minor"
    if kind == "major":
        return f"{major + 1}.0.0"
    if kind == "minor":
        return f"{major}.{minor + 1}.0"
    return f"{major}.{minor}.{patch + 1}"


def is_bot(login):
    return login.endswith("[bot]") or login in {"github-actions", "dependabot"}


def notes(prs, newcomers, last_tag, tag, repo):
    """Markdown grouped by change type, each line crediting its author, then everyone who contributed."""
    def line(pr):
        _, scope, subject, breaking = parse(pr["title"], pr.get("body", ""))
        lead = f"**{scope}:** " if scope else ""
        flag = " ⚠️ breaking" if breaking else ""
        return f"- {lead}{subject}{flag} by @{pr['author']} in #{pr['number']}"

    out = []
    grouped = {kind: [] for kind, _ in SECTIONS}
    other = []
    for pr in sorted(prs, key=lambda p: p["number"]):
        kind = parse(pr["title"])[0]
        (grouped[kind] if kind in grouped else other).append(line(pr))
    for kind, heading in SECTIONS:
        if grouped[kind]:
            out += [f"## {heading}", *grouped[kind], ""]
    if other:
        out += ["## Other changes", *other, ""]
    people = sorted({pr["author"] for pr in prs if not is_bot(pr["author"])}, key=str.lower)
    if people:
        out += ["## Contributors", "Thanks to " + ", ".join(f"@{p}" for p in people) + " for this release.", ""]
    firsts = [pr for pr in sorted(prs, key=lambda p: p["number"]) if pr["author"] in newcomers]
    if firsts:
        seen, lines = set(), []
        for pr in firsts:
            if pr["author"] not in seen:
                seen.add(pr["author"])
                lines.append(f"- @{pr['author']} made their first contribution in #{pr['number']}")
        out += ["## New contributors", *lines, ""]
    out.append(f"**Full changelog:** https://github.com/{repo}/compare/{last_tag}...{tag}")
    return "\n".join(out) + "\n"


def in_app_notes(prs, version):
    """The notes the app bundles: `# version`, then a `## section` per change type with one plain line per PR."""
    out = [f"# {version}", ""]
    for kind, heading in IN_APP:
        lines = []
        for pr in sorted(prs, key=lambda p: p["number"]):
            pr_kind, _, subject, _ = parse(pr["title"], pr.get("body", ""))
            if pr_kind == kind:
                lines.append(f"- {subject[:1].upper()}{subject[1:]}")
        if lines:
            out += [f"## {heading}", *lines, ""]
    return "\n".join(out).rstrip() + "\n"


def cargo_version():
    with open("Cargo.toml") as f:
        return re.search(r'^version = "([^"]+)"', f.read(), re.M)[1]


def apply_version(old, new):
    with open("Cargo.toml") as f:
        toml = f.read()
    with open("Cargo.toml", "w") as f:
        f.write(re.sub(rf'^version = "{re.escape(old)}"', f'version = "{new}"', toml, count=1, flags=re.M))
    with open("Cargo.lock") as f:
        lock = f.read()
    with open("Cargo.lock", "w") as f:
        f.write(lock.replace(f'name = "waffle"\nversion = "{old}"', f'name = "waffle"\nversion = "{new}"', 1))


def sh(*args):
    return subprocess.run(args, check=True, capture_output=True, text=True).stdout.strip()


def merged_since(last_tag):
    """PRs merged into main whose merge commit the last release doesn't contain."""
    since = sh("git", "log", "-1", "--format=%cI", last_tag)
    raw = sh("gh", "pr", "list", "--base", "main", "--state", "merged", "--search", f"merged:>={since}", "--limit", "500",
             "--json", "number,title,body,author,mergeCommit")
    prs = []
    for pr in json.loads(raw):
        commit = (pr.get("mergeCommit") or {}).get("oid")
        released = commit and subprocess.run(["git", "merge-base", "--is-ancestor", commit, last_tag]).returncode == 0
        if not released:
            prs.append({"number": pr["number"], "title": pr["title"], "body": pr.get("body") or "", "author": pr["author"]["login"]})
    return prs, since


def first_timers(prs, since):
    """Authors with no PR merged into main before this release's window."""
    out = set()
    for login in {pr["author"] for pr in prs if not is_bot(pr["author"])}:
        earlier = sh("gh", "pr", "list", "--base", "main", "--state", "merged", "--author", login, "--search", f"merged:<{since}",
                     "--limit", "1", "--json", "number", "--jq", "length")
        if earlier == "0":
            out.add(login)
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo", required=True)
    ap.add_argument("--notes", required=True)
    ap.add_argument("--apply", action="store_true")
    args = ap.parse_args()
    last_tag = sh("git", "describe", "--tags", "--abbrev=0", "--match", "v*")
    prs, since = merged_since(last_tag)
    kind = bump_kind(prs)
    tag = ""
    if kind:
        version = cargo_version()
        new = next_version(version, kind)
        tag = f"v{new}"
        with open(args.notes, "w") as f:
            f.write(notes(prs, first_timers(prs, since), last_tag, tag, args.repo))
        if args.apply:
            apply_version(version, new)
            with open(WHATS_NEW, "w") as f:
                f.write(in_app_notes(prs, new))
    print(f"{len(prs)} PRs since {last_tag}; bump: {kind or 'none'}; tag: {tag or 'none'}", file=sys.stderr)
    with open(os.environ.get("GITHUB_OUTPUT", os.devnull), "a") as out:
        out.write(f"tag={tag}\n")


if __name__ == "__main__":
    main()

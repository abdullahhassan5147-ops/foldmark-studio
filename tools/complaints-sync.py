#!/usr/bin/env python3
"""Sync Foldmark complaints from GitHub Issues to a local folder.

Why this exists: the website is static (GitHub Pages) and the apps are
local-first, so neither can write to Abdullah's laptop directly.
Complaints therefore land in GitHub Issues (the reachable inbox), and
this script mirrors them into a local folder — by default
D:\\FoldMark\\complaints on Windows — one Markdown file per complaint,
plus an index.json. Muse's scheduled support check runs the same sync,
verifies each complaint, fixes genuine issues and replies on the issue.

Usage:
    python complaints-sync.py [--out FOLDER] [--repo owner/name]

No token is needed to read a public repo's issues. Set GITHUB_TOKEN in
the environment to raise the API rate limit. The script only reads; it
never posts, edits or closes anything.
"""
import argparse
import json
import os
import sys
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

DEFAULT_REPO = "abdullahhassan5147-ops/foldmark-studio"


def default_out() -> Path:
    if os.name == "nt":
        return Path(r"D:\FoldMark\complaints")
    return Path.home() / "FoldMark" / "complaints"


def fetch_issues(repo: str) -> list:
    issues = []
    page = 1
    while True:
        url = (
            f"https://api.github.com/repos/{repo}/issues"
            f"?state=all&per_page=100&page={page}"
        )
        request = urllib.request.Request(url, headers={
            "Accept": "application/vnd.github+json",
            "User-Agent": "foldmark-complaints-sync",
        })
        token = os.environ.get("GITHUB_TOKEN")
        if token:
            request.add_header("Authorization", f"Bearer {token}")
        with urllib.request.urlopen(request, timeout=30) as response:
            batch = json.loads(response.read().decode("utf-8"))
        if not batch:
            break
        # The issues endpoint also returns pull requests; skip those.
        issues.extend(i for i in batch if "pull_request" not in i)
        if len(batch) < 100:
            break
        page += 1
    return issues


def render(issue: dict) -> str:
    labels = ", ".join(l["name"] for l in issue.get("labels", [])) or "none"
    return (
        f"# #{issue['number']} — {issue['title']}\n\n"
        f"- State: {issue['state']}\n"
        f"- Opened: {issue['created_at']} by {issue['user']['login']}\n"
        f"- Updated: {issue['updated_at']}\n"
        f"- Labels: {labels}\n"
        f"- Link: {issue['html_url']}\n\n"
        f"{issue.get('body') or '(no description)'}\n"
    )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--out", type=Path, default=default_out(),
                        help="folder for complaint records")
    parser.add_argument("--repo", default=DEFAULT_REPO)
    args = parser.parse_args()

    try:
        issues = fetch_issues(args.repo)
    except Exception as error:  # network, rate limit, bad repo name
        print(f"Could not fetch issues from {args.repo}: {error}", file=sys.stderr)
        return 1

    args.out.mkdir(parents=True, exist_ok=True)
    index = []
    for issue in issues:
        name = f"issue-{issue['number']:04d}.md"
        (args.out / name).write_text(render(issue), encoding="utf-8")
        index.append({
            "number": issue["number"],
            "title": issue["title"],
            "state": issue["state"],
            "created_at": issue["created_at"],
            "updated_at": issue["updated_at"],
            "url": issue["html_url"],
            "file": name,
        })
    index.sort(key=lambda i: i["number"])
    (args.out / "index.json").write_text(json.dumps({
        "repo": args.repo,
        "synced_at": datetime.now(timezone.utc).isoformat(),
        "complaints": index,
    }, indent=2), encoding="utf-8")

    open_count = sum(1 for i in index if i["state"] == "open")
    print(f"Synced {len(index)} complaint(s) ({open_count} open) to {args.out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

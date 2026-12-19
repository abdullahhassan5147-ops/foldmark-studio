#!/usr/bin/env bash
# Publish-order guard: docs/Pages must never present a version as the
# current release before its GitHub release tag (and installer asset)
# actually exist. A 404 here is the bug this prevents (docs claimed
# 10.2.1 current while releases/tag/v10.2.1 returned 404).
#
# Run BEFORE pushing/merging any change that makes docs/, README or the
# site call VERSION "current"/"latest", and again after the release
# workflow finishes. The release workflow also runs it as its last step.
# This script only checks; it never publishes anything.
#
# Usage: bash tools/check-publish-order.sh [--version X.Y.Z] [--dry-run]
# Env:   FOLDMARK_REPO (default abdullahhassan5147-ops/foldmark-studio)
set -u
cd "$(dirname "$0")/.." || exit 2

VERSION=""
DRY_RUN=0
while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION="${2:-}"; shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    *) echo "usage: $0 [--version X.Y.Z] [--dry-run]" >&2; exit 2 ;;
  esac
done
if [ -z "$VERSION" ]; then
  VERSION="$(python3 -c 'import json;print(json.load(open("contracts.json"))["version"])')" || {
    echo "FAIL publish-order: cannot read version from contracts.json" >&2; exit 2; }
fi
REPO="${FOLDMARK_REPO:-abdullahhassan5147-ops/foldmark-studio}"
TAG_URL="https://github.com/${REPO}/releases/tag/v${VERSION}"
ASSET_URL="https://github.com/${REPO}/releases/download/v${VERSION}/Foldmark-Studio-${VERSION}-Setup.exe"

if [ "$DRY_RUN" = 1 ]; then
  echo "publish-order dry-run: would curl --fail $TAG_URL"
  echo "publish-order dry-run: would curl --fail $ASSET_URL"
  exit 0
fi

fail=0
# curl --fail: HTTP >=400 (e.g. tag not published yet) is a hard failure,
# not a successful download of a 404 page.
if curl --fail --silent --show-error --location --head --max-time 30 "$TAG_URL" >/dev/null; then
  echo "OK   release tag live: $TAG_URL"
else
  echo "FAIL release tag NOT live: $TAG_URL" >&2
  echo "     Do not push docs/Pages calling $VERSION current until the" >&2
  echo "     release workflow has created the v$VERSION release." >&2
  fail=1
fi
if curl --fail --silent --show-error --location --head --max-time 30 "$ASSET_URL" >/dev/null; then
  echo "OK   installer asset live: $ASSET_URL"
else
  echo "FAIL installer asset NOT live: $ASSET_URL" >&2
  fail=1
fi
[ "$fail" = 0 ] && echo "publish-order: v$VERSION is live; docs may call it current."
exit "$fail"

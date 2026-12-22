#!/usr/bin/env bash
set -euo pipefail

if [ $# -lt 1 ]; then
    echo "Usage: $0 <version> (contoh: $0 v0.1.0 atau $0 0.1.0)"
    exit 1
fi

TAG="$1"
if [[ "$TAG" != v* ]]; then
    TAG="v${TAG}"
fi

if git rev-parse "$TAG" >/dev/null 2>&1; then
    echo "Error: tag '$TAG' sudah ada."
    exit 1
fi

echo "Membuat tag '$TAG'..."
git tag -a "$TAG" -m "Release $TAG"

echo "Push tag '$TAG' ke origin..."
git push origin "$TAG"

echo "Selesai! '$TAG' ter-push ke origin."

#!/bin/sh
# Gets the awsm-renderer source this game builds against: the released version
# plus gpu-written-textures.patch, until a release includes that change.
# Does nothing if vendor/awsm-renderer exists already; to work on the renderer
# itself, make that a link to your own checkout.
set -eu
cd "$(dirname "$0")/.."
target=vendor/awsm-renderer
if [ -e "$target" ]; then
  exit 0
fi
mkdir -p vendor
rm -rf "$target.partial"
git clone --quiet --depth 1 --branch v0.47.0 -c advice.detachedHead=false \
  https://github.com/awsm-fun/awsm-renderer.git "$target.partial"
git -C "$target.partial" apply "$PWD/renderer-patch/gpu-written-textures.patch"
mv "$target.partial" "$target"

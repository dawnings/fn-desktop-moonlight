#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ ${1:-x86_64/generic} == x86_64/generic ]] || exit 2
out="$PWD/dist/x86_64/generic"
stage=$(mktemp -d "$out/stage.XXXXXX")
cp -R fnos/. "$stage/"
mkdir -p "$stage/app" "$stage/wizard"
cp "$out/provider" "$out/surface" registration.json "$stage/app/"
if [[ -n ${FN_MOONLIGHT_RUNTIME:-} ]];then test -x "$FN_MOONLIGHT_RUNTIME/moonlight"; cp -R "$FN_MOONLIGHT_RUNTIME" "$stage/app/runtime";fi
(cd "$stage";fnpack build --nosign;mv ./*.fpk "$out/")
echo "$stage" > "$out/stage.txt"

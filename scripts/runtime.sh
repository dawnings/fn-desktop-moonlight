#!/bin/bash
# Prepare a local runtime from an already extracted official AppImage.
set -euo pipefail
src=${1:?extracted squashfs-root}
plugin=${2:?matching Qt offscreen plugin}
lib=${3:?libOpenGL.so.0}
dest=${4:?new output directory}
test -x "$src/AppRun"
test -f "$plugin"
test -f "$lib"
mkdir "$dest"
cp -R "$src" "$dest/moonlight-qt"
cp "$plugin" "$dest/moonlight-qt/usr/plugins/platforms/libqoffscreen.so"
cp -L "$lib" "$dest/libOpenGL.so.0"
cat >"$dest/moonlight" <<'RUN'
#!/bin/sh
set -eu
root=$(dirname "$0")
export LD_LIBRARY_PATH="$root${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
exec "$root/moonlight-qt/AppRun" "$@"
RUN
chmod 755 "$dest/moonlight"

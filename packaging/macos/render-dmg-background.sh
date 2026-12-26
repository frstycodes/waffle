#!/bin/sh
# Renders dmg-background.html to dmg-background@2x.png and its half-size dmg-background.png. Run after changing the page
# or the website's valley; the PNGs are committed, so CI only combines them (tiffutil, in release.yml).
set -e
cd "$(dirname "$0")"
port=4391
python3 -m http.server $port --bind 127.0.0.1 --directory ../.. >/dev/null 2>&1 &
server=$!
trap 'kill $server' EXIT
sleep 1
"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" --headless=new --hide-scrollbars --virtual-time-budget=8000 \
  --window-size=1320,800 --force-device-scale-factor=1 --screenshot="$PWD/dmg-background@2x.png" "http://127.0.0.1:$port/packaging/macos/dmg-background.html"
sips -z 400 660 dmg-background@2x.png --out dmg-background.png >/dev/null

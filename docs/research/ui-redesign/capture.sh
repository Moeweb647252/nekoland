#!/usr/bin/env bash
# Capture every built-in UI surface of nekoland on the headless backend.
# usage: capture.sh OUT_DIR [OUTPUT_SPEC]
set -u
OUT=${1:?out dir}
SPEC=${2:-2000x1200@60:1.5}
REPO=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
BIN=$REPO/target/debug
mkdir -p "$OUT"
RT=$(mktemp -d)
export XDG_RUNTIME_DIR=$RT HOME=$RT
SOCK=neko-cap
export NEKOLAND_SOCKET=$RT/nekoland-$SOCK.sock

ADDR=$(dbus-daemon --session --fork --print-address=1 --print-pid=3 3>"$RT/bus.pid" | head -1)
export DBUS_SESSION_BUS_ADDRESS=$ADDR DBUS_SYSTEM_BUS_ADDRESS=$ADDR
"$BIN/dbus-mock" >"$RT/mock.out" 2>&1 &
MOCK=$!
for _ in $(seq 50); do grep -q ready "$RT/mock.out" && break; sleep 0.1; done
ctl() { busctl --address="$ADDR" call net.nekoland.TestControl /net/nekoland/TestControl net.nekoland.TestControl "$@" >/dev/null; }
ctl SetBattery d 76
ctl SetWifiConnected s "Home-5G"
ctl SetBluetooth b true

"$BIN/nekoland" --backend headless --clock manual --socket $SOCK --output "$SPEC" >"$RT/neko.log" 2>&1 &
NEKO=$!
for _ in $(seq 100); do [ -S "$NEKOLAND_SOCKET" ] && break; sleep 0.1; done
m() { "$BIN/nekoland" msg "$@"; }
adv() { m clock advance "$1" >/dev/null; }
shot() { sleep 0.4; m screenshot "$OUT/$1.png" >/dev/null || echo "shot $1 failed"; }
tap() { m inject touch down 0 "$1" "$2" >/dev/null; m inject touch frame >/dev/null; m inject touch up 0 >/dev/null; m inject touch frame >/dev/null; sleep 0.2; adv 50; }

sleep 1; adv 1000
shot 01-empty

WAYLAND_DISPLAY=$SOCK "$BIN/toplevel" --app-id org.gnome.TextEditor --title "文本编辑器 — notes.md" --color 3b6ea8 >/dev/null 2>&1 &
sleep 0.8; adv 500
WAYLAND_DISPLAY=$SOCK "$BIN/toplevel" --app-id firefox --title "Firefox — nekoland" --color c8553d >/dev/null 2>&1 &
sleep 0.8; adv 500
shot 02-canvas

tap 600 12; adv 400
shot 03-quick-settings
tap 600 760; adv 400

m stage overview >/dev/null; adv 600
shot 04-overview
m inject key tap Escape >/dev/null 2>&1; adv 600
m windows --json > "$OUT/windows.json"
id=$(python3 -c "import json;r=json.load(open('$OUT/windows.json'));v=r['result'];v=v.get('Ok',v);print(v[0]['id'])" 2>/dev/null)
[ -n "$id" ] && m stage single "$id" >/dev/null; adv 600

m osk show >/dev/null; adv 600
shot 05-osk
m osk hide >/dev/null; adv 600

m inject key tap XF86AudioRaiseVolume >/dev/null 2>&1; adv 100
shot 06-osd

m inject power-button press >/dev/null; adv 900
shot 07-power-menu
m inject power-button release >/dev/null; adv 100

kill $NEKO $MOCK 2>/dev/null; kill "$(cat "$RT/bus.pid")" 2>/dev/null
tail -5 "$RT/neko.log"
rm -rf "$RT"

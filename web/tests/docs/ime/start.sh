#!/bin/sh
set -eu
if [ "$#" -eq 0 ]; then
  export XDG_RUNTIME_DIR="$HOME/runtime"
  mkdir -p -m 700 "$XDG_RUNTIME_DIR"
  exec dbus-run-session -- xvfb-run -a -s "-screen 0 1280x900x24" sh "$0" start
fi

ibus-daemon -drx --panel=disable --emoji-extension=disable </dev/null
for i in $(seq 1 40); do
  if ibus engine hangul 2>/dev/null && [ "$(ibus engine)" = hangul ]; then
    exec node ime/check.mjs
  fi
  sleep 0.2
done
echo "한글 입력기 시작 실패" >&2
exit 1

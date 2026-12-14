#!/usr/bin/env bash
set -euo pipefail

# 실제 sudo, apt-get 또는 설치된 도구를 호출하지 않는다.
script=$(dirname "$0")/prepare-preview.sh
root=$(mktemp -d)
trap 'rm -rf -- "$root"' EXIT
mkdir "$root/bin" "$root/work"
for tool in awk chmod mkdir mktemp rm sed; do
  ln -s "$(command -v "$tool")" "$root/bin/$tool"
done

tools() {
  : >"$root/bin/pdftoppm"
  : >"$root/bin/pdfinfo"
  printf '#!/bin/sh\necho Input:\necho "  fd"\n' >"$root/bin/ffmpeg"
  chmod +x "$root/bin/"{pdftoppm,pdfinfo,ffmpeg}
}

mktemp() {
  command mktemp -d "$root/work/tmp.XXXXXXXX"
}

sed() {
  printf 'URIs: %s\nSuites: resolute resolute-security\nSigned-By: /test.gpg\n' "$uri" |
    command sed "$1" "$2"
}

sudo() {
  local call="$*"
  if [[ $call == "rm -rf -- $root/work/"* ]]; then
    command "$@"
    return
  fi
  if [[ $call == *Dir::Etc::sourcelist=* ]]; then
    local opts="-o Dir::Etc::sourcelist=$tmp/ubuntu.sources -o Dir::Etc::sourceparts=- -o Dir::State::lists=$tmp/lists"
    [[ -d $tmp/lists && $(<"$tmp/ubuntu.sources") == "$expected" ]] || exit 90
    call=${call/"$opts"/retry}
  fi
  case "$call" in
    'apt-get update') echo update >>"$root/log" ;;
    'timeout -k 10s 120s apt-get install -y --download-only poppler-utils ffmpeg')
      echo download >>"$root/log"
      return "$first" ;;
    'timeout -k 10s 120s apt-get retry update --error-on=any')
      echo refresh >>"$root/log"
      if [[ $scenario == index ]]; then return 100; fi ;;
    'timeout -k 10s 120s apt-get retry install -y --download-only poppler-utils ffmpeg')
      echo retry >>"$root/log"
      if [[ $scenario == exhausted ]]; then return 124; fi ;;
    'apt-get install -y --no-download poppler-utils ffmpeg'|'apt-get retry install -y --no-download poppler-utils ffmpeg')
      echo "${call%% install*}" >>"$root/log"
      if [[ $scenario == broken ]]; then return 100; fi
      tools
      if [[ $scenario == missing ]]; then rm "$root/bin/pdfinfo"; fi
      if [[ $scenario == protocol ]]; then printf '#!/bin/sh\necho Output:\necho fd\n' >"$root/bin/ffmpeg"; fi ;;
    *) exit 91 ;;
  esac
}

expected=$'URIs: https://archive.ubuntu.com/ubuntu/\nSuites: resolute resolute-security\nSigned-By: /test.gpg'
check() {
  local scenario=$1 first=$2 status calls uri=mirror+file:/etc/apt/apt-mirrors.txt
  if [[ $scenario == azure ]]; then uri=http://azure.archive.ubuntu.com/ubuntu/; fi
  rm -f "$root/bin/"{pdftoppm,pdfinfo,ffmpeg}
  : >"$root/log"
  if [[ $scenario == ready ]]; then tools; fi
  set +e
  (export PATH="$root/bin"; source "$script") >"$root/result" 2>&1
  status=$?
  set -e
  calls=$(<"$root/log")
  [[ $status == "$3" && ${calls//$'\n'/ } == "$4" && -z $(ls -A "$root/work") ]] ||
    { cat "$root/result" >&2; echo "실패 $scenario ($status) $calls" >&2; exit 1; }
  echo "통과 $scenario"
}

check ready 0 0 ''
check normal 0 0 'update download apt-get'
check azure 100 0 'update download refresh retry apt-get retry'
check mirror 124 0 'update download refresh retry apt-get retry'
check index 124 100 'update download refresh'
check exhausted 100 124 'update download refresh retry'
check broken 0 100 'update download apt-get'
check missing 0 1 'update download apt-get'
check protocol 0 1 'update download apt-get'

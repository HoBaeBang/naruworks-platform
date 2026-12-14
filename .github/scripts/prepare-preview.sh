#!/usr/bin/env bash
set -euo pipefail

preview_ready() {
  command -v pdftoppm >/dev/null &&
    command -v pdfinfo >/dev/null &&
    command -v ffmpeg >/dev/null &&
    ffmpeg -protocols 2>/dev/null | awk '/^Output:/ { output = 1 } !output && $1 == "fd" { found = 1 } END { exit !found }'
}

if preview_ready; then
  exit 0
fi

packages=(poppler-utils ffmpeg)
apt=(apt-get)
download() {
  # dpkg가 실행되지 않는 다운로드 구간만 중단할 수 있다.
  sudo timeout -k 10s 120s "${apt[@]}" install -y --download-only "${packages[@]}"
}

sudo apt-get update
if ! download; then
  echo '기본 미러 다운로드 실패 또는 시간 초과. Ubuntu 공식 저장소에서 한 번 더 시도합니다.'
  tmp=$(mktemp -d)
  trap 'sudo rm -rf -- "$tmp"' EXIT
  mkdir "$tmp/lists"
  chmod 755 "$tmp"
  # 러너의 배포판·보안 업데이트·서명 키는 그대로 두고 임시 사본의 미러만 바꾼다.
  sed -E 's#^(URIs:[[:space:]]+)(mirror\+file:/+etc/apt/apt-mirrors\.txt|https?://azure\.archive\.ubuntu\.com/ubuntu/?)([[:space:]]*)$#\1https://archive.ubuntu.com/ubuntu/#' \
    /etc/apt/sources.list.d/ubuntu.sources >"$tmp/ubuntu.sources"
  apt=(apt-get -o "Dir::Etc::sourcelist=$tmp/ubuntu.sources" -o Dir::Etc::sourceparts=-
           -o "Dir::State::lists=$tmp/lists")
  sudo timeout -k 10s 120s "${apt[@]}" update --error-on=any
  download
fi

sudo "${apt[@]}" install -y --no-download "${packages[@]}"
preview_ready || { echo 'Poppler 또는 fd 입력을 지원하는 FFmpeg가 필요합니다.' >&2; exit 1; }

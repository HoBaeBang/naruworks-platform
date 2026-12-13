#!/usr/bin/env bash
# 저장소 루트에서 명시적으로 실행한다. 기존 DB와 저장소는 사용하지 않는다.
set -euo pipefail
export POSTGRES_PASSWORD=$(openssl rand -hex 24)
container=$(docker run --rm -d -e POSTGRES_PASSWORD -p 127.0.0.1::5432 \
  --health-cmd='pg_isready -h 127.0.0.1 -U postgres' --health-interval=1s \
  --health-retries=30 postgres:16-alpine)
trap 'docker stop "$container" >/dev/null' EXIT
while true; do
  case $(docker inspect -f '{{.State.Health.Status}}' "$container") in
    healthy) break ;;
    starting) sleep 1 ;;
    *) echo "테스트용 PostgreSQL 시작 실패" >&2; exit 1 ;;
  esac
done
port=$(docker port "$container" 5432/tcp | cut -d: -f2)
export DATABASE_URL="postgres://postgres:${POSTGRES_PASSWORD}@127.0.0.1:${port}/postgres"
unset POSTGRES_PASSWORD
cargo test -p naru-http --test slice2_drive_integration drive_upload_boundaries -- --ignored --exact --nocapture

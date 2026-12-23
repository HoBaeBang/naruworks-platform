# Windows 홈 PC에서 개인용 NaruWorks 실행하기

Docker Desktop의 Linux 컨테이너에서 실행한다. 기본 주소는 **http://127.0.0.1:18086** 이다. 웹만 루프백에 게시하며 PostgreSQL 16과 API는 프로젝트 내부에서만 연결한다. 기존 개발용 `docker-compose.yml`은 DB 전용으로 그대로 둔다. 두 파일을 합치지 않는다.

## 1. 설치 상태와 버전 확인

Windows PowerShell에서 저장소 루트로 이동한다. 아래 예시는 PowerShell 5.1 이상, Docker Engine 28 이상과 Compose v2.40 기준이다. [구버전의 루프백 공개 문제](https://docs.docker.com/engine/network/port-publishing/) 때문에 엔진 버전도 확인한다.

```powershell
$ErrorActionPreference = 'Stop'
docker context show
docker version
docker info --format '{{.OSType}}/{{.Architecture}}'
docker compose version
docker compose ls -a
docker ps -a --format '{{.Names}} {{.Ports}}'
docker volume ls
docker network ls
Get-NetTCPConnection -LocalPort 18086 -State Listen -ErrorAction SilentlyContinue
Get-PSDrive -PSProvider FileSystem
Get-ChildItem Env: | Where-Object Name -Match '^(PRIVATE_|COMPOSE_)' | Select-Object Name
```

- 현재 엔진이 이 PC의 `linux`인지, Docker 디스크와 백업 디스크에 공간이 충분한지 확인한다. Windows 컨테이너 모드나 원격 엔진이면 중단한다. Mac도 Linux 엔진을 사용한다. CPU 종류를 강제하지 않는다.
- 최초 실행 전 `naruworks-private` 프로젝트와 같은 접두사의 컨테이너·네트워크·볼륨, 웹 포트가 비어 있어야 한다. 개발 DB와 구 서비스는 그대로 둔다. 충돌하면 새 프로젝트 이름과 빈 포트를 정한다. 배포 후에는 같은 프로젝트 이름을 유지해야 같은 볼륨을 찾는다. 셸에 남은 `PRIVATE_*` 값이 환경 파일을 덮어쓸 수 있으므로 깨끗한 세션을 쓴다.
- Mac에서 검증한 앱 기준은 `0f88ed7`이며, 이 버전에 배포 설정을 추가했다. 실제 설치에는 배포 파일까지 포함한 승인된 커밋을 쓴다.

다음 예시는 로컬 Git에 있는 커밋 하나에서 빌드 입력과 배포 설정을 함께 꺼낸다. 개발 브랜치나 미추적 파일은 건드리지 않는다. 배포할 때 사용한 전체 커밋 ID를 기록한다.

```powershell
$Root = Join-Path $HOME 'NaruPrivate'
$Revision = Read-Host '승인된 배포 커밋 ID 40자리'
if ($Revision -notmatch '^[0-9a-f]{40}$') { throw '커밋 ID를 확인하세요' }
$Release = Join-Path $Root $Revision
New-Item -ItemType Directory -Path $Release | Out-Null
$Archive = Join-Path $Root "$Revision.zip"
git archive --format=zip --output=$Archive $Revision Cargo.toml Cargo.lock Dockerfile .dockerignore crates web docker-compose.private.yml .env.private.example
if ($LASTEXITCODE) { throw '지정한 커밋의 소스가 필요합니다' }
Expand-Archive -LiteralPath $Archive -DestinationPath $Release
Set-Location $Release
Get-FileHash docker-compose.private.yml,.dockerignore,web/.dockerignore
```

커밋, 배포 파일 해시, Docker 버전과 이전 배포 폴더를 함께 보관한다. 기반 이미지와 PostgreSQL은 다이제스트로, 앱 의존성은 두 잠금 파일로 고정했다. OS 패키지는 빌드 시점에 따라 달라질 수 있다. 정확한 복귀가 필요하면 아래 이미지 보관 단계도 수행한다.

## 2. 최초 환경 준비

개인용 Compose는 `PRIVATE_OWNER_EMAIL`에 소유자의 기본 Gmail 주소 한 개를 요구한다. 아래 생성 절차 후 운영자 전용 환경 파일에 직접 입력한다. 기존 설치도 업그레이드 전에 추가한다. 누락되면 Compose 검증이 실패하고 형식이 잘못되면 API가 기동하지 않는다. 외부 연결 전에는 새 이미지로 비로그인 차단을 확인한다. 이전 이미지로 복귀할 때는 먼저 외부 연결을 끊는다.

`$Root`는 동기화·공유 경로 밖에 두고 운영자만 읽도록 권한을 확인한다. 아래 명령은 최초 한 번만 실행한다. 서버를 재배포할 때 기존 값을 재사용한다.

```powershell
$PrivateEnv = Join-Path $Root '.env.private'
if (Test-Path $PrivateEnv) { throw '기존 설정을 보호하려고 생성을 중단합니다' }
function New-NaruRandomHex {
    $bytes = New-Object byte[] 32
    $rng = [Security.Cryptography.RandomNumberGenerator]::Create()
    try { $rng.GetBytes($bytes) } finally { $rng.Dispose() }
    [BitConverter]::ToString($bytes).Replace('-', '').ToLowerInvariant()
}
$template = Get-Content -Raw -Encoding UTF8 .env.private.example
$template = $template.Replace('PRIVATE_DB_PASSWORD=', "PRIVATE_DB_PASSWORD=$(New-NaruRandomHex)")
$template = $template.Replace('PRIVATE_CSRF_SECRET=', "PRIVATE_CSRF_SECRET=$(New-NaruRandomHex)")
[IO.File]::WriteAllText($PrivateEnv, $template, [Text.UTF8Encoding]::new($false))
Remove-Variable template
```

DB 비밀번호는 URL에도 그대로 들어가므로 64자리 16진수를 유지한다. 기존 DB의 암호는 환경 파일만 바꿔도 변경되지 않는다. CSRF 비밀값은 공유 링크 키에도 쓰인다. 두 값과 로그인 설정은 암호화해 백업과 별도 보관한다. Docker 접근 권한이 있으면 컨테이너 환경도 볼 수 있다. 전체 `config`, `inspect` 결과와 인증 로그를 공유하지 않는다.

## 3. 기동과 확인

새 PowerShell 세션에서는 배포 폴더로 이동하고 다음 블록으로 변수와 함수를 준비한다. 프로젝트 이름, 배포 폴더와 환경 파일을 명시해서 다른 폴더의 개발 설정과 분리한다.

```powershell
$ErrorActionPreference = 'Stop'
$Release = (Get-Location).Path
$Root = Split-Path $Release -Parent
$PrivateEnv = Join-Path $Root '.env.private'
$Project = 'naruworks-private'
$ComposeFile = Join-Path $Release 'docker-compose.private.yml'
function Invoke-NaruPrivate {
    docker compose -p $Project --env-file $PrivateEnv -f $ComposeFile @args
    if ($LASTEXITCODE) { throw "개인용 Compose 실패 ($LASTEXITCODE)" }
}
Invoke-NaruPrivate config --quiet
```

최초 기동 또는 새 버전 설치 시 아래 두 명령을 실행한다. 실행 중인 이미지 태그가 교체되므로 재배포 전에는 반드시 4절부터 진행한다.

```powershell
Invoke-NaruPrivate build
Invoke-NaruPrivate up -d --no-build --wait --wait-timeout 180
```

상태 확인은 빌드 없이 다음 명령만 실행한다.

```powershell
Invoke-NaruPrivate ps -a
Invoke-NaruPrivate images
$Base = 'http://' + (Invoke-NaruPrivate port web 8080)
Invoke-RestMethod "$Base/livez"
Invoke-RestMethod "$Base/readyz"
(Invoke-WebRequest -UseBasicParsing "$Base/login").StatusCode
Invoke-NaruPrivate exec -T postgres psql -U naru_private -d naru_private -c 'SELECT count(*), bool_and(success) FROM _sqlx_migrations'
Invoke-NaruPrivate logs --tail 100 --since 10m naru-api naru-worker web postgres
```

PostgreSQL이 TCP를 받으면 API가 내장 SQLx 이행을 실행한다. `/readyz`에서 DB 조회가 성공해야 워커와 웹이 시작한다. 네 서비스 모두 `healthy`, 응답은 차례대로 `ok`, `ready`, 200이어야 한다. 이행 결과는 위 기준에서 80건 모두 성공이다. API와 워커는 같은 DB와 `storage` 볼륨의 `/data/storage`를 UID 10001로 사용한다. 워커 검사는 프로세스·쓰기 권한·DB 포트까지만 확인한다. 약 1분마다 `naru-worker heartbeat`의 `db_ready`가 참인지 보고, 로그인 후 이미지 업로드와 썸네일 생성까지 확인한다.

### 접속 허용과 실인증은 별도 작업

- 기본값은 로그인 전 기동 시험용이다. `PRIVATE_WEB_PORT`를 바꾸면 빈 `PRIVATE_PUBLIC_ORIGIN`은 해당 루프백 포트를 따라간다. 외부 URL이 필요하면 승인된 HTTPS 출처만 경로 없이 지정한다. 앱은 이 값에서 Secure 쿠키 여부를 결정한다.
- CO-03에서 웹 클라이언트의 리디렉션 URI를 **실제 출처 + `/api/v1/auth/google/callback`** 과 일치시킨다. `PRIVATE_GOOGLE_CLIENT_ID`와 `PRIVATE_GOOGLE_CLIENT_SECRET`을 함께 채운다. `PRIVATE_ADMIN_EMAILS`에는 해당 Google 계정을 쉼표로 구분해 넣고 `Invoke-NaruPrivate up -d --no-build --wait` 후 다시 로그인한다. 관리자 메뉴에서 **관리 → 서비스 노출 관리 → 나루닥스 → 서비스 노출**을 선택한다. 기본은 숨김이며 노출하면 홈의 Litpage 항목은 숨겨진다.
- Google이 확인한 주소가 소유자와 일치해야 가입과 세션 발급이 가능하다. 기존 세션도 검사하며 공개 링크·폼과 문서 실시간 연결에도 소유자 세션이 필요하다. 관리자 목록은 별도 권한이다. 일반 배포에서는 `NARU_PRIVATE_OWNER_EMAIL`이 없으면 기존 가입 정책을 유지한다. 외부 연결 시 상태 검사는 내부로 제한한다. CO-01·02와 TLS 설정은 별도로 승인받는다. 라우터 포트 개방이나 DB·API 직접 공개는 필요 없다.
- 현재 Caddy는 내부 HTTP를 사용한다. 앞단에서 외부 Host(포트 포함), Origin과 WebSocket 업그레이드를 보존한다. Caddy가 `/api/*`, `/oidc/*`, 두 상태 경로를 `naru-api:8080`으로 보낸다. 실제 주소에서 Google 왕복, 로그아웃, 두 탭의 문서 `/api/v1/docs/documents/{id}/live` 응답 101, 동시 편집·재연결을 확인한다. 재기동 중인 로그인은 처음부터 다시 시작한다.

## 4. 쓰기를 멈추고 DB와 파일 함께 보관하기

개인 서버 전체를 같은 시점으로 되돌리기 위한 **수동 복구본**이다. 세션·공유 링크·내부 작업까지 포함하므로 민감한 자료로 다룬다. 제품 명세의 선별 백업, 30일 만료나 자동 삭제 원장 재적용은 수행하지 않는다. 예약 실행도 설정하지 않는다.

1. 업로드·편집 완료를 확인하고 외부 연결과 열린 문서 탭을 닫는다. DB에 따로 쓰는 클라이언트가 없어야 한다.
2. 아래에서 쓰기 주체가 모두 정상 종료한 후에만 덤프와 파일 보관을 시작한다. 종료 실패, 강제 종료, 디스크 부족이나 중간 오류가 있으면 해당 세트를 폐기하고 원인 해소 후 새 폴더에서 다시 시작한다. PowerShell의 바이너리 리디렉션은 사용하지 않는다.

```powershell
$Backup = Join-Path $Root ('backup-' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
New-Item -ItemType Directory -Path $Backup | Out-Null
Invoke-NaruPrivate stop web naru-api naru-worker
Invoke-NaruPrivate ps -a
$Stopped = @(Invoke-NaruPrivate ps -a --status exited --format '{{.Service}} {{.ExitCode}}' web naru-api naru-worker)
if ($Stopped.Count -ne 3 -or ($Stopped -notmatch ' 0$')) { throw '서비스 종료 상태를 확인하세요' }
Invoke-NaruPrivate exec -T postgres pg_dump -U naru_private -d naru_private -Fc -f /tmp/private.dump
Invoke-NaruPrivate cp postgres:/tmp/private.dump "$Backup/db.dump"
Invoke-NaruPrivate exec -T postgres rm /tmp/private.dump
Invoke-NaruPrivate run --rm --no-deps -T -v "${Backup}:/backup" --entrypoint tar naru-api -C /data/storage -cf /backup/storage.tar .
Get-FileHash "$Backup/db.dump","$Backup/storage.tar" | Select-Object @{n='File';e={Split-Path $_.Path -Leaf}},Hash | Export-Csv "$Backup/hashes.csv" -NoTypeInformation
Invoke-NaruPrivate images | Out-File "$Backup/images.txt"
Split-Path $Release -Leaf | Out-File "$Backup/revision.txt"
```

3. 세 파일 `db.dump`, `storage.tar`, `hashes.csv`와 버전 기록을 한 세트로 암호화해 다른 디스크에도 보관한다. 이미지까지 보존할 경우 다음 빌드 **전에** 현재 배포의 태그와 `images`의 ID가 일치하는지 확인하고 아래를 실행한다. 단순 백업이면 3절의 `up`과 상태 확인을 다시 실행한다. 업그레이드 예정이면 중지 상태를 유지한다.

```powershell
docker image save -o "$Backup/app-images.tar" "${Project}-naru-api:latest" "${Project}-naru-worker:latest" "${Project}-web:latest"
if ($LASTEXITCODE) { throw '배포 이미지 저장 실패' }
```

## 5. 별도 프로젝트에서 복원 점검

백업 당시의 배포 폴더에서 3절의 변수와 함수를 준비한다. `$Backup`은 복원할 절대 경로로 지정한다. 예시는 기존 세션의 값을 이어 쓴다. 새 프로젝트 이름과 빈 포트로 복원하며 운영 볼륨은 마운트하지 않는다. 복원용 환경 파일은 예시에서 별도로 만들어 동일한 소유자 주소, DB용 새 난수와 백업 당시 CSRF 비밀값을 넣고 포트를 18087로 지정한다. 외부 출처와 Google·관리자 값은 비운다.

```powershell
$RestoreProject = 'naru-restore-' + (Get-Date -Format 'yyyyMMddHHmmss')
$RestoreEnv = Join-Path $Root '.env.private.restore'
Get-NetTCPConnection -LocalPort 18087 -State Listen -ErrorAction SilentlyContinue
if (!(Test-Path $RestoreEnv)) { Copy-Item .env.private.example $RestoreEnv }
notepad.exe $RestoreEnv
```

저장 후 계속한다. 새 프로젝트가 기존 자원과 겹치거나 해시가 다르면 중단한다.

```powershell
function Invoke-NaruRestore {
    docker compose -p $RestoreProject --env-file $RestoreEnv -f $ComposeFile @args
    if ($LASTEXITCODE) { throw "복원 Compose 실패 ($LASTEXITCODE)" }
}
$Hashes = Import-Csv "$Backup/hashes.csv"
foreach ($File in 'db.dump','storage.tar') {
    $Expected = ($Hashes | Where-Object File -eq $File).Hash
    if ((Get-FileHash "$Backup/$File").Hash -ne $Expected) { throw "$File 검증 실패" }
}
Invoke-NaruRestore config --quiet
if (Invoke-NaruRestore ps -a -q) { throw '이미 사용 중인 프로젝트입니다' }
$ExistingVolumes = docker volume ls -q --filter "name=${RestoreProject}_"
if ($LASTEXITCODE -or $ExistingVolumes) { throw '빈 복원 환경을 확인하세요' }
Invoke-NaruRestore build
Invoke-NaruRestore up -d --no-build --wait postgres
Invoke-NaruRestore cp "$Backup/db.dump" postgres:/tmp/private.dump
Invoke-NaruRestore exec -T postgres pg_restore -U naru_private -d naru_private --exit-on-error --single-transaction /tmp/private.dump
Invoke-NaruRestore exec -T postgres rm /tmp/private.dump
Invoke-NaruRestore run --rm --no-deps -T -v "${Backup}:/backup:ro" --entrypoint tar naru-api -C /data/storage -xf /backup/storage.tar
Invoke-NaruRestore run --rm --no-deps -T -v "${Backup}:/backup:ro" --entrypoint tar naru-api -C /data/storage -df /backup/storage.tar
Invoke-NaruRestore exec -T postgres psql -U naru_private -d naru_private -c 'SELECT count(*), bool_and(success) FROM _sqlx_migrations'
Invoke-NaruRestore up -d --no-build --wait naru-api web
Invoke-RestMethod 'http://127.0.0.1:18087/readyz'
Invoke-NaruRestore ps -a
```

`tar -d`의 차이가 없어야 한다. 서비스 상태와 데이터 건수를 원본 기록과 비교한다. 실제 문서 열기와 첨부 다운로드는 별도 인증 환경에서 점검한다. 같은 호스트의 쿠키는 포트 사이에 공유될 수 있으므로 별도 브라우저 프로필을 쓴다. 점검 후 `Invoke-NaruRestore down`으로 정지한다. 복원 볼륨과 설정도 민감 자료이므로 시험용 이름과 소유자를 확인한 뒤 별도로 정리한다.

실제 복구 전에는 백업 이후 쓰기 손실을 평가하고 최신 `deletion_events`와 대조해 영구 삭제를 재적용한다. 기존 세션·공개 링크·권한과 대기 작업 재실행 위험을 검토한 뒤에만 외부 접속과 워커를 허용한다. 확인할 수 없으면 격리 상태를 유지한다.

## 6. 재배포, 정지와 복귀

- **재배포** 전에 4절 백업과 5절 복원 점검을 끝낸다. 새 승인 커밋을 1절처럼 새 폴더에 준비한다. 이전 워커와 API가 중지됐는지 확인한 후 같은 프로젝트 이름과 같은 환경 파일로 새 폴더에서 3절을 반복한다. 앱 버전이 같고 설정만 바꿨다면 빌드는 생략한다. `restart`만으로는 설정이 바뀌지 않는다.
- **정지**는 `Invoke-NaruPrivate stop`, 컨테이너와 네트워크까지 제거하려면 `Invoke-NaruPrivate down`을 쓴다. 볼륨 삭제 옵션과 일괄 정리 명령은 쓰지 않는다. 재개는 `Invoke-NaruPrivate up -d --no-build --wait` 후 3절의 상태 확인을 반복한다.
- **복귀**할 때는 새 버전의 쓰기를 막고 상태를 별도로 보관한다. DB와 파일이 바뀌지 않았다면 이전 배포 폴더와 설정으로 돌아가 보관한 이미지를 `docker image load -i "$Backup/app-images.tar"`로 불러오고 같은 프로젝트에서 빌드 없이 재개한다. 이미지가 없으면 이전 버전을 다시 빌드한다. 이행이 시작됐거나 변경 여부가 불명확하면 새 DB에 과거 앱을 연결하지 않는다. 5절에 따라 이전 버전과 같은 시점의 세트를 새 프로젝트에 복구하고 검증 후 기존 서비스를 내린다. 복구 프로젝트에 실제 접속 설정을 적용하고 해당 이름과 볼륨을 새 운영 기준으로 기록한다.
- **Windows 재부팅** 후에는 [Docker Desktop 로그인 시 시작 설정](https://docs.docker.com/desktop/settings-and-maintenance/settings/)과 실제 엔진 기동 여부를 확인한다. 로그인 전·로그아웃·절전 중 가용성을 전제하지 않는다. [unless-stopped](https://docs.docker.com/engine/containers/start-containers-automatically/)는 수동 정지한 서비스를 다시 켜지 않으며 비정상 헬스 판정만으로 재시작하지 않는다. 엔진 재시작은 Compose의 시작 순서도 보장하지 않는다. 재로그인 후 3절의 상태·워커 로그를 확인하고 필요하면 `up`을 다시 실행한다. 상시 가동 여부는 실제 PC에서 재부팅과 절전 복귀까지 시험한 뒤 판단한다.

# NaruWorks 시스템 아키텍처 & 기술 설계 (`03-ARCHITECTURE`)

> 이 문서는 [01-SPEC.md](01-SPEC.md)의 모든 요구사항(1차 MVP, `DEC-001~135`)을 구현하기 위한 **유일한 최신 기술 설계서**입니다.  
> 백엔드는 **Rust (`Axum`)**, 프런트엔드는 **React (`Vite + TypeScript + Tailwind CSS`)**, 데이터베이스는 **PostgreSQL**을 사용하며, 기존 Java·Keycloak·구 Next.js 레거시는 전면 교체합니다.

---

## 1. 기술 스택 및 각 기술의 역할

프로젝트에 들어가는 모든 기술이 **정확히 어떤 역할을 맡고 왜 선택했는지** 한눈에 볼 수 있게 정리합니다.

### 1.1 백엔드 (Rust)

| 기술 / 크레이트 | 분류 | NaruWorks에서의 역할 | 선택 이유 |
| --- | --- | --- | --- |
| **Rust** | 언어 | 백엔드 API 서버와 백그라운드 워커 전체 작성 | 메모리 누수·데이터 경합을 컴파일 단계에서 차단하며, 단일 홈서버에서 매우 적은 RAM/CPU로 안정적 운영 가능 |
| **`tokio`** | 비동기 런타임 | 수많은 HTTP 연결, 1 GiB 파일 스트리밍 디스크 I/O, 백그라운드 주기 작업(만료 삭제·썸네일·백채널 재시도)을 동시에 실행하는 엔진 | Rust 비동기 생태계의 사실상 표준. 스레드 블로킹 없이 동시 접속 20명 + 대용량 스트리밍 처리 |
| **`axum`** | 웹 프레임워크 | REST API(`/api/v1/*`) 및 OIDC Provider(`/oidc/*`) 라우팅, 요청 파싱, 스트리밍 응답, 의존성 주입(`State`) | Tokio 팀 공식 유지보수. 매크로 마법이 없어 컴파일 오류가 명확하고, 스트리밍 업로드와 미들웨어 조합이 가장 깔끔함 |
| **`tower` / `tower-http`** | HTTP 미들웨어 | 요청 상관 ID(`X-Request-Id`), 구조화 요청 로그(`TraceLayer`), 타임아웃, 바디 제한, 보안 헤더, 레이트 리밋(공개 링크 보호) | `axum`과 네이티브로 결합되어 모든 라우트에 일관된 보안·관측 정책을 계층적으로 적용 |
| **`sqlx`** | DB 드라이버 & 마이그레이션 | PostgreSQL 비동기 쿼리 실행, 트랜잭션 제어, `sqlx migrate` 기반 스키마 버전 관리 | ORM 추상화 없이 순수 SQL로 동시성(이름 충돌, 코드 일회성 소비, 정지-갱신 직렬화)과 인덱스를 정밀하게 제어 |
| **`utoipa`** | OpenAPI 생성기 | Rust 라우트·요청/응답 구조체에서 **OpenAPI 3.1 명세(`openapi.yaml`) 자동 생성** | API 문서와 실제 서버 코드가 어긋나는 문제를 원천 차단하고, 프런트엔드 타입 검증 기준으로 활용 |
| **`tracing`** | 구조화 로깅·추적 | JSON 형식 구조화 로그 출력, 요청·작업 단위 스팬(span) 추적, 민감 정보(토큰·이메일·링크 키) 마스킹 | 장애 발생 시 `request_id` 하나로 HTTP 요청부터 DB·워커 처리까지 일관되게 추적 |
| **`openidconnect` / `jsonwebtoken` / `hmac`·`sha2`** | 인증·암호화 | ① Google OIDC 로그인 검증(RP), ② 나루 자체 OIDC Provider(OP)의 `RS256` ID 토큰·JWKS·로그아웃 토큰 서명/검증, ③ 세션 쿠키 다이제스트 및 HMAC CSRF 토큰 검증 | Keycloak과 전용 DB를 완전히 제거하고, 나루 백엔드가 회원 상태·세션·Litpage SSO를 한 DB에서 일관되게 통제 |
| **`tokio::fs` + `ObjectStore` 트레이트** | 파일 저장소 | 1 GiB 파일 스트리밍을 임시 경로에 기록 후 원자적 확정(실패 시 정리). 1차는 로컬 디스크에 저장하되 내부 인터페이스로 추상화 | 100명·단일 홈서버 규모에서 MinIO/S3 운영 부담을 없애면서도, 향후 S3/MinIO로 코드 수정 최소화해 교체 가능 |
| **`comrak` / `csv` / `zip`** | 문서 패키징 | Litpage 작업물을 사용자 가독용 Markdown(`.md`)·CSV(`.csv`)로 저장하고, 복원 메타데이터를 ZIP 사이드카(`.naru-meta.zip`)에 담아 무손실 재열기 지원 | 오픈소스를 바꿔도 표준 파일이 드라이브에 남으면서, Litpage 재열기 시 고유 속성 손실 0건 보장 |
| **`image` / `ffmpeg` / `pdf` 렌더러** | 미디어 처리 | 백그라운드 워커에서 대표 썸네일 생성 및 다운로드 금지 공유용 화면 렌더링(원본 미전송) | 무거운 변환 작업을 HTTP 요청에서 분리해 화면 이동 p95 ≤ 2초 유지 |

### 1.2 프런트엔드 (TypeScript)

| 기술 | 분류 | NaruWorks에서의 역할 | 선택 이유 |
| --- | --- | --- | --- |
| **React + TypeScript** | UI 프레임워크 | 로그인·홈·드라이브·공유·프로필·관리자 전 화면(16개)과 공통 헤더·푸터 컴포넌트 구현 | 연동 오픈소스인 **Litpage 역시 React + TypeScript** 기반이라 공통 헤더·푸터·디자인 토큰·아이콘을 가장 자연스럽게 공유 |
| **Vite** | 빌드 도구 | 초고속 로컬 개발 서버 및 프로덕션 정적 자산(`dist/`) 번들링 | 로그인 기반 워크스페이스 앱에서 SSR(Next.js)의 서버-세션 복잡도 없이 정적 파일 + 동일 오리진 API 프록시로 단순·고속 배포 |
| **Tailwind CSS** | 스타일링 | `02-DESIGN.md`의 시맨틱 CSS 변수(라이트/다크·WCAG 2.1 AA)를 반응형 유틸리티로 일관 적용 | Google Stitch 출력 HTML/CSS를 프로덕션 컴포넌트로 이식하기 가장 빠르고 유지보수 쉬움 |
| **TanStack Query** | 서버 상태 관리 | 드라이브 목록·공유 목록·프로필·관리자 목록 조회 캐싱, 뮤테이션 후 자동 갱신, 세션 만료/CSRF 갱신 연동 | 로딩·오류·빈 상태와 목록 갱신 로직을 선언적으로 통일 |
| **React Router** | 라우팅 | 클라이언트 페이지 전환, 비로그인 접근 시 `returnTo` 보존, 기로그인 시 홈 이동, 비관리자 URL 접근 시 홈 리다이렉트 | `01-SPEC.md`의 모든 접근 제어·복귀 규칙을 라우트 가드 한 곳에서 관리 |
| **i18next** | 국제화(i18n) | 한국어/영어 번역 키 관리, 미설정 시 기기 언어 감지, 로그인 후 계정 언어 우선 적용 | 로그인·비로그인 링크 보기·차단 안내·법적 문서까지 일관된 한·영 전환 |

### 1.3 데이터베이스·인프라

| 기술 | 분류 | NaruWorks에서의 역할 | 선택 이유 |
| --- | --- | --- | --- |
| **PostgreSQL** | 주 데이터베이스 | 회원·세션·OIDC·카테고리·드라이브 메타데이터·리비전·공유·공개링크·감사 기록·삭제 원장·백그라운드 잡 큐 저장 | 단일 DB 트랜잭션으로 정지-갱신 직렬화, OIDC 코드 일회성 소비, 이름 충돌 해결, 멱등 잡 실행까지 전부 해결(별도 Redis 불필요) |
| **Docker Compose** | 로컬·운영 실행 | `naru-api`, `naru-worker`, `web`(정적), `litpage`, `postgres` 컨테이너 통합 구동 및 일일 백업 실행 | 홈서버 단일 머신에서 재현 가능한 배포·롤백 환경 제공 |
| **Cloudflare + Caddy** | 도메인·프록시·HTTPS | 도메인(`CO-01`), 프록시/터널(`CO-02`), TLS 종단, 동일 오리진 경로 분기(`/`, `/api/v1`, `/oidc`, `/litpage`) | 브라우저 동일 오리진 쿠키(`SameSite=Lax`)와 CSRF 보안 계약을 깔끔하게 유지 |
| **GitHub Actions** | CI 게이트 | PR마다 Rust(`fmt`, `clippy`, `test`, `sqlx migrate`) + Frontend(`lint`, `typecheck`, `build`) + Docker 빌드 자동 검증 | 머지 전 회귀 오류와 비밀 값 유출 차단 |

---

## 2. 시스템 전체 구조 및 저장소 레이아웃

### 2.1 논리 아키텍처

```mermaid
flowchart LR
    U["사용자 (회원 · 관리자 · 비회원)"] --> P["Cloudflare / 리버스 프록시 (HTTPS 동일 오리진)"]
    P -->|"/ (정적 웹)"| W["React SPA (web/)"]
    P -->|"/api/v1/* · /oidc/*"| A["naru-api (Rust Axum)"]
    P -->|"/litpage/*"| L["Litpage (연동 오픈소스 · 새 OIDC RP)"]

    W -->|"동일 오리진 쿠키 + X-CSRF-Token"| A
    A -->|"Google OIDC 로그인"| G["Google OAuth (CO-03)"]
    A <-->|"SSO B-1 (OP/RP · 백채널 로그아웃 · 자동 저장)"| L
    A --> DB["PostgreSQL"]
    A --> FS["로컬 파일 저장소 (ObjectStore 포트)"]
    J["naru-worker (Rust Tokio)"] --> DB
    J --> FS
    J -.->|"백채널 로그아웃 재시도"| L
```

### 2.2 저장소 디렉토리 구조 (신규 구현 기준)

```text
naruworks-platform/
  docs/                  # 유일한 최신 마스터 문서 4종 (01-SPEC ~ 04-CHECKLIST)
  Cargo.toml             # Rust 워크스페이스 루트
  crates/
    naru-core/           # 도메인 모델, 비즈니스 규칙, 유스케이스, 포트(트레이트) — 외부 프레임워크 비의존
    naru-adapters/       # sqlx PostgreSQL 영속성 + migrations/, Google/OIDC 어댑터, 로컬 FS ObjectStore, 잡 러너
    naru-http/           # Axum 라우터, DTO, utoipa OpenAPI, CSRF/세션/로깅 미들웨어, 오류 매핑
    naru-api/            # HTTP API 서버 실행 바이너리
    naru-worker/         # 백그라운드 워커 실행 바이너리 (만료 삭제·썸네일·백업·백채널 재시도·경보)
  web/                   # 신규 React + Vite + TypeScript + Tailwind 프런트엔드
  services/litpage/      # 연동 오픈소스 Litpage (Keycloak RP 제거 → 나루 OP용 새 RP + 공통 셸 부착)
  docker-compose.yml     # 신규 Rust + React + Litpage + PostgreSQL 실행 구성
  _legacy/               # 과거 Java·Next.js·Keycloak·구 문서 아카이브 (작업 시 참조 금지)
```

- **의존성 규칙 (헥사고날/포트-어댑터)**: `naru-core`는 `axum`, `sqlx`, `utoipa`를 의존하지 않습니다. `naru-http`와 `naru-adapters`가 `naru-core`의 포트를 구현하고, `naru-api`·`naru-worker`가 진입점에서 조립합니다.

---

## 3. 인증·세션·정지·Litpage SSO (B-1) 설계

### 3.1 Google 로그인 & 나루 세션
1. **Google OIDC RP**: `GET /api/v1/auth/google/start?returnTo=...` → 서버가 일회용 `state`, `nonce`, PKCE `S256` verifier를 생성하고 임시 `HttpOnly` 쿠키에 바인딩 → `GET /api/v1/auth/google/callback`에서 ID 토큰 검증 후 `google_subject`(`sub`)로 회원 식별.
2. **세션 쿠키(`naru_session`)**: CSPRNG 256비트 불투명 토큰 발급, DB에는 SHA-256 다이제스트만 저장. 쿠키 속성은 `Secure; HttpOnly; SameSite=Lax; Path=/` (host-only).
3. **CSRF 보호(`X-CSRF-Token`)**: 서버 전용 CSRF 키 + 세션 쿠키 값의 HMAC-SHA-256으로 산출. `GET /api/v1/auth/session` 응답 헤더로 전달해 브라우저 메모리에만 보관하며, 모든 인증 변경 요청에서 상수 시간 비교 검증.
4. **세션 수명**: `min(last_activity_at + 7일, login_started_at + 30일)` (UTC 경과 시간 기준). 자동 폴링·세션 갱신은 `last_activity_at`을 연장하지 않음.
5. **정지 회원 5분 상한 차단 (`DEC-098·127·135`)**:
   - 정지 저장 자체로 열린 세션을 즉시 강제 삭제하지 않되, **재로그인 · 세션 갱신(`POST /api/v1/auth/session/refresh`) · OIDC 인가/토큰/UserInfo · Litpage 진입** 시 DB의 최신 `members.suspended`를 직렬화 조회해 즉시 차단(`403 MEMBER_SUSPENDED`).
   - 액세스 토큰 및 세션 재판정 주기를 **5분 이내**로 설정해 정지 확정 후 최대 5분 안에 열린 세션의 차단 지점에 반영되도록 보장.
   - 열린 세션으로 Litpage 직접 진입 차단 시 `WF-10`으로 이동시키지 않고 진입 위치에서 차단 안내 반환.

### 3.2 Litpage SSO (B-1: 나루 얇은 OP + Litpage 새 RP)
- **OP 엔드포인트**:
  - `GET /.well-known/openid-configuration` (Discovery)
  - `GET/POST /oidc/authorize` (PKCE `S256`, 등록 URI 완전 일치, 정지 시 `access_denied`)
  - `POST /oidc/token` (`client_secret_basic`, 코드 일회성 소비, 리프레시 토큰 회전 — 재사용 감지 시 해당 `family_id` 전체 폐기)
  - `GET /oidc/jwks` (`RS256` 공개 키, 활성 키 + 정상 회전 유예 키 게시)
  - `GET/POST /oidc/userinfo` (UserInfo 전용 불투명 Bearer 토큰, `sub` 반환, 정지/만료 시 `401`)
  - `GET/POST /oidc/end-session` (RP 시작 로그아웃)
- **수명**: 인가 코드 60초 · ID 토큰 5분 · 액세스 토큰 5분 · 리프레시 토큰 24시간(항상 원본 나루 세션 만료로 상한 클램핑).
- **현재 기기 통합 로그아웃**: `POST /api/v1/auth/logout` 시 현재 `sessions.id`(`sid`)만 폐기하고 동일 트랜잭션에 `oidc_logout_deliveries` 행을 기록 → `naru-api`/`naru-worker`가 Litpage RP `POST /oidc/backchannel-logout`으로 서명된 `logout_token` 전송 → Litpage가 해당 `sid`의 세션과 WebSocket 연결을 즉시 종료(타 기기 세션은 유지).

---

## 4. 드라이브·업로드·공유·Litpage 저장 설계

### 4.1 1 GiB 업로드 및 Cloudflare 예외 분할 업로드 (`DEC-086·090·106~108·122·128`)
- **기본 경로 (단일 요청 스트리밍)**: `POST /api/v1/drive/uploads/file` (`multipart/form-data`). 서버는 실수신 바이트를 세며 `ObjectStore` 임시 파일에 스트리밍 기록(목표 메모리 증가 ≤ 64 MiB). `0 B`는 `422`, `> 1,073,741,824 B`는 즉시 중단 후 `413` 반환 및 임시 파일 삭제.
- **분할 업로드 예외 (`DEC-122`)**: `CO-02` Cloudflare 플랜의 요청 본문 한도(예: Free/Pro 100 MB)로 1 GiB 단일 요청이 막히는 경우, 클라이언트가 내부적으로 청크(예: 50 MiB 이하)로 나누어 `POST /api/v1/drive/uploads/sessions` → `PUT /api/v1/drive/uploads/sessions/{uploadId}/parts/{partNumber}` → `POST .../complete`로 전송.
  - **UI 계약 (`DEC-128`)**: 단일·분할 예외 모두 화면에는 **진행률(%) 없이 '업로드 중' 상태와 취소 버튼**만 표시하며, 실패 시 이어 올리기 없이 임시 청크를 정리하고 처음부터 재선택.
- **폴더 통째 업로드**: 상대 경로 계층을 보존해 생성하며, `0 B`와 `1 GiB` 초과 파일만 제외해 응답의 `skipped` 목록에 사유와 함께 반환.
- **이름 충돌 자동 넘버링**: 동일 부모 폴더 내 같은 이름이 있으면 DB 유니크 제약/트랜잭션으로 `(1)`, `(2)` 순의 첫 빈 번호 부여.

### 4.2 공유·충돌 사본·화면용 보기 (`DEC-095·109·112·123·124·130·133`)
- **공유받은 파일**: `GET /api/v1/drive/shared-with-me`로 드라이브 상단 「공유받은 파일」 탭의 목록과 권한(`view`/`edit`, `downloadAllowed`) 반환.
- **동시 편집 충돌 사본**: `POST /api/v1/drive/files/{fileId}/revisions`에 `expectedRevisionId` 포함. 버전 불일치 시 원본을 덮어쓰지 않고 **원본 폴더에 `이름 (충돌 사본)` 새 파일을 생성**하며, 소유권은 **원본 소유자**에게 두고 충돌을 일으킨 편집자에게 `member_file_shares` 접근 권한을 자동 부여(`DEC-124`). 버전은 최근 10개·30일 보관.
- **원본 보호 (화면용 보기)**: 다운로드 금지된 회원 보기 공유·비회원 링크·탈퇴 보관 중 소유 공유는 원본 다운로드 엔드포인트를 `403`으로 차단하고, `/view`에서 변환된 화면용 표현(이미지 리사이즈/WebP, PDF 페이지 렌더, 텍스트·Markdown 정제 HTML 등)만 제공.
- **회원·비회원 미리보기** — `GET /api/v1/drive/files/{fileId}/view`와 `GET /api/v1/public/links/{linkKey}/view`는 권한 확인 후 같은 변환 과정을 거친다. 요청 로그에는 HTTP 메서드와 라우트 패턴만 남기며 실제 경로와 쿼리는 남기지 않는다.
  - 텍스트는 처음 256 KiB까지만 읽는다. 화면에서는 `previewText`를 일반 텍스트로 표시하고, `truncated`가 참이면 일부만 표시했음을 알린다.
  - JPEG·PNG·GIF·WebP·BMP는 WebP로, PDF는 `?page=1`부터 한 쪽씩 PNG로 변환한다. 응답의 `previewDataUrl`에 긴 변이 최대 1,280 px인 변환본을 담는다. PDF의 `page` 기본값은 1이다. 잘못된 쪽 번호는 `400`, 없는 쪽이나 변환할 수 없는 파일은 `422`로 처리하고 원본을 대신 반환하지 않는다.
  - API 실행 환경과 통합 테스트 환경에 Poppler의 `pdftoppm`이 필요하다. macOS는 `brew install poppler`, Debian·Ubuntu는 `apt-get install poppler-utils`로 설치한다. 프로세스당 최대 두 건을 동시에 변환하고 PDF 한 쪽의 변환 시간은 10초로 제한한다.

### 4.3 날짜 경계 & 보존 규칙 (`DEC-096·126·129`)
- **달력 30일 경계**: 휴지통과 탈퇴 보관 모두 **`Asia/Seoul` 자정 경계, 시작일을 1일째로 산입**해 30일째가 끝나는 자정(`(start_date_kst + 30 days) 00:00:00+09:00`)에 만료 판정.
- 요청 시점에 실시간 만료 판정을 우선 적용하고, `naru-worker`가 매시간 만료 항목을 영구 삭제 + `deletion_events` 삭제 원장에 기록.
- 휴지통 복원 시 원래 부모 폴더가 삭제/휴지통 상태이면 **내 드라이브 최상위(`parent_id = NULL`)**로 자동 복원.

### 4.4 Litpage 무손실 자동 저장
- 지정 폴더에 사용자 가독용 **Markdown(`.md`) / 표 CSV(`.csv`)**와 복원용 메타데이터·첨부를 담은 **ZIP 사이드카(`{이름}.naru-meta.zip`)**를 동일 저장 버전 해시(SHA-256)로 함께 기록.
- 드라이브에서 열 때 사이드카 검증으로 손실 0건 복원하며, 외부에서 `.md`/`.csv`가 수정된 경우 해시 불일치(드리프트)를 감지해 안전하게 처리.

---

## 5. PostgreSQL 핵심 데이터 모델 (16개 테이블)

| 그룹 | 테이블 | 핵심 역할 및 제약 |
| --- | --- | --- |
| **회원·세션** | `members` | `id`, `google_subject`(UNIQUE), `google_name`, `google_email`, `photo_url`, `suspended`, `withdrawn_at` |
| | `member_settings` | `member_id`(PK), `display_name`(UNIQUE, 탈퇴 30일 예약), `language`(`ko`/`en`), `theme`(`system`/`light`/`dark`) |
| | `sessions` | `id`(PK, `sid`), `member_id`, `credential_digest`(SHA-256), `login_started_at`, `last_activity_at`, `data_restored` |
| **OIDC OP** | `oidc_clients` | Litpage RP 정적 등록 (`client_id`, HTTPS `redirect_uri`·`post_logout_redirect_uri`·`backchannel_logout_uri`, `client_secret_ref`) |
| | `oidc_authorization_codes` | 일회용 인가 코드 다이제스트, PKCE `S256`, `nonce`, `session_id`, `consumed_at` |
| | `oidc_signing_keys` | `kid`, `RS256`, `activated_at`, `deactivated_at`, `key_ref` (키 원문 DB 미저장) |
| | `oidc_token_grants` | `refresh_token_digest`, `access_token_digest`, `family_id`(재사용 감지 계열 폐기), `session_id`, `revoked_at` |
| | `oidc_logout_deliveries` | `UNIQUE(client_id, sid)` 현재 기기 백채널 로그아웃 발송·재시도 큐 |
| **카탈로그** | `categories` | `id`, `name`(UNIQUE, 규격 길이 제한), `sort_order` (초기 시드: 문서·저장소) |
| | `services` | `id`, `slug`, `name`, `category_id`(단일 카테고리), `kind`(`native`/`oss`), `visible` (초기 시드: Litpage=문서, 드라이브=저장소) |
| **드라이브·공유** | `drive_items` | 폴더·파일 공통 트리(`owner_id`, `parent_id`, `kind`, `name`, `trashed_at`, `original_parent_id`) |
| | `drive_files` | 파일 메타(`item_id`, `current_revision_id`, `mime_type`, `is_litpage_doc`, `thumbnail_status`, `thumbnail_key`) |
| | `file_revisions` | 버전 이력(`file_id`, `revision_no`, `object_key`, `size_bytes`, `sha256`, `created_at` — 최근 10개·30일 보관) |
| | `litpage_storage_folders` | 회원별 Litpage 저장 폴더(`member_id` PK, `folder_item_id`) |
| | `member_file_shares` | 회원 공유(`file_id`, `grantee_member_id`, `role`(`view`/`edit`), `download_allowed`) |
| | `public_file_links` | 비회원 공개 링크(`file_id` UNIQUE, `link_key_digest` 128비트+, `enabled`, `download_allowed`) |
| **운영·감사·잡** | `admin_audit_logs` | 관리자 정지/해제·오픈소스 숨김/노출 감사 기록(`actor_id`, `action`, `target_type`, `target_id`, `request_id`, `occurred_at`) |
| | `deletion_events` | 백업 복원 후 탈퇴·휴지통 영구 삭제를 재적용하기 위한 삭제 원장(FK 없이 보존) |
| | `background_jobs` | 썸네일·만료 삭제·임시 파일 정리·백업·경보 등 멱등 잡 상태 테이블 |

*(※ 필요 시 분할 업로드 예외용 `upload_sessions` / `upload_parts` 테이블을 추가합니다.)*

---

## 6. API 계약 개요 (`/api/v1` + `/oidc` + 운영)

아래 목록은 1차 출시 목표 계약이다. 현재 [HTTP 라우터](../crates/naru-http/src/lib.rs)에는 파일 선택 시 사용하는 `/view`가 등록돼 있다. 호버용 `/thumbnail`, `/litpage/open`, Litpage 저장·진입 API와 나루 OIDC 제공자 경로는 아직 등록되지 않았다. [화면별 준비 상태](04-CHECKLIST.md#화면별-준비-상태)를 기준으로 웹 연동 순서를 정한다.

- **공통 오류 응답**: `{ "code": "ERROR_CODE", "message": "공개 안내", "requestId": "..." }` (`X-Request-Id` 헤더와 동일)
- **주요 엔드포인트 그룹**:
  - **Auth**: `GET /auth/google/start`, `GET /auth/google/callback`, `GET /auth/session`, `POST /auth/session/refresh`, `POST /auth/logout`
  - **Account**: `GET/PATCH /account/profile`, `DELETE /account`
  - **Catalog & Legal**: `GET /catalog/categories`, `GET /catalog/services`, `GET /legal/{document}` (`terms`/`privacy`/`licenses`, `?lang=ko|en`)
  - **Drive**: `GET /drive/items` (breadcrumbs 포함), `GET /drive/shared-with-me`, `POST /drive/folders`, `PATCH /drive/folders/{id}`, `POST /drive/uploads/file`, `POST /drive/uploads/folder` *(+ Cloudflare 예외 시 `/drive/uploads/sessions/*`)*, `GET /drive/files/{id}/download`, `GET /drive/files/{id}/view`, `GET /drive/files/{id}/thumbnail`, `POST /drive/files/{id}/litpage/open`
  - **Trash**: `DELETE /drive/items/{id}`, `GET /drive/trash`, `POST /drive/trash/{id}/restore`
  - **Sharing & PublicLinks**: `POST /drive/files/{id}/share-recipient-lookup`, `GET/PUT/DELETE /drive/files/{id}/shares[/{memberId}]`, `GET /drive/files/{id}/edit-content`, `POST /drive/files/{id}/revisions`, `GET/PUT/DELETE /drive/files/{id}/link`, `GET /public/links/{linkKey}[/view|/download]`
  - **Litpage**: `POST /litpage/entry`, `GET/PUT /litpage/storage-folder`, `PUT /litpage/results/{resultId}`
  - **Admin**: `GET /admin/members` (**20명 고정 페이지네이션**), `PUT /admin/members/{id}/suspension`, `GET /admin/open-sources`, `PUT /admin/open-sources/{id}/visibility`, `GET/POST/PATCH/DELETE /admin/categories[/{id}]`, `GET /admin/service-assignments`, `PUT /admin/services/{id}/category`
  - **OIDC OP (루트 경로)**: `/.well-known/openid-configuration`, `/oidc/authorize`, `/oidc/token`, `/oidc/jwks`, `/oidc/userinfo`, `/oidc/end-session`
  - **Health (운영 전용)**: `GET /livez`, `GET /readyz`

---

## 7. 백그라운드 워커·백업·관측·CI

1. **`naru-worker` 주기/비동기 작업**:
   - **만료 스위프 (매시간)**: 휴지통 30일 만료 삭제 + 탈퇴 30일 보관 만료 삭제(`Asia/Seoul` 자정 경계) + `deletion_events` 기록
   - **미확정 임시 파일 정리**: 실패·취소된 업로드 임시 파일 및 만료 청크 정리
   - **비동기 썸네일 & 화면용 변환**: 업로드 확정 시 잡 등록, 중복·삭제 원본 건너뜀
   - **백채널 로그아웃 재시도**: `oidc_logout_deliveries` 미전달 건 지수 백오프 재전송
   - **일일 백업 (매일 03:00 KST)**: 회원 정보(`members`, `member_settings`) + 드라이브 파일만 백업, 30일 자동 만료. 복원 스크립트는 `deletion_events`를 재적용해 삭제 데이터 부활 방지
   - **운영 경보**: 가입자 80·100명 도달 경보, 전체 저장 용량 임계치 경보(업로드·가입 차단 없음)
   - **로그 30일 만료 & 성공 지표 집계 분리**: 운영 로그 30일 후 삭제, PRD 성공 지표 일별 비식별 집계는 별도 보존
2. **CI 파이프라인 (GitHub Actions)**:
   - Rust: `cargo fmt --all -- --check` · `cargo clippy --workspace --all-targets -- -D warnings` · 임시 PostgreSQL `sqlx migrate run` · `cargo test --workspace`
   - Frontend: `npm ci` · `npm run lint` · `npm run typecheck` · `npm run build`
   - Container: `naru-api` · `naru-worker` · `web` 다단계 Docker 빌드 검증

---

## 8. 수직 슬라이스 구현 로드맵

1. **Slice 0 (기반 + 디자인 확정)**: Google Stitch 톤 선택 → `02-DESIGN.md` 토큰 확정 + Rust 5-크레이트 워크스페이스·PostgreSQL 초기 마이그레이션·CI 부트스트랩 + React/Vite 프로젝트 스캐폴딩
2. **Slice 1 (인증·공통 셸·프로필·탈퇴)**: Google 로그인, 세션/CSRF, 홈, 공통 헤더·푸터, 프로필(표시 이름·한/영·라이트/다크), 탈퇴·30일 복구 풀스택 완성
3. **Slice 2 (나루 드라이브 핵심)**: 폴더 CRUD, 1 GiB 업로드(Cloudflare 분할 예외 포함)·폴더 업로드·다운로드, PC 호버 썸네일, 휴지통(30일·복원)
4. **Slice 3 (공유·비회원 링크·관리자)**: 회원 공유(`공유받은 파일`·충돌 사본·버전), 비회원 링크(화면용 뷰어), 관리자(회원 20명 페이지·정지 5분 차단·오픈소스·카테고리·감사 로그)
5. **Slice 4 (Litpage OIDC SSO & 무손실 저장)**: 나루 OP ↔ Litpage 새 RP 부착, 백채널 통합 로그아웃(웹소켓 종료), 저장 폴더·Markdown/CSV+ZIP 사이드카 무손실 자동 저장·재열기
6. **Slice 5 (운영 정비·QA·전면 전환)**: 백업/삭제 원장·경보·로그 마스킹, `04-CHECKLIST.md` 전수 검증, 스테이징 리허설 후 기존 Java·Keycloak에서 전면 전환 오픈

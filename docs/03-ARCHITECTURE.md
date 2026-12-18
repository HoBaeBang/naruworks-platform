# NaruWorks 시스템 아키텍처 & 기술 설계 (`03-ARCHITECTURE`)

> [제품 스펙](01-SPEC.md)의 목표 설계다. 구현 상태는 [체크리스트](04-CHECKLIST.md)에서 구분한다.
> 백엔드는 **Rust (`Axum`)**, 프런트엔드는 **React (`Vite + TypeScript + Tailwind CSS`)**, 데이터베이스는 **PostgreSQL**을 사용하며, 기존 Java·Keycloak·구 Next.js 레거시는 전면 교체합니다.

---

## 1. 기술 스택 및 각 기술의 역할

프로젝트에 들어가는 모든 기술이 **정확히 어떤 역할을 맡고 왜 선택했는지** 한눈에 볼 수 있게 정리합니다.

### 1.1 백엔드 (Rust)

| 기술 / 크레이트 | 분류 | NaruWorks에서의 역할 | 선택 이유 |
| --- | --- | --- | --- |
| **Rust** | 언어 | 백엔드 API 서버와 백그라운드 워커 전체 작성 | 메모리 누수·데이터 경합을 컴파일 단계에서 차단하며, 단일 홈서버에서 매우 적은 RAM/CPU로 안정적 운영 가능 |
| **`tokio`** | 비동기 런타임 | 수많은 HTTP 연결, 1 GiB 파일 스트리밍 디스크 I/O, 백그라운드 주기 작업(만료 삭제·썸네일·문서 작업 처리)을 동시에 실행하는 엔진 | Rust 비동기 생태계의 사실상 표준. 스레드 블로킹 없이 동시 접속 20명 + 대용량 스트리밍 처리 |
| **`axum`** | 웹 프레임워크 | REST API(`/api/v1/*`) 및 문서 실시간 연결 라우팅, 요청 파싱, 스트리밍 응답, 의존성 주입(`State`) | Tokio 팀 공식 유지보수. 매크로 마법이 없어 컴파일 오류가 명확하고, 스트리밍 업로드와 미들웨어 조합이 가장 깔끔함 |
| **`tower` / `tower-http`** | HTTP 미들웨어 | 요청 상관 ID(`X-Request-Id`), 구조화 요청 로그(`TraceLayer`), 타임아웃, 바디 제한, 보안 헤더, 레이트 리밋(공개 링크 보호) | `axum`과 네이티브로 결합되어 모든 라우트에 일관된 보안·관측 정책을 계층적으로 적용 |
| **`sqlx`** | DB 드라이버 & 마이그레이션 | PostgreSQL 비동기 쿼리 실행, 트랜잭션 제어, `sqlx migrate` 기반 스키마 버전 관리 | ORM 추상화 없이 순수 SQL로 동시성(이름 충돌, 편집 중복 방지, 정지-갱신 직렬화)과 인덱스를 정밀하게 제어 |
| **`utoipa`** | OpenAPI 생성기 | Rust 라우트·요청/응답 구조체에서 **OpenAPI 3.1 명세(`openapi.yaml`) 자동 생성** | API 문서와 실제 서버 코드가 어긋나는 문제를 원천 차단하고, 프런트엔드 타입 검증 기준으로 활용 |
| **`tracing`** | 구조화 로깅·추적 | JSON 형식 구조화 로그 출력, 요청·작업 단위 스팬(span) 추적, 민감 정보(토큰·이메일·링크 키) 마스킹 | 장애 발생 시 `request_id` 하나로 HTTP 요청부터 DB·워커 처리까지 일관되게 추적 |
| **`openidconnect` / `hmac`·`sha2`** | 인증·암호화 | Google OIDC 로그인 검증, 세션 다이제스트와 CSRF 검증 | 편집기와 드라이브에 같은 회원·세션 정책 적용 |
| **`tokio::fs` + `ObjectStore` 트레이트** | 파일 저장소 | 1 GiB 파일 스트리밍을 임시 경로에 기록 후 원자적 확정(실패 시 정리). 1차는 로컬 디스크에 저장하되 내부 인터페이스로 추상화 | 100명·단일 홈서버 규모에서 MinIO/S3 운영 부담을 없애면서도, 향후 S3/MinIO로 코드 수정 최소화해 교체 가능 |
| **`comrak` / `csv` / `zip`** | 문서 패키징 | 나루닥스 문서의 Markdown·CSV와 복원용 ZIP 생성 | 구조화 원본과 읽기용 파일의 버전 일치 검증 |
| **`image` / `ffmpeg` / `pdf` 렌더러** | 미디어 처리 | 백그라운드 워커에서 대표 썸네일 생성 및 다운로드 금지 공유용 화면 렌더링(원본 미전송) | 무거운 변환 작업을 HTTP 요청에서 분리해 화면 이동 p95 ≤ 2초 유지 |

### 1.2 프런트엔드 (TypeScript)

| 기술 | 분류 | NaruWorks에서의 역할 | 선택 이유 |
| --- | --- | --- | --- |
| **React + TypeScript** | UI 프레임워크 | `web/`에 나루닥스 편집기·DB·협업 화면 내장 | 공통 탐색, 계정 언어·테마, 오류 처리 재사용 |
| **Vite** | 빌드 도구 | 초고속 로컬 개발 서버 및 프로덕션 정적 자산(`dist/`) 번들링 | 로그인 기반 워크스페이스 앱에서 SSR(Next.js)의 서버-세션 복잡도 없이 정적 파일 + 동일 오리진 API 프록시로 단순·고속 배포 |
| **Tailwind CSS** | 스타일링 | `02-DESIGN.md`의 시맨틱 CSS 변수(라이트/다크·WCAG 2.1 AA)를 반응형 유틸리티로 일관 적용 | Google Stitch 출력 HTML/CSS를 프로덕션 컴포넌트로 이식하기 가장 빠르고 유지보수 쉬움 |
| **TanStack Query** | 서버 상태 관리 | 드라이브 목록·공유 목록·프로필·관리자 목록 조회 캐싱, 뮤테이션 후 자동 갱신, 세션 만료/CSRF 갱신 연동 | 로딩·오류·빈 상태와 목록 갱신 로직을 선언적으로 통일 |
| **React Router** | 라우팅 | 클라이언트 페이지 전환, 비로그인 접근 시 `returnTo` 보존, 기로그인 시 홈 이동, 비관리자 URL 접근 시 홈 리다이렉트 | `01-SPEC.md`의 모든 접근 제어·복귀 규칙을 라우트 가드 한 곳에서 관리 |
| **i18next** | 국제화(i18n) | 한국어/영어 번역 키 관리, 미설정 시 기기 언어 감지, 로그인 후 계정 언어 우선 적용 | 로그인·비로그인 링크 보기·차단 안내·법적 문서까지 일관된 한·영 전환 |

### 1.3 데이터베이스·인프라

| 기술 | 분류 | NaruWorks에서의 역할 | 선택 이유 |
| --- | --- | --- | --- |
| **PostgreSQL** | 주 데이터베이스 | 회원·세션·카탈로그·드라이브·공유·문서·DB·편집 이력·감사·작업 큐 | 문서 변경, 버전, 권한과 작업 예약을 트랜잭션으로 처리 |
| **Docker Compose** | 로컬·운영 실행 | `naru-api`, `naru-worker`, `web`(정적), `postgres` 컨테이너 통합 구동 및 일일 백업 실행 | 홈서버 단일 머신에서 재현 가능한 배포·롤백 환경 제공 |
| **Cloudflare + Caddy** | 도메인·프록시·HTTPS | 도메인(`CO-01`), 프록시/터널(`CO-02`), TLS 종단, 동일 오리진 경로 분기(`/`, `/api/v1`, 문서 WebSocket) | 브라우저 동일 오리진 쿠키(`SameSite=Lax`)와 CSRF 보안 계약을 깔끔하게 유지 |
| **GitHub Actions** | CI 게이트 | PR마다 Rust(`fmt`, `clippy`, `test`, `sqlx migrate`) + Frontend(`lint`, `typecheck`, `build`) + Docker 빌드 자동 검증 | 머지 전 회귀 오류와 비밀 값 유출 차단 |

---

## 2. 시스템 전체 구조 및 저장소 레이아웃

### 2.1 논리 아키텍처

```mermaid
flowchart LR
    U["사용자 (회원 · 관리자 · 비회원)"] --> P["Cloudflare / 리버스 프록시 (HTTPS 동일 오리진)"]
    P -->|"/ (정적 웹)"| W["React SPA (web/)"]
    P -->|"/api/v1/* 및 실시간 연결"| A["naru-api (Rust Axum)"]
    W --> D["나루닥스 · 블록·DB·협업"]
    W -->|"나루 세션과 CSRF 보호"| A
    D -->|"문서 변경과 접속 상태"| A
    A -->|"Google OIDC 로그인"| G["Google OAuth (CO-03)"]

    A --> DB["PostgreSQL"]
    A --> FS["로컬 파일 저장소 (ObjectStore 포트)"]
    J["naru-worker (Rust Tokio)"] --> FS
    J -->|"패키징·집계·예약 실행"| DB
```

### 2.2 저장소 디렉토리 구조 (신규 구현 기준)

```text
naruworks-platform/
  docs/                  # 유일한 최신 마스터 문서 4종 (01-SPEC ~ 04-CHECKLIST)
  Cargo.toml             # Rust 워크스페이스 루트
  crates/
    naru-core/           # 도메인 모델, 비즈니스 규칙, 유스케이스, 포트(트레이트) — 외부 프레임워크 비의존
    naru-adapters/       # sqlx PostgreSQL 영속성 + migrations/, Google 로그인 어댑터, 로컬 FS ObjectStore, 잡 러너
    naru-http/           # Axum 라우터, DTO, utoipa OpenAPI, CSRF/세션/로깅 미들웨어, 오류 매핑
    naru-api/            # HTTP API 서버 실행 바이너리
    naru-worker/         # 백그라운드 워커 실행 바이너리 (만료 삭제·썸네일·백업·문서 작업 처리·경보)
  web/                   # 신규 React + Vite + TypeScript + Tailwind 프런트엔드
  services/litpage/      # 기능·포맷 호환성 검증용 소스. 내장 편집기의 런타임 의존성에서 제외
  docker-compose.yml     # Rust + React + PostgreSQL 실행 구성
  _legacy/               # 과거 Java·Next.js·Keycloak·구 문서 아카이브 (작업 시 참조 금지)
```

- **의존성 규칙 (헥사고날/포트-어댑터)**: `naru-core`는 `axum`, `sqlx`, `utoipa`를 의존하지 않습니다. `naru-http`와 `naru-adapters`가 `naru-core`의 포트를 구현하고, `naru-api`·`naru-worker`가 진입점에서 조립합니다.

---

## 3. 인증·세션·정지·나루닥스 접근 제어

### 3.1 Google 로그인 & 나루 세션
1. **Google OIDC RP**: `GET /api/v1/auth/google/start?returnTo=...` → 서버가 일회용 `state`, `nonce`, PKCE `S256` verifier를 생성하고 임시 `HttpOnly` 쿠키에 바인딩 → `GET /api/v1/auth/google/callback`에서 ID 토큰 검증 후 `google_subject`(`sub`)로 회원 식별.
2. **세션 쿠키(`naru_session`)**: CSPRNG 256비트 불투명 토큰 발급, DB에는 SHA-256 다이제스트만 저장. 쿠키 속성은 `Secure; HttpOnly; SameSite=Lax; Path=/` (host-only).
3. **CSRF 보호(`X-CSRF-Token`)**: 서버 전용 CSRF 키 + 세션 쿠키 값의 HMAC-SHA-256으로 산출. `GET /api/v1/auth/session` 응답 헤더로 전달해 브라우저 메모리에만 보관하며, 모든 인증 변경 요청에서 상수 시간 비교 검증.
4. **세션 수명**: `min(last_activity_at + 7일, login_started_at + 30일)` (UTC 경과 시간 기준). 자동 폴링·세션 갱신은 `last_activity_at`을 연장하지 않음.
5. **정지 회원 5분 상한 차단 (`DEC-098·127·135`)**:
   - 정지 저장 자체로 열린 세션을 즉시 강제 삭제하지 않되, **재로그인 · 세션 갱신(`POST /api/v1/auth/session/refresh`) · 나루닥스 진입·저장·실시간 재연결** 시 DB의 최신 `members.suspended`를 직렬화 조회해 즉시 차단한다. API 응답은 `403 MEMBER_SUSPENDED`를 유지한다.
   - 정지 회원의 Google 콜백에서 최상위 HTML 문서 이동(`Sec-Fetch-Mode: navigate`, `Sec-Fetch-Dest: document`, `Accept`에 허용된 `text/html`)만 `303 /login/blocked`로 보낸다. 주소에 `returnTo`나 인증 정보를 붙이지 않는다. 두 응답 모두 세션을 발급하지 않고 임시 쿠키를 지우며 `Cache-Control: no-store`와 `Referrer-Policy: no-referrer`를 설정한다. 보관 데이터 복구 시에만 `X-Naru-Data-Restored: true`를 반환한다.
   - 열린 세션과 편집 연결의 재판정 주기를 **5분 이내**로 설정해 정지 확정 후 최대 5분 안에 열린 세션의 차단 지점에 반영되도록 보장.
   - 열린 세션으로 나루닥스 직접 진입 차단 시 `S-10`으로 이동시키지 않고 진입 위치에서 차단 안내 반환.

### 3.2 나루닥스 진입과 실시간 연결

- `web/`의 `naru-docs` 화면은 기존 나루 세션을 사용한다. Google 로그인은 유지한다. Litpage 전용 OIDC 제공자·별도 RP·백채널 로그아웃은 이번 구현 범위에서 제외한다.
- 홈, 직접 주소, 드라이브에서 열기 모두 같은 서버 판정을 거친다. 세션·정지·서비스 노출·휴지통·소유자 탈퇴 상태·문서 공유 범위를 확인한 뒤 하위 데이터의 권한을 적용한다. 비회원은 공개 보기와 승인된 폼 제출만 별도 경로로 허용한다.
- WebSocket은 동일 출처와 유효한 세션을 확인하고 문서별 구독을 승인한다. 변경 및 재연결마다 권한을 확인한다. `POST /api/v1/auth/logout`은 해당 세션과 연결만 종료한다. 같은 세션을 사용하는 모든 탭에서 문서 제목과 본문을 지우며, 다른 기기의 세션과 연결은 유지한다. 공유 회수·서비스 숨김 시 해당 구독과 쓰기를 즉시 차단하고 화면의 민감한 상태를 비운다.
- 문서 최초 열기(`GET /api/v1/docs/documents/{id}`)와 편집 요청은 활동으로 기록한다. 다른 사용자의 저장이나 연결 복구로 발생하는 `?afterSeq=…` 조회와 `/live` 구독·재연결은 세션을 검증하되 유휴 기한을 연장하지 않는다. 구독 서버는 1초마다 세션 ID로 문서 접근을 다시 확인한다. 세션 갱신으로 쿠키가 바뀌어도 세션 ID와 구독은 유지된다.
- [관리 저장소](../crates/naru-adapters/src/persistence/admin_repo.rs)에서 오픈소스와 내장 나루닥스에 한해 노출을 제어한다. 기존 오픈소스 경로는 그대로 유지한다. 내장 서비스 변경은 같은 트랜잭션에서 `service_show` 또는 `service_hide`로 기록한다. 나루닥스를 숨기면 기존 Litpage 노출 설정을 다시 적용한다. 드라이브는 숨길 수 없다.

**페이지 접속자 표시**

1. [기존 실시간 연결](../crates/naru-http/src/routes/docs.rs) `GET /api/v1/docs/documents/{id}/live`는 동일 출처와 현재 문서 열람권을 확인한다. 이전 클라이언트에는 기존 순번 알림만 보낸다. [웹 편집기](../web/src/docs/editor.ts)는 접속할 때 한 번 `type=presence`와 `pageId`를 전송한다. 루트는 null이다. 별도 이름·회원 지정, 중복 참여 등 잘못된 메시지는 연결을 종료한다.
2. [접속 관리](../crates/naru-http/src/routes/docs_presence.rs)는 Axum 라우터별 메모리에서 문서·페이지가 같은 연결만 모은다. 연결 종료·작업 취소 시 해당 항목을 제거한다. [접속자 판정](../crates/naru-adapters/src/persistence/docs_presence.rs)은 1초 주기로 현재 세션과 회원, 원문 공유, 페이지 존재·상위 행·보관 상태를 모든 대상과 수신자에 대해 확인한다. 문서를 읽을 수 없으면 연결을 닫는다. 페이지를 읽을 수 없으면 빈 목록을 보내고 기존 문서 변경 신호는 유지해 다시 권한을 확인한다.
3. 회원별로 묶은 명단을 변경 시와 5초마다 `presence` 배열로 보낸다. 각 항목은 `name`, `mine`, `connections`만 포함한다. 이름을 표시할 수 없으면 null이다. 본문 순번, 회원·세션·페이지 식별자와 커서 정보는 이 프레임에 넣지 않는다. 서버는 5초마다 Ping을 보내고 Pong이 20초 이상 없으면 종료한다. 화면은 명단 수신이 15초 동안 끊기면 비우고 재연결한다.
4. 접속자 명단은 DB·브라우저 저장소에 쓰지 않는다. 여러 API 인스턴스 사이에서는 명단을 합치지 않는다. 페이지를 바꾸면 새 연결로 참여한다. [접속자 창](../web/src/docs/Presence.tsx)은 끊긴 연결의 명단을 남기지 않는다.

### 3.3 열린 화면의 카탈로그 갱신

- 서비스와 카테고리를 바꾸면 [PostgreSQL 트리거](../crates/naru-adapters/migrations/20261214000007_catalog_revision.sql)가 같은 트랜잭션에서 `catalog_revision`의 UUID를 교체한다. 여러 서버가 같은 값을 읽고, 롤백하면 기존 버전이 유지된다.
- `GET /api/v1/catalog/revision`은 `revision`과 `sessionId`만 반환한다. `GET /api/v1/catalog/categories`와 `GET /api/v1/catalog/services`는 기존 `items`에 두 값을 추가한다. 각 목록과 버전은 PostgreSQL의 같은 읽기 전용 `REPEATABLE READ` 스냅샷에서 읽는다. 세 응답에는 `Cache-Control: private, no-store`를 적용한다. 버전 조회와 `poll=true`를 붙인 목록 자동 조회는 `PollingSession`으로 인증하고 유휴 7일 기한을 유지한다. 일반 목록 조회는 활동으로 기록한다.
- [회원 화면](../web/src/Home.tsx)은 처음 열 때 두 목록을 받고 이후 2초마다 버전을 확인한다. 관리자가 저장하거나 사용자가 서비스 전환을 열면 즉시 조회한다. 서버는 숨김이 커밋되는 즉시 문서 접근을 차단한다. 화면 반영까지는 다음 조회와 응답 시간이 걸린다. 비활성 탭의 타이머가 지연되면 탭 복귀나 네트워크 재연결 시 다시 확인한다.
- [카탈로그 요청](../web/src/api.ts)은 버전이 바뀐 때만 두 목록을 다시 받고 현재 세션과 두 버전이 일치할 때 홈·헤더·사이드바의 공통 캐시를 교체한다. 조회 중에는 같은 주기의 중복 요청을 합친다. 통신 오류나 버전 불일치 시 기존 목록과 작성 중인 내용을 유지하고 다시 확인한다. 401 또는 다른 세션이면 이전 화면을 지우고 403이면 이전 목록을 폐기한다. 새 목록 두 개를 정상적으로 받기 전에는 다시 표시하지 않는다. 숨김으로 차단된 문서는 재노출되더라도 사용자가 다시 진입할 때까지 자동으로 열지 않는다.

---

## 4. 드라이브·업로드·공유·나루닥스 저장 설계

### 4.1 1 GiB 업로드 및 Cloudflare 예외 분할 업로드 (`DEC-086·090·106~108·122·128`)
- **기본 경로 (단일 요청 스트리밍)**: `POST /api/v1/drive/uploads/file` (`multipart/form-data`). 서버는 실수신 바이트를 세며 `ObjectStore` 임시 파일에 스트리밍 기록(목표 메모리 증가 ≤ 64 MiB). `0 B`는 `422`, `> 1,073,741,824 B`는 즉시 중단 후 `413` 반환 및 임시 파일 삭제.
- **분할 업로드 예외 (`DEC-122`)**: `CO-02` Cloudflare 플랜의 요청 본문 한도(예: Free/Pro 100 MB)로 1 GiB 단일 요청이 막히는 경우, 클라이언트가 내부적으로 청크(예: 50 MiB 이하)로 나누어 `POST /api/v1/drive/uploads/sessions` → `PUT /api/v1/drive/uploads/sessions/{uploadId}/parts/{partNumber}` → `POST .../complete`로 전송.
  - **분할 확정과 취소**　완료 시 1부터 연속인 파트 번호, 신고 크기(입력된 경우), 각 파트의 실제 크기와 SHA-256을 대조한다. 누락·불일치는 `422`로 거절하고 세션을 취소한다. [저장소](../crates/naru-adapters/src/persistence/drive_repo.rs)는 파트 등록과 완료 시 같은 세션 행을 잠근다. 조립에 사용한 파트 목록과 기록을 다시 비교하고 파일·첫 리비전·썸네일 잡·완료 상태를 한 트랜잭션에서 저장한다. 이미 취소된 세션의 완료와 중복 완료는 `409`다. `DELETE /api/v1/drive/uploads/sessions/{uploadId}`는 취소 시 `204`, 완료가 앞선 경우 `409`(`UPLOAD_SESSION_CLOSED`)를 반환하고 화면은 완료를 표시한다.
  - **UI 계약 (`DEC-128`)**: 단일·분할 예외 모두 화면에는 **진행률(%) 없이 '업로드 중' 상태와 취소 버튼**만 표시하며, 실패 시 이어 올리기 없이 임시 청크를 정리하고 처음부터 재선택.
- **폴더 통째 업로드**: 상대 경로 계층을 보존해 생성하며, `0 B`와 `1 GiB` 초과 파일만 제외해 응답의 `skipped` 목록에 사유와 함께 반환.
- **이름 충돌 자동 넘버링**: 동일 부모 폴더 내 같은 이름이 있으면 DB 유니크 제약/트랜잭션으로 `(1)`, `(2)` 순의 첫 빈 번호 부여.

### 4.2 공유·충돌 사본·화면용 보기 (`DEC-095·109·112·123·124·130·133`)
- **공유받은 파일**: `GET /api/v1/drive/shared-with-me`로 드라이브 상단 「공유받은 파일」 탭의 목록과 권한(`view`/`edit`, `downloadAllowed`)을 반환한다. 일반 조회는 사용자 활동으로 기록한다. 공유 파일을 열어 둔 동안 30초마다 수행하는 권한 재확인에는 `poll=true`를 붙인다. 이때도 세션과 권한을 검증하며 유휴 기한은 유지한다. 공유가 회수되면 미리보기나 편집 화면을 닫고 자동 조회를 멈춘다.
- **동시 편집 충돌 사본**: `POST /api/v1/drive/files/{fileId}/revisions`에 `expectedRevisionId` 포함. 버전 불일치 시 원본을 덮어쓰지 않고 **원본 폴더에 `이름 (충돌 사본)` 새 파일을 생성**하며, 소유권은 **원본 소유자**에게 두고 충돌을 일으킨 편집자에게 `member_file_shares` 접근 권한을 자동 부여(`DEC-124`). 버전은 최근 10개·30일 보관.
- **원본 보호 (화면용 보기)**: 다운로드 금지된 회원 보기 공유·비회원 링크·탈퇴 보관 중 소유 공유는 원본 다운로드 엔드포인트를 `403`으로 차단하고, `/view`에서 변환된 화면용 표현(이미지 리사이즈/WebP, PDF 페이지 렌더, 텍스트·Markdown 정제 HTML 등)만 제공.
- **회원·비회원 미리보기** — `GET /api/v1/drive/files/{fileId}/view`와 `GET /api/v1/public/links/{linkKey}/view`는 권한 확인 후 같은 변환 과정을 거친다. 요청 로그에는 HTTP 메서드와 라우트 패턴만 남기며 실제 경로와 쿼리는 남기지 않는다.
  - 텍스트는 처음 256 KiB까지만 읽는다. 화면에서는 `previewText`를 일반 텍스트로 표시하고, `truncated`가 참이면 일부만 표시했음을 알린다.
  - JPEG·PNG·GIF·WebP·BMP는 WebP로, PDF는 `?page=1`부터 한 쪽씩 PNG로 변환한다. 응답의 `previewDataUrl`에 긴 변이 최대 1,280 px인 변환본을 담는다. PDF의 `page` 기본값은 1이다. 잘못된 쪽 번호는 `400`, 없는 쪽이나 변환할 수 없는 파일은 `422`로 처리하고 원본을 대신 반환하지 않는다.
  - API 실행 환경과 통합 테스트 환경에 Poppler의 `pdftoppm`과 나루닥스 쪽 수 확인용 `pdfinfo`가 필요하다. macOS는 `brew install poppler`, Debian·Ubuntu는 `apt-get install poppler-utils`로 설치한다. 프로세스당 최대 두 건을 동시에 변환하고 PDF 한 쪽의 변환 시간은 10초로 제한한다.

**드라이브 회원용 썸네일 (`FR-DRV-008`)**

1. 업로드 확정·일반 파일 저장·충돌 사본 생성 시 같은 트랜잭션에서 `generate_thumbnail`을 등록한다. 버전 교체 시 `drive_files`의 썸네일 키를 지우고 상태를 `pending`으로 바꾼다. 이전 버전은 별도 `delete_thumbnail` 잡이 파일·버전 UUID로만 경로를 만들어 정리한다. 현 버전은 보존하며 삭제 실패 시 최대 5분 간격으로 계속 재시도한다.
2. [워커](../crates/naru-worker/src/main.rs)가 문서 처리와 별도로 [대기 작업](../crates/naru-adapters/src/persistence/thumbnails.rs)을 한 건씩 `FOR UPDATE SKIP LOCKED`로 선점한다. 작업 도중 종료되면 트랜잭션이 취소되어 다음 워커가 처리한다. 변환 전과 저장 직전에 현재 버전·상위 폴더를 확인한다. 휴지통은 5분 뒤 다시 확인한다. 삭제·교체·중복 결과는 버린다.
3. [변환기](../crates/naru-adapters/src/storage/preview.rs)가 크기와 SHA-256을 확인한다. JPEG·PNG·GIF·WebP·BMP와 PDF는 32 MiB, MP4·QuickTime·WebM·Matroska는 256 MiB까지 처리한다. PDF는 표준 입력으로 첫 쪽만, 동영상은 FFmpeg의 `fd` 프로토콜과 지정한 컨테이너만 허용해 첫 영상 프레임을 읽는다. 외부 파일·URL을 입력으로 받지 않는다. 변환 대기는 15초, 외부 변환 결과는 1 MiB로 제한한다. 긴 변 최대 256px의 정적 WebP를 저장하면 `ready`, 문서 패키지나 미지원 형식·크기는 `unsupported`, 생성·저장 오류는 10초와 20초 뒤 재시도 후 `failed`로 둔다.
4. `GET /api/v1/drive/files/{fileId}/thumbnail`은 로그인한 소유자와 보기·편집 회원에게만 제공한다. 저장소 읽기 전후로 보기 권한과 현 버전 키를 확인한다. 호버 중 204 응답은 1·2·4초 뒤에 한 번씩 다시 요청한다. 표시 중에는 4초마다 권한을 확인한다. 이 조회는 세션의 마지막 활동 시각을 연장하지 않는다. 다운로드 금지 공유도 축소본만 받을 수 있다. 응답은 200 `image/webp` 또는 204(준비 전·제공 불가), 비로그인 401, 권한 없음·삭제 404이다. `private, no-store`와 `nosniff`를 설정한다. 공개 링크에는 경로를 추가하지 않는다.

워커와 통합 시험에는 Poppler 외에 `ffmpeg -protocols`에 `fd`가 있는 FFmpeg가 필요하다. Ubuntu에서는 `apt-get install poppler-utils ffmpeg`로 준비한다. macOS의 격리 시험에서는 Poppler 설치 후 다음 명령으로 FFmpeg를 준비했다.

```sh
uv venv target/ff-tools
uv pip install --python target/ff-tools/bin/python imageio-ffmpeg==0.8.2
ln -s "$(target/ff-tools/bin/python -c 'import imageio_ffmpeg; print(imageio_ffmpeg.get_ffmpeg_exe())')" target/ff-tools/bin/ffmpeg
export PATH="$PWD/target/ff-tools/bin:$PATH"
```

### 4.3 날짜 경계 & 보존 규칙 (`DEC-096·126·129`)
- **달력 30일 경계**: 휴지통과 탈퇴 보관 모두 **`Asia/Seoul` 자정 경계, 시작일을 1일째로 산입**해 30일째가 끝나는 자정(`(start_date_kst + 30 days) 00:00:00+09:00`)에 만료 판정.
- 요청 시각을 기준으로 먼저 만료를 판정한다. [만료 처리기](../crates/naru-adapters/src/persistence/expiry.rs)는 워커 시작 시와 매시간 휴지통 항목과 탈퇴 회원을 각각 최대 32건 선택하고, 대상마다 행을 잠근 뒤 만료를 다시 확인한다. 탈퇴 보관 중에도 휴지통 시계는 계속 흐른다.
- 폴더 삭제 전 하위 항목을 잠근다. 별도로 휴지통에 넣어 보관 기간이 남은 하위 항목은 하위 트리와 함께 분리하고 휴지통 상태를 유지한다. 다른 회원 소유의 자식이나 삭제 범위 밖의 현재 파일 버전이 연결돼 있으면 처리를 보류한다.
- 삭제하는 항목마다 `drive_item_purged`, 만료 회원에게 `member_purged`를 기록한다. 원장, 데이터 삭제와 객체 회수 예약은 같은 트랜잭션에서 확정한다. 원장에는 UUID와 종류·시각만 기록한다.
- 보관 중 재가입은 같은 UUID와 정지 상태를 유지한다. 만료 후 가입은 [로그인 처리기](../crates/naru-adapters/src/persistence/auth_repo.rs)가 워커와 같은 정리를 거친 뒤 새 UUID를 발급한다. 표시 이름은 워커가 아직 처리하지 않은 경우에도 만료 시각부터 다시 쓸 수 있다.
- 관리자 감사 기록의 `actor_id`가 참조하는 회원은 외래 키 제약 때문에 UUID를 남긴다. 이때 Google 식별자와 개인정보를 비식별 값으로 교체하고 설정과 세션을 지운 뒤 `purged_at`을 기록해 로그인과 만료 대상에서 제외한다. 감사 기록이 없는 회원은 행을 삭제한다.
- 휴지통 복원 시 원래 부모 폴더가 삭제/휴지통 상태이면 **내 드라이브 최상위(`parent_id = NULL`)**로 자동 복원.

### 4.4 나루닥스 문서와 드라이브

다음은 나루닥스의 목표 설계다. 문단 저장과 변경 알림의 구현 범위는 4.4.1에 구분했다. 현재 [편집 서비스](../crates/naru-core/src/application/sharing_service.rs)는 UTF-8 본문 전체를 읽고 저장한다. 일반 파일에는 4.2절을 적용한다. 나루닥스 문서는 전용 변경 경로만 허용해 일반 텍스트 저장으로 구조를 덮어쓸 수 없게 한다.

1. **문서 단위**　드라이브 항목 하나를 루트 문서에 연결한다. 하위 페이지·블록·탭·DB 행은 이름이나 경로와 독립된 ID를 갖는다. 부모와 순서, 본문 서식, 첨부 참조, 스키마 버전을 기록한다. 동기화 블록은 원본 ID를 참조하고 순환 참조를 차단한다. 연결 해제는 허용된 내용을 독립 블록으로 복제한다.
2. **변경 수신**　실시간 편집과 자동 저장은 동일한 변경 처리기를 사용한다. 기준 버전·클라이언트 변경 ID·대상 ID를 검증하고 권한 확인 후 변경과 증가하는 문서 순번을 한 트랜잭션에 기록한다. 영속화 후 승인하고 허용된 변경만 전파한다. 중복 요청에는 기존 결과를 반환한다.
3. **병합과 복구**　동시 입력에는 문자와 블록 순서를 보존하는 병합 방식이 필요하다. 4.4.1의 브라우저 검증을 서버 병합 및 복원 검증으로 확장한다. 마지막 승인 순번부터 누락분을 복구하고 미승인 변경만 재전송한다. 복구할 수 없는 충돌은 4.2절의 충돌 사본으로 분리하며 원본의 하위 접근 제한도 유지한다.
4. **저장 버전**　편집 변경 기록과 드라이브의 복원 버전을 구분한다. 확정 순번의 구조화 원본에서 Markdown·CSV와 `.naru-meta.zip`을 만든다. 원본 구조·보기·댓글·제안·첨부 목록과 각 파일의 SHA-256을 기록한다. 모든 객체를 검증한 뒤 드라이브 현재 버전을 원자적으로 교체한다. 실패하면 이전 버전과 승인된 변경을 유지하고 재시도한다. 오래된 패키징 작업이 최신 버전을 덮어쓰지 못하게 한다.
5. **재열기와 복원**　마지막 검증 버전과 이후 승인된 변경을 합친다. 외부 수정·첨부 누락·해시 불일치 시 자동 덮어쓰기를 중단한다. 복원은 새 버전으로 기록하며 현재 권한을 다시 적용한다. 버전은 최근 10개·30일 정책을 따르고 현행 문서와 보존 버전이 참조하는 첨부는 지우지 않는다.
6. **호환성**　Litpage 원본과 실제 내보내기 파일을 각각 확보해 변환 가능 범위를 기록한다. Markdown·CSV만으로 재구성되지 않는 관계, 보기, 댓글, 제안, 권한과 미지원 블록을 식별한다. 원본 ID 대응표와 첨부 해시를 대조하고 누락 시 성공 처리하지 않는다. 원본은 별도 검증 없이 폐기하지 않는다.

#### 4.4.1 공동 편집 시험과 저장 계약

**4.1의 기술 선택**　첫 문서 구현에는 ProseMirror를 본문 편집기로, Yjs와 y-prosemirror를 동시 입력 병합 후보로 사용한다. 문단 단위 서식과 브라우저 입력을 ProseMirror가 처리하고, 브라우저 간 독립 시험에서는 Yjs가 같은 텍스트의 변경을 병합한다. 실제 서버와의 연동 시험에서는 문단의 변경 범위와 입력 문자열을 보내고 서버가 위치를 보정한다. 문서 트리·DB·권한은 나루닥스가 관리한다. Yjs [시험 화면](../web/tests/docs/probe.ts)은 테스트 전용이다. [나루닥스 화면](../web/src/docs/Docs.tsx)은 진입할 때 ProseMirror를 불러오고, 실제 서버 시험과 [저장 처리](../web/src/docs/editor.ts)를 공유한다.

| 단위 | 저장할 값과 불변 조건 |
| --- | --- |
| 문서 | `documentId`와 `driveFileId`를 일대일로 연결한다. `schemaVersion`으로 해석 규칙을 구분하고 `headSeq`로 마지막 승인 순번을 관리한다. 이름·폴더 변경 시 ID를 유지한다. |
| 블록 | `blockId`, `parentId`, 정렬 키, 타입, 속성과 본문을 분리한다. 부모는 같은 문서의 활성 블록이어야 하며 최종 순서는 정렬 키와 ID로 결정한다. 이동은 부모와 순서를 함께 변경한다. 삭제와 이동이 겹치면 삭제를 유지하고 복원은 명시적인 새 작업으로 처리한다. |
| 동기화·DB | 동기화 참조는 원본 문서·블록 ID를 가리킨다. DB의 `sourceId`, `rowId`, `propertyId`, `viewId`는 표시 이름과 독립적이다. 참조를 따라갈 때 원본 권한을 재확인한다. |
| 첨부 | `attachmentId`, 저장 객체 키, MIME, 크기와 SHA-256을 보관한다. 원본 URL을 문서의 복원 근거로 사용하지 않는다. |
| 변경 | 문서·작성자·클라이언트 변경 ID 조합으로 중복을 판단한다. 기준 순번, 대상 ID, 변경 종류와 본문 해시를 함께 확인한다. 같은 ID에 다른 내용이 오면 거부한다. |
| 복원 버전 | `snapshotSeq`, 문서 구조, 본문 병합 상태, 참조·첨부 목록, 드라이브 리비전 ID를 연결한다. 재시작 시 해당 순번 이후의 승인 기록만 순서대로 적용한다. |

**처리 순서**

1. 서버가 세션, 서비스 노출, 드라이브와 대상 블록·행·열의 권한을 확인한다. 요청자가 보낸 사용자 식별자로 실행 주체를 바꾸지 않는다. 권한 변경 후에는 재전송도 현재 권한으로 판정한다.
2. 문서의 최신 순번을 잠그고 중복을 검사한다. 유효한 재전송에는 최초 승인 순번을 반환한다. 미래 순번은 거부하고 기록 보관 범위 밖의 요청에는 재동기화를 요구한다.
3. 본문 변경은 허용된 대상 단위에서만 병합한다. 부모 이동과 삭제는 서버에서 최신 트리 기준으로 순환·삭제 여부를 검증한다. 전체 문서를 한 덩어리로 전송하면 제한한 셀이나 과거 내용이 함께 전달될 수 있으므로 권한 범위가 다른 데이터를 같은 병합 상태에 넣지 않는다.
4. 변경 기록과 증가한 순번을 함께 커밋한 뒤 승인한다. 접속자는 마지막 순번 이후의 허용된 변경만 받는다. 권한이 축소되면 기존 구독을 닫고 허용된 새 상태를 구성한다. 복원 파일과 이력에도 같은 제약을 적용한다.
5. 한글 조합 중에는 해당 편집 영역의 원격 본문 변경을 잠시 대기시킨다. 조합 확정이 입력에 반영되면 대기 변경을 합친다. 접근 회수·로그아웃은 대기하지 않는다.

[두 브라우저 회귀 시험](../web/tests/docs/merge.spec.ts)은 Chromium의 서로 다른 컨텍스트에서 한글 조합, 블록 이동과 삭제 경합, 분리 상태의 입력·역순 전달·중복 재전송과 스냅샷 재열기를 재현한다. 시험 코드가 변경 바이트를 전달한다. Rust에서의 Yjs 병합 호환성, 하위 접근 제한과 실기기 IME는 별도 검증한다. 서버에서 검증할 수 없는 병합 데이터를 그대로 저장하거나 중계하지 않는다.

**4.1 서버에서 검증하는 범위**　[저장소](../crates/naru-adapters/src/persistence/docs_repo.rs)와 [통합 시험](../crates/naru-http/tests/docs_sync.rs)은 기존 문서의 일반 텍스트 문단을 대상으로 한다. 서비스 등록이나 기존 파일 변환은 수행하지 않는다.

- 문서와 연결된 파일 및 상위 폴더가 활성 상태이고, `naru-docs`가 공개된 내장 서비스이며, 유효한 세션과 원문 읽기 권한이 있어야 한다. 보기 전용이면서 다운로드가 금지된 회원에게는 원문을 제공하지 않는다. 일반 파일의 `edit-content`와 리비전 저장 경로에서는 연결된 문서를 제외한다.
- 변경은 `changeId`, `blockId`, `baseSeq`, `text`로 보낸다. 한 문단은 UTF-8 기준 최대 64 KiB다. 문서 잠금 후 현재 편집 권한을 검사하고, 같은 작성자가 보낸 동일한 변경에는 최초 순번을 반환한다. 같은 ID로 다른 내용을 보내거나 미래 순번을 지정하면 409로 거절한다. 범위를 생략하면 문단 전체를 교체하므로 해당 문단의 최신 순번보다 오래된 입력도 거절한다.
- 부분 변경에는 기준 문단에서 UTF-16 단위로 센 `range.start`와 `range.end`를 추가한다. 끝 위치는 제외한다. 시작과 끝이 같으면 삽입, 빈 문자열이면 삭제다. 서버는 [범위 변경 이력](../crates/naru-adapters/migrations/20261213000002_docs_splices.sql)을 따라 앞에서 바뀐 길이만큼 좌표를 보정한다. 같은 위치의 삽입은 승인 순서대로 유지한다. 이모지의 서로게이트 쌍을 분리하는 좌표는 422로 거절한다.
- 삭제·교체 범위가 겹치거나 문단 전체 교체를 거쳐야 하면 409로 재동기화를 요청한다. 같은 문단에서 기준 순번 이후 256건을 초과하거나 중간 기록이 빠진 경우도 같다. 클라이언트는 미승인 입력을 보관하고 바뀐 문단을 다시 읽는다. 자동 재시도 시 다른 입력을 덮어쓰지 않도록 기존 변경 ID와 원래 범위를 유지한다.
- 같은 출처의 WebSocket에 접속하면 최신 `headSeq`를 보낸다. 연결별로 1초마다 권한과 순번을 다시 조회해 본문 순번이나 보기 회원의 추가 권한이 달라지면 현재 순번을 알린다. 기기 세션 또는 원문 열람권이 사라지거나 편집 역할이 바뀌면 연결을 닫는다. 재접속 시에는 마지막으로 적용한 순번을 `GET /docs/documents/{id}?afterSeq=순번`으로 보낸다. 권한 확인 후 현재 `headSeq`와 변경된 문단별 최신 값을 받는다. 마지막 적용 이후 블록 구조가 바뀌었으면 순서대로 전체 블록을 받는다. 응답은 블록 ID로 반영하고 누락 없이 적용한 뒤에만 기준 순번을 갱신한다. 전체 문서가 필요하면 쿼리를 생략한다.
- [서버 재접속 시험](../crates/naru-http/tests/docs/recovery.rs)은 PostgreSQL을 유지한 채 Axum 서버를 다시 띄우고 HTTP와 WebSocket으로 승인 순번과 본문을 대조한다. [브라우저 연동 시험](../web/tests/docs/browser-live.mjs)은 Chromium의 두 격리된 세션을 같은 Axum 서버와 PostgreSQL에 연결한다.
- [ProseMirror 시험 편집기](../web/tests/docs/live.ts)는 한글 조합이 끝나면 문단의 이전 값과 입력에서 달라진 범위를 찾는다. 제출한 변경 ID와 내용을 승인 확인까지 메모리에 유지한다. WebSocket 재접속 시 승인 순번을 비교하고 누락된 문단을 다시 읽는다. 응답만 유실된 경우 최초 요청을 그대로 재전송한다.
- 겹친 수정은 미승인 입력을 보존하고 자동 저장을 멈춘다. 권한 회수 시에는 미승인 입력도 화면에서 제거한다. 탭을 닫으면 메모리의 미승인 입력이 사라진다. 운영 UI, 장기 오프라인 복구, Yjs 형식의 서버 호환성, 서식·트리 병합, 충돌 사본 저장, 이력 정리와 부하 검증은 남아 있다.

**4.2 첫 문서 구현 범위**

- `naru-docs`를 기본 숨김 상태로 등록한다. 공개된 경우 홈에서 Litpage 준비 타일 대신 나루닥스를 표시한다. 기존 파일과 서비스 설정은 보존한다. 운영 전환은 4.7에서 별도로 진행한다.
- 새 문서 화면은 회원별 저장 위치를 조회한다. 미설정 또는 휴지통에 든 위치는 `null`을 반환한다. 생성 요청에 활성 폴더 ID를 보내면 본인 소유인지 확인한다. `null`이면 루트의 `naru-docs` 폴더를 재사용하거나 만든다. 선택 위치, 드라이브 항목, 파일, 문서, 초기 블록을 한 트랜잭션으로 저장한다. 위치 설정만 바꾸면 기존 파일은 이동하지 않는다.
- 제목은 드라이브 항목 이름으로 관리한다. 소유자만 `expectedTitle`과 현재 이름이 일치할 때 변경할 수 있다. 빈 문서는 줄바꿈을 포함한 일반 텍스트 한 문단(UTF-8 64 KiB)으로 시작한다. `headSeq`는 본문의 승인 순번이다. 재열기와 용량 계산은 PostgreSQL의 문단을 사용한다.
- 패키지 생성 전에는 `current_revision_id`가 비어 있다. 일반 파일 미리보기와 공개 링크는 제공하지 않는다. 공유받은 문서는 편집 또는 원문 읽기 권한이 있는 경우에만 열린다.

**4.2 나루닥스 홈과 최초 생성**

1. `GET /api/v1/docs/home`은 세션과 서비스 노출을 검사하고 `firstVisit`과 최근 8개 및 즐겨찾기의 합집합을 연 순서대로 반환한다. [홈 조회](../crates/naru-adapters/src/persistence/docs_home.rs)는 현재 소유자 상태, 회원 공유의 편집·다운로드 권한, 파일부터 상위 폴더까지의 휴지통 상태를 검사한다. 응답은 캐시하지 않는다. 열린 홈은 포커스 복귀 시와 화면이 보이는 동안 10초마다 세션 유휴 기한을 연장하지 않고 목록을 갱신한다. 조회가 실패하면 이전 목록을 숨긴다. 문서를 열 때 다시 권한을 확인한다.
2. [마이그레이션](../crates/naru-adapters/migrations/20261215000024_docs_home.sql)은 기존 소유 문서의 수정 시각을 초기 열람 시각으로 사용한다. 기존 소유자, 저장 폴더가 등록된 회원과 편집 이력이 있는 회원은 최초 이용 대상에서 뺀다. 공유 수신 자체는 열람으로 세지 않는다. 이전에 별도 기록이 없던 읽기 전용 방문은 복원할 수 없다.
3. 회원·문서별 `docs_visits`는 생성 시와 정상 열기 시 갱신한다. `afterSeq` 재조회는 제외한다. `PUT /api/v1/docs/documents/{id}/favorite`는 CSRF와 현재 열람 권한을 확인하고 본인의 `favorite`만 변경한다. 문서 삭제 시 열람 기록도 지운다.
4. `POST /api/v1/docs/getting-started`는 CSRF 검증 후 `folderId`와 계정 언어를 사용한다. 계정 언어가 없을 때만 기기의 `english` 값을 따른다. `docs_starts`의 회원·요청 ID 고유 키에서 최초 이용은 `NULL`도 같은 값으로 취급한다. 일반 생성도 폴더 변경 전에 이 키를 선점한다. 도움말 사본은 매번 새 `copyId`를 발급하며 같은 요청의 재시도에는 재사용한다.
5. 기존 생성 절차로 활성 폴더와 충돌 없는 파일명을 정하고 [내장 예제](../crates/naru-core/src/application/docs_guide.rs)의 블록·페이지·행·속성·보기와 최초 기록을 한 트랜잭션에 넣는다. [공용 보기](../crates/naru-adapters/src/persistence/docs_guide.rs)는 인라인 DB 하나의 속성과 집계 규칙을 참조한다. 실패하면 전부 되돌린다. 중복 요청은 기존 문서에 접근할 수 있을 때만 같은 ID를 돌려준다. 휴지통에 있으면 404, 영구 삭제되거나 일반 문서로 이미 시작한 경우에는 409를 반환한다. 문서가 삭제돼도 최초 기록과 사본 요청 키는 남긴다.

**4.3 DOC-C2 내장 문서 템플릿**

1. `GET /api/v1/docs/templates`는 로그인 세션과 나루닥스 이용 권한을 확인한다. [내장 목록](../crates/naru-core/src/application/docs_templates.rs)에서 언어와 버전이 포함된 ID, 언어, 제목, 설명, 문서 조회와 같은 형식의 블록을 반환한다. [미리보기](../web/src/docs/Templates.tsx)는 이 블록을 읽기 전용으로 그린다. 폴더와 파일을 만들거나 외부 서비스를 호출하지 않는다.
2. `POST /api/v1/docs/documents`에 `title`, `folderId`와 선택한 `templateId`를 보낸다. ID를 생략하면 기존대로 빈 문단 하나로 시작한다. 서버는 CSRF와 회원 권한을 다시 확인하고, 등록되지 않은 템플릿은 422로 거부한다. 숨긴 서비스나 타인의 폴더는 404를 반환한다. 클라이언트가 보낸 블록은 허용하지 않는다.
3. [문서 저장소](../crates/naru-adapters/src/persistence/docs_repo.rs)는 같은 버전의 원본에서 새 블록 ID와 부모 관계를 만들고 순서·종류·본문·서식·체크 상태를 `docs_blocks`에 일괄 저장한다. 기존 생성 트랜잭션이 커밋되면 201과 `documentId`를 반환한다. 도중에 실패하면 새 기본 폴더와 문서까지 롤백한다. 별도 테이블이나 원본과의 연결 없이 회원 소유의 일반 문서로 편집·재열기·복원 ZIP 생성을 처리한다.

**4.2 문단 복원 버전**

1. `naru-worker`는 API와 같은 PostgreSQL과 파일 저장소를 사용한다. 10초마다 현재 드라이브 버전과 문서의 승인 순번 또는 제목이 다른 문서를 최대 32개 고른다. 문서와 파일을 잠시 잠가 같은 시점의 문단을 읽고 잠금을 해제한다.
2. [패키지 처리기](../crates/naru-adapters/src/persistence/docs_packages.rs)는 `document.json`에 문서·드라이브·문단 ID, 순서, 제목, 본문과 승인 순번을 보관한다. `document.md`는 읽기용이고 `blocks.csv`는 문단 목록이다. 수식으로 해석될 수 있는 CSV 셀은 이스케이프한다. `manifest.json`에 각 파일의 SHA-256과 크기를 기록한다. 첨부가 있으면 `attachments/{id}`에 원본을 포함한다. 데이터베이스 표는 후속 범위다.
3. 새 ZIP을 독립된 키에 쓴 뒤 저장된 바이트를 다시 읽어 비교한다. 승인 순번·제목·기존 리비전과 파일 활성 상태가 그대로일 때만 드라이브 리비전, 복원 버전, 현재 버전 포인터를 한 트랜잭션으로 변경한다. 실패 시 기존 버전과 승인 본문은 유지된다. 다음 주기에 다시 시도하며 이미 최신인 경우 건너뛴다.
4. 새 버전을 발행할 때 현재 버전을 제외하고 최근 10개 또는 30일 범위를 벗어난 이전 패키지를 정리한다. 삭제된 버전과 발행하지 못한 임시 객체는 대기열에서 정리한다. 임시 객체에는 한 시간의 유예를 둔다.
5. 편집 화면의 `복원 ZIP`은 `GET /api/v1/drive/files/{fileId}/download`를 사용한다. 서비스가 공개 상태이고 최신 승인 순번과 제목이 일치할 때만 소유자에게 `.naru-meta.zip`을 전달한다. 저장 중·보류 중에는 버튼을 비활성화한다. ZIP을 다시 가져와 기존 문서로 복원하는 작업은 후속 범위다.

**4.3 하위 페이지와 경로**

1. [마이그레이션](../crates/naru-adapters/migrations/20261214000004_docs_pages.sql)은 드라이브 항목과 문서 ID를 그대로 둔다. 루트는 문서 자체다. 하위 페이지만 `docs_pages`에 ID·부모·형제 순서·제목으로 저장한다. 기존 `docs_blocks`, `docs_changes`, `docs_edit_history`의 새 열 `page_id`는 루트에서 NULL이다. 위치 제약에 `NULLS NOT DISTINCT`를 적용해 루트의 블록과 직속 하위 페이지도 각각 위치 중복을 막는다.
2. [트리와 경로](../web/src/docs/PageTree.tsx)는 `/docs/{id}`와 `/docs/{id}/pages/{pageId}`로 연결한다. `GET /api/v1/docs/documents/{id}`의 선택 쿼리 `pageId`가 없으면 루트를 연다. `pages`는 문서 전체의 하위 페이지 목록이다. `blocks`와 실행 취소·다시 실행 대상은 현재 페이지만 반환한다. 다른 문서의 페이지나 읽을 수 없는 문서는 404다.
3. `POST /api/v1/docs/documents/{id}/changes`와 `/blocks`는 JSON 본문, `/attachments` 업로드는 쿼리에 선택 값 `pageId`를 받는다. [페이지 명령](../crates/naru-adapters/src/persistence/docs_pages.rs)은 `/blocks`에 현재 페이지의 기준 블록 ID·변경 ID·기준 순번과 함께 보낸다. `createPage`는 클라이언트가 만든 UUID인 `id`와 `title`로 마지막 자식과 빈 첫 문단을 함께 만든다. `renamePage`는 한 줄 제목 1~200자를 받는다. `movePage`는 대상 `parentId`(루트는 null)와 이동 후 0부터 세는 `position`을 받는다. 루트 이동·개명, 잘못된 부모와 자기·자손 아래로의 이동은 422다. 루트 개명에는 기존 소유자 전용 문서 PATCH를 쓴다.
4. 변경은 문서 잠금과 원문·편집 권한을 확인하고 같은 `headSeq`와 변경 ID 공간을 쓴다. 동일 재전송에 최초 승인 순번을 반환하며 다른 페이지로 같은 변경 ID를 보내거나 오래된 순번의 구조 명령을 보내면 409다. 페이지 명령은 본문 실행 취소 내역에 섞지 않는다. 문서 WebSocket으로 순번을 알리면 트리와 열린 페이지를 다시 읽는다. 일괄 선택·이동·찾기와 바꾸기·이력 복원은 한 페이지로 한정한다.
5. [복원 ZIP](../crates/naru-adapters/src/persistence/docs_packages.rs)은 같은 문서 잠금 안에서 트리·블록·첨부 참조를 읽는다. `schemaVersion=1`에서 하위 페이지가 없으면 이전 형식을 유지한다. 하위 페이지가 있으면 `document.json`에 `pages`를 추가하고 하위 블록에만 `pageId`를 쓴다. 두 필드가 없는 이전 자료는 루트 한 장으로 읽는다. JSON·Markdown·CSV는 루트 다음으로 부모와 자식을 형제 순서대로 깊이 우선 나열한다. Markdown은 페이지별 제목과 ID·부모·순서 주석, CSV는 페이지 ID·부모·순서·제목 열을 추가한다. 첨부 원본은 한 번씩 담는다. ZIP 재가져오기는 후속 범위다.
6. `duplicatePage`는 현재 하위 페이지와 선택한 범위의 자손을 같은 부모 아래 원본 바로 다음에 복제한다. 클라이언트는 복제본 첫 페이지의 새 UUID인 `id`와 한 줄 제목 `title`(1~200자)을 보낸다. DB가 없는 가지는 이 두 필드만 쓴다. DB가 있으면 4.4의 복제 범위도 지정한다. 루트와 행 단독 복제는 422다. 원본·상위 페이지·자손 중 하나라도 잠금·보관·휴지통 상태이면 전체 복제를 409로 거절한다. 서버는 한 트랜잭션과 승인 순번으로 자손 페이지·블록에 새 ID를 발급하고 부모 참조를 다시 연결한다. 본문·서식·표·첨부 참조와 문서 권한은 유지하며 편집 이력은 복제하지 않는다.

**하위 페이지 잠금·보관·휴지통**

- [상태 열](../crates/naru-adapters/migrations/20261214000006_docs_page_state.sql)은 기존 페이지를 `active`로 둔다. 편집자는 현재 페이지와 기준 블록을 지정한 `/blocks` 요청에 `setPageState`와 대상 페이지 `id`, `state`를 보낸다. 루트는 대상에서 제외한다. 활성 페이지는 `locked`, `archived`, `trashed` 가운데 하나로 전환한다. 잠금 해제는 해당 페이지에서, 보관 해제와 복원은 루트의 기준 블록으로 요청한다. 세 경우 모두 `active`로 돌아간다. 실제 삭제나 보관 기한은 적용하지 않는다.
- [상태 검사](../crates/naru-adapters/src/persistence/docs_pages.rs)는 기존 문서 잠금·권한·승인 순번과 변경 ID를 사용한다. 잠금은 자손도 읽기 전용으로 만든다. 비활성 가지는 일반 트리와 본문에서 제외한다. 비활성 또는 잠긴 페이지 아래로 이동할 수 없다. 본문·구조·첨부·이력 변경을 막을 때는 409로 원문을 보류하고 문서 접근을 잃으면 화면을 닫는다. 이동 위치는 보이는 형제 순서로 계산하고 같은 부모의 비활성 형제 위치를 유지한다.
- 조회 응답의 `canManagePages`는 문서 편집 권한, `canEdit`는 현재 페이지의 실제 편집 가능 여부다. `pageState`는 상위 상태를 반영한다. 비활성 직접 주소는 본문과 이력을 비우고 상태를 알린다. 루트의 편집자에게만 복원 가능한 `inactivePages` 목록을 보낸다. 부모를 복원하면 자손의 개별 상태·ID·위치·본문·첨부·이력이 유지된다.
- 복원 ZIP의 `document.json`은 각 페이지의 자체 `state`를 기록하고 첨부 원본을 보존한다. 읽기용 Markdown·CSV에서는 비활성 가지를 제외한다. 비활성 페이지만 참조하는 첨부는 일반 다운로드·미리보기에서 제외한다.

**4.3 블록 편집·다중 선택·중첩**

[슬래시 검색](../web/src/docs/slash.ts)은 [명령 메뉴](../web/src/docs/commands.ts)의 한국어·영어 이름과 별칭에서 공백과 대소문자를 구분하지 않고 검색한다. 완전 일치, 앞부분 일치, 포함 순으로 표시하고 같은 순위는 메뉴 순서를 유지한다. 방향키는 실행할 수 있는 항목만 순환한다. 검색어와 선택 상태는 본문·저장 이력에 남기지 않는다. 선택 후 기존 블록 명령과 편집 창을 그대로 사용한다.

1. [블록 마이그레이션](../crates/naru-adapters/migrations/20261213000006_docs_blocks.sql)은 기존 문단의 `kind`를 `paragraph`로 설정한다. 같은 페이지 안에서 위치는 유일하다. `heading1`~`heading4`, `bullet`, `quote`를 지원한다.
2. [블록 변경 처리기](../crates/naru-adapters/src/persistence/docs_blocks.rs)는 서비스 노출과 편집 권한을 확인한다. 같은 사용자가 같은 `changeId`와 같은 내용으로 재시도하면 기존 승인 결과를 돌려준다. 새 구조 변경은 `baseSeq`가 현재 `headSeq`와 일치할 때만 적용한다. 오래된 요청은 409로 보류하고 마지막 블록 삭제와 잘못된 분할 경계는 422로 거부한다.
3. 구조 변경과 `docs_changes`의 명령·생성 ID 기록, `head_seq`와 `structure_seq` 갱신을 한 트랜잭션으로 묶는다. `afterSeq`가 없거나 `structure_seq`보다 작으면 `fullSnapshot=true`로 전체 순서를 반환한다. 나머지는 `fullSnapshot=false`로 바뀐 문단만 반환한다.
4. [편집기](../web/src/docs/editor.ts)는 분할 승인 전 새 문단의 입력을 임시로 보관하고 서버가 발급한 ID에 연결한다. 구조 충돌 시 자동 덮어쓰기를 중단한다. 복원 ZIP의 JSON과 CSV는 블록 종류를 보관하고 Markdown은 제목·글머리 목록·인용을 표시한다. 기존 ZIP은 그대로 유지한다.
5. [다중 선택 처리기](../crates/naru-adapters/src/persistence/docs_selection.rs)는 문서를 잠근 뒤 선택 ID를 현재 순서와 대조한다. 빈 선택, 중복, 문서에 없는 ID, 순서 불일치, 경계를 넘는 이동과 전체 삭제를 거부한다. 선택한 각 묶음은 형제 사이에서 한 칸씩 이동하고 복제본은 부모별로 마지막 선택 묶음 뒤에 원래 순서대로 삽입한다. 삭제 후 위치는 0부터 다시 매긴다.
6. 선택을 한 번에 처리하고 한 건의 변경과 승인 순번을 기록한다. 응답 유실 시 같은 명령을 재전송해도 최초 승인 순번을 반환한다. 원격 구조 변경이 도착하면 편집기는 이전 선택을 해제한다.
7. [중첩 마이그레이션](../crates/naru-adapters/migrations/20261213000007_docs_nesting.sql)은 `docs_blocks.parent_id`를 추가한다. 기존 행과 최상위 블록의 부모는 `null`이다. 복합 외래 키가 부모를 같은 문서로 한정한다. 서버는 부모 ID를 요청에서 직접 받지 않는다. 들여쓰기는 앞 형제의 마지막 자식으로, 내어쓰기는 부모의 다음 형제로 옮긴다. 추가·분할은 토글이거나 자식이 있는 경우 첫 자식, 그 외에는 다음 형제를 만든다.
8. 부모와 자식을 함께 선택해도 이동·복제는 하위 구조를 한 번만 처리한다. 복제 시 새 ID로 부모 연결을 다시 만든다. 삭제는 지정한 ID만 제거하고 남은 자식을 가장 가까운 생존 조상에게 연결한다. 서버는 최상위부터 부모를 먼저 방문해 `position`을 매기고 순환이나 부모 누락으로 방문하지 못한 블록이 있으면 트랜잭션을 취소한다.
9. 문서 조회와 복원 ZIP의 `document.json`, `blocks.csv`에 `parentId`를 포함한다. 읽기용 Markdown은 최대 16단계까지 공백으로 들여쓰며 실제 계층은 부모 ID로 보존한다. 이미 발행한 ZIP은 다시 쓰지 않는다.

**4.3 본문 실행 취소와 다시 실행**

1. [편집 이력 테이블](../crates/naru-adapters/migrations/20261213000008_docs_history.sql) `docs_edit_history`는 문서와 최초 승인 순번으로 `docs_changes`를 참조한다. [이력 처리기](../crates/naru-adapters/src/persistence/docs_history.rs)는 변경된 블록의 전후 ID·순서·종류·부모·완료 상태를 저장하고, 본문 편집·생성·삭제·분할 등 원문 복원이 필요한 경우에만 텍스트를 포함한다. 드라이브 제목과 ZIP 버전은 이력 대상에 포함하지 않는다.
2. 문서별로 마지막 편집 세션의 연속 변경을 최대 50건 유지한다. 같은 세션으로 새로고침하면 이어서 사용할 수 있다. 다른 세션의 변경이 승인되면 이전 이력을 비우고, 세션 삭제 시 연결된 이력을 삭제한다. 실행 취소 후 새로 편집하면 다시 실행할 분기를 비운다. 기존 승인 기록은 유지한다.
3. 서버는 문서 잠금 안에서 편집 권한과 세션, 현재 `baseSeq`, 변경 ID를 확인한다. 실행 취소는 아직 적용된 가장 최근 변경, 다시 실행은 취소된 변경 중 가장 이른 순번만 허용한다. 복원 자료는 서버에서 읽고 같은 블록 ID로 복원한다. 적용 결과와 이력 전환, 새 승인 순번을 함께 저장한다. 원래 순번으로 되감지 않는다.
4. 서버가 반환한 전체 블록 목록을 적용한 뒤 다음 입력을 받는다. 응답이 유실되면 같은 변경 ID로 재시도한다. 다른 변경이 먼저 승인되어 409가 오면 최신 내용을 읽고 기존 명령을 중단한다.

**4.3 목록과 강조 블록**

1. [블록 종류 확장](../crates/naru-adapters/migrations/20261213000009_docs_content_blocks.sql)은 `docs_blocks.kind`에 `numbered`, `checklist`, `toggle`, `callout`, `divider`를 추가한다. `checked`의 기본값은 `false`이며 체크리스트에서만 참이 될 수 있다. 다른 종류로 변환하면 해제하고 복제 시에는 유지한다. 기존 편집 이력에서 필드가 없으면 미완료로 복원한다.
2. [블록 처리기](../crates/naru-adapters/src/persistence/docs_blocks.rs)는 체크 변경을 구조 변경과 같은 순번으로 승인한다. 새 체크 항목은 미완료다. 구분선 변환은 자식이 없는 빈 문단에만 허용한다. 구분선에 본문 쓰기·분할·하위 들여쓰기는 거부한다.
3. [편집 화면](../web/src/docs/content.ts)은 부모별 연속 번호를 다시 계산한다. 토글을 접어도 하위 블록은 동기화하며 접힘 상태는 화면을 닫으면 초기화한다. 문서 저장이나 다른 사용자의 화면에 영향을 주지 않는다.
4. 복원 ZIP의 JSON과 CSV에 `checked`를 기록한다. Markdown은 번호, 체크 표시, 토글 제목과 들여쓰기, 메모 인용, 구분선을 출력한다. 이전 ZIP은 변경하지 않는다.

**4.3 목차 블록**

1. 빈 본문에서 목차를 선택하면 `POST /api/v1/docs/documents/{id}/blocks`에 `blockId`, `baseSeq`, `changeId`와 `operation={ "action": "convert", "kind": "toc" }`를 보낸다. [블록 처리기](../crates/naru-adapters/src/persistence/docs_blocks.rs)는 편집 권한과 순번을 확인하고 하위 블록이 없는 빈 본문에만 변환을 허용한다. 같은 변경을 재전송하면 최초 승인 순번을 반환한다.
2. [목차 마이그레이션](../crates/naru-adapters/migrations/20261213000018_docs_toc.sql)은 기존 `docs_blocks.kind`에 `toc`를 허용하고 본문과 서식을 비워 둔다. 목차에 직접 입력하거나 분할하거나 자식을 둘 수 없다. 블록 이동·복제와 실행 취소·다시 실행은 기존 구조 이력을 사용한다. 복원 ZIP의 JSON·CSV는 블록 종류와 ID를, Markdown은 해당 위치에 `[TOC]` 표식을 남긴다.
3. [편집기](../web/src/docs/content.ts)는 전체 스냅샷과 부분 변경, 로컬 제목 입력을 반영한 문서 순서에서 `heading1`~`heading4`를 읽는다. [목차](../web/src/docs/toc.ts)는 제목 목록을 따로 저장하지 않는다. 항목을 누르면 현재 블록 ID로 대상을 찾고 부모 토글을 펼친 뒤 해당 제목에 초점을 둔다.

**4.3 본문 다단과 탭 묶음**

1. [마이그레이션](../crates/naru-adapters/migrations/20261216000013_docs_layout.sql)은 기존 `docs_blocks`의 종류와 제약을 확장한다. 최상위 `columns` 아래에는 `column` 2~4개, `tabs` 아래에는 `tab` 1~12개를 두고 각 항목에는 일반 블록을 하나 이상 둔다. 묶음의 본문은 비운다. 단과 탭의 이름은 서식 없는 한 줄로 저장하며 공백을 다듬은 뒤 1~80자로 제한한다.
2. `POST /api/v1/docs/documents/{id}/blocks`의 `wrapColumns`·`wrapTabs`는 선택한 블록과 자식을 첫 항목으로 옮기고 두 번째 항목에 빈 문단을 넣는다. `addPanel`·`renamePanel`은 `name`을 받는다. 순서 이동은 기존 `move`를 사용한다. `moveIntoPanel`은 같은 페이지의 대상 ID를 `panel`로 받는다. `afterLayout`은 묶음 다음에 문단을 추가한다. `removePanel`과 `unwrapLayout`은 본문의 ID와 순서를 보존한다.
3. [구조 처리기](../crates/naru-adapters/src/persistence/docs_layout.rs)는 문서 잠금 안에서 기존 권한·페이지 상태·변경 ID·기준 순번을 확인한 뒤 부모와 순서를 함께 저장한다. 다른 기기가 먼저 승인받은 구조 변경은 최신 문서를 읽고 사용자가 다시 선택한다. 일반 이동·삭제·다중 복제도 최종 계층을 검사한다. 구조 블록은 직접 입력, 서식, 바꾸기에서 제외한다. 기존 실행 취소·복제와 복원 ZIP의 JSON·CSV에 이름과 트리를 보존한다. Markdown에는 단과 탭을 읽는 순서대로 표시한다.
4. [편집기](../web/src/docs/layout.ts)는 스냅샷의 블록 순서에 맞춰 기존 문단을 배치한다. 탭 선택은 열린 편집기의 메모리에만 둔다. 접힌 토글과 비활성 탭도 변경을 수신하고 목차·검색으로 이동할 때 펼친다.

**4.3 동기화 블록**

1. [마이그레이션](../crates/naru-adapters/migrations/20261216000014_docs_synced.sql)은 `docs_blocks.kind`에 `synced`를 추가한다. 참조 행의 `body`에는 원본 UUID만 두고 서식을 비운다. 블록·페이지 복제는 같은 원본 ID를 유지한다. 복원 ZIP의 JSON에는 `syncedSourceId`를 기록하고 CSV와 Markdown에도 ID만 남긴다. 원본은 자체 위치에서만 내보낸다.
2. [조회 처리기](../crates/naru-adapters/src/persistence/docs_synced.rs)는 참조가 있는 페이지에서 `afterSeq`를 받더라도 전체 스냅샷을 반환한다. 같은 문서의 일반 문단만 한 번에 조회한다. 원본 페이지와 조상 상태·행 제한을 적용해 접근할 수 있는 참조에만 `synced`의 원본 ID·페이지 ID·편집 가능 여부와 현재 본문·서식을 채운다. 원본이 없거나 숨겨진 경우에는 위치와 본문을 비운다.
3. `POST /api/v1/docs/documents/{id}/blocks`에서 `linkSynced`, `editSynced`, `detachSynced`는 `source`로 원본 문단을 지정한다. 연결할 자리는 자식이 없는 빈 문단이어야 한다. 이미 원본으로 쓰이는 문단은 참조로 바꿀 수 없다. 원본·참조 권한과 상태는 재전송에서도 확인한다. 편집은 기준 순번이 일치할 때 UTF-16의 `start`·`end`와 `text`를 원본에 적용한다. 원본 페이지의 이력과 위키 검증 만료일을 갱신한다. 해제할 때는 서버에서 읽은 본문과 서식을 복사한다.
4. [참조 편집기](../web/src/docs/synced.ts)는 같은 탭에서 원본 선택을 유지하려고 문서별 문단 ID만 기억한다. 새 순번 통지나 연결 종료가 오면 기존 표시를 먼저 지운다. 갱신 전의 늦은 스냅샷을 차단하고 읽기 권한을 잃었으면 초안도 비운다. 직접 입력·서식·일괄 바꾸기는 원본에서 수행한다.

**4.3 마크다운 입력**

1. [입력 처리기](../web/src/docs/markdown.ts)는 편집 가능한 문단에서 선택 영역이 비어 있고 조합 중이 아닐 때 직접 입력한 공백 또는 닫는 기호를 확인한다. ProseMirror에 변환 결과를 먼저 표시하고 변환 시점의 원문을 보관한다. 붙여넣기·원격 갱신·재열기에는 규칙을 다시 적용하지 않는다.
2. [저장 처리기](../web/src/docs/editor.ts)는 기호를 포함한 원문이 아직 저장되지 않았다면 `POST /api/v1/docs/documents/{id}/changes`로 먼저 저장한다. 승인된 순번을 기준으로 `POST /api/v1/docs/documents/{id}/blocks`에 `action=markdown`, `marker`, `start`, `end`를 담은 `operation`을 보낸다. 범위는 기호를 포함하는 UTF-16 구간이며 끝 위치는 제외한다. 블록 기호에는 마지막 공백까지 포함한다.
3. [변환 규칙](../crates/naru-core/src/application/docs_markdown.rs)은 블록 종류·원문 기호·문자 경계를 확인한다. 코드 블록·수식·다이어그램·표·구분선은 제외한다. 인라인 변환은 날짜·페이지 멘션과 인라인 코드 위에 겹쳐 적용하지 않는다. 기호를 제거한 길이만큼 기존 서식 위치를 조정한다.
4. [블록 처리기](../crates/naru-adapters/src/persistence/docs_blocks.rs)는 본문·블록 종류·완료 상태·서식을 같은 트랜잭션에 기록하고 승인 순번을 반환한다. 원문 저장과 변환은 별도 이력이므로 변환을 한 번 취소하면 기호가 복원된다. 응답을 기다리는 동안 이어 쓴 글자와 문단 분할은 변환 뒤에 저장한다. 새 DB 열은 사용하지 않는다.

**4.3 선택 영역 서식과 링크**

1. [서식 저장](../crates/naru-adapters/migrations/20261213000010_docs_inline_marks.sql)은 `docs_blocks.marks`에 JSONB 배열을 추가한다. 원문은 평문 그대로 유지한다. 이전 문단은 빈 배열로 시작하며 조회 시 `marks`를 함께 반환한다.
2. `POST /api/v1/docs/documents/{id}/blocks`의 `operation`에 `action=format`, `start`, `end`, `kind`, `remove`를 보낸다. 글자색·배경색과 링크를 지정할 때는 `value`를 추가한다. 한 문단 안의 UTF-16 위치를 사용하며 끝 위치는 제외한다. 권한·순번·재전송·실행 취소 규칙은 기존 블록 명령과 같다.
3. [범위 처리](../crates/naru-core/src/application/docs_inline.rs)는 `bold`, `italic`, `underline`, `strike`, `code`, `color`, `highlight`, `link`를 지원한다. 색상은 `blue`, `red`, `green`, `amber`로 한정한다. 링크는 사용자 정보가 없는 HTTP·HTTPS 절대 주소만 허용하고 정규화 전후 각각 2,048바이트 이내로 제한한다. 같은 속성의 인접 범위를 합치고 문단당 최대 512개를 허용한다.
4. 부분 편집은 실제 승인 위치에 따라 범위를 보정한다. 양쪽 경계에 덧붙인 글자는 서식을 물려받지 않는다. 문단 분할은 양쪽에 걸친 범위를 잘라 보존하며 본문 전체를 평문으로 교체하는 API는 서식을 비운다. 같은 문단의 서식 변경과 충돌하는 오래된 요청은 자동 병합하지 않는다.
5. 복원 ZIP의 `document.json`에 서식과 링크를 기록한다. Markdown과 CSV는 기존 평문 표현을 유지한다.
6. [여러 문단 선택](../web/src/docs/ranges.ts)은 문단별 UTF-16 구간으로 나눈다. 둘 이상이면 같은 블록 API에 `action=formatRanges`와 공통 `kind`·`remove`·선택적 `value`를 보낸다. `ranges`에는 각 문단의 `blockId`·`start`·`end`를 문서 순서대로 한 번씩 넣는다. 최상위 `blockId`는 첫 구간과 같아야 한다.
7. [블록 처리기](../crates/naru-adapters/src/persistence/docs_blocks.rs)는 문서 잠금 안에서 대상 ID와 순서, 각 구간과 서식을 검증한 뒤 한 번의 갱신으로 `marks`를 기록한다. 다른 문서의 블록, 중복, 순서 불일치, 표·구분선·원문 블록 또는 잘못된 경계가 포함되면 전체를 거절한다. 성공하면 하나의 순번과 이력을 기록하며 기존 조회·동기화·실행 취소 경로를 사용한다.

**4.3 서식 붙여넣기**

1. [클립보드 처리기](../web/src/docs/clipboard.ts)는 여러 문단을 복사할 때 평문과 서식이 있는 HTML을 함께 제공한다. 붙여넣을 때는 분리된 `template`에서 텍스트와 허용된 서식만 읽는다. 원본 HTML을 화면에 삽입하거나 서버에 보내지 않는다. HTML이 200만 UTF-16 단위를 넘거나 중첩 깊이가 64를 넘거나 서식이 512개를 넘으면 클립보드의 평문을 사용한다.
2. [편집기](../web/src/docs/paste.ts)는 한 문단 안의 선택을 교체하고 삽입한 글자 끝으로 커서를 옮긴다. 미승인 원문이 있으면 `/changes`로 먼저 저장한 뒤 `POST /api/v1/docs/documents/{id}/blocks`에 `action=paste`, `start`·`end`, `text`·`marks`를 담은 `operation`을 보낸다. 교체 범위는 원문 기준이고 서식은 삽입 문자열 기준이다. 두 범위 모두 UTF-16 단위를 사용하며 끝 위치는 제외한다.
3. [서식 검증](../crates/naru-core/src/application/docs_inline.rs)은 이모지 경계, 같은 종류의 서식 중복, 링크·색상, 교체 후 본문 65,536바이트와 서식 512개 한도를 확인한다. 외부 멘션 생성과 표·구분선·원문 블록 편집은 허용하지 않는다. 교체 구간에 걸친 기존 서식은 양쪽으로 나누고 잘린 멘션은 해제한다.
4. [블록 처리기](../crates/naru-adapters/src/persistence/docs_blocks.rs)는 `docs_blocks`의 본문과 서식을 같은 트랜잭션에서 갱신하고 승인 순번과 이력을 하나씩 기록한다. 같은 `changeId`의 재전송은 기존 승인 결과를 반환한다. 다른 탭에서 변경 내용을 조회하고 실행 취소·다시 실행으로 본문과 서식을 함께 복원할 수 있다.

**4.3 한글 조합과 커서**

1. [문단](../web/src/docs/paragraph.ts)이 조합 중이면 [편집기](../web/src/docs/editor.ts)는 본문 저장을 미룬다. 조합 확정 후 `POST /api/v1/docs/documents/{id}/changes`로 본문을 저장한다.
2. Linux IBus 두벌식과 Chromium에서 조합 중 Enter를 한 번 누르면 `Process`(229)와 `Enter`가 같은 키 코드(`code`)와 시각(`timeStamp`)으로 이어질 수 있다. [키보드 처리기](../web/src/docs/commands.ts)는 같은 문단에서 키를 떼기 전 두 조건을 만족하는 후속 Enter만 소비한다. 다음 Enter는 기존대로 `POST /api/v1/docs/documents/{id}/blocks`에 `action=split`과 UTF-16 커서 위치를 보낸다.
3. [일반 브라우저 시험](../web/tests/docs/blocks.mjs)은 중복 키 이벤트를 재현한다. [Linux 입력기 시험](../web/tests/docs/ime/check.mjs)은 별도 Xvfb 화면에서 xdotool로 키를 보내 IBus와 Chromium을 거친다. 서버에 미확정 글자가 저장되지 않는지 확인하고 커서 이동, 받침 삭제, 이모지 앞에서 확정과 분할, 재열기 결과를 PostgreSQL과 대조한다. 호스트의 입력기 설정은 변경하지 않는다.

Docker와 테스트 전용 PostgreSQL을 준비하고 `DATABASE_URL`을 설정한 뒤 저장소 루트에서 실행한다. 웹 코드를 바꾼 뒤에는 다시 빌드한다.

```sh
(cd web && npm ci && npm run build)
docker build -t naru-docs-ime:local - < web/tests/docs/ime/Dockerfile
cargo test -p naru-http --test docs_sync native_ime -- --ignored --nocapture
```

**4.3 문서 내 찾기·바꾸기**

1. [검색창](../web/src/docs/Find.tsx)과 [결과 표시](../web/src/docs/findMatches.ts)는 열린 문서의 문단과 표 셀을 순서대로 훑는다. 검색만 할 때는 서버에 검색어를 전송하지 않는다. 대소문자를 구분하고 서로 겹치지 않는 일치만 센다. 결과 수와 이동은 전체를 기준으로 하며 동시에 강조하는 DOM 범위는 현재 위치 주변 최대 300개다. 표시는 저장 본문에 포함되지 않는다.
2. 편집 권한이 있고 본문 저장을 마친 상태에서 `POST /api/v1/docs/documents/{id}/blocks`에 `changeId`·`baseSeq`·`blockId`와 `operation`을 보낸다. `action=replace`, `query`, `replacement`, `all`은 필수다. `sources` 기본값은 거짓이며 참일 때만 코드·수식·Mermaid 원문을 포함한다. 한 건은 대상 블록에 대한 UTF-16 시작 위치 `start`를 지정하고, 표라면 0부터 세는 `cell=[행,열]`을 추가한다. 전체 교체는 첫 일치 블록의 ID만 지정하고 `start`·`cell`은 생략한다.
3. [서버 처리](../crates/naru-adapters/src/persistence/docs_replace.rs)는 문서 잠금과 권한·기준 순번 확인을 거친 뒤 승인된 원본에서 다시 찾는다. [문자열 교체](../crates/naru-core/src/application/docs_replace.rs)는 새 문자열을 다시 검색하지 않는다. 영역을 감싸는 서식과 링크는 보존하고 부분적으로 걸친 서식은 경계에서 자른다. 내용이 바뀐 날짜·페이지 멘션은 연결을 해제한다.
4. 빈 검색어, 검색어와 같은 대체 문구, 잘못된 위치, 교체 후 본문·셀 크기 초과는 422로 전체를 거부한다. 다른 변경이 먼저 승인되면 409를 반환한다. 자동 재적용하지 않고 최신 결과를 다시 표시한다. 성공 시 변경된 블록을 한 번에 갱신하고 승인 순번과 이력을 하나씩 기록한다. 동일 변경 ID의 재전송은 기존 승인 결과를 반환한다.

**4.3 파일 드롭과 첨부**

1. [첨부 입력](../web/src/docs/attachments.ts)은 문서 안의 파일 드롭과 블록 메뉴의 파일 선택을 처리한다. [편집기](../web/src/docs/editor.ts)가 직전 입력을 승인받은 뒤 `POST /api/v1/docs/documents/{id}/attachments`에 쿼리 `blockId`·`baseSeq`·`changeId`와 `multipart/form-data`의 `file` 한 개를 보낸다. 다시 보낼 때는 같은 변경 ID를 유지한다. 전송 취소 시 서버가 이미 승인했을 수 있어 현재 상태를 다시 읽는다.
2. [저장소](../crates/naru-adapters/src/persistence/docs_attachments.rs)는 문서 편집 권한과 기준 순번, 파일명, 크기를 확인한다. ZIP 생성에 필요한 메모리를 고려해 나루닥스 첨부는 1바이트부터 10 MiB까지, 문서 내 고유 원본은 총 32 MiB까지 허용한다. 드라이브 일반 업로드 한도는 그대로다. 원본은 드라이브와 같은 객체 저장소의 문서별 경로에 저장한다. 공개 드라이브 항목은 추가하지 않는다.
3. SHA-256과 저장한 바이트를 대조한 뒤 다시 문서 잠금을 잡고 권한과 순번을 확인한다. [첨부 테이블](../crates/naru-adapters/migrations/20261213000013_docs_attachments.sql)의 메타데이터와 `docs_blocks.attachment_id`, 승인 기록, 실행 취소 이력을 함께 저장하고 `seq`와 `createdBlockId`를 반환한다. 블록 복제 시 첨부 ID를 공유한다. 이력과 현재 블록·첨부 셀에서 모두 사라진 원본과 확정되지 않은 임시 객체는 워커가 정리한다.
4. `GET /api/v1/docs/documents/{id}/attachments/{attachment}`는 문서 접근 권한과 현재 블록 참조를 확인한다. 원본 다운로드가 금지된 열람자는 받을 수 없다. 크기와 SHA-256을 대조하고 `application/octet-stream`, `attachment`, `nosniff`, `no-store`로 전달한다. 문서 조회 응답의 `attachment`에는 이름·크기·MIME·ID·해시를 포함한다.
5. [패키지 처리기](../crates/naru-adapters/src/persistence/docs_packages.rs)는 `document.json`에 블록별 첨부 ID와 고유 파일 목록을 기록한다. 원본은 ZIP에 한 번씩 포함하고 `manifest.json`의 크기와 SHA-256으로 대조할 수 있게 한다. 원본이 없거나 다르면 새 리비전을 공개하지 않는다. 보존 중인 ZIP은 원본이 정리돼도 독립적으로 읽을 수 있다.

**4.3 이미지 미리보기와 설명**

1. [첨부 저장소](../crates/naru-adapters/src/persistence/docs_attachments.rs)는 새 첨부의 파일 헤더에서 PNG·JPEG·GIF·WebP·BMP를 식별한다. 기존 `attachment` 블록에 [`docs_blocks.image`](../crates/naru-adapters/migrations/20261213000014_docs_images.sql)를 추가하고 이미지에는 `alt`와 `caption`을 빈 문자열로 초기화한다. 기존 첨부와 미지원 형식은 `NULL`로 두고 파일 카드로 표시한다.
2. [이미지 블록](../web/src/docs/images.ts)은 `GET /api/v1/docs/documents/{id}/attachments/{attachment}/preview`를 요청한다. 서버는 원본과 같은 세션·문서 권한, 현재 이미지 블록 참조, 원본 크기와 SHA-256을 확인한다. [드라이브와 공유하는 변환기](../crates/naru-adapters/src/storage/preview.rs)는 긴 변을 최대 1,280px로 줄이고 정적 WebP를 반환한다. 응답은 `private, no-store`와 `nosniff`를 사용한다. 접근이 불가능하면 404, 디코딩 실패 시 422를 반환한다. 미리보기 실패 시 원본을 자동으로 요청하지 않는다.
3. 편집자는 `POST /api/v1/docs/documents/{id}/blocks`에 `blockId`·`changeId`·`baseSeq`와 `operation={ "action": "setImage", "alt": "종이배", "caption": "첫 시안" }`을 보낸다. [블록 처리기](../crates/naru-adapters/src/persistence/docs_blocks.rs)는 대체 텍스트 500자, 캡션 1,000자까지 허용하고 제어 문자는 거부한다. 기존 승인 순번·재전송·실행 취소 규칙을 적용한다. 설명만 바꿔도 다른 탭에 반영하며 원본을 다시 전송하지 않는다.
4. 블록을 복제하면 설명은 독립적으로 편집하며 첨부 ID는 공유한다. ZIP은 `document.json`의 블록별 설명과 고유 원본을 보존한다. `document.md`에는 대체 텍스트를 담은 이미지 링크와 캡션, `blocks.csv`에는 설명 JSON을 기록한다.

**4.3 PDF 첨부 미리보기**

1. [첨부 저장소](../crates/naru-adapters/src/persistence/docs_attachments.rs)는 업로드 바이트가 `%PDF-`로 시작하면 [`docs_attachments.pdf`](../crates/naru-adapters/migrations/20261213000015_docs_pdf.sql)를 참으로 기록한다. 확장자나 요청 MIME만으로 판별하지 않는다. 기존 행은 기본값 `false`를 유지한다. 문서 응답의 `attachment`와 복원 ZIP의 `document.json`에는 해당 첨부에만 `pdf: true`를 포함한다. 복제한 블록은 같은 첨부를 참조하고 ZIP은 원본을 한 번만 담는다.
2. [본문 미리보기](../web/src/docs/pdf.ts)가 `GET /api/v1/docs/documents/{id}/attachments/{attachment}/preview/pdf?page=1`을 요청한다. 쪽 번호의 기본값은 1이다. [저장소](../crates/naru-adapters/src/persistence/docs_repo.rs)는 기존 문서 접근 규칙에 따라 세션·권한과 현재 블록의 PDF 참조를 확인한다. 원본 크기와 SHA-256을 대조하고 변환이 끝나면 권한과 참조를 다시 확인한다. 다운로드 금지 열람자에게는 문서와 첨부를 제공하지 않는다.
3. [변환기](../crates/naru-adapters/src/storage/preview.rs)는 드라이브와 동시 실행 한도 두 건을 공유한다. 검증한 바이트를 Poppler 표준 입력으로 보내 `pdfinfo`로 쪽 수를 읽고 `pdftoppm`으로 요청한 한 쪽을 변환한다. 두 작업을 합쳐 10초로 제한한다. 응답은 긴 변 최대 1,280px의 `image/png`와 `X-Page-Count`, `Cache-Control: private, no-store`, `X-Content-Type-Options: nosniff`를 사용한다.
4. 쪽 번호 형식 오류나 1 미만은 400, 조회할 수 없는 문서·첨부는 404, 없는 쪽이나 변환 실패는 422로 응답한다. 미리보기에 원본을 반환하지 않는다. 쪽 이동은 문서 순번이나 편집 이력을 바꾸지 않는다.

**4.3 웹 북마크**

1. [북마크 편집 창](../web/src/docs/bookmarks.ts)은 웹 주소와 제목을 받는다. 제목을 비우면 호스트 이름을 넣는다. `POST /api/v1/docs/documents/{id}/blocks`에 `blockId`·`changeId`·`baseSeq`와 `operation={ "action": "setBookmark", "title": "검토 안내", "url": "https://example.org/review" }`를 보낸다. 외부 메타데이터 요청 없이 새 탭 링크에 `noopener noreferrer`를 적용한다.
2. [블록 처리기](../crates/naru-adapters/src/persistence/docs_blocks.rs)는 문서 편집 권한과 순번을 검사하고 자식이 없는 빈 본문 또는 기존 북마크에만 적용한다. [링크 검증](../crates/naru-core/src/application/docs_inline.rs)은 한 줄 제목 1~300자와 사용자 정보가 없는 HTTP·HTTPS 주소를 확인한다. 주소는 정규화 전후 2,048바이트까지 허용한다. 같은 변경의 재전송에는 최초 승인 순번을 돌려준다.
3. [마이그레이션](../crates/naru-adapters/migrations/20261213000016_docs_bookmarks.sql)에서 `docs_blocks.kind`에 `bookmark`를 추가한다. 제목은 `body`, 주소는 제목 전체를 덮는 UTF-16 범위의 단일 `link` 서식에 저장한다. 기존 복제·실행 취소·다시 실행과 복원 ZIP에서 둘을 같이 보존한다. 일반 입력·서식·일괄 바꾸기와 자식 중첩은 차단한다. [내보내기](../crates/naru-adapters/src/persistence/docs_packages.rs)는 Markdown 링크와 CSV의 제목·주소 JSON을 생성한다.

**4.3 동영상·오디오 첨부와 재생**

1. `POST /api/v1/docs/documents/{id}/attachments`는 기존 한도(파일당 10 MiB, 문서당 32 MiB)를 적용한다. [첨부 저장소](../crates/naru-adapters/src/persistence/docs_attachments.rs)는 이미지·PDF를 제외하고 `file-format`으로 파일 내용을 판별한다. 영상은 MP4·M4V·MOV·WebM·Ogg Theora, 소리는 MP3·M4A·오디오 MP4·AAC·Ogg Vorbis/Opus/FLAC·WAV·FLAC을 구분한다. 인식하지 못한 파일과 기존 일반 첨부는 파일 카드로 유지한다.
2. [마이그레이션](../crates/naru-adapters/migrations/20261213000017_docs_media.sql)은 `docs_blocks.media`에 재생 형식 `mime`과 대체 설명 `description`을 JSONB로 보관한다. 문서 조회 응답은 해당 블록에만 `media`를 포함한다. 원본의 업로드 MIME과 분리하며, 복제본끼리 같은 원본을 써도 설명은 독립적이다.
3. [재생 버튼](../web/src/docs/media.ts)을 누르면 `GET /api/v1/docs/documents/{id}/attachments/{attachment}`에서 권한과 현재 참조, 크기와 SHA-256을 확인한 뒤 `application/octet-stream`과 `private, no-store`로 응답한다. 웹은 파일 전체를 받아 서버가 판별한 형식으로 Blob URL을 만들고 브라우저에서 재생·탐색한다. 브라우저에 따라 지원 코덱이 다르다. 스트리밍과 서버 변환은 사용하지 않는다.
4. 정지·블록 삭제·문서 종료 시 요청을 취소하고 재생 주소를 해제한다. 401·403·404는 접근 불가로 처리한다. 다운로드 금지 열람자에게 제공할 변환본이 없어 기존 문서 접근 제한을 유지한다. 권한 회수 시 실시간 연결에서 권한을 다시 확인하고 플레이어를 제거한다.
5. `POST /api/v1/docs/documents/{id}/blocks`의 `setMediaDescription`은 미디어 블록에서만 제어 문자 없는 설명을 1,000자까지 받는다. 복제·실행 취소·다시 실행과 복원 ZIP의 `document.json`에 설명과 재생 형식을 보존한다. Markdown 링크에는 설명이 있으면 설명을, 없으면 파일명을 쓴다. CSV에는 파일명과 미디어 정보를 JSON으로 담는다.

**4.3 날짜와 페이지 멘션**

1. `GET /api/v1/docs/documents/{id}/mention-targets?q=`는 현재 문서의 편집 권한을 확인한 뒤 [대상 검색](../crates/naru-adapters/src/persistence/docs_mentions.rs)을 실행한다. 현재 문서를 제외하고 제목에 검색어가 포함된 문서를 최근 수정 순으로 최대 12개 반환한다. 소유자, 편집자, 다운로드가 허용된 열람자만 조회할 수 있다. 휴지통의 문서와 하위 항목은 제외한다.
2. `POST /api/v1/docs/documents/{id}/blocks`의 `operation`에 `action=mention`, UTF-16 범위 `start`·`end`, `kind`, `value`, `label`을 보낸다. `date`는 실제 달력에 있는 `YYYY-MM-DD`를 값과 표시 문구로 사용한다. `page`는 문서 ID와 선택한 제목을 보내며 저장 직전에 대상의 접근 권한과 제목을 대조한다. 달라졌다면 422로 거부하고 다시 선택하도록 안내한다.
3. [멘션 처리](../crates/naru-core/src/application/docs_inline.rs)는 본문과 `docs_blocks.marks`를 한 번에 바꾼다. 승인 순번과 실행 취소 이력을 함께 기록하며 기존 조회·동기화·복원 ZIP의 `document.json`을 사용한다. `format`의 `remove=true`로 연결만 제거할 수 있다. 멘션 내부 글자를 직접 변경하거나 중간에서 블록을 나누면 해당 멘션을 해제한다.
4. 삽입한 제목은 현재 문서의 본문으로 남는다. 대상 문서를 개명해도 기존 문구는 그대로 유지한다. 열 때는 대상 문서의 현재 접근 권한을 확인한다. 공유 권한 부여, 역링크, 날짜 알림과 사람·그룹 멘션은 이 명령의 범위에 포함하지 않는다.

**4.3 일반 표**

1. [일반 표 마이그레이션](../crates/naru-adapters/migrations/20261213000011_docs_simple_table.sql)은 `docs_blocks.kind`에 `table`을 허용하고 `cells` JSONB 열을 추가한다. 일반 표만 셀 배열을 가지며 본문과 인라인 서식은 비워 둔다. `GET /api/v1/docs/documents/{id}`의 표 블록은 행 단위의 2차원 문자열 배열 `cells`를 반환한다.
2. `POST /api/v1/docs/documents/{id}/blocks`에 `operation.action=setTable`과 `operation.cells`를 보낸다. 하위 블록이 없는 빈 본문이나 기존 표만 허용한다. 행과 열은 각각 1~100개와 1~20개이고 모든 행의 열 개수는 같다. 셀에는 한 줄의 평문을 받으며 UTF-8 기준 셀당 2,048바이트, 전체 65,536바이트까지 저장한다.
3. [블록 처리기](../crates/naru-adapters/src/persistence/docs_blocks.rs)는 편집 권한, 변경 ID와 기준 순번을 검증한 뒤 표 전체와 이력을 같은 트랜잭션에 기록하고 승인 순번을 반환한다. 본문 쓰기와 분할, 표 아래로 들여쓰기, 값이 남은 표의 종류 변경은 거부한다. 위치만 바뀐 표는 이력에 셀을 복제하지 않는다.
4. [표 편집기](../web/src/docs/table.ts)는 승인된 값과 초안을 분리한다. 다른 탭의 수정이 먼저 반영되거나 기준 순번이 맞지 않으면 초안을 편집 창에 유지한다. 초안은 브라우저 메모리에만 남으며 셀별 자동 병합은 지원하지 않는다. 저장한 표 전체가 한 번의 실행 취소 단위다.
5. 복원 ZIP은 `document.json`에 셀 배열을 보존하고 `document.md`에 첫 행을 제목으로 한 표를 쓴다. `blocks.csv`는 블록당 한 행을 유지하며 표의 `text` 필드에 셀 배열을 JSON 문자열로 기록한다.

**4.3 코드·수식·Mermaid**

1. [원문 블록 마이그레이션](../crates/naru-adapters/migrations/20261213000012_docs_source_blocks.sql)은 `docs_blocks.kind`에 `code`·`math`·`mermaid`를 추가한다. 원문은 `body`에 저장한다. `language`는 코드에만 필요하며 `plaintext`, `typescript`, `javascript`, `python`, `rust`, `sql`, `json`, `bash` 중 하나다.
2. `POST /api/v1/docs/documents/{id}/blocks`에 변경 ID·블록 ID·기준 순번과 `operation.action=setSource`, `kind`, `text`, 코드의 경우 `language`를 보낸다. 편집 권한과 기준 순번을 확인하고 하위 블록이 없는 빈 본문 또는 같은 종류의 원문 블록에만 적용한다. UTF-8 기준 65,536바이트까지 허용하며 NUL은 거부한다. 이력과 함께 저장한 후 승인 순번을 반환한다.
3. `GET /api/v1/docs/documents/{id}`에서 원문·종류·코드 언어를 읽는다. 원문에는 일반 본문 변경, 인라인 서식, 멘션, 분할과 자식 배치를 허용하지 않는다. 본문으로 변환할 때는 원문을 보존하고 코드 언어를 지운다.
4. [미리보기](../web/src/docs/preview.ts)는 브라우저에서 처리한다. 코드는 실행 없이 구문만 강조하고 수식은 KaTeX로 표시한다. Mermaid는 동일 출처 권한이 없는 샌드박스 안에서 별도 자산을 불러온다. 전용 메시지 채널로 원문을 보내고 높이나 오류 위치만 받는다. 구문 분석 실패는 원문 저장에 영향을 주지 않는다.
5. 복원 ZIP의 `document.json`에는 원문과 코드 언어를 유지한다. `document.md`에는 원문 안의 연속 백틱보다 긴 울타리를 쓰고 `blocks.csv`에는 기존 셀 보호 규칙을 적용한다.

**4.3 구분선 기반 발표**

1. [편집기](../web/src/docs/editor.ts)는 현재 페이지의 `GET /api/v1/docs/documents/{id}`와 기존 실시간 연결을 그대로 사용한다. 변경 알림을 받으면 `afterSeq`로 조회한 내용과 문서 순서를 반영한 뒤 발표 화면에도 같은 블록을 전달한다. 입력·조합·제목 변경·저장이 남았거나 최신 순번을 받기 전에는 발표를 시작하지 않는다.
2. [발표 화면](../web/src/docs/Presentation.tsx)은 `divider`에서 문서를 나누고 현재 장만 [기존 블록 표시기](../web/src/docs/content.ts)로 그린다. 모달을 열어 배경 조작을 차단하며 발표 본문에는 편집·이력 단축키를 연결하지 않는다. 토글은 발표 화면에서만 동작한다. 슬라이드 이동은 문서 변경 요청을 만들지 않으며 전용 API나 DB 열을 추가하지 않는다.
3. 다른 탭이 구분선을 변경하면 현재 장의 첫 블록 ID를 찾아 새 위치로 따라간다. 블록이 사라지면 같은 번호 또는 마지막 장을 연다. 권한 회수·서비스 숨김·세션 종료가 확인되면 편집기와 함께 발표 화면을 제거하고 미리보기 요청을 중단한다.

#### 4.4.2 Litpage 내보내기 대조

[합성 문서 시험](../web/tests/docs/litpage-export.mjs)에서 저장소의 [내보내기 코드](../services/litpage/apps/server/src/content/render.ts)를 임시 DB에 실행했다. 이 결과는 해당 샘플에 한정한다.

| 원본 | Markdown·CSV와 첨부에서 확인한 내용 | 나루닥스 이관에 필요한 자료 |
| --- | --- | --- |
| 문단·Mermaid·파일 | 본문, 다이어그램 소스·언어, 첨부 바이트의 SHA-256 일치 | 원본 ID와 첨부 대응표, 서식·보기 설정 |
| 탭과 버튼 | 탭 안의 문단과 버튼 이름 누락 | 탭 계층과 전체 자식, 버튼 정의와 중지 상태 |
| 동기화 블록 | 원본 문단은 남지만 동기화 원본 ID가 없음 | 원본·참조 연결과 권한 |
| 보드 DB | CSV에 행 제목이 있고 보드 이름은 없음 | 원본 스키마·속성 ID·관계·보기와 접근 규칙 |

이 샘플에서 확인된 누락은 Markdown·CSV만으로 복구할 수 없다. 실제 이관 전에는 댓글·제안·행과 열 권한을 포함한 원본 레코드 확보 여부를 확인한다. 누락 항목은 이관 결과에 명시하고 복원 검증 전까지 원본을 유지한다.

### 4.5 데이터베이스와 협업

**4.4 첫 구현 · 전체 페이지 원본과 제목 속성**

1. [페이지 메뉴](../web/src/docs/PageTree.tsx)의 ‘데이터베이스 만들기’는 일반 표 블록과 별개다. 편집자는 현재 페이지에서 `POST /api/v1/docs/documents/{id}/blocks`에 `pageId`(루트는 생략), `blockId`, `changeId`, `baseSeq`와 `operation={action:"createDatabase",id,title}`을 보낸다. `id`는 새 페이지 UUID다. [서버](../crates/naru-adapters/src/persistence/docs_pages.rs)는 페이지와 기준 문단, 원본과 제목 속성을 한 트랜잭션에서 생성하고 승인 순번 `seq`를 반환한다.
2. `GET /api/v1/docs/documents/{id}?pageId={pageId}`의 `pages`에 원본 페이지는 `sourceId`와 `titlePropertyId`, 행 페이지는 `sourceId`와 `rowId`를 추가한다. [제목 열](../web/src/docs/DatabaseTable.tsx)은 해당 원본의 행을 페이지 순서대로 표시한다. 원본 페이지에서 같은 변경 경로로 `operation={action:"createRow",id,title,sourceId}`를 보내면 새 행 페이지와 빈 문단, 행 ID가 함께 생긴다. 제목은 1~200자 한 줄이다. 값은 `docs_pages.title` 하나로 유지하고 `renamePage`로 변경한다. 본문은 행의 페이지 ID로 기존 편집기와 이력을 사용한다.
3. [원본 마이그레이션](../crates/naru-adapters/migrations/20261214000008_docs_databases.sql)은 `docs_databases`, `docs_properties`(`kind=title`), `docs_rows`에 독립 ID를 발급한다. 문서 ID를 포함한 복합 외래 키로 속성과 원본, 행과 원본 페이지, 행 페이지와 직속 부모를 검증한다. 같은 문서 잠금에서 드라이브 편집 권한과 페이지 상태, 기준 순번을 검사한다. 같은 회원의 동일 변경 ID 재전송은 최초 순번을 반환한다. 다른 요청에 ID를 재사용하거나 오래된 순번으로 생성하면 409다.
4. 원본의 빈 문단은 페이지 명령의 기준으로만 쓴다. 원본 직접 본문 변경·첨부, 원본 아래 일반 페이지 생성·이동, 잘못된 원본으로 행 생성, 행 자체 이동·단독 복제는 422로 거부한다. 원본 페이지를 이동하면 행과 연결이 유지된다. 상위 잠금은 행까지 읽기 전용으로 만든다. 보관·휴지통은 기존 페이지 상태로 처리하며 원본에서 비활성 행을 숨긴다. 루트에서 복원하면 이전 ID와 본문을 다시 사용한다.
5. 복원 ZIP의 `document.json`은 같은 순번의 전체 페이지에 위 연결 ID와 자체 상태를 담는다. 읽기용 Markdown·CSV에는 활성·잠금 페이지의 제목과 본문만 내보낸다. ZIP 재가져오기와 추가 보기는 후속 범위다.

**4.4 직속 부모 본문의 인라인 DB**

1. [표시 방식 마이그레이션](../crates/naru-adapters/migrations/20261215000012_docs_database_inline.sql)은 `docs_databases.is_inline`을 추가한다. 기본값은 `false`다. 부모 위치와 순서는 기존 `docs_pages.parent_id`와 `position`으로 정한다. [페이지 조회](../crates/naru-adapters/src/persistence/docs_pages.rs)는 인라인 원본에만 `inline:true`를 보낸다. [본문](../web/src/docs/Docs.tsx)은 마지막 문단 아래에 직속 원본마다 [편집 표](../web/src/docs/DatabaseTable.tsx)를 표시한다.
2. `POST /api/v1/docs/documents/{id}/blocks`에서 `createDatabase`에 `inline:true`를 붙이면 인라인으로 생성한다. 원본에서 `operation={action:"database",sourceId,change:{action:"setInline",inline:true}}`로 전환한다. `change.inline:false`는 전체 페이지로 돌린다. 원본과 상위 페이지가 활성 상태이고 구조 편집 권한이 있으며 구조 잠금이 풀려 있어야 한다. 전환 시 표시 여부만 바꾸므로 페이지·원본·속성·행 ID, 값과 순서, 제한과 본문 이력을 유지한다.
3. 부모의 [편집 세션](../web/src/docs/editor.ts)은 부모의 `pageId`(문서 루트는 생략)와 기준 블록을 사용한다. `createRow`와 `database`의 `operation.inline:true`는 이 부모에서 보낸 명령을 뜻한다. [서버](../crates/naru-adapters/src/persistence/docs_pages.rs)는 같은 문서 잠금에서 `sourceId`가 가리키는 직속 인라인 원본과 상위 경로의 상태를 확인한다. 해당 원본에만 행 추가, 열 추가, 값 저장·삭제, 전체 페이지 전환을 허용한다. 담당자 후보는 원본 페이지 주소로 조회한다.
4. [승인과 재전송](../crates/naru-adapters/src/persistence/docs_blocks.rs)에서 공유·행·열 권한과 대상 상태를 검사한다. 이동 후 이전 부모에서 보낸 요청은 거부한다. 이미 승인된 전체 페이지 전환은 같은 부모에서 재전송할 수 있다. 본문에 미승인 변경이 있으면 표 명령과 페이지 이동을 보류한다. 다른 기기에서 먼저 저장했을 때 이전 순번의 쓰기는 409로 거부한다.
5. [복제](../crates/naru-adapters/src/persistence/docs_duplicate.sql)는 데이터 포함과 구조만 복제 모두 새 원본에 표시 방식을 복사한다. 복원 ZIP의 `document.json`도 원본별 표시 방식을 보존한다.

**4.4 같은 문서의 여러 원본 연결**

1. [연결 테이블](../crates/naru-adapters/migrations/20261215000013_docs_database_links.sql)은 `docs_database_links(document_id, host_id, target_id, position)`에 단방향 참조와 표시 순서만 저장한다. 출발과 대상은 각각 문서 ID를 포함한 복합 외래 키로 `docs_databases`를 참조한다. 자기 연결과 중복을 금지한다. 원본 페이지를 이동해도 연결은 같은 원본 ID를 가리킨다.
2. `POST /api/v1/docs/documents/{id}/blocks`의 `operation={action:"database",sourceId,change}`에서 `sourceId`는 현재 페이지의 원본이다. `change.action`은 `linkSource`, `moveSource`, `unlinkSource` 중 하나이며 `targetId`에 연결 대상을 지정한다. 이동할 때만 `destinationId`로 연결을 받을 원본을 지정한다.
3. [연결 처리](../crates/naru-adapters/src/persistence/docs_database_links.rs)는 문서 잠금 안에서 출발·대상·도착 원본과 상위 페이지의 상태, 구조 편집 권한과 잠금을 검사한다. 숨김·읽기 전용을 상속받은 원본도 보호한다. 이동은 연결 삭제와 삽입을 한 트랜잭션으로 처리한다. 대상에서 도착 원본으로 돌아오는 경로가 있으면 순환이므로 거부한다. 실패 시 기존 연결을 유지한다. 해제는 참조만 제거한다.
4. `GET /api/v1/docs/documents/{id}?pageId={page}`는 현재 DB에 직접 연결된 원본 중 열람 가능한 원본의 ID만 `pages[].linkedSourceIds`에 저장 순서대로 반환한다. [속성 조회](../crates/naru-adapters/src/persistence/docs_properties.rs)는 해당 표의 행과 열에 기존 회원별 제한을 적용한다. 다른 원본의 연결을 따라가서 추가로 읽지 않는다.
5. [원본 선택](../web/src/docs/SourceLinks.tsx)은 현재 방문 기록에서만 유지한다. [표](../web/src/docs/DatabaseTable.tsx)는 현재 페이지의 기준 블록과 승인 순번에 `linked:true`를 붙인 `createRow`·`database` 명령으로 선택한 `sourceId`에 행을 추가하거나 값을 저장·삭제한다. [서버](../crates/naru-adapters/src/persistence/docs_pages.rs)는 직접 연결과 양쪽 페이지의 상태를 새 요청과 재전송 모두에서 검사한다. 구조 잠금 중에도 행과 값 편집은 유지한다. 인라인 명령과 혼용하거나 연결을 통해 구조를 변경할 수 없다.
6. [복제](../crates/naru-adapters/src/persistence/docs_duplicate.sql)는 복제되는 두 원본 사이의 연결만 새 ID로 바꿔 복사한다. 구조만 복제하면 행 아래 원본도 제외된다. 사본에서 외부 원본의 데이터를 변경할 수 없도록 복제 범위 밖의 연결은 제외한다. 복원 ZIP의 `document.json`은 보관·휴지통을 포함한 각 원본과 연결 ID를 구분해 보존한다.

**4.4 기본 속성과 행 값**

1. [마이그레이션](../crates/naru-adapters/migrations/20261215000001_docs_property_values.sql)은 기존 제목 속성의 ID를 유지한다. `docs_properties`에 이름과 표시 순서를 추가하고 원본별 제목에만 유형 중복을 금지한다. `docs_property_values`의 복합 외래 키는 문서·원본·행을 한쪽에서, 문서·원본·속성·유형을 다른 쪽에서 검증한다. 제목은 계속 페이지에서 읽는다.
2. `POST /api/v1/docs/documents/{id}/blocks`의 기존 페이지·블록·변경 ID와 기준 순번에 `operation={action:"database",sourceId,change}`를 보낸다. 원본 페이지에서 `change.action`으로 `createProperty`(`kind`, `name`), `renameProperty`(`propertyId`, `name`), `deleteProperty`(`propertyId`, `confirm:true`)를 사용할 수 있다. 제목은 추가·개명·삭제할 수 없다. 이름은 앞뒤 공백을 제거한 한 줄 1~80자다. ‘제목’과 ‘Title’은 예약하고 같은 원본 안에서 대소문자만 다른 이름을 허용하지 않는다.
3. 원본 표, 인라인 표, 연결된 표와 해당 행 페이지에서 `setValue`(`propertyId`, `rowId`, `value`)와 `clearValue`(`propertyId`, `rowId`)를 사용한다. [서버](../crates/naru-adapters/src/persistence/docs_properties.rs)는 `text`에 한 줄 문자열 1~2,048자, `number`에 부호·소수점 포함 최대 128자의 십진 문자열(선택적 음수 부호, 정수부 필수, 소수점 뒤에는 숫자 필수), `checkbox`에 불리언만 받는다. JSON 숫자·지수·null은 거부한다. 지우면 레코드가 사라지므로 `"0"`과 `false`는 빈 값과 다르다.
4. `GET /api/v1/docs/documents/{id}?pageId={pageId}`의 `pages`에 현재 원본의 추가 속성 목록 `properties`(`id`, `kind`, `name`)과 행별 `values`(속성 ID에서 값으로의 대응)를 넣는다. DB 화면에서는 자체 원본과 직접 연결한 원본의 활성·잠금 행을 읽고, 행 상세는 자기 값만 읽는다. 문서 루트와 본문에서는 직속 인라인 원본에 한해 볼 수 있는 열과 행 값을 함께 받는다. 그 밖의 원본과 복원 목록에는 속성과 값을 보내지 않는다. 빈 목록과 빈 값 맵은 생략한다. 복원 ZIP의 `document.json`은 같은 승인 순번의 전체 원본과 비활성 행까지 보존한다.
5. 현재 드라이브 권한과 페이지 상태를 검사한다. 잠금·보관·휴지통 행에 값이 남아 있으면 속성 삭제를 409로 거부한다. 삭제를 확정하면 해당 속성의 값도 같은 트랜잭션에서 삭제한다. 속성 명령은 본문 실행 취소 이력에서 제외한다. 같은 변경 재전송에는 최초 승인 순번을 반환하고 다른 요청의 ID 재사용과 오래된 기준 순번은 409로 거부한다. [편집창](../web/src/docs/PropertyDialog.tsx)은 최신 내용을 확인하기 전에는 재저장을 막고 입력을 유지한다.

**4.4 양방향 관계 속성**

1. [관계 이행](../crates/naru-adapters/migrations/20261215000015_docs_relations.sql)은 `docs_properties.kind='relation'`일 때만 `target_id`와 `inverse_id`를 받는다. 서로 다른 두 원본의 속성이 같은 문서에서 정확히 서로를 가리키도록 복합 외래 키로 검사한다. `docs_relation_edges`는 작은 속성 UUID 쪽을 기준으로 행 쌍 한 건만 저장한다. `docs_relation_values` 뷰는 같은 연결을 양쪽에서 읽는다. 원본을 전환하는 `docs_database_links`와 별개다.
2. 기존 `POST /api/v1/docs/documents/{id}/blocks`의 `database` 명령에서 `createRelation`은 `targetId`, `name`, `inverseName`을 받는다. 두 열을 함께 만들고 양쪽에 새 속성 ID를 발급한다. `editRelation`은 같은 필드와 `propertyId`로 이름만 바꾼다. `deleteRelation`은 `targetId`, `propertyId`, `confirm:true`로 두 열과 연결을 모두 삭제한다. 잠금·보관·휴지통 상태인 행의 연결이 남아 있으면 409다. 일반 속성의 값 설정·지우기·개명·삭제 명령으로 관계를 바꿀 수 없다.
3. 원본·인라인·연결한 표와 해당 행 상세는 `changeRelations`에 `propertyId`, `rowId`, 추가할 상대 행 `add`와 해제할 상대 행 `remove`를 보낸다. 두 배열 전체에서 중복 없이 한 개 이상을 지정한다. [저장소](../crates/naru-adapters/src/persistence/docs_relations.rs)는 문서 잠금 아래에서 양쪽 원본과 상위 경로·행·열을 검사한다. 다른 문서·원본의 ID, 중복 연결, 없는 연결 해제는 422다. 일부만 변경해도 숨긴 연결은 그대로 둔다. 변경된 양쪽 행에 같은 승인 순번과 각자의 수정 속성 ID를 기록한다. 한 건이라도 실패하면 전체를 되돌린다.
4. 구조 변경에는 양쪽의 구조 편집 권한과 잠금 해제가 필요하다. 내용만 편집하거나 구조가 잠긴 경우에도 양쪽 셀이 쓰기 가능하면 행 연결을 바꿀 수 있다. 요청 지문은 변경 ID와 명령의 SHA-256이다. 재전송도 공유 및 양쪽 권한을 다시 확인한 뒤 같은 요청에는 최초 승인 순번만 돌려준다. 다른 요청의 ID 재사용이나 오래된 순번의 신규 변경은 409다.
5. 전체·증분 조회에서 `properties`는 `targetId`, `inverseId`, `inverseName`을, 행별 `values`는 허용된 상대 행 ID 배열을 제공한다. [관계 셀](../web/src/docs/PropertyRelation.tsx)은 현재 페이지 목록에서 제목과 주소를 읽는다. 상대 열을 숨기거나 상대 원본을 열 수 없으면 관계 정의와 값을 뺀다. 공유 회원에게는 상대 행 제한이 있을 때 해당 관계를 통한 마지막 수정자와 시각도 감춘다. 숨어 있는 행의 실제 순번과 전체 연결 수도 보내지 않는다.
6. [복제](../crates/naru-adapters/src/persistence/docs_duplicate.sql)는 양쪽 원본이 범위에 포함될 때만 두 속성의 새 ID를 연결한다. 데이터 포함 시에는 새 행 ID와 속성 UUID 순서를 기준으로 연결을 다시 만든다. 소유자 복원 ZIP의 `document.json`에는 비활성 행도 원래 ID로 보존한다.
7. 양방향 조회 자체는 계산 의존성이 없다. 롤업·수식은 참조한 속성 ID를 별도로 보존하고 해당 ID가 사라지면 삭제된 참조 오류를 표시한다. 같은 이름으로 다시 만든 속성은 다른 ID를 받는다. 계산 간 순환 검사는 다음 절의 의존성 순서를 따른다.

**4.4 수식과 관계 롤업**

1. [계산 이행](../crates/naru-adapters/migrations/20261215000016_docs_calculations.sql)은 `docs_properties`에 `formula`·`rollup` 유형과 `expression`, `input_ids`를 추가한다. 입력 ID는 이름 변경 후에도 유지한다. 삭제된 ID를 같은 이름의 다른 열로 대체하지 않는다. `docs_calculated_values`는 문서·원본·행·속성·유형을 복합 외래 키로 확인하고 결과 문자열과 입력 지문을 저장한다. 계산 결과는 사용자 입력이나 행 수정 기록에 쓰지 않는다.
2. 기존 `POST /api/v1/docs/documents/{id}/blocks`의 `database` 명령에서 `saveCalculation`은 `kind`, `name`, `expression`, `inputIds`를 받는다. 기존 속성을 수정할 때만 `propertyId`를 추가한다. 원본에서 생성·수정·삭제하고 직속 인라인 표에서도 생성할 수 있다. 삭제는 `deleteCalculation`에 `propertyId`, `confirm:true`를 보낸다. 구조 권한과 잠금, 문서·페이지·행·열 제한과 기준 순번을 확인한다. 재전송도 현재 권한을 다시 확인한다. 승인 기록에는 명령 원문 대신 변경 ID와 명령의 SHA-256을 남긴다.
3. [수식 해석기](../crates/naru-adapters/src/persistence/docs_arithmetic.rs)는 십진 상수, `$1`부터 시작하는 참조, 공백, 사칙연산과 괄호만 허용한다. 입력은 같은 원본의 숫자·자동 번호·수식·롤업 ID를 순서대로 넣는다. 중복 없이 모두 사용해야 한다. 식은 512자, 입력은 16개, 연산과 항은 합계 128개, 파서 중첩은 16단계까지 허용한다. 임의 코드는 실행하지 않는다. 문법이나 참조가 잘못되면 422다.
4. 롤업의 `expression`은 `count`, `sum`, `average`, `min`, `max` 중 하나다. 첫 입력은 관계 속성 ID다. 개수 외에는 두 번째 입력으로 상대 원본의 숫자·자동 번호·수식·롤업 ID를 지정한다. 상대 행과 모든 상위 경로가 활성·잠금일 때만 포함한다. 보관·휴지통과 복원도 집계에 반영한다. 수식은 빈 입력이 있으면 비어 있다. 개수는 연결 행을 세고 나머지는 빈 값을 제외한다. 숫자가 없으면 합계는 0, 평균·최소·최대는 빈 값이다.
5. 십진수에 10의 12제곱을 곱한 값을 정수로 다루는 고정 소수점 방식을 사용한다. 정수부는 최대 128자리이고 입력과 연산마다 소수점 아래 12자리로 반올림한다. 정확히 절반이면 절댓값이 큰 쪽을 선택한다. 순환과 그 의존 열은 `#CYCLE!`, 계산 깊이 32단계 초과는 `#DEPTH!`, 삭제된 참조는 `#REF!`, 0으로 나누기는 `#DIV/0!`, 범위 초과는 `#RANGE!`다. 오류는 해당 결과와 이를 참조한 계산에만 전파하며 참조나 값을 고치면 다시 계산한다.
6. [계산 저장소](../crates/naru-adapters/src/persistence/docs_calculations.rs)는 승인 트랜잭션에서 계산 정의, 숫자 입력, 관계, 행 생성, 가지 복제·이동·상태 변경을 처리한 뒤 계산 열의 참조 순서를 정한다. 본문 입력, 개명, 계산에 쓰지 않는 숫자나 일반 셀 변경은 재계산을 건너뛴다. 대상 문서의 계산 후보를 순회하며 식·참조·오류 상태·입력값의 지문이 달라진 셀만 다시 계산해 저장한다. 이전 결과와 같은 값이 내려오면 그 뒤의 계산은 재사용한다. 승인 순번과 결과를 함께 확정한다.
7. 전체·증분 조회는 허용된 계산 열의 읽기 전용 결과를 행의 `values`에 포함한다. 빈 결과는 생략한다. 구조를 편집할 수 있는 사용자에게만 정의와 입력 ID 및 관계의 집계 후보(`canRollup`, `options`)를 제공한다. 숨긴 열·상대 원본, 상대 표에 숨긴 행이 있는 경우 또는 공유 회원에게 끊긴 참조가 있는 경우 해당 계산과 의존하는 모든 열의 이름·정의·결과·오류를 제외한다. 숨긴 행을 뺀 부분 합계도 표시하지 않는다.
8. [복제 SQL](../crates/naru-adapters/src/persistence/docs_duplicate.sql)은 데이터 포함·구조만 복제 모두 참조 순서를 보존하고 사본 안의 새 ID로 바꾼다. 범위 밖이나 삭제된 입력은 외부를 가리키지 않는 새 ID를 발급해 누락 오류로 남긴다. 소유자의 복원 ZIP `document.json`에는 원래 정의와 참조 배열, 승인된 결과와 오류를 보존한다.

**4.4 행 검증과 DB 버튼**

1. [이행](../crates/naru-adapters/migrations/20261215000017_docs_actions.sql)은 `docs_properties`에 `verification`과 `button`을 허용한다. `docs_verifications`는 행·속성별 마지막 검증 또는 취소 승인 순번과 만료일을 저장한다. `docs_buttons`는 같은 원본의 대상 열, 선택지 또는 인수와 일시중지 상태, 정의 승인 순번을 보관한다. `docs_button_runs`는 실행 승인 순번에 요청 행, 버튼과 당시 대상 열, 생성한 행을 연결한다.
2. 기존 `POST /api/v1/docs/documents/{id}/blocks`의 `database` 명령을 사용한다. 검증 열은 `createProperty`·`renameProperty`·`deleteProperty`로 관리한다. `verifyRow`는 `propertyId`·`rowId`·`expiresOn`을, `cancelVerification`은 두 ID를 받는다. 만료일은 사용자가 고른 한국시간의 오늘 이후 날짜로 오늘을 포함한다. 형식은 `YYYY-MM-DD`다. PostgreSQL의 명령 시작 시각과 한국시간 기준 다음 날 0시를 비교한다. 검증과 취소는 행의 수정 기록을 갱신한다. 자연 만료는 새 쓰기를 만들지 않는다.
3. `saveButton`은 `name`·`fieldId`·`argument`·`paused`와 수정 시 `propertyId`를 받는다. 제목 열이면 새 행 제목을, 숫자·텍스트·체크박스면 문자열 값 또는 `true`·`false` 문자열을, 상태·단일 선택이면 선택지 ID를 지정한다. 외래 키가 사용 중인 대상 열과 선택지 삭제를 차단한다. 일시중지해도 참조는 유지된다. 버튼 삭제는 `deleteProperty`로 확인을 받는다.
4. [실행 처리기](../crates/naru-adapters/src/persistence/docs_actions.rs)는 `runButton`의 `propertyId`·`rowId`와 `confirm=true`를 요구한다. 로그인·서비스·드라이브·공유를 확인하고 문서 잠금 안에서 기준 순번, 표시 경로와 원본·행·상위 페이지 상태, 실행 주체의 행과 각 열 변경 권한, 일시중지를 검사한다. 구조 잠금은 정의 편집을 막고 허용된 행 작업은 유지한다. 기존 셀 변경 또는 행 삽입 한 건과 계산 갱신·실행 기록을 한 트랜잭션에서 승인한다. 다른 버튼 호출, 임의 코드, 외부 전송 경로는 없다.
5. 실행 키는 문서·주체·`changeId` 조합이다. 승인 내역에는 명령 원문 대신 지문을 저장한다. 재전송 시 현재 권한과 생성 행의 접근, 정의 순번을 다시 확인한다. 설정이 달라진 요청은 재실행 없이 거절한다. 권한·입력·버전 오류는 전체를 롤백하고 실행 기록을 남기지 않는다.
6. 전체·증분 조회에서 허용된 행의 `verifications`에 마지막 처리자 표시명, 시각, 만료일·상태를 담는다. [편집기](../web/src/docs/editor.ts)가 서버가 보낸 `remainingMs`에 맞춰 변경 순번이 같아도 다시 조회한다. `button`은 편집 가능한 버튼과 대상 열의 설정이다. `buttonRuns`는 해당 행에서 보이는 대상과 생성 행의 실행만 최근순으로 최대 10건 제공한다. 숨김 처리한 참조는 기록의 개수에도 포함하지 않는다.
7. [복제](../crates/naru-adapters/src/persistence/docs_duplicate.sql)는 구조만 복제하거나 행까지 포함하는 두 방식 모두 버튼의 대상 열·선택지 ID를 사본 ID로 바꾸고 일시중지를 유지한다. 검증과 실행 기록은 비운다. 복원 ZIP에는 원본 설정·마지막 검증 상태와 전체 실행 이력을 보존하고 일시적인 남은 시간은 제외한다. 가져온 자동화는 향후 가져오기 단계에서 일시중지해야 한다.

**4.4 첨부 속성**

1. 기존 원본 명령의 `createProperty`에서 `kind:"file"`을 받는다. [마이그레이션](../crates/naru-adapters/migrations/20261215000014_docs_property_files.sql)은 `docs_property_files(document_id, row_id, property_id)`를 기본 키로 두고 한 셀에 원본 하나를 연결한다. 행과 속성은 같은 문서·원본에 속해야 한다. 속성 유형과 첨부의 문서 ID도 복합 외래 키로 검사한다.
2. [첨부 편집](../web/src/docs/PropertyFile.tsx)은 본문과 같은 승인 대기열을 쓴다. `POST /api/v1/docs/documents/{id}/attachments`에 본문 첨부의 쿼리와 파일 한 개, `sourceId`·`rowId`·`propertyId`를 함께 보낸다. 인라인 표는 `inline=true`, 연결된 표는 `linked=true`를 붙인다. 원본 표·행 상세는 두 표시를 생략한다. `pageId`는 요청을 보낸 화면의 페이지다. 일반 `setValue`에서 파일 ID나 메타데이터를 지정할 수 없다.
3. [첨부 저장소](../crates/naru-adapters/src/persistence/docs_attachments.rs)는 문서·상위 경로·원본·행·열 접근과 현재 연결을 검사한다. 본문과 셀의 고유 원본 합계는 32 MiB까지다. 교체하는 셀의 이전 파일이 다른 곳에 남으면 계속 합산한다. 본문 실행 취소로 첨부를 복원할 때도 한도를 검사한다. 임시 객체 정리를 예약하고 저장한 바이트와 해시를 확인한다.
4. 문서 잠금 아래에서 권한과 기준 순번을 다시 확인한 뒤 [셀 참조](../crates/naru-adapters/src/persistence/docs_properties.rs), 첨부 메타데이터, 행 수정 기록과 승인 순번을 함께 확정한다. 구조 잠금은 내용 편집을 막지 않는다. 같은 요청을 다시 보내면 권한과 변경 지문을 대조해 기존 승인 순번을 반환한다. 제거는 `POST /api/v1/docs/documents/{id}/blocks`의 `clearValue`로 처리한다. 셀 변경은 본문 실행 취소 대상에서 제외한다.
5. 문서 조회는 열람 가능한 행의 `files`에 속성 ID별 파일 ID·이름·크기·MIME·SHA-256을 반환한다. `GET /api/v1/docs/documents/{id}/attachments/{attachment}?rowId={rowId}&propertyId={propertyId}`는 저장소를 읽기 전후에 권한과 해당 셀의 현재 참조를 확인하고 크기·해시를 검증한 원본을 내려준다. 교체·삭제 전 주소나 본문 첨부 주소로 다른 셀의 파일을 열 수 없다.
6. [복제](../crates/naru-adapters/src/persistence/docs_duplicate.sql)는 데이터 포함 시에만 새 행·열 ID로 기존 첨부 ID를 참조한다. [복원 ZIP](../crates/naru-adapters/src/persistence/docs_packages.rs)은 `document.json`에 행별 참조를, `attachments/{id}`에 고유 원본을 한 번씩, `manifest.json`에 크기와 SHA-256을 보존한다. 현재 참조와 본문 이력이 모두 없는 원본, 한 시간 내 확정되지 않은 임시 객체는 기존 정리 작업으로 회수한다.

**4.4 단일 선택·다중 선택·상태**

1. [선택 속성 마이그레이션](../crates/naru-adapters/migrations/20261215000006_docs_property_options.sql)은 `docs_properties`에 `select`, `multiSelect`, `status`를 허용한다. 기존 속성·값·회원별 제한을 유지한다. `docs_property_options`는 속성별 선택지 ID·이름·순서·진행 단계를 보관한다. `docs_option_values`는 행과 선택지를 연결한다. 복합 외래 키로 문서·원본·속성·유형을 대조하며 단일 선택과 상태는 행과 속성 조합당 한 건으로 제한한다.
2. `POST /api/v1/docs/documents/{id}/blocks`의 기존 `database` 명령에서 선택 속성을 만들 때 `createProperty`에 `kind`, `name`, `options` 배열을 보낸다. `renameProperty`는 `propertyId`, `name`과 선택적으로 전체 `options`를 받는다. 배열을 생략하면 기존 목록을 유지한다. 새 항목은 ID를 생략하고 기존 항목은 ID를 유지한다. 배열 순서를 표시 순서로 사용한다. 이름은 한 줄 1~80자이며 앞뒤 공백과 대소문자 차이만 있는 중복은 허용하지 않는다.
3. 상태 항목의 `stage`는 `todo`(준비), `inProgress`(진행), `done`(완료) 중 하나다. 같은 단계에 여러 이름을 붙일 수 있다. 단일·다중 선택에는 단계를 두지 않는다. [서버](../crates/naru-adapters/src/persistence/docs_options.rs)는 개명·추가·삭제와 순서 변경을 한 번에 승인한다. 목록에서 뺀 ID가 어느 행에서든 사용 중이면 `409 OPTION_IN_USE`로 요청 전체를 취소한다. 속성 전체 삭제는 기존 확인과 비활성 행 보호 절차를 따른다.
4. 원본 표와 행 상세에서 `setValue`의 `value`로 선택지 ID 배열을 보낸다. 단일 선택과 상태는 하나, 다중 선택은 중복 없는 한 개 이상을 받는다. 잘못된 형식이나 다른 속성·원본 ID는 422다. 값 지우기는 `clearValue`로 연결을 제거한다. 구조 잠금과 내용 편집 권한은 선택지 관리에 적용하며 값 변경은 드라이브·페이지·행·열 권한을 따른다.
5. 전체·증분 조회의 `properties[].options`는 ID·이름과 상태의 단계가 든 목록이다. 빈 목록은 생략한다. `values`의 ID 배열은 선택지 정의 순서로 정렬한다. 숨긴 열의 선택지와 숨긴 행의 값은 응답에 넣지 않는다. [복제 SQL](../crates/naru-adapters/src/persistence/docs_duplicate.sql)은 두 복제 방식 모두 선택지마다 새 ID를 발급한다. 데이터 포함 사본은 새 행과 새 선택지를 연결한다. 복원 ZIP의 `document.json`에는 비활성 행까지 원래 ID로 보존한다.
6. [편집창](../web/src/docs/PropertyDialog.tsx)은 다른 변경이 먼저 승인되면 저장을 멈춘다. [선택지 병합](../web/src/docs/optionMerge.ts)은 편집 전·현재 입력·최신 목록을 비교해 손대지 않은 속성명, 이름, 단계와 순서를 최신 값으로 유지한다. 같은 항목을 다르게 바꾼 경우 명시적으로 한쪽 변경을 선택한다. 다른 사용자가 삭제한 항목에 내 변경을 적용할 때는 새 ID를 발급한다.

**4.4 날짜·기간과 연락처**

1. [마이그레이션](../crates/naru-adapters/migrations/20261215000007_docs_property_fields.sql)은 PostgreSQL 16에서 기존 속성과 값의 검사 제약만 교체한다. 기존 ID·표시 순서·선택지·권한과 기본값은 유지한다. 새 유형도 `docs_property_values.value`의 JSON 문자열을 사용한다. [서버](../crates/naru-adapters/src/persistence/docs_fields.rs)와 [입력창](../web/src/docs/propertyFields.ts)은 다음 형식을 확인한다.
   - `date`는 `YYYY-MM-DD`, `dateRange`는 `YYYY-MM-DD/YYYY-MM-DD`다. 그레고리력 0001~9999년의 실제 날짜만 허용한다. 양 끝 날짜를 포함하고 종료일은 시작일 이상이다. 시각이나 시간대 변환을 적용하지 않는다.
   - `url`은 호스트가 있는 HTTP·HTTPS 절대 주소로 최대 2,048자다. 사용자 정보, 공백, 제어 문자, 역슬래시와 꺾쇠·큰따옴표는 거부한다. 파싱만 하고 입력한 대소문자와 경로를 보존한다. 브라우저와 서버 모두 주소로 요청을 보내지 않는다.
   - `email`은 ASCII 254자 이내다. 앞부분은 1~64자로 처음과 끝에 점을 두거나 점을 연속으로 쓰지 않는다. 도메인은 점으로 나뉜 두 개 이상의 이름으로 구성한다. `phone`은 40자 이내며 숫자 3~15자, 맨 앞의 +, 공백·하이픈·점과 숫자 묶음을 감싼 괄호를 받는다. 끝은 숫자다. 숫자 변환이나 외부 확인을 하지 않는다.
2. 기존 `POST /api/v1/docs/documents/{id}/blocks`의 `database` 명령을 쓴다. 구조 변경은 원본의 `createProperty`·`renameProperty`·`deleteProperty`로 처리한다. 원본 또는 해당 행에서 `setValue`로 한 값을 저장하고 `clearValue`로 지운다. 값이 잘못되면 422를 반환하며 오류 본문에 입력을 싣지 않는다. [승인 처리](../crates/naru-adapters/src/persistence/docs_blocks.rs)는 새 문자열 셀 변경에 대해 `docs_changes.block_operation`에 동작 구분과 변경 ID·직렬화한 명령의 SHA-256만 남긴다. 이전 명령 형식도 대조해 같은 변경을 재전송할 수 있다.
3. 구조 잠금과 내용 편집 권한은 값 편집을 허용한다. 행·열별 읽기 전용과 숨김 제한은 조회와 재전송에도 적용한다. 복제 시 두 방식 모두 속성을 새 ID로 만들고 데이터 포함 사본에만 행 값을 연결한다. 복원 ZIP의 `document.json`은 승인된 문자열을 원래 ID에 연결한다.

**4.4 자동 번호 및 생성·수정 기록**

1. [행 기록 마이그레이션](../crates/naru-adapters/migrations/20261215000008_docs_row_records.sql)은 `docs_databases.last_number`와 `docs_rows.row_number`를 추가한다. 기존 행은 보관함과 휴지통을 포함해 원본별 페이지 순서로 1부터 번호를 매긴다. 신규 행은 같은 트랜잭션에서 원본 카운터를 증가시키고 원본 안에서 번호 중복을 금지한다. 실패하면 번호도 되돌린다. 동일 요청 재전송과 복원은 새 번호를 발급하지 않는다.
2. 생성과 마지막 수정의 승인 순번 `created_seq`·`edited_seq`는 문서 ID와 함께 `docs_changes`를 참조한다. 승인 시각은 잠금 획득 뒤 변경 이력을 삽입하는 SQL의 시작 시각이다. [행 생성](../crates/naru-adapters/src/persistence/docs_pages.rs) 시 두 순번을 같은 값으로 시작한다. 이후 제목, [본문·실행 취소·다시 실행](../crates/naru-adapters/src/persistence/docs_history.rs), [셀 값](../crates/naru-adapters/src/persistence/docs_properties.rs)의 변경은 수정 순번만 갱신한다. 같은 제목·값 재저장, 빈 셀 지우기, 선택 순서만 다른 재저장, 속성 관리·권한·페이지 상태 변경은 수정으로 세지 않는다.
3. 기존 생성 정보는 행과 원본이 일치하는 `createRow` 승인에서만 가져온다. 행 페이지의 본문·제목 또는 행과 속성이 식별되는 셀 승인에서 마지막 수정 정보를 찾는다. 원본에서 이보다 뒤에 지문만 있는 변경이 있으면 어느 행의 값이 바뀌었는지 알 수 없으므로 수정 정보를 미확인으로 둔다. 이후 행이 확정된 승인으로 다시 표시한다. 생성 근거가 없는 과거 사본은 생성자와 생성 시각을 추정하지 않는다.
4. 기존 `POST /api/v1/docs/documents/{id}/blocks`의 `database` 명령에서 `createProperty`로 `autoNumber`, `createdBy`, `createdAt`, `editedBy`, `editedAt`을 추가한다. 구조 편집자가 `renameProperty`와 `deleteProperty`를 사용해도 행 기록은 유지한다. 이 열의 `setValue`와 `clearValue`는 소유자도 422로 거부한다. 구조 잠금, 드라이브 권한과 행·열 제한을 먼저 검사한다.
5. 전체·증분 조회의 `properties`에 `readOnly=true`를 제공한다. [서버](../crates/naru-adapters/src/persistence/docs_records.rs)는 허용된 행·열에 한해 `values`에 십진 정수 문자열, UTC 시각 문자열 또는 회원 표시 이름을 담는다. 회원 ID·이메일은 보내지 않는다. 탈퇴자는 ‘탈퇴 회원’, 근거가 없거나 안전하게 표시할 수 없는 이름은 ‘미확인’으로 표시한다. 마지막으로 바뀐 열인 `edited_property_id`가 숨김이거나 이미 삭제됐으면 공유 회원에게 수정자와 수정 시각도 미확인으로 표시한다. 소유자와 복원 ZIP은 이 제한을 적용하지 않는다.
6. [복제](../crates/naru-adapters/src/persistence/docs_duplicate.sql)는 원본별 독립 카운터를 만든다. 구조만 복제하면 첫 번호는 1이다. 데이터 포함 사본은 원본 행 번호 순으로 1부터 다시 발급하고 복제 승인 순번을 생성·수정 순번으로 쓴다. 소유자 복원 ZIP의 `document.json`에는 추가된 속성의 값만 담는다. 내부 승인 순번과 회원 ID를 별도 필드로 내보내지 않는다.

**4.4 담당자**

1. [마이그레이션](../crates/naru-adapters/migrations/20261215000009_docs_assignees.sql)은 `docs_properties.kind`에 `assignee`를 허용한다. `docs_assignees`는 문서·원본·행·속성 유형을 복합 외래 키로 확인하고 셀마다 한 회원만 연결한다. `docs_databases.assignee_scope`는 원본별 구분 코드를 만드는 데 쓴다. 내부 회원 ID와 원본의 구분 코드 생성값은 응답이나 ZIP에 싣지 않는다.
2. [편집창](../web/src/docs/AssigneePicker.tsx)은 `POST /api/v1/docs/documents/{id}/pages/{page}/assignees` 본문으로 `rowId`, `propertyId`, `name`을 보낸다. `name`이 null이면 본인만, 문자열이면 공백을 정리한 표시 이름과 정확히 일치하는 후보만 조회한다. 검색어는 URL에 넣지 않는다. [서버](../crates/naru-adapters/src/persistence/docs_assignees.rs)는 세션과 CSRF, 원본 또는 해당 행 페이지, 편집 권한과 행·열 제한을 확인한다. 조회 전용 사용자와 변경이 금지된 셀에는 후보를 제공하지 않는다.
3. 후보는 소유자 또는 해당 파일의 활성 공유 회원 중 문서를 열 수 있고 상위 행과 대상 행·열을 볼 수 있는 사람이다. 읽기 전용도 지정 대상이 될 수 있다. 정지·탈퇴·접근 회수 회원과 안전하게 표시할 수 없는 이름은 제외한다. 결과는 표시 이름과 원본별 구분 코드가 든 `label`, 해당 셀에서만 사용하는 `choice` 쌍의 배열이다. 공유 역할·제한·연락처는 포함하지 않는다.
4. 기존 `POST /api/v1/docs/documents/{id}/blocks`의 `database` 명령으로 속성을 추가·개명·삭제한다. `setValue`의 `value`에는 선택한 `choice`만 받는다. 소유자도 임의 회원 ID를 넣을 수 없다. 승인 전 회원과 공유 상태를 다시 확인한다. 다른 셀의 참조, 이름 변경이나 공유 해제 후 재생성으로 무효화된 참조는 422로 거부한다. `clearValue`는 연결만 지운다. 실제 변경만 행 수정 기록에 반영한다. 지정과 해제는 공유나 알림을 만들지 않는다.
5. 전체·증분 조회와 소유자 ZIP은 현재 권한을 다시 확인해 행 값에 표시용 문자열만 담는다. 접근 불가 상태의 연결은 ‘지정 불가’로 남기고 교체·해제를 허용한다. 같은 회원이 접근 권한을 되찾으면 기존 연결에 표시 이름이 다시 보인다. [복제](../crates/naru-adapters/src/persistence/docs_duplicate.sql)는 데이터 포함 사본에만 연결을 옮기고 새 원본에서 구분 코드를 다시 만든다.

**4.4 위치·장소**

1. [마이그레이션](../crates/naru-adapters/migrations/20261215000010_docs_locations.sql)은 기존 열과 값을 유지하며 `docs_properties`와 `docs_property_values`의 제약을 확장한다. 두 유형 모두 JSON 문자열을 쓴다. `location`은 `위도,경도`, `place`는 한 줄 장소명 또는 장소명에 LF 한 개와 좌표 쌍을 붙인 값이다. 장소명 안의 쉼표는 그대로 보존한다. 공백만 있는 이름, 제어 문자와 200자를 넘는 이름은 거부한다.
2. [편집창](../web/src/docs/PropertyDialog.tsx)과 [서버](../crates/naru-adapters/src/persistence/docs_fields.rs)는 선택적 마이너스 부호, 정수부 1~3자리와 선택적 소수부 1~20자리만 받는다. 위도는 ±90, 경도는 ±180 이내다. 정수부가 한계에 닿으면 소수부의 모든 자리가 0이어야 한다. PostgreSQL은 형식 검사 후 `numeric`으로 비교한다. 지수나 외부 위치 조회를 사용하지 않는다.
3. 기존 `POST /api/v1/docs/documents/{id}/blocks`의 `database` 명령에서 열 추가·개명·삭제는 구조 권한과 잠금을 확인한다. `setValue`와 `clearValue`는 문서·행·열 권한과 승인 순번을 확인한다. 잘못된 값은 422로 거부하고 응답과 변경 기록에 원문을 복제하지 않는다. 실제 변경만 행 수정 정보에 반영하고 재시도에는 기존 승인 순번을 돌려준다. 전체·증분 조회는 숨긴 행과 열을 제외한다. 데이터 포함 사본과 소유자 복원 ZIP에 값이 보존된다.

**4.4 원본 속성 표시 순서**

1. [순서 편집창](../web/src/docs/PropertyOrder.tsx)은 원본 페이지 또는 해당 행 상세의 현재 페이지·기준 블록·변경 ID와 기준 순번을 사용한다. 기존 `POST /api/v1/docs/documents/{id}/blocks`에 `operation={action:"database",sourceId,change:{action:"moveProperty",propertyId,position}}`을 보낸다. `position`은 제목을 제외한 목록에서 이동을 마친 뒤의 위치이며 첫 항목은 0이다. 제목·타 원본·없는 속성, 범위 밖 위치와 제자리 이동은 422로 거절한다.
2. [서버](../crates/naru-adapters/src/persistence/docs_property_order.rs)는 문서 잠금 안에서 드라이브·행·열 권한과 현재 페이지, 상위 경로, 원본과 행의 소속, 공유 구조 권한과 구조 잠금을 확인한다. 행 상세에서 허용하는 구조 편집은 해당 원본의 속성 순서 변경뿐이다. 오래된 순번이나 변경 ID 재사용은 409다. 동일 요청 재전송은 현재 권한·잠금을 다시 확인한 뒤 최초 승인 순번을 반환한다.
3. [마이그레이션](../crates/naru-adapters/migrations/20261215000011_docs_property_order.sql)은 기존 `docs_properties.position`의 순번과 시퀀스를 유지하고 자동 발급을 `GENERATED BY DEFAULT`로 바꾼다. 이동 구간에서만 기존 순번을 한 문장으로 재배정한다. 문장 종료 시 원본별 순번 중복을 검사한다. 새 열은 마지막에 추가되고 열 삭제 뒤에도 남은 순서를 유지한다. 속성 ID·선택지·값·권한과 행 수정 기록은 건드리지 않는다.
4. 전체·증분 조회와 복원 ZIP의 `properties` 배열은 저장된 순서를 따른다. 조회할 때 숨긴 열과 행을 제외하고 내부 순번을 내보내지 않는다. 데이터 포함·구조만 복제는 모두 원본 순서대로 새 속성 ID를 발급한다.

**4.4 원본별 구조 잠금**

1. [구조 잠금 마이그레이션](../crates/naru-adapters/migrations/20261215000002_docs_database_structure.sql)은 `docs_databases.structure_locked`를 추가한다. 기존 원본과 새 원본 모두 기본값은 `false`다. 문서 조회의 `pages`와 복원 ZIP의 `document.json`은 원본 페이지에만 `structureLocked`를 담는다. 행은 부모 원본의 상태를 사용한다. 이 필드가 없는 이전 자료는 잠금 해제로 해석한다.
2. 구조 편집 권한이 있는 사용자는 `POST /api/v1/docs/documents/{id}/blocks`에 원본 페이지 ID와 기준 블록·변경 ID·기준 순번을 지정하고 `operation={action:"database",sourceId,change:{action:"setStructureLock",locked:true}}`를 보낸다. 해제는 `locked:false`다. [서버](../crates/naru-adapters/src/persistence/docs_properties.rs)는 기존 문서 잠금 안에서 드라이브 편집 권한과 페이지 상태를 확인한 뒤 현재 문서·원본·페이지의 일치를 검사한다. 다른 원본이나 행에서 요청하면 422다.
3. 승인 순번과 구조 상태를 같은 트랜잭션에 기록한다. 같은 요청을 재전송하면 최초 승인 순번만 돌려준다. 다른 요청이 먼저 승인되거나 다른 변경 ID로 이미 적용된 상태를 다시 요구하면 409다. 잠금 상태의 `createProperty`, `renameProperty`, `moveProperty`, `deleteProperty`는 409 `DATABASE_STRUCTURE_LOCKED`로 거절한다. 열린 [속성 편집창](../web/src/docs/PropertyDialog.tsx)은 입력을 유지하고, 해제 뒤 최신 내용을 확인하기 전에는 재제출하지 않는다.
4. 구조 잠금은 편집자의 실수를 막는 기능이다. 기존 편집자는 행 추가와 제목·본문·값 변경을 계속할 수 있다. 행 잠금은 해당 행의 수정을 막는다. 원본이나 그 상위 페이지의 잠금·보관·휴지통은 구조 잠금 변경과 행 수정을 모두 막으며, 페이지를 복원하거나 페이지 잠금을 해제해도 원본의 구조 잠금은 유지된다. 행·열별 권한은 별도 범위다.

**4.4 DB가 포함된 페이지 복제**

1. 편집자는 현재 DB 원본이나 상위 페이지에서 `POST /api/v1/docs/documents/{id}/blocks`로 페이지·기준 블록·변경 ID와 기준 순번, `operation={action:"duplicatePage",id,title,includeData:true}`를 보낸다. `true`는 데이터 포함, `false`는 구조만 복제한다. 이 선택은 해당 가지의 모든 DB에 적용한다. DB가 있는데 선택을 생략하거나 DB가 없는 가지에 선택을 지정하면 422다. 기존 일반 페이지 요청과 승인 기록은 그대로 사용한다.
2. [페이지 명령](../crates/naru-adapters/src/persistence/docs_pages.rs)은 드라이브 편집 권한과 기준 순번을 확인하고 상위 경로부터 전체 자손까지 잠금·보관·휴지통 상태를 검사한다. 구조만 선택해도 제외될 행과 그 자손까지 검사한다. 원본의 구조 잠금은 복제를 막지 않으며 사본에도 유지한다.
3. [재귀 복제](../crates/naru-adapters/src/persistence/docs_duplicate.sql)는 같은 문서에서 페이지·블록·원본·속성·행의 새 ID를 각각 발급하고 부모와 원본 참조, 행 값의 속성 참조를 새 ID에 연결한다. 제목 속성도 새로 만들며 일반 속성은 기존 표시 순서대로 삽입한다. 구조만 복제할 때는 행 페이지부터 순회를 중단하므로 그 아래의 본문과 중첩 DB도 제외된다. 행 밖의 일반 페이지와 본문은 두 방식 모두 유지한다.
4. 형제 순서 조정부터 사본 생성과 승인 기록까지 같은 문서 잠금과 트랜잭션에서 처리한다. 실패하면 모두 취소한다. 성공하면 `seq`를 반환하고 권한을 유지한 동일 회원의 같은 요청 재전송에는 최초 순번만 돌려준다. 같은 변경 ID로 선택을 바꾸거나 오래된 순번으로 새 복제를 요청하면 409다. 복원 ZIP의 `document.json`은 원본과 사본의 연결과 값을 구별한다. 첨부 바이트는 기존 참조 하나를 공유한다.

**4.4 원본별 공유 편집 권한**

1. [마이그레이션](../crates/naru-adapters/migrations/20261215000003_docs_database_access.sql)은 `docs_databases.shared_structure_editable`을 추가한다. 새 원본과 기존 원본은 기본값이 `true`다. 문서 조회의 원본 페이지와 복원 ZIP의 `document.json`에 `sharedStructureEditable`을 기록한다. 이전 자료에 필드가 없으면 `true`로 해석한다. 데이터 포함과 구조만 복제 모두 원본별 권한과 구조 잠금을 각각 보존한다.
2. 소유자가 활성 원본에서 `POST /api/v1/docs/documents/{id}/blocks`에 현재 페이지·기준 블록·변경 ID와 기준 순번, `operation={action:"database",sourceId,change:{action:"setSharedStructure",editable:false}}`를 보낸다. `false`는 해당 원본의 모든 공유 편집자에게 내용만, `true`는 구조도 허용한다. [서버](../crates/naru-adapters/src/persistence/docs_repo.rs)가 문서와 드라이브 항목을 잠그고 소유 여부와 편집 권한을 확인한다. 클라이언트의 권한 표시는 인가에 사용하지 않는다.
3. [권한 변경](../crates/naru-adapters/src/persistence/docs_properties.rs)은 드라이브 편집 권한, 문서 순번과 상위 페이지 상태, 원본과 페이지의 일치 여부를 먼저 확인한다. 다른 원본·행에서의 설정은 422, 공유 편집자의 설정은 403이다. 소유자는 구조가 잠긴 동안에도 공유 편집 권한을 회수하거나 복구할 수 있으며 구조 잠금도 직접 해제할 수 있다. 속성 정의 변경은 소유자도 구조 잠금을 해제해야 가능하다.
4. 내용만 편집할 수 있으면 행 추가와 행 제목·본문·값 변경은 유지한다. 속성 추가·개명·삭제, 구조 잠금 변경, 원본 개명과 원본 또는 상위 가지의 이동·복제·상태 변경, 직속 행의 상태 변경은 403 `DATABASE_STRUCTURE_FORBIDDEN`이다. [페이지 검사](../crates/naru-adapters/src/persistence/docs_pages.rs)는 보관·휴지통 자손까지 포함한다. 공유 편집자에게는 관리가 제한된 가지의 `protectedBranch:true`를 전달하고 복구 목록에서 제한 항목을 제외한다. 이 표시는 ZIP에 넣지 않는다. 소유자는 기존 상위 페이지 잠금 해제와 루트 복구 경로를 계속 사용한다.
5. 승인 응답은 기존 `seq`다. 같은 회원의 동일 요청은 권한 확인 뒤 최초 승인 순번을 반환한다. 다른 요청에 같은 변경 ID를 쓰거나 기준 순번이 오래됐거나 이미 적용된 상태를 새로 요청하면 409다. 다른 기기는 기존 문서 갱신으로 최신 권한을 읽는다. 구조 권한 변경 시 [편집기](../web/src/docs/editor.ts)는 미승인 입력을 남긴다. 드라이브 공유가 해제되거나 편집 권한이 사라지면 문서와 입력을 지운다. 회원별 열과 행 제한은 다음 두 절에서 다룬다.

**4.4 공유 회원별 열 제한**

1. [마이그레이션](../crates/naru-adapters/migrations/20261215000004_docs_column_limits.sql)은 `docs_column_limits`에 문서·회원·원본·속성 ID 조합별로 `readOnly` 또는 `hidden`과 변경 순번을 기록한다. 기록이 없으면 기본 권한을 상속한다. 속성 유형을 포함한 복합 외래 키와 제약으로 제목 열을 제외한다. 개명은 속성 ID를 유지하고 삭제는 제한을 함께 지운다. 회원 공유를 해제해도 제한은 남는다. 이 테이블은 문서 접근 권한을 부여하지 않는다.
2. 소유자가 활성 원본의 설정창을 열 때만 `GET /api/v1/docs/documents/{id}/pages/{page}/column-access/{source}`를 호출한다. [서버](../crates/naru-adapters/src/persistence/docs_columns.rs)는 현재 공유 회원의 ID, 표시 이름, 역할, 해당 원본의 속성별 제한 목록을 반환한다. 응답은 저장하지 않도록 지시하고 이메일 주소를 제외한다. 공유 편집자와 열람자의 목록 요청은 403이다.
3. 소유자는 기존 `POST /api/v1/docs/documents/{id}/blocks`에 원본 페이지·기준 블록·변경 ID와 기준 순번, `operation={action:"database",sourceId,change:{action:"setColumnAccess",memberId,propertyId,mode}}`를 보낸다. `mode`는 상속 복원 `inherit`, 읽기 전용 `readOnly`, 숨김 `hidden`이다. 동일 문서 잠금에서 드라이브·페이지 상태와 원본, 현재 공유 회원, 대상 속성을 확인한다. 잘못된 연결이나 제목 열은 422, 변경 ID 재사용·오래된 순번·같은 상태의 새 요청은 409다. 동일 요청 재전송은 권한을 다시 확인한 뒤 최초 승인 순번을 반환한다.
4. [조회](../crates/naru-adapters/src/persistence/docs_properties.rs)는 원본·행의 전체 및 증분 응답 모두에서 숨긴 속성의 이름과 ID, 값을 SQL 단계에서 제외한다. 읽기 전용은 정의에 `readOnly:true`를 표시한다. 두 모드 모두 값 변경과 지우기를 403으로 거부한다. 제한된 사용자에게만 원본에 `columnsLimited:true`를 표시한다. 해당 원본의 속성 관리와 구조 잠금·개명, 원본과 상위 가지의 이동·복제·상태 변경 및 행 상태 변경도 차단한다. 드라이브·페이지 상태와 원본별 구조 권한은 독립적으로 적용한다.
5. 실시간 알림은 문서 순번 외에 해당 회원에게 적용되는 최신 제한 순번 `columnSeq`만 추가한다. 이름·속성 ID·값·회원 식별자는 전송하지 않는다. [편집기](../web/src/docs/editor.ts)는 새 제한을 확인하면 기존 열과 입력을 먼저 숨기고, 쓰기 대기 중에도 별도 조회로 권한을 확인한다. 과거 응답으로 숨긴 값을 다시 표시하지 않는다. 대상 셀 편집이 계속 허용될 때만 검토 후 재시도를 제공한다. 블록 실행 취소·다시 실행 이력에는 열 변경이나 값이 포함되지 않는다.
6. 복제할 권한이 있는 사용자가 데이터 포함 또는 구조만 복제하면 새 원본과 속성에 기존 회원별 제한도 다시 연결한다. 현재 공유가 해제된 회원의 제한도 포함한다. [복원 ZIP](../crates/naru-adapters/src/persistence/docs_packages.rs)은 소유자만 받을 수 있고 전체 속성·값은 포함하지만 회원별 제한이나 공유 허가, 회원 식별자는 담지 않는다. 공유 회원은 드라이브 다운로드나 버전 조회로 패키지를 가져올 수 없다.

**4.5 공유 회원별 행 제한**

1. 소유자가 활성 원본에서 행 권한을 열면 `GET /api/v1/docs/documents/{id}/pages/{page}/row-access/{source}`로 현재 공유 회원의 ID·표시 이름·역할과 해당 원본의 행 ID별 제한을 읽는다. 열 권한과 같은 회원 조회를 사용하며 이메일은 제외한다. 응답은 `no-store`로 반환하고 공유 회원의 조회는 403으로 거부한다.
2. 소유자는 `POST /api/v1/docs/documents/{id}/blocks`에 원본 페이지·기준 블록·변경 ID·기준 순번과 `operation={action:"database",sourceId,change:{action:"setRowAccess",memberId,rowId,mode}}`를 보낸다. 서버는 문서 잠금 안에서 원본과 현재 공유 회원, 행 연결을 검사한다. 잘못된 대상이나 모드는 422, 순번 충돌·변경 ID 재사용·같은 상태의 새 요청은 409다. 동일한 요청의 재전송은 권한 검사 후 최초 승인 순번을 반환한다.
3. [행 제한 테이블](../crates/naru-adapters/migrations/20261215000005_docs_row_limits.sql)은 문서·회원·원본·행 ID별로 `readOnly` 또는 `hidden`과 변경 순번을 저장한다. `inherit`는 해당 기록을 삭제한다. 공유 회수 후에도 제한은 유지되며 별도로 접근을 허용하지 않는다. 행을 삭제하면 제한도 삭제된다.
4. [조회와 변경 검사](../crates/naru-adapters/src/persistence/docs_rows.rs)는 제한된 행에서 모든 하위 페이지와 중첩 DB까지 따라간다. 숨김은 읽기 전용보다 우선한다. 전체·증분 응답은 숨긴 가지를 제외한 뒤 속성값을 읽는다. 숨겨진 페이지의 직접 조회와 첨부 다운로드·미리보기는 404다. 읽기 전용 페이지에 `rowReadOnly:true`를 표시하고 본문·제목·값·첨부·상태 변경과 실행 취소·다시 실행을 차단한다. 행의 권한은 드라이브·페이지 상태·구조·열 제한을 완화하지 않는다.
5. 제한된 회원에게는 원본에 `rowsLimited:true`를 표시한다. 원본의 셀 값 변경과 승인 재전송도 같은 행과 열을 다시 검사한다. 속성 삭제 등 구조 변경과 원본·상위 가지의 이동·복제·상태 변경, 제한된 행 아래로의 이동은 허용하지 않는다. [데이터 포함 복제](../crates/naru-adapters/src/persistence/docs_duplicate.sql)는 새 행에 기존 제한을 다시 연결한다. 구조만 복제하면 행과 행 제한이 모두 제외된다. 소유자 복원 ZIP에 회원 식별자와 제한, 공유 허가는 포함하지 않는다.
6. 실시간 알림에는 적용 중인 행 제한의 최근 순번 `rowSeq`만 추가한다. 기존 행 아래로 페이지가 이동하면 상속될 제한 순번도 갱신한다. [편집기](../web/src/docs/editor.ts)는 승인 대기·충돌 중에도 권한을 다시 확인하며 오래된 응답을 무시한다. 접근이 사라진 페이지와 초안을 지우고, 원본의 다른 행에서 계속 편집할 수 있는 입력은 보존한다.

**4.5 원본별 개인·공용 표 보기**

1. [보기 이행](../crates/naru-adapters/migrations/20261215000018_docs_views.sql)은 기본 표에 별도 레코드를 만들지 않는다. `docs_views`는 문서·원본·보기 ID로 식별한다. `owner_id`가 비어 있으면 공용이고 개인 보기에는 요청자의 회원 ID를 저장한다. 이름은 원본과 공개 범위별로 대소문자를 무시하고 중복을 막는다. `docs_view_rules`의 순서와 복합 외래 키로 정렬 우선순위, 속성·선택지 ID를 보존한다. 열이나 선택지를 지우면 참조한 조건만 사라진다.
2. `POST /api/v1/docs/documents/{id}/blocks`의 `operation={action:"database",sourceId,change}`를 사용한다. 인라인과 연결한 표는 기존 `inline` 또는 `linked`를 지정한다. `saveView`는 `shared`와 `settings={kind,name,search,matchAny,filters,sorts}`를 받고 수정할 때만 `viewId`를 넣는다. `deleteView`는 `shared`, `viewId`, `confirm:true`가 필요하다. 보기 이름은 한 줄 1~80자, 검색어와 필터 입력은 각각 200자까지다. 공용 검색어는 빈 문자열만 허용한다.
3. [저장소](../crates/naru-adapters/src/persistence/docs_views.rs)는 문서 잠금 안에서 현재 편집 권한과 페이지 상태, 원본과 속성 참조, 개인 보기의 회원 일치를 검사한다. 공용 변경에는 구조 편집 권한과 잠금 해제도 필요하다. 조건은 `{propertyId,operator,value}` 배열로 필터와 정렬 각각 8개까지 받는다. 필터는 빈 값·값 있음, 포함·같음, 수치·날짜 대소, 선택지 ID, 체크·해제를 유형별로 검증한다. 정렬은 속성 중복 없이 `asc`나 `desc`를 지정한다. 잘못된 조건은 422, 기준 순번 충돌과 변경 ID의 다른 요청 재사용은 409다. 재전송도 현재 권한을 재검사한다.
4. 전체·증분 조회의 `pages[].views`에는 해당 원본의 공용 보기와 요청자 개인 보기만 포함한다. 제한된 행·열과 관계·계산의 참조를 확인하고 접근할 수 없는 조건이 있으면 보기 전체를 제외한다. 행·열 제한이 적용된 원본은 공용 이름과 필터 문구도 숨긴다. 실시간 알림은 기존 승인 순번을 사용한다. `docs_changes`에는 변경 ID로 구분한 요청 해시만 기록하고 본문 실행 취소 대상에서 제외한다.
5. [조회 처리](../web/src/docs/tableQuery.ts)는 서버가 허용한 행과 표시값에서만 검색·필터·정렬한다. [보기 선택](../web/src/docs/TableViews.tsx)은 탭에 원본별로 마지막 선택 ID만 남기고 다시 열 때 최신 응답에 없는 보기는 기본 표로 대체한다. [표](../web/src/docs/DatabaseTable.tsx)는 표시 순서가 바뀌어도 편집 대상 행과 속성을 ID로 찾는다.
6. [두 복제 방식](../crates/naru-adapters/src/persistence/docs_duplicate.sql)은 공용 보기만 복제한다. 사본에서 새 보기·속성·선택지 ID를 사용하고 복제 범위 밖 관계 조건을 뺀다. 소유자 복원 ZIP의 `document.json`에는 공용 보기와 원래 참조 ID를 보존한다. 개인 보기는 소유자 본인 것도 복제와 ZIP에서 제외한다.

**4.5 그룹·집계·조건부 색**

1. 기존 `saveView` 요청과 전체·증분 응답의 `settings`에 선택 필드 `groupBy`(속성 ID 하나), `aggregates`와 `colors`(각각 순서가 있는 규칙 최대 8개)를 추가했다. 설정이 없으면 해당 필드를 생략한다. [이행](../crates/naru-adapters/migrations/20261215000019_docs_view_groups.sql)은 기존 순번과 필터·정렬을 유지하고 `docs_view_rules`에 `color`와 그룹·집계 연산자를 추가한다.
2. [서버](../crates/naru-adapters/src/persistence/docs_views.rs)는 문서 잠금 안에서 모든 참조를 원본·회원별로 검사한다. 그룹은 `group`, 집계는 `count`, `sum`, `average`, `min`, `max`로 저장하며 집계 규칙의 `value`는 빈 문자열이다. 같은 열에 같은 집계를 중복 지정할 수 없다. 개수 외의 집계는 숫자·자동 번호·수식·롤업에만 허용한다. 색 규칙은 기존 필터 조건과 `color` 값 `blue`, `green`, `amber`, `red`, `purple` 중 하나를 받는다.
3. [그룹 처리](../web/src/docs/tableGroups.ts)는 조회가 허용된 셀에서만 검색·필터·정렬을 마친 뒤 같은 값을 모은다. 다중 선택과 관계는 표시 가능한 ID 조합별로 한 번만 센다. 수치 집계는 소수 자릿수를 맞춘 정수로 계산한다. 평균은 입력에서 가장 긴 소수부와 12자리 중 더 긴 쪽을 기준으로 삼고 정확히 절반이면 0에서 먼 쪽으로 반올림한다. 각 행은 위에서 처음 일치한 규칙의 색과 순번만 표시한다.
4. [표](../web/src/docs/DatabaseTable.tsx)는 원본·인라인·연결한 표에 같은 로직을 적용한다. 집계 결과와 표시색은 저장하지 않는다. 실시간 갱신이나 권한 변경 후 새 응답으로 다시 계산하며 허용되지 않는 참조가 있는 보기는 전체를 제외한다. 속성·선택지 삭제 시 외래 키로 관련 조건만 제거한다. [복제](../crates/naru-adapters/src/persistence/docs_duplicate.sql)는 데이터 유무와 무관하게 공용 보기 규칙만 새 속성·선택지에 연결한다. 복원 ZIP에는 공용 설정의 원래 ID를 보존한다.

**4.5 목록·갤러리·보드와 카드 이동**

1. [보기 형식 이행](../crates/naru-adapters/migrations/20261215000020_docs_view_cards.sql)은 `docs_views.kind`의 허용값을 `table`, `list`, `gallery`, `board`로 넓힌다. [보기 저장](../crates/naru-adapters/src/persistence/docs_views.rs)은 기존 보기 ID를 유지해 형식을 수정한다. 보드에는 같은 원본에서 접근 가능한 `status` 또는 `select` 속성의 `groupBy`가 필요하다. 잘못된 형식이나 기준은 422로 거부한다. 두 복제 방식은 공용 보기의 형식과 새 기준 열 ID를 사용하고 복원 ZIP은 공용 보기의 원래 ID를 유지한다.
2. [보기 전환](../web/src/docs/TableViews.tsx)은 같은 조회 결과에서 필터·다중 정렬·조건부 색을 유지한다. [그룹 처리](../web/src/docs/tableGroups.ts)는 보드에서만 먼저 전체 선택지와 미지정 열을 만든다. 조회가 허용된 행을 각각 한 번씩 배치하고 열과 전체를 집계한다. 열·선택지의 이름 변경은 ID에 영향을 주지 않는다. 사용 중인 선택지 삭제는 409로 거부한다. 기준 속성을 삭제하면 외래 키로 그룹 규칙이 사라지며 남아 있는 다른 속성으로 이동 명령을 보내지 않는다.
3. [카드](../web/src/docs/CardViews.tsx)는 표의 셀 편집기와 행 상세 링크를 사용한다. 드래그 데이터에는 고정된 형식 표시만 넣고 시작한 보드에 행 ID와 기준 순번을 보관한다. 버튼과 드래그 모두 이동 확인 후 기존 `POST /api/v1/docs/documents/{id}/blocks`에 `database` 명령을 보낸다. 선택지로 옮길 때는 `setValue`의 `value`에 선택지 ID 하나를 배열로 담고, 미지정은 `clearValue`로 처리한다. 행 순서는 바꾸지 않는다.
4. 원본·행 잠금과 행·열 쓰기 권한을 적용한다. 구조 잠금은 기존 셀 편집 규칙을 따른다. 권한 재확인 중에는 카드와 이동 창을 내리고 이전 초안을 폐기한다. 확인 중 순번이 바뀌면 제출을 막는다. 서버에서 경합하면 409를 반환하며, 응답 유실 시 같은 변경 ID를 재전송한다. 승인한 뒤 실시간 조회로 다른 기기와 모든 보기의 카드·셀·집계를 갱신한다.

**4.5 월간 캘린더와 타임라인**

1. [일정 보기 이행](../crates/naru-adapters/migrations/20261215000021_docs_view_schedule.sql)이 `docs_views.kind`에 `calendar`와 `timeline`을 더하고 `docs_view_rules`의 순번 범위를 0~33으로 확장한다. [저장소](../crates/naru-adapters/src/persistence/docs_views.rs)는 두 형식에서만 `settings.dateBy`를 요구한다. 같은 원본에서 읽을 수 있는 `date` 또는 `dateRange` 속성 하나를 `schedule` 규칙으로 저장한다. `groupBy`와 독립적이며 기존 보기의 요청·응답에서는 생략한다.
2. [보기 선택](../web/src/docs/TableViews.tsx)에서 승인된 행과 열에 검색·필터·정렬·색·집계를 적용한다. [일정 화면](../web/src/docs/ScheduleViews.tsx)은 그 결과를 그룹별로 표시한다. 표시 월은 화면에서만 유지한다. 기준 열을 숨기면 해당 보기를 응답에서 제외한다. 기준 열을 삭제하면 외래 키로 해당 규칙만 지우고 사용자가 새 기준을 고르기 전까지 일정 이동과 보기 저장을 막는다. 두 복제 방식은 공용 보기 기준을 새 속성에 연결하고 복원 ZIP은 원래 속성 ID를 유지한다.
3. [날짜 계산](../web/src/docs/schedule.ts)은 기기 현지 날짜로 오늘을 표시한다. 날짜 값은 그레고리력 `YYYY-MM-DD`, 기간은 `시작일/종료일`이다. UTC 자정을 기준으로 날짜를 정수 일수로 바꿔 두 날짜의 차이를 새 시작일에 더한다. 기기 시차나 일광 절약 시간 변경이 저장값과 기간 길이에 영향을 주지 않는다. 달력의 주별 조각과 월간 막대는 해당 날짜 범위와 겹치는 부분만 그리며 0001~9999년을 벗어나는 이동을 거부한다.
4. 끌기와 버튼은 같은 이동 확인창을 연다. 끌기 데이터에는 고정된 형식 표시만 넣는다. 화면에 보관한 원본·행·기준 열과 순번이 유효할 때만 기존 `POST /api/v1/docs/documents/{id}/blocks`의 `database` → `setValue`를 보낸다. 기존 행·열 접근 제한과 페이지 잠금을 적용한다. 확인 중 권한을 회수하면 일정을 내리고 초안을 폐기한다. 오래된 순번의 요청은 409로 거부하며 응답 유실 시 같은 변경 ID로 재전송한다. 승인한 뒤 증분 조회로 다른 보기와 기기를 갱신한다.

**4.5 하위 작업과 선행 일정**

1. [작업 연결 이행](../crates/naru-adapters/migrations/20261216000006_docs_tasks.sql)으로 `docs_task_links`를 추가한다. 두 행과 선택한 날짜·기간 열은 복합 외래 키로 같은 원본에 한정한다. 하위 행에서 상위 행으로 향하는 `parent`는 행당 최대 하나다. 후속 행에서 선행 행으로 향하는 `predecessor`는 여러 개를 둘 수 있다. 같은 방향·종류·행 쌍의 중복과 자기 참조를 금지한다.
2. [행 상세](../web/src/docs/TaskLinks.tsx)는 `GET /api/v1/docs/documents/{id}`의 `pages[].taskLinks`에서 양쪽 목록을 구성한다. 숨긴 행이나 열, 보관·휴지통 행이 연결에 포함되면 그 연결을 응답에서 제외한다. 읽기 전용인 행이나 연동 기준은 변경할 수 없다. 원본의 구조 잠금 중에는 연결 추가·해제를 막고 기존 날짜 셀 편집 규칙을 유지한다.
3. `POST /api/v1/docs/documents/{id}/blocks`에 `database` → `setTaskLink`로 `rowId`, `relatedId`, `kind`, 선택한 `dateBy`와 추가·해제 여부인 `active`를 보낸다. [저장소](../crates/naru-adapters/src/persistence/docs_tasks.rs)는 문서 잠금 안에서 원본 경로, 양쪽 행과 날짜 열 권한, 페이지 상태를 검사하고 같은 종류의 연결을 따라 순환 여부를 확인한다. 같은 변경 ID는 현재 권한을 다시 확인하고 기존 승인 순번만 돌려준다. 새 요청의 기준 순번이 오래되면 409로 거부한다.
4. 선행 연결 추가와 기존 `setValue`·`clearValue`는 같은 날짜 열에 연동된 후속 행을 위상순으로 처리한다. 각 행에서 변경 경로 밖의 선행까지 포함해 가장 늦은 종료일을 찾는다. 빈 값은 비교에서 뺀다. 겹치는 후속 작업은 그 다음 날로 옮기고 시작일과 종료일의 차를 유지한다. 사용자가 직접 앞당긴 후속 일정이 선행과 겹치거나 연도가 9999를 넘으면 422를 반환한다. 관련 행이 제한되거나 잠겼으면 전체 요청을 거부한다. 이동한 셀과 행 수정 기록은 한 트랜잭션에서 같은 승인 순번으로 반영한다.
5. 열 이름을 바꿔도 연결은 유지하고 열을 삭제하면 해당 열에 연동한 선행 관계만 지운다. 보관·휴지통 행은 복원 전까지 연동 변경을 막고 영구 삭제 시 관련 연결을 지운다. [데이터 포함 복제](../crates/naru-adapters/src/persistence/docs_duplicate.sql)는 양쪽 행과 기준 열을 사본 ID로 매핑한다. 구조만 복제하면 연결이 없다. 복원 ZIP은 원본 ID를 유지한다.

**4.5 내 작업과 스프린트**

1. [저장소](../crates/naru-adapters/src/persistence/docs_sprints.rs)는 전체·증분 `GET /api/v1/docs/documents/{id}` 조회에서 현재 문서의 `docs_assignees.member_id`와 로그인한 회원을 비교한다. `docs_assignee_choices`로 담당자 열과 상위 행까지 다시 확인한 뒤 열람 가능한 페이지에만 `myTask: true`를 표시한다. 이름이 같거나 한 행에서 담당자 열 여러 개에 지정돼도 [내 작업](../web/src/docs/Sprints.tsx)에 해당 행이 한 번만 나온다. 개인 표시를 복원 ZIP에 직렬화하지 않는다.
2. [스프린트 이행](../crates/naru-adapters/migrations/20261216000007_docs_sprints.sql)은 `docs_sprints`에 원본별 고유 이름, 시작일·종료일과 `planned`·`active`·`closed` 상태를 둔다. 부분 고유 인덱스로 진행 중인 스프린트는 원본당 하나만 허용한다. `docs_sprint_rows`는 같은 원본의 행과 스프린트만 참조하고 행당 한 건을 허용한다. 배정 해제와 행 영구 삭제 시 해당 연결을 지운다.
3. 기존 `POST /api/v1/docs/documents/{id}/blocks`의 `database` 명령을 사용한다. `saveSprint`는 `name`, `startsOn`, `endsOn`과 수정 시 `sprintId`를 받는다. `changeSprint`는 해당 ID에 `transition` 값 `start`, `finish`, `delete`를 적용한다. `assignSprint`는 `rowId`를 지정한 `sprintId`로 옮기고 값이 비면 배정을 해제한다. 다른 기기가 먼저 변경한 순번은 409로 거부한다. 승인한 요청의 재전송에는 현재 권한을 확인하고 기존 순번을 돌려준다.
4. 스프린트 관리에는 구조 편집 권한이 필요하다. 행·열 제한을 받은 공유 회원은 관리할 수 없다. 삭제 전에는 화면에서 제외된 배정도 확인한다. 배정은 편집 가능한 행에 한해 허용한다. 원본이나 상위 페이지가 잠기거나 구조 잠금을 켜면 관리와 배정을 모두 차단한다.
5. 원본 페이지의 `sprints`와 보이는 행의 `sprintId`를 내려준다. 스프린트를 펼칠 때만 [작업 목록과 편집 화면](../web/src/docs/SprintPanel.tsx)을 불러온다. 선택한 상태 열의 `stage=done`인 행 수를 표시한 행 수로 나눠 진행률을 계산한다. 권한 재확인 중에는 개인 목록과 스프린트 창을 내린다. 데이터 포함 복제는 새 원본·스프린트·행 ID로 매핑한다. 구조 사본에는 스프린트와 배정을 복사하지 않는다. 복원 ZIP에는 원래 스프린트 ID와 행 배정을 담는다.

**4.5 행 템플릿과 수동 생성**

1. [행 템플릿 이행](../crates/naru-adapters/migrations/20261216000008_docs_row_templates.sql)은 원본별 고유한 이름, 제목·본문과 정의 순번을 `docs_row_templates`에 저장한다. `docs_row_template_fields`는 같은 원본의 속성 ID·유형과 선택지 ID 또는 문자열 기본값을 가진다. 이름을 바꿔도 참조는 유지한다. 참조 중인 열·선택지 삭제는 409로 거부한다.
2. 기존 `GET /api/v1/docs/documents/{id}` 응답에서 원본 페이지의 `rowTemplates`에 보이는 정의만 담는다. 기본값 중 하나라도 숨긴 열을 참조하면 이름과 본문까지 제외한다. [편집 창](../web/src/docs/RowTemplates.tsx)은 열 때 불러온다. 본문은 일반 문자열로만 표시한다.
3. `POST /api/v1/docs/documents/{id}/blocks`의 `database` 명령에 `sourceId`와 `change`를 전달한다. `saveRowTemplate`은 `name`, `title`, `body`, `fields`와 수정 시 `templateId`를 받는다. 각 필드는 `propertyId`와 문자열 `value`로 구성한다. 체크박스는 `true` 또는 `false`, 단일 선택·상태는 선택지 ID, 날짜는 `YYYY-MM-DD` 또는 `{{date}}`, 기간은 두 날짜를 `/`로 이은 값 또는 `{{date}}/{{date}}`다. `deleteRowTemplate`은 `templateId`로 정의를 삭제한다.
4. `applyRowTemplate`은 `templateId`와 새 행의 `pageId`를 받는다. [저장소](../crates/naru-adapters/src/persistence/docs_row_templates.rs)는 문서 잠금 안에서 원본, 상위 페이지와 편집 권한을 재검사한다. 구조 변경은 행·열 제한이 없는 구조 편집자만 허용한다. 실행 시 숨김·읽기 전용·존재하지 않는 정의는 같은 403을 반환한다. 시각 하나를 받아 한국 시간으로 날짜와 분을 치환한다. 제목 200자, 본문 64문단·8,192자, 기본값 32개까지 허용한다.
5. 행과 문단, 기본값, 수식 갱신을 같은 트랜잭션에 기록한다. 승인 이력은 명령의 해시만 담는다. 같은 변경 ID를 재전송하면 현재 권한과 정의 순번을 검사해 기존 승인을 반환한다. 기준 순번이 다른 신규 요청은 409로 거부한다. 두 복제 방식 모두 템플릿·속성·선택지를 새 ID로 연결한다. 복원 ZIP에는 원래 ID와 치환 전 변수를 보존한다. 예약 실행은 포함하지 않는다.

**4.5 행 템플릿 반복 예약**

1. [예약 이행](../crates/naru-adapters/migrations/20261216000009_docs_row_repeats.sql)은 `docs_row_repeats`에 원본·템플릿당 한 건의 등록자, 승인한 정의 순번, 주기, 실행일과 분, 상태, 다음 회차·최근 생성 시각과 실패 구분을 둔다. 기존 템플릿은 예약 없이 유지한다. 정의 수정 시 정지하고 삭제 시 함께 지운다. 두 복제 방식과 복원 ZIP 모두 예약 정보를 제외한다.
2. 기존 `POST /api/v1/docs/documents/{id}/blocks`의 `database` 명령을 쓴다. `setRowRepeat`에 `templateId`, `frequency`, `day`, `minute`을 보낸다. 매일은 `daily`와 0, 매주는 `weekly`와 월요일 1부터 일요일 7, 매월은 `monthly`와 1~31을 사용한다. `minute`은 한국 시간 자정부터 0~1439분이다. `changeRowRepeat`은 `templateId`와 `transition` 값 `pause`, `resume`, `retry`, `remove`를 받는다. 구조 편집자만 등록하며 기존 예약은 권한이 있는 등록자와 소유자만 바꾼다.
3. `GET /api/v1/docs/documents/{id}`의 보이는 템플릿에만 `repeat`를 제공한다. 회원 ID를 보내지 않고 `mine`으로 등록자 여부를 알린다. 행·열 제한 회원과 열람자는 예약을 받지 않는다. [예약 화면](../web/src/docs/RowRepeat.tsx)은 서버가 계산한 한국 시간과 실패 유형을 표시한다. 실패는 문서 순번을 올리지 않으므로 예정 시각 이후 `refreshMs`에 맞춰 재조회한다.
4. [워커](../crates/naru-worker/src/main.rs)가 탭과 로그인 세션 없이 [예약 처리기](../crates/naru-adapters/src/persistence/docs_repeat.rs)를 10초마다 호출한다. 별도 실행 환경에서는 이행을 마친 전용 PostgreSQL 풀로 `naru_adapters::persistence::docs_repeat::tick(&pool).await`을 호출한다. 회당 최대 32건을 처리한다. `FOR UPDATE OF d SKIP LOCKED`로 문서를 먼저 잠그고 실행할 예약을 다시 조회해 잠근다. 현재 처리 중인 문서는 다음 주기에 확인한다.
5. 서비스 노출, 등록자와 소유자의 정지·탈퇴, 파일과 상위 폴더의 휴지통, 공유 편집 권한, 원본·상위 페이지·행·열·구조 제한과 정의 순번을 확인한다. [수동 생성 경로](../crates/naru-adapters/src/persistence/docs_row_templates.rs)에 같은 실행 시각을 전달한다. 행·문단·기본값·수식·승인 순번과 다음 시각을 한 트랜잭션으로 확정한다. 중단되면 미완료 거래 전체가 취소되고 이미 확정된 회차는 재실행되지 않는다.
6. 지연된 회차는 현재 시각으로 한 번만 실행한다. 매월 말일 보정은 원래 일자를 바꾸지 않는다. 실패하면 저장점까지 되돌려 문서와 행을 유지하고 예약에만 `failed`와 `access` 또는 `save`를 남긴다. 재시도는 기한이 지난 기존 회차와 등록자를 유지한다. 수정·재개는 새 승인자와 정의 순번으로 미래 회차를 다시 계산한다. 날짜 도래 규칙은 같은 워커 주기에서 별도 조회한다.

**4.5 행 추가·속성 변경 자동화**

1. [이행](../crates/naru-adapters/migrations/20261216000010_docs_automations.sql)은 기존 데이터에 규칙을 만들지 않는다. `docs_automations`에 원본별 최대 32개 규칙과 등록자·정의 순번·정지 여부를 담는다. 조건 열, 대상 열과 선택지는 같은 원본의 외래 키로 보호한다. `docs_automation_runs`에 원래 승인 순번, 시도 순번, 행, 정의 순번, 편집 주체와 실패 구분을 기록한다. 셀 값은 이력에 복사하지 않는다.
2. [명령과 응답](../crates/naru-http/src/routes/docs.rs)은 기존 `POST /api/v1/docs/documents/{id}/blocks`의 `database`를 쓴다. `saveAutomation`은 이름 `name`, 조건 열 `watchId`(생략 시 행 추가), 대상 열 `fieldId`, 고정값 `argument`를 받는다. 수정 시 `ruleId`를 보내면 등록자가 저장한 사람으로 바뀌고 기존 일시 정지 상태를 유지한다. `changeAutomation`은 `ruleId`와 `transition`을 받는다. `pause`·`resume`은 등록자를 유지하고 `remove`는 이력도 삭제한다. `retry`는 실패한 `attemptSeq`를 추가로 받는다. 문서 편집권과 원본의 구조 편집권을 확인한 뒤 등록자 또는 문서 소유자만 기존 규칙을 관리한다.
3. [승인 처리기](../crates/naru-adapters/src/persistence/docs_blocks.rs), [폼](../crates/naru-adapters/src/persistence/docs_forms.rs), [반복 예약](../crates/naru-adapters/src/persistence/docs_repeat.rs)이 문서 잠금 안에서 원래 변경을 반영한 직후 [자동화 처리기](../crates/naru-adapters/src/persistence/docs_automations.rs)를 한 번 호출한다. 새 행은 직접 추가·버튼·회원 및 비회원 폼·수동 및 반복 템플릿만 포함한다. 속성 변경은 `setValue`·`clearValue`·`runButton`으로 직접 바뀐 행의 `edited_seq`와 `edited_property_id`로 판별한다. 텍스트·숫자·체크박스·단일 및 다중 선택·상태·날짜·기간·URL·전화·이메일·담당자·위치·장소를 지원한다. 같은 값 재입력, 기본값, 연동으로 이동한 다른 행, 계산 결과, 복제와 자동화의 변경은 제외한다.
4. 조건을 먼저 확정하고 정의 승인 순서대로 실행한다. 같은 칸에는 마지막 성공값이 남는다. [반복 실행의 권한 검사](../crates/naru-adapters/src/persistence/docs_repeat.rs)를 공유해 서비스 노출, 등록자와 소유자의 현재 계정, 파일과 상위 폴더, 공유 편집권, 원본과 상위 페이지, 구조 잠금, 행·열 제한을 확인한다. 최초 편집자의 현재 행·열 권한도 확인한다. 제출 전용 폼은 승인된 새 행에 등록자의 고정값만 쓴다. [버튼 값 검증](../crates/naru-adapters/src/persistence/docs_actions.rs)과 셀 변경·계산 갱신을 재사용한다. 규칙별 저장점에서 실패한 변경만 되돌리고 `access` 또는 `save`를 남긴다. 원래 입력, 성공 결과와 이력을 한 승인으로 확정한다.
5. 기존 `changeId` 지문으로 재전송을 판정하고 원본·규칙·원래 승인 순번마다 한 번만 성공하도록 제한한다. 재시도는 마지막 실패의 등록자와 최초 편집자 권한을 재검사한다. 정의 순번 또는 행 수정 순번이 바뀌었거나 같은 사건에서 나중 규칙이 같은 칸에 성공하면 이전 실패를 재시도할 수 없다.
6. `GET /api/v1/docs/documents/{id}`의 `pages[].automations`는 활성 원본의 행·열 제한 없는 구조 편집자에게 제공한다. 등록자 여부는 `mine`으로, 최근 시도 20건은 `runs`로 보낸다. [편집 창](../web/src/docs/Automations.tsx)은 권한 재확인 중 내용을 내리고 기준 순번이 바뀌면 재열기를 안내한다. 두 복제 방식과 복원 ZIP에서 규칙·이력을 제외한다.

**4.5 자동화의 새 행 생성과 날짜 도래**

1. [이행](../crates/naru-adapters/migrations/20261216000011_docs_automation_schedule.sql)에서 `docs_automations`에 템플릿 참조·승인 순번, 실행 분·적용 시작일·최근 보류 시각을 추가한다. `docs_automation_runs`는 생성 행·예정일·행 순번을 보존한다. 기존 셀 규칙, 실행 내역과 재전송 지문을 유지한다.
2. [기존 명령](../crates/naru-http/src/routes/docs.rs)의 `saveAutomation`은 행 추가·속성 변경에 `fieldId`와 `argument`를 보내거나 같은 원본의 `templateId`만 보낸다. 날짜 조건은 `watchId`에 단일 날짜 열, `dueMinute`에 한국 시간 자정부터 0~1439분을 지정하고 셀 수정 또는 내부 알림을 허용한다. `GET /api/v1/docs/documents/{id}`의 `automations`에 `templateId`, `templateChanged`, `dueMinute`를, 실행 기록에 `createdRowId`, `dueOn`을 해당하는 경우에만 보낸다.
3. [실행 처리기](../crates/naru-adapters/src/persistence/docs_automations.rs)는 원인 행과 등록자·편집자의 현재 권한, 원본 및 템플릿의 승인 순번을 확인한다. [템플릿 생성 처리](../crates/naru-adapters/src/persistence/docs_row_templates.rs)를 통해 제목·본문·기본값과 계산을 같은 저장점에서 확정한다. 새 행은 추가 조건으로 되돌리지 않는다. 수정한 템플릿은 연결된 규칙을 정지시키고 규칙을 다시 저장하기 전까지 재개를 막는다. 외래 키로 사용 중인 템플릿 삭제를 거부한다.
4. `docs_property_values`의 `date_actor`로 날짜 입력자의 현재 권한도 확인한다. 이전 자료와 제출 전용 폼처럼 입력 주체가 없으면 등록자의 권한으로만 판단한다. 자동 생성 행의 기본 날짜와 날짜 편집으로 함께 이동한 후행 작업의 날짜는 `automatic_date`로 제외한다. 날짜를 직접 바꾸면 새 입력 주체와 함께 다시 적용한다.
5. [반복 예약 처리기](../crates/naru-adapters/src/persistence/docs_repeat.rs)의 `naru_adapters::persistence::docs_repeat::tick(&pool).await`이 10초마다 날짜 조건도 최대 32건 처리한다. `docs_automation_due` 뷰에서 저장·재개한 한국 날짜부터 현재 시각까지 도래한 셀을 찾는다. `FOR UPDATE OF d SKIP LOCKED`로 문서를 잠그고 규칙·날짜·정지 여부·회차를 재조회한다. 서비스가 숨겨지거나 등록자의 문서 접근이 거부되면 문서 변경 없이 보류한다. 구조·행·열 제한이나 저장 오류는 실패 이력에 남기고 명시적 재시도를 기다린다.
6. 규칙·행·예정일별 최초 시도에 유일 인덱스를 두며 워커 재기동·동시 실행 또는 날짜 재입력으로 같은 회차를 중복 처리하지 않는다. 실패 시도 이후 행 수정 순번 또는 규칙 정의가 바뀌면 재시도를 거부한다. 셀과 계산 결과·이력·문서 승인 순번을 함께 확정한다. 두 복제 방식과 복원 ZIP에는 실행 규칙·이력·입력자 정보를 넣지 않는다.

**4.5 자동화 내부 알림과 회원별 읽음**

1. [이행](../crates/naru-adapters/migrations/20261216000012_docs_notifications.sql)은 기존 규칙과 이력을 유지한다. `POST /api/v1/docs/documents/{id}/blocks`의 `database` → `saveAutomation`에 `notify`로 `creator` 또는 `assignee`를 지정한다. 후자는 속성 변경·날짜 도래에서만 허용하고 같은 원본 담당자 열의 `assigneeId`를 요구한다. 회원 ID는 받지 않는다. `fieldId`·`templateId`·`notify` 중 하나만 저장한다.
2. [실행 처리기](../crates/naru-adapters/src/persistence/docs_automations.rs)와 날짜 도래 워커가 현재 규칙을 다시 조회한다. 등록자·원래 편집자의 권한 및 구조 잠금을 검사하고 [알림 처리기](../crates/naru-adapters/src/persistence/docs_notifications.rs)가 수신자 계정, 공유, 현재 담당 여부와 행·상위 페이지·관련 열의 접근권을 확인한다. 전달에 실패하면 규칙별 저장점으로 되돌려 원래 입력을 유지한다. 이력과 재시도는 기존 경로를 쓴다.
3. `docs_notifications`는 원본·규칙·최초 사건·수신자별 한 건만 허용한다. 제목과 셀 값, 표시명을 저장하지 않는다. 실행 이력에 대한 지연 외래 키로 같은 거래에서 확정한다. 규칙·행·참조 열 삭제와 담당 변경 시 관련 알림을 지운다. 담당 열을 비웠다가 같은 회원을 다시 지정해도 이전 알림을 복구하지 않는다.
4. [알림 API](../crates/naru-http/src/routes/docs.rs)의 `GET /api/v1/docs/documents/{id}/notifications?offset=0`은 세션·서비스·문서 열람권 확인 후 `docs_visible_notifications`에서 현재 회원의 공유 시점, 계정과 `docs_can_receive` 조건을 다시 검사한다. `docs_inbox`에서 댓글 알림도 합쳐 최신순 50건의 `items`에 알림 ID, 페이지 ID, 종류, 시각, 읽음 상태와 해당 시 댓글 ID를 담고 `unread`·`more`·`sessionId`를 반환한다. 미확인 수는 본인이 지금 볼 수 있는 전체 알림만 센다.
5. `PUT /api/v1/docs/documents/{id}/notifications/{notice}/read`는 세션·CSRF와 동일한 열람 조건을 확인하고 최초 `read_at`을 유지해 `pageId`를 반환한다. 타인 또는 접근할 수 없는 알림은 404로 처리한다. 읽음은 문서 순번·복원 ZIP·자동화 실행에 관여하지 않는다. 두 응답 모두 캐시하지 않는다.
6. [문서 알림함](../web/src/docs/Notifications.tsx)은 페이지 트리가 보이면 10초마다, 목록을 열면 2초마다 다시 조회한다. 문서 순번이 바뀌면 즉시 갱신하고 세션이 다르거나 조회가 실패하면 목록을 숨긴다. 현재 문서에서 받은 페이지 이름을 표시하고 ‘행 열기’는 읽음 응답의 페이지와 항목이 일치할 때만 미저장 이동 검사를 거쳐 원본을 연다.

**4.5 차트 보기**

1. [차트 이행](../crates/naru-adapters/migrations/20261215000022_docs_view_charts.sql)은 기존 보기와 규칙을 유지하고 `docs_views.kind`에 `bar`·`line`·`donut`·`number`를 허용한다. 기존 `POST /api/v1/docs/documents/{id}/blocks`의 `database` → `saveView`에서 같은 원본의 접근 가능한 속성과 집계 종류를 검사한다. 차트에 집계가 없으면 422로 거부한다.
2. [보기 저장소](../crates/naru-adapters/src/persistence/docs_views.rs)는 집계를 다른 규칙보다 먼저 저장한다. 차트는 `docs_view_rules.position=0`에 선택한 지표를 둔다. 지표가 삭제되면 외래 키로 해당 규칙을 지우되 나머지 순번은 보존한다. 조회 응답의 `pages[].views[].missingMetric`이 참이면 다른 집계가 남아 있어도 지표 재선택을 요구한다. 두 복제 방식은 공용 보기 순번을 보존하면서 새 속성 ID를 사용하고 복원 ZIP은 원래 ID를 쓴다.
3. 전체·증분 조회 시 개인 보기는 본인만 받는다. 숨긴 속성·계산 참조가 있으면 해당 보기를 제외하고 행·열을 제한한 회원에게 공용 보기를 내리지 않는다. 권한 재확인 중에는 차트와 설정을 내린다. [보기 전환](../web/src/docs/TableViews.tsx)은 원본·인라인·연결한 표에서 같은 검색·필터·정렬·그룹을 사용한다. [차트](../web/src/docs/ChartView.tsx)는 승인된 행의 집계로 다시 그리며 결과를 저장하거나 기기 간 전송하지 않는다.
4. [좌표 계산](../web/src/docs/chart.ts)은 십진수의 소수 자릿수를 맞춘 정수로 최솟값·최댓값과 비중을 구한다. 도넛의 경계는 누적 비율로 계산하고 표의 백분율은 그룹별로 소수 첫째 자리까지 반올림한다. 0으로 반올림되는 작은 양수는 0.1% 미만으로 안내한다. 원래 정밀도의 집계는 표에서 확인할 수 있다.
5. [차트 만들기](../web/src/docs/ChartCreator.tsx)는 현재 보기의 검색·필터·정렬·색 조건을 복사하고 별도 초안에 유형과 집계를 둔다. 권한을 통과한 현재 행에 `queryRows`와 `groupRows`를 적용해 기존 `ChartView`로 미리 본다. 공용은 미리보기와 저장 모두 검색어를 비운다. 기존 보기의 ID를 보내지 않고 `saveView`로 새 보기를 생성한다. 권한 재확인 또는 지표 열 삭제 시 열린 초안을 제거한다. [시작 문서](../crates/naru-core/src/application/docs_guide.rs)의 차트 안내는 새로 생성하는 문서에만 적용한다.

**4.5 대시보드 보기**

1. [대시보드 이행](../crates/naru-adapters/migrations/20261215000023_docs_view_dashboard.sql)은 `docs_views.kind`에 `dashboard`를 추가하고 `widgets` JSONB의 기본값을 빈 배열로 둔다. [보기 설정](../web/src/docs/TableViews.tsx)은 기존 `POST /api/v1/docs/documents/{id}/blocks`의 `database` → `saveView`에서 `settings.widgets`에 차트 종류 `kind`와 0부터 시작하는 집계 순번 `aggregate`를 표시 순서대로 보낸다.
2. [저장소](../crates/naru-adapters/src/persistence/docs_views.rs)는 대시보드에서만 위젯을 1~8개 허용한다. 모든 위젯은 같은 보기의 집계를 참조하며 사용하지 않는 집계, 잘못된 종류나 순번을 거부한다. 속성은 기존 `docs_view_rules`의 외래 키와 권한 검사를 거친다. 잠금·권한·변경 순번·재전송은 기존 보기와 동일하게 검사한다.
3. 전체·증분 조회와 복원 ZIP에는 남은 규칙의 원래 순번을 현재 집계 배열의 순번으로 바꿔 담는다. 속성 삭제로 규칙이 사라진 위젯은 `aggregate`를 생략한다. 해당 위젯은 비우고 재선택 또는 제거하기 전에는 저장을 막는다. [두 복제 방식](../crates/naru-adapters/src/persistence/docs_duplicate.sql)은 공용 위젯과 순번을 유지하고 복제한 속성 ID로 규칙을 연결한다. 권한 제한으로 조회할 수 없는 보기는 위젯까지 응답에서 제외한다.
4. [위젯 구성](../web/src/docs/dashboard.ts)은 위젯 순서와 지표가 바뀌면 중복 참조를 합치고 쓰지 않는 집계를 제거한다. [대시보드](../web/src/docs/DashboardView.tsx)는 권한을 통과한 같은 행·그룹의 집계 결과를 공유하고 [차트](../web/src/docs/ChartView.tsx)마다 지정된 지표만 표시한다.

**4.5 지도 보기와 핀**

1. [지도 이행](../crates/naru-adapters/migrations/20261216000003_docs_view_map.sql)은 기존 데이터를 유지하며 `docs_views.kind`에 `map`을 추가한다. `docs_view_rules`의 `pin`은 위치·장소 열만 참조하며 보기당 최대 한 개다. 일정 기준과 동시에 쓰지 않아 기존 순번 범위를 유지한다.
2. `POST /api/v1/docs/documents/{id}/blocks`의 `database` → `saveView`에서 지도일 때만 `settings.locationBy`를 요구한다. [저장소](../crates/naru-adapters/src/persistence/docs_views.rs)는 같은 원본의 접근 가능한 열인지 검사하고 잘못된 조합을 422로 거절한다. 기존 개인·공용 보기 권한을 적용한다. 두 복제 방식 모두 공용 보기에 새 속성 ID를 연결한다. 복원 ZIP에는 원래 ID를 쓴다. 기준 열 삭제 시 외래 키에 따라 규칙이 사라지고 응답에서 기준을 생략한다.
3. [지도](../web/src/docs/MapView.tsx)는 열람 가능한 행에 검색·필터·정렬·그룹을 적용한 결과를 쓴다. [좌표 계산](../web/src/docs/map.ts)은 정거원통도법으로 경도 사이의 가장 큰 빈 구간을 빼고 맞춘다. 양끝 경도는 같은 위치로 처리한다. 서로 가까운 핀은 화면상 묶고 원래 셀의 소수 자릿수는 유지한다. 지도 중심으로 지정할 때만 소수점 여섯 자리까지 채운다. [셀 편집창](../web/src/docs/PropertyDialog.tsx)에서 확인하면 기존 `setValue` 또는 `clearValue`가 원본의 행과 속성을 갱신한다. 권한 재확인 중에는 지도와 입력을 숨긴다.
4. [Natural Earth의 1:50,000,000 육지 도형](https://www.naturalearthdata.com/downloads/50m-physical-vectors/50m-land/)은 [퍼블릭 도메인](https://www.naturalearthdata.com/about/terms-of-use/)이다. [원본](https://naturalearth.s3.amazonaws.com/50m_physical/ne_50m_land.zip)의 각 육지 윤곽을 더글러스–포이커 알고리즘으로 0.05° 허용 오차까지 단순화했다. 경도에 180을 더하고 90에서 위도를 뺀 뒤 각각 100배로 반올림한 [SVG 경로](../web/src/docs/land.path)를 지도 코드와 함께 필요할 때만 읽는다. 해안과 작은 섬은 실제와 다를 수 있으며 도로나 건물은 표시하지 않는다. 지도 이동·확대 시 외부 요청이 없고 중심과 배율은 저장하지 않는다.

**4.5 피드 보기와 회원 반응**

1. [피드 이행](../crates/naru-adapters/migrations/20261216000004_docs_feed.sql)은 기존 보기를 유지하고 `docs_views.kind`에 `feed`를 허용한다. `docs_row_reactions`는 문서·행·종류·회원 조합을 기본 키로 두고 문서·원본·행의 외래 키를 검사한다. 행이나 회원 레코드를 삭제하면 해당 반응도 삭제한다.
2. 개인·공용 피드는 기존 `saveView`로 저장한다. [카드](../web/src/docs/CardViews.tsx)는 권한을 통과한 행·열과 기존 검색·필터·정렬·그룹·집계·색 규칙을 사용한다. 정렬이 없을 때만 검색·필터 결과를 거꾸로 표시한다. 행·열 권한 재확인 중에는 카드와 반응을 숨긴다. 숨김 계산을 참조한 보기도 제외한다.
3. [반응 버튼](../web/src/docs/FeedReactions.tsx)은 `POST /api/v1/docs/documents/{id}/blocks`의 `database → setReaction`으로 `rowId`, `kind`(`like`·`heart`·`celebrate`), 원하는 상태 `active`를 보낸다. [저장소](../crates/naru-adapters/src/persistence/docs_reactions.rs)는 세션에서 회원을 정하고 문서 잠금 안에서 현재 편집 권한, 연결·인라인 경로, 원본과 행 소속, 행 제한, 상위 페이지와 행 잠금을 검사한다. 열 값을 쓰지 않으므로 열 제한 또는 구조 잠금만으로 반응을 차단하지 않는다.
4. 선택은 중복 없는 삽입, 해제는 해당 회원의 반응 삭제로 처리한다. [변경 이력](../crates/naru-adapters/src/persistence/docs_blocks.rs)에 요청 지문과 순번을 남긴다. 같은 변경 ID의 재전송은 현재 권한을 확인한 뒤 최초 승인을 반환하며 이후 상태를 덮어쓰지 않는다. 같은 기준 순번에서 다른 요청이 먼저 승인되면 409로 재조회를 요구한다.
5. 승인 후 전체·증분 조회에서 볼 수 있는 행만 대상으로 `pages[].reactions`에 종류·개수·내 선택(`kind`, `count`, `mine`)을 담는다. 개수가 0인 종류와 빈 배열은 생략한다. 권한 회수 뒤에도 기존 반응은 집계에 남고 추가·해제는 차단된다. 복제와 복원 ZIP은 공용 보기 설정만 보존하고 회원별 반응과 집계를 제외한다.

**4.5 위키 전환과 페이지 검증**

1. [위키 이행](../crates/naru-adapters/migrations/20261216000005_docs_wiki.sql)은 기존 문서를 일반 문서로 유지한다. 전환하면 `docs_wikis`에 문서별 행을 만들고 `docs_wiki_pages`에 페이지별 담당 회원과 선택한 만료일을 저장한다. 첫 페이지는 `page_id IS NULL`이며 문서·페이지 조합은 첫 페이지까지 유일하다. 위키 해제 시 두 표의 해당 기록만 연쇄 삭제한다. 기존 페이지·블록을 바꾸거나 공유를 생성하지 않는다.
2. [위키 화면](../web/src/docs/Wiki.tsx)은 `POST /api/v1/docs/documents/{id}/blocks`로 기존 기준 순번·변경 ID·페이지와 기준 블록을 보낸다. 소유자만 첫 페이지의 `setWiki(enabled)`와 현재 페이지의 `assignWiki(choice)`를 실행한다. 선택값은 위키와 페이지에 묶이며 `null`이면 배정을 지운다. [저장소](../crates/naru-adapters/src/persistence/docs_wiki.rs)는 문서 잠금 안에서 편집 권한과 상위 페이지 상태를 확인하고 후보 회원과 공유를 잠가 재검사한다. 담당자만 `verifyWiki(expiresOn)`과 `cancelWikiVerification`을 실행한다. 같은 변경 ID는 최초 승인 순번을 반환하고 다른 변경이 앞서면 409를 반환한다. 이력에는 요청 지문만 남긴다.
3. 전체·증분 문서 조회의 `wiki.assignments`는 보이는 일반 페이지의 ID, 표시 이름과 구분 코드, 본인 여부, 만료일과 남은 시간을 제공한다. `wiki.choices`는 현재 페이지를 배정할 수 있는 소유자에게만 후보를 제공한다. 일반 문서와 비활성 페이지는 `wiki`를 생략한다. 사본과 복원 ZIP은 별도 위키 표를 읽지 않는다.
4. 만료일 다음 날 한국 시간 0시까지 남은 밀리초를 PostgreSQL에서 계산한다. [편집기](../web/src/docs/editor.ts)는 문서 순번이 바뀌거나 만료 시점이 되면 재조회한다. 문서 순번을 바꾸지 않는 계정·공유 변경은 열린 위키에서 15초마다, 탭을 다시 표시할 때 확인한다. 본문 변경은 검증을 지우고, 계정 정지·탈퇴, 공유 회수·보기 전환, 상위 행 제한이나 이동으로 편집권을 잃으면 배정도 삭제한다.

**4.5 내부 회원 폼**

1. [폼 정의](../crates/naru-adapters/migrations/20261216000001_docs_forms.sql)는 문서와 원본의 복합 키에 하나씩 둔다. 원본·인라인·연결 표에서 소유자만 `GET/PUT /api/v1/docs/documents/{id}/forms/{source}`를 사용한다. 저장은 현재 버전을 대조하고 새 버전을 발급한다. 초안에는 게시 주소가 없다. 중지 시 주소를 폐기하고 재게시하면 새 주소를 만든다. 설정·게시 주소는 문서 조회, 복제와 복원 ZIP에 포함하지 않는다.
2. [회원 화면](../web/src/docs/MemberForm.tsx)은 `/docs/forms`의 주소 조각에서 게시 식별자를 읽는다. 로그인 복귀 시 같은 탭에서만 5분간 복귀 정보를 보관한다. `GET /api/v1/docs/forms/{publication}`은 세션·서비스·소유자·드라이브·상위 페이지·원본 구조 잠금·상위 행과 질문 열 제한을 검사한다. 문서 열람권은 부여하지 않는다. 질문과 선택지는 게시 당시의 속성 유형·선택지와 대조하고, 응답자에게는 문서·원본·행·속성·선택지 ID를 보내지 않는다.
3. 같은 주소에 CSRF 검증을 거쳐 `POST`한다. [저장소](../crates/naru-adapters/src/persistence/docs_forms.rs)는 문서 잠금 안에서 게시 상태와 버전을 다시 확인한다. 질문 순서대로 보낸 답과 선택지 순번을 기존 셀 명령으로 변환한다. 응답자별 요청 ID와 요청 지문이 같으면 기존 승인을 반환하고, 내용이 다르거나 버전이 오래되면 409로 거절한다.
4. 새 행 페이지·속성값·계산·변경 이력·문서 순번을 한 트랜잭션에서 갱신한다. 변경 주체는 응답자이며 이력에는 응답 원문 대신 지문만 남긴다. 제출 결과는 성공 여부만 반환하고 문서 열람자에게는 기존 실시간 순번으로 새 행을 반영한다.

**4.5 비회원 폼**

1. 소유자는 CSRF 검증을 거치는 `POST /api/v1/docs/documents/{id}/forms/{source}/link`로 게시본에 한해 주소를 발급·재발급(`issue`), 복사(`copy`), 회수(`revoke`)한다. 폼과 링크 버전을 모두 대조한다. [이행](../crates/naru-adapters/migrations/20261216000002_docs_form_links.sql) 후 기존 폼도 기본 차단이다. `docs_forms`에 별도 버전과 256비트 난수 키의 SHA-256 다이제스트 및 암호문만 둔다. 재발급·회수 시 회원 주소와 회원 게시 버전은 유지한다. 질문 재게시·접수 중지 시 비회원 키를 지운다.
2. [비회원 화면](../web/src/docs/PublicForm.tsx)은 `/forms`의 주소 조각에서 키를 읽어 쿠키 없이 `GET/POST /api/v1/public/forms`의 `X-Form-Link` 헤더로만 전달한다. 요청 URL·조회 캐시 키와 로그에 원문을 넣지 않는다. 로그인 시 탭에는 AES-GCM으로 암호화한 복귀 정보를 두고, 로그인 복귀 주소에는 일회용 난수만 담는다. 같은 탭에서 5분 이내 한 번만 복귀한다.
3. [저장소](../crates/naru-adapters/src/persistence/docs_forms.rs)는 문서 잠금 뒤 링크 버전·게시 상태, 서비스 노출, 소유자의 탈퇴·정지, 드라이브 경로, 원본과 상위 페이지 상태·구조 잠금, 질문 유형과 선택지를 확인한다. 응답자에게 문서 조회권은 주지 않는다. 유효하지 않거나 회수한 주소는 같은 안내를 반환한다.
4. 공개 제출은 같은 출처에서만 받는다. 이번 구현의 기술적 기본값은 요청 본문 64 KiB와 원본별 최근 60초 내 비회원 승인 30건이다. 각각 초과 시 413과 429를 반환한다. 주소를 교체해도 직전 승인 건수를 포함한다. 원본별 요청 ID와 내용 지문이 같은 재전송은 한도보다 먼저 확인해 추가 저장 없이 성공 처리한다.
5. 회원 제출과 행 저장·검증 경로를 공유한다. 비회원 응답은 `docs_changes.actor_id`에 NULL을 기록하며 비회원 폼 변경 표시와 페이지가 있는 경우에만 허용한다. 기존 회원 이력과 별도로 원본별 요청 ID의 중복을 제한한다. 복제와 복원 ZIP에는 응답 행만 포함하고 활성 링크는 포함하지 않는다.

**4.6 보기 회원의 댓글·제안 권한**

1. 소유자가 S-07의 `PUT /api/v1/drive/files/{fileId}/shares/{memberId}`에서 `role`, `downloadAllowed`와 함께 `commentAllowed`와 `suggestionAllowed`를 각각 저장한다. 두 값은 생략하면 거짓이다. 기존 회원 공유 목록 GET과 저장 응답에 두 값을 포함한다. DELETE로 공유를 해제하면 추가 권한도 지운다. 재공유할 때 이전 권한을 상속하지 않는다.
2. 추가 권한은 나루닥스가 공개된 상태에서 활성 문서의 소유자가 다운로드를 명시적으로 허용한 보기 회원에게만 부여한다. 일반 파일·편집 역할·다운로드 금지에 추가 권한을 요청하면 422로 거부한다. 공개 링크 요청에는 두 필드를 받지 않는다. 편집 권한은 기존 규칙을 유지한다.
3. `GET /api/v1/docs/documents/{id}`의 `canComment`와 `canSuggest`는 **보기 회원에게 별도로 허용한 범위**를 표시한다. 소유자·편집자, 잠긴 페이지, 보관·휴지통과 읽기 전용 행에서는 거짓이다. 문서 접근 회수, 다운로드 금지 보기 또는 숨긴 행은 원문을 반환하지 않는다. 행·열 제한과 편집 권한, 복원 ZIP 접근은 그대로 적용한다. 댓글 작성과 제안 작성·수락·거절은 아래 페이지별 권한을 따른다.
4. [이행](../crates/naru-adapters/migrations/20261217000001_docs_review_access.sql)은 기존 회원 공유에 기본값이 거짓인 두 열을 추가한다. 생성 열 `review_file_id`에 문서 외래 키를 걸어 추가 권한이 있는 공유는 나루닥스 파일만 가리키도록 제한한다. 보기 역할과 다운로드 조건은 DB에서도 확인한다.
5. `/live` 구독은 본문 순번이 같아도 추가 권한이 바뀌면 재조회 신호를 보낸다. 보기 기기는 마지막 수신 순번이 반복되면 이전 권한 표시를 숨기고 현재 페이지의 권한을 다시 조회한다. 먼저 시작된 조회의 지연 응답을 폐기한다. 권한 변경으로 문서 순번을 올리지 않는다. 문서 열람권을 잃거나 역할이 달라지면 기존 구독을 닫는다.

**4.6 페이지·행·피드 댓글**

1. `GET /api/v1/docs/documents/{id}/threads`는 루트, `?pageId={pageId}`는 하위 페이지와 행 페이지의 대화를 읽는다. 피드는 행 페이지와 같은 스레드를 사용한다. 원문 열람이 불가능하거나 상위 행이 숨겨졌거나 보관·휴지통에 있으면 404다. 잠금·읽기 전용은 읽기만 가능하다. 표와 본문 스냅샷에는 댓글과 개수를 넣지 않는다.
2. 같은 경로의 `POST`는 `changeId`와 `action`을 받는다. 소유자·편집자·댓글을 허용한 보기 회원은 작성(`create`), 답글(`reply`), 반응(`react`)을 할 수 있다. 편집자와 현재 작성권이 있는 원글 작성자가 스레드 버전 확인 후 해결하거나 재개한다(`resolve`). 해결하면 재개 전까지 대화를 읽기만 한다. 세션 없음은 401, 권한과 위조 방지 검증 실패는 403, 중복 ID의 다른 명령과 버전·상태 충돌은 409, 공백·2,000자 초과·잘못된 반응은 422로 처리한다.
3. 응답에는 현재 세션과 작성 가능 여부, 스레드별 해결 권한·상태·버전, 댓글별 작성자 표시 이름·내 글 여부·작성 시각·본문·반응 수와 내 선택만 담는다. 읽기는 세션을 연장하지 않으며 응답을 저장하지 않는다.
4. [이행](../crates/naru-adapters/migrations/20261218000002_docs_threads.sql)에서 `docs_threads`는 문서와 페이지에 연결한다. 루트의 페이지 ID는 비워 두고 원글과 답글은 `docs_thread_comments`, 반응은 `docs_thread_reactions`에 기록한다. 문서를 잠근 뒤 권한을 확인하고 `docs_thread_changes`에 회원별 변경 ID와 대상·명령의 해시를 저장한다. 같은 명령은 재실행하지 않는다. 열린 댓글 창은 2초마다 상태를 다시 읽는다.
5. 본문 편집 순번을 유지하고 문서의 `thread_seq`를 올린다. [복원 ZIP](../crates/naru-adapters/src/persistence/docs_packages.rs) 대상 선택·생성·게시와 소유자 다운로드는 본문·댓글 버전과 제목을 모두 비교한다. `document.json`에 스레드와 대화·반응을 보존하며 작성자와 반응자는 문서별 해시로 구분한다. Markdown과 CSV 및 페이지 사본에는 넣지 않는다. 계정을 영구 삭제하거나 감사용 회원 행만 남기면 작성자 연결, 해당 반응과 재전송 기록을 지우고 영향을 받은 문서의 댓글 버전을 올린다.

**4.6 본문 선택 영역 댓글**

1. 기존 `POST /api/v1/docs/documents/{id}/threads`의 `create`에 선택적으로 `anchor`를 보낸다. 페이지는 기존 `pageId`로 지정하고 한 블록의 `blockId`, 문서 순번 `baseSeq`, UTF-16 기준 시작·끝 위치 `start`, `end`와 선택한 `quote`를 받는다. 끝 위치는 제외한다. 현재 페이지와 문서 권한을 먼저 판정하고 버전·선택문 불일치는 409, 잘못된 범위·공백은 422, 다른 페이지·동기화 참조 등 대상이 아닌 블록은 404로 거부한다.
2. 기존 응답의 스레드별 `anchor`는 연결된 위치만 `state=active`와 현재 원문 범위 `range`를 담는다. 겹친 편집과 확실하지 않은 변경은 `changed`, 선택 전체·블록 삭제는 `deleted`로 표시하며 둘 다 원문과 이동 좌표를 제공하지 않는다. 페이지 댓글은 기존 응답을 유지한다.
3. [위치 이행](../crates/naru-adapters/migrations/20261218000003_docs_thread_ranges.sql)은 `docs_threads`에 블록 ID·최초 순번·시작·끝·연결 상태를 추가한다. 페이지 댓글은 모두 비워 둔다. 선택문은 원문에서 그때마다 읽고 재전송 검사에는 요청 지문만 보관한다. 권한을 다시 판정한 뒤 동일 작성자의 같은 명령이면 현재 대화를 반환한다.
4. 블록 저장과 같은 트랜잭션에서 지연 트리거가 `docs_changes`의 승인 위치·삭제 길이·삽입 길이와 이전 블록 순번을 확인한다. 앞에서 편집한 길이 차이만큼 이동하고 끝에 붙인 글은 포함하지 않는다. 선택과 겹치거나 승인 위치를 확인할 수 없으면 좌표를 지우고 기록으로 남긴다. 위치나 상태가 바뀌면 스레드 버전을 올린다. 본문 변경이므로 ZIP의 최신성은 문서 순번으로 구분한다.
5. 복원 ZIP의 `document.json`에서 `threads[].anchor.baseSeq`는 최초 선택 순번이고 위치는 `snapshotSeq` 시점이다. 원문을 중복 보관하지 않고 기록에는 좌표를 담지 않는다. 이전 페이지 댓글과 같은 다운로드·사본 제한을 적용한다.

**4.6 행 속성 댓글**

1. 행 페이지와 피드에서 같은 `GET /api/v1/docs/documents/{id}/threads?pageId={rowPageId}`를 사용한다. 같은 경로의 `POST`에서 새 대화는 `action=create`, `changeId`, `text`와 `propertyId`를 보낸다. 본문 선택 `anchor`와 동시에 보내면 422다. 답글·반응·해결·재개는 대상 대화에서 속성을 확인한다.
2. 문서를 잠그고 원문·상위 페이지·행 권한과 현재 행 원본의 속성 목록을 확인한다. 숨김·다른 원본·삭제된 대상은 404, 페이지 잠금·행 또는 속성 읽기 전용·댓글 작성권 없음은 쓰기에 403이다. 구조 잠금은 속성 구조의 변경만 제한한다. 재전송에도 현재 권한을 적용하고 변경 번호 재사용과 해결 버전 충돌은 409로 거부한다.
3. 응답의 `headSeq`는 문서 순번이고 스레드의 `canWrite`는 해당 대상의 작성 권한이다. `anchor.state=property`이면 `propertyId`로 현재 속성을 찾는다. 숨긴 대상은 대화와 개수에서 빼고 삭제 후에는 소유자에게만 `deletedProperty` 상태로 읽기 전용 기록을 제공한다. 삭제된 속성 ID·이름·값은 제공하지 않는다.
4. 행 상세의 필드 판정을 [공통 속성 조회](../crates/naru-adapters/src/persistence/docs_properties.rs)에서 재사용한다. 관계의 반대편 열·계산 입력 제한도 확인하고 `writableProperties`에는 댓글을 작성할 수 있는 속성 ID만 담는다. 피드와 행 화면은 문서·권한 순번별로 조회를 분리하며 늦은 응답에서 이전 속성 대화와 개수를 표시하지 않는다.
5. [속성 댓글 이행](../crates/naru-adapters/migrations/20261218000004_docs_property_threads.sql)에서 `docs_threads.property_id`는 행 원본의 현재 속성을 가리킨다. 속성을 삭제할 때 연결을 비우고 `property_deleted`를 켜며 버전과 문서 댓글 순번을 올린다. 기존 열 제한의 연쇄 삭제와 무관하게 공유 회원의 조회와 재전송을 차단한다. 복원 ZIP의 `document.json`은 연결 중인 속성 ID와 삭제 기록 상태를 구분한다.

**4.6 본문 삽입·삭제 제안**

1. [제안 API](../crates/naru-http/src/routes/docs_suggestions.rs)의 `GET /api/v1/docs/documents/{id}/suggestions`는 선택한 `pageId`의 목록을 읽는다. 생략하면 루트다. 응답은 `headSeq`, `sessionId`, `canPropose`, `canDecide`, `suggestions`를 포함한다. 대기 중인 항목만 현재 위치와 현재 선택문 또는 삽입할 글을 전달한다. 회원 ID와 이메일은 제공하지 않는다. 창이 열린 동안 2초마다 확인하고 세션·권한·본문 순번이 달라지면 지난 응답을 표시하지 않는다.
2. 같은 경로에 `POST`로 `changeId`와 `action`을 보낸다. `insert`는 `anchor`에 현재 블록 ID·문서 순번·같은 UTF-16 시작과 끝·빈 인용문을 보내고 `text`에 공백만으로 이루어지지 않은 2,000자 이내의 글을 보낸다. `delete`는 기존 선택 영역 댓글과 동일한 `anchor`를 보낸다. `decide`는 `suggestionId`, 검토한 `baseSeq`, 수락 여부 `accept`를 보낸다. 성공과 동일 요청 재전송은 204다.
3. 문서와 파일을 잠그고 회원·세션·서비스·공유, 상위 페이지와 행 제한을 재조회한다. 원문 열람권이 있어야 하며 소유자·편집자와 제안 허용 회원만 등록하고 편집 권한이 있어야 처리한다. 로그인 필요는 401, 권한 부족·위조 방지 실패는 403, 원문 접근 불가·다른 페이지·동기화 참조는 404, 순번·내용·처리 경합이나 변경 번호 재사용은 409, 잘못된 범위·길이는 422다.
4. [제안 저장소](../crates/naru-adapters/src/persistence/docs_suggestions.rs)는 대기 중인 제안만 한 번 처리한다. 수락은 같은 트랜잭션에서 문단 저장 경로의 범위 편집·서식 보정, 이력, 위키 검증 해제, 본문 순번과 댓글 위치 갱신을 거친다. 실시간 문서 갱신은 기존 본문 순번을 사용한다. 등록·거절은 본문 순번을 유지한다.
5. [제안 이행](../crates/naru-adapters/migrations/20261218000005_docs_text_suggestions.sql)의 `docs_suggestions`는 원문을 저장하지 않고 등록 순번, 페이지·블록, 현재 범위와 삽입 내용, 상태, 수락 순번을 둔다. 승인 이력의 실제 편집 위치로 범위를 보정한다. 겹침·같은 지점 입력·이력 누락·블록 제거는 적용할 수 없는 기록으로 바꾼다. `docs_thread_changes`에서 같은 회원의 변경 번호와 명령 지문을 확인한다. 제안 변경·작성자 익명화 시 `thread_seq`를 올려 이전 ZIP과 늦게 완료된 작업을 차단한다. 소유자 전용 복원 ZIP의 `document.json`에 제안과 문서별 작성자 키를 포함하며 공유 권한과 재전송 정보는 넣지 않는다.

**4.6 본문 서식 제안**

1. [제안 API](../crates/naru-http/src/routes/docs_suggestions.rs)의 `GET /api/v1/docs/documents/{id}/suggestions?includeFormatting=true`는 서식 제안도 반환한다. 하위·행 페이지는 `pageId`를 함께 지정한다. 기존 화면이 삭제 제안으로 표시하지 않도록 새 옵션을 생략하면 삽입·삭제만 반환한다. 서식 제안은 `format` 객체가 있고, 검토 중일 때만 현재 선택문과 위치가 있다.
2. 같은 경로에 `POST`로 `action=format`, `changeId`, 삭제 제안과 같은 `anchor`, `format`을 보낸다. `format.kind`는 `bold`, `italic`, `underline`, `strike`, `code`, `color`, `highlight` 중 하나다. `remove`는 해제 여부이고, 색을 지정할 때만 `value`에 `blue`, `red`, `green`, `amber` 중 하나를 보낸다. 권한과 `decide` 처리 방식은 삽입·삭제와 같다. 잘못된 범위·서식은 422, 실제 변화가 없거나 오래된 요청은 409다.
3. [서식 이행](../crates/naru-adapters/migrations/20261218000006_docs_format_suggestions.sql)은 `docs_suggestions.format`에 종류·동작과 필요한 색상만 JSONB로 보관한다. 기존 제안은 NULL이다. 본문 변화는 기존 위치 보정을 거친다. 서식만 바뀌면 같은 종류를 선택 경계에서 잘라 비교한다. 일부라도 달라지면 위치를 비우고 `changed`로 옮긴다. 다른 종류 또는 선택 바깥 변화는 새 문서 순번으로 다시 확인한 뒤 수락할 수 있다.
4. [서식 지정·해제](../crates/naru-core/src/application/docs_inline.rs)로 등록 전과 수락 직전에 검증한다. 수락은 제안 트랜잭션 안의 저장점에서 [기존 블록 명령](../crates/naru-adapters/src/persistence/docs_blocks.rs)을 실행한다. 권한·문서 순번 재확인, 구조 순번과 변경 이력, 위키 검증 해제, 제안 처리와 재전송 기록이 함께 확정된다. 거절은 본문과 적용된 서식을 그대로 둔다. 소유자 전용 복원 ZIP은 기존 제안 형식을 유지하며 서식 제안에만 `format`을 추가한다.

**4.6 페이지 댓글 구독과 알림함**

1. [구독 API](../crates/naru-http/src/routes/docs_threads.rs)는 문서 아래 `GET /subscription`으로 현재 회원의 `enabled`·`version`·`sessionId`를 반환한다. 하위·행 페이지에는 `pageId`를 지정하고 루트는 생략한다. 최초 상태는 해제, 버전은 null이다. `PUT`으로 목표 상태와 마지막 버전을 보낸다. 본인만 변경할 수 있다. 같은 상태는 200으로 다시 반환하며 다른 기기에서 바뀐 설정을 오래된 버전으로 덮어쓰면 409다. 인증 실패 401, 정지 또는 위조 방지 검증 실패 403, 서비스·문서·페이지 접근 불가 404, 잘못된 입력 422다.
2. [구독 이행](../crates/naru-adapters/migrations/20261218000007_docs_page_subscriptions.sql)은 `docs_page_subscriptions`에 문서·페이지·회원별 설정 한 건을 두고 `docs_comment_notifications`에 구독 버전과 댓글별 한 건을 기록한다. 공유 삭제·원문 열람 불가 전환과 구독 해제는 버전을 교체하고 이전 알림을 지운다. 버전은 오래된 변경을 막기 위해 해제 뒤에도 보관한다. 개인 기록은 본문·댓글 순번을 바꾸지 않고 사본·복원 ZIP에 싣지 않는다.
3. [전달](../crates/naru-adapters/src/persistence/docs_subscriptions.rs)은 댓글·답글을 저장하는 거래 안에서 처리한다. 회원별 구독은 로그인 기기 수와 관계없이 유지한다. 작성자를 제외한 해당 페이지의 구독자 중 현재 계정·공유·상위 행을 검사하고 속성 댓글은 [댓글과 같은 열 판정](../crates/naru-adapters/src/persistence/docs_threads.rs)을 거친다. 공유 잠금 뒤 유효한 구독 버전만 다시 잠그므로 동시에 회수된 회원을 빼고 댓글을 저장할 수 있다.
4. [통합 목록과 읽음](../crates/naru-adapters/src/persistence/docs_notifications.rs)은 본인에게 현재 보이는 항목만 집계·정렬·페이지 분할한다. `kind`가 `comment`, `reply` 또는 `mention`이면 `commentId`가 포함되며 루트는 `pageId`가 null이다. 삭제된 속성, 보관·휴지통, 숨긴 상위 행과 열의 알림은 목록·미확인 수·읽음에서 함께 제외한다. 숨김 중에는 새 알림을 쌓지 않는다. 기존 수신분은 접근이 복구되면 다시 보인다.
5. [구독 버튼](../web/src/docs/PageSubscription.tsx)은 댓글 창에서 2초마다 본인의 설정을 확인한다. [알림함](../web/src/docs/Notifications.tsx)은 읽음 응답과 다시 조회한 현재 항목이 모두 일치할 때만 미저장 이동 검사를 거쳐 페이지를 연다. 주소 조각의 댓글 식별자는 화면에서 지우고, 현재 읽을 수 있는 대화 안에서만 해당 글에 초점을 둔다.

**4.6 댓글과 답글의 회원 멘션**

1. [후보 조회](../crates/naru-http/src/routes/docs_threads.rs)는 문서 아래 `POST /threads/mention-choices`에 표시 이름 전체 `name`을 보낸다. 하위·행 페이지는 `pageId` 쿼리를 지정한다. 속성에 새 글을 쓸 때는 본문에 `propertyId`, 답글은 `threadId`를 지정한다. 댓글 작성과 같은 권한을 확인하며 세션 식별자와 `items`를 저장 금지 응답으로 반환한다. 인증 실패 401, 위조 방지·작성 권한 실패 403, 접근 불가 404, 해결된 대화 409, 잘못된 입력 422다.
2. [후보 판정](../crates/naru-adapters/src/persistence/docs_comment_mentions.rs)은 담당자 선택의 이름 검사와 반환 형식을 따른다. 작성자를 제외하고 같은 문서의 소유자 또는 원문을 열 수 있는 공유 회원 중 현재 페이지와 상위 행·속성을 확인한다. 일치하는 이름과 문서별 8자리 구분 코드 `label`, 작성자·문서·페이지·속성·답글 대상·이름·공유 시점에 묶인 `choice`만 최대 10건 반환한다. 이메일·계정 ID·전화번호 형태는 표시하지 않는다. 후보가 없거나 볼 수 없으면 빈 목록이다.
3. `POST /threads`의 `create`·`reply`에 선택값 `mention` 하나를 생략하거나 지정한다. [저장](../crates/naru-adapters/src/persistence/docs_threads.rs) 시 대상의 계정·공유를 잠그고 다시 확인한다. 오래된 선택값은 댓글과 알림을 함께 취소하고 409를 반환한다. 기존 요청은 재전송 지문을 유지한다. `mentioned`와 `mentionedMe`만 댓글 응답에 추가한다.
4. [이행 SQL](../crates/naru-adapters/migrations/20261218000008_docs_comment_mentions.sql)은 문서별 구분값 `mention_scope`, 댓글의 `mentioned`, 댓글별 개인 수신 내역 `docs_comment_mentions`를 추가한다. [구독 전달](../crates/naru-adapters/src/persistence/docs_subscriptions.rs)에서 멘션 수신자를 빼고 기존 `docs_inbox`에서 `kind=mention`을 함께 집계한다. 열람과 읽음은 기존 페이지·상위 행·속성 정책을 거친다. 구독을 해제해도 수신 기록은 남으며 원문 공유 회수·회원 영구 삭제 시 폐기한다. [복원 ZIP](../crates/naru-adapters/src/persistence/docs_packages.rs)은 멘션한 댓글에만 `mentioned=true`를 넣는다.
5. [입력 화면](../web/src/docs/CommentMention.tsx)은 이름을 바꾸거나 창을 닫으면 검색을 중단하고 세션이 다른 결과를 폐기한다. 자유 문구에서의 자동 인식과 외부 발송은 지원하지 않는다.

**4.6 댓글과 답글의 공유 편집자 멘션**

1. [댓글 API](../crates/naru-http/src/routes/docs_threads.rs)는 댓글을 쓸 수 있는 소유자에게만 `canMentionEditors=true`를 돌려준다. 문서 아래 `POST /threads/editor-mention`에 빈 객체, 속성 댓글의 `propertyId` 또는 답글의 `threadId`를 보낸다. 하위 페이지는 `pageId` 쿼리를 붙인다. 세션과 요청 위조 방지, 서비스, 소유권, 페이지·상위 행·속성·답글 상태를 검사한다. 200 응답은 저장을 금지하며 세션 식별자와 `choice`만 담는다. 로그인 필요 401, 권한·위조 방지 실패 403, 접근 불가 404, 해결된 대화·수신자 없음 409, 대상 중복·임의 회원 지정 422다.
2. [대상 확정](../crates/naru-adapters/src/persistence/docs_comment_mentions.rs)은 작성자를 제외한 활성 공유 편집자의 계정과 공유를 회원 순으로 잠근다. 숨긴 상위 행과 속성을 걸러내고 문서별 비공개 구분값, 작성자·페이지·속성·대화, 대상과 공유 생성·변경 시각을 묶은 선택값을 만든다. `POST /threads`의 `create`·`reply`는 기존 `mention` 하나에 개인 또는 그룹 선택값을 받는다. 소유권을 확인하고 전송 시점에 다시 계산한다. 수신자 없음은 `NO_SHARED_EDITORS`, 범위 변경은 `EDITOR_GROUP_CHANGED`로 409를 반환하며 댓글과 알림을 함께 취소한다. 성공 요청은 같은 변경 식별자로 재전송해도 다시 알리지 않는다.
3. [이행 SQL](../crates/naru-adapters/migrations/20261218000009_docs_editor_mentions.sql)은 댓글과 수신 내역에 기본값이 거짓인 `editor_mention`을 추가한다. `docs_comment_mentions`의 기본 키에 수신자를 포함하고 개인 멘션은 부분 고유 인덱스로 댓글당 한 건만 허용한다. 같은 댓글의 수신자는 구독 발송에서 제외한다. `docs_inbox`는 현재 편집 공유를 검사하며 목록과 읽음 처리에 페이지·행·열 정책을 적용한다. 편집 역할을 잃으면 그룹 수신 내역을 지운다. 원문 열람 공유가 유지되면 개인 멘션은 남는다.
4. 알림함에는 `kind=editorMention`을 반환한다. 댓글에는 `editorMention`과 본인의 `mentionedMe`만으로 그룹 여부와 수신 여부를 알린다. 수신자 명단과 인원수는 제공하지 않는다. 복원 ZIP에는 해당 댓글에만 `mentioned=true`, `editorMention=true`를 보존한다. 사본과 ZIP은 개인 수신 내역과 선택값을 제외한다.

**4.6 페이지별 내 리마인더**

1. [리마인더 API](../crates/naru-http/src/routes/docs_reminders.rs)는 문서 아래 `GET /reminder`로 본인의 세션 식별자, 설정 버전 `version`, UTC 시각 `at`, IANA 시간대 `timeZone`, 도래 여부 `due`와 읽음 여부 `read`를 반환한다. 루트에는 쿼리를 생략하고 하위·행 페이지는 `pageId`로 지정한다. 최초 조회도 문서·페이지·회원과 공유 행에 묶인 버전을 반환하며 DB에는 행을 만들지 않는다.
2. `PUT /reminder`에 마지막 버전과 `action=set`, 현지 시각 `local`(YYYY-MM-DDTHH:mm), `timeZone`을 보내 설정·변경한다. 취소는 버전과 `action=cancel`을 보낸다. [시간 검증](../crates/naru-core/src/application/docs_reminders.rs)은 현지 시각이 정확히 한 UTC 시점에 대응하는지 확인한다. [저장](../crates/naru-adapters/src/persistence/docs_reminders.rs)은 문서와 권한을 잠근 뒤 DB 시계로 미래인지 확인한다. 같은 상태 재전송은 버전을 유지한다. 인증 필요 401, 계정·요청 위조 방지 실패 403, 열람 불가 404, 변경 충돌 409, 잘못된 시간·추가 필드 422다.
3. [이행](../crates/naru-adapters/migrations/20261218000010_docs_page_reminders.sql)은 `docs_page_reminders`에 문서·페이지·회원당 한 건을 두며 루트의 NULL도 동일하게 처리한다. `docs_inbox`에서 도래한 버전 한 건을 `kind=reminder`로 조회한다. 별도 발송 작업이나 기기별 알림 복사가 없다. 현재 원문 권한과 상위 행, 드라이브 경로, 계정 및 서비스를 확인한다. 공유 회수와 회원 영구 정리 시 삭제한다. 일시 제한 중인 예약은 보류하고 시각이 지난 뒤 복구하면 새 버전으로 취소한다.
4. [화면](../web/src/docs/PageReminder.tsx)은 알림함을 연 동안 2초마다 다시 조회한다. [읽음 처리](../web/src/docs/Notifications.tsx)는 기존 알림 API로 버전과 현재 권한을 확인하고, 페이지를 열 때 최신 목록에 같은 버전이 있어야 이동한다. 본문·댓글 순번, 복원 ZIP과 사본은 변경하지 않는다.

**4.6 문서 권한 요청**

1. 로그인한 신청자가 `/api/v1/docs/documents/{id}` 아래 `POST /access-request`에 `kind`를 보낸다. 열람(`view`)은 문서 유무와 무관하게 200과 임의 요청 ID를 반환한다. 원문을 여는 보기 회원만 `comment`, `suggestion`, `edit` 중 하나를 추가로 신청할 수 있다. 요청에 자유 입력을 받지 않는다.
2. `GET /access-request`는 현재 세션 식별자와 본인의 요청 ID·종류·상태·만료 시각(유닉스 초)을 반환한다. 신청이 없으면 요청 값은 비어 있다. `DELETE /access-request/{request}`는 본인의 대기 요청만 취소한다. 같은 신청을 재전송하면 결과가 유지된다. 처리 결과를 확인한 뒤 다시 신청할 때는 그 ID를 `previousId`로 보낸다.
3. 소유자만 `GET /access-requests`에서 대기 중인 요청 ID·종류·만료 시각과 표시 이름을 본다. 원문 이메일을 포함하지 않는다. `PUT /access-requests/{request}`로 요청한 `kind`를 확인하고 `approve`와 `downloadAllowed`를 승인 시 모두 참, 거절 시 모두 거짓으로 보낸다. 문서·파일·회원·기존 공유·요청을 잠그고 처리 직전 권한과 만료를 검사한다. 승인 시 드라이브의 회원 공유 저장과 결과 기록을 함께 커밋한다. 댓글·제안은 다른 허용을 유지하고 편집 전환 시 보기 전용 설정을 해제한다. 거절은 공유를 변경하지 않는다.
4. [이행](../crates/naru-adapters/migrations/20261218000001_docs_access_requests.sql)에서 `docs_access_requests`의 신청자와 주소 쌍을 고유하게 둔다. 주소와 실제 연결 문서를 분리한다. 공유 변경·회수, 회원 정지·탈퇴, 문서와 상위 폴더의 휴지통 이동은 처리 연결을 끊는다. 신청자는 연결 여부를 구별할 수 없으며 기존 대기를 취소한 뒤 재신청할 수 있다. 신청부터 7일이 지난 요청과 결과는 조회·승인에서 제외하고 다음 신청 때 정리한다. 신청자 단위로 동시 접수를 직렬화해 미만료 주소를 50개로 제한한다.
5. 비로그인은 401, 위조 방지 검증 실패는 403, 접근 불가는 404, 중복 처리·만료·다른 종류의 대기 요청은 409, 잘못된 권한·동의 또는 한도 초과는 422다. 조회로 세션을 연장하지 않고 응답은 저장하지 않는다. 화면은 2초마다 요청 상태를 다시 확인하고 구독으로 문서 권한을 갱신한다. 열람과 편집 승인 후에는 문서를 다시 연다.

**후속 설계**

- **조회와 계산**　DB 원본·속성·행 페이지와 보기 설정을 분리한다. 동일 원본의 서로 다른 보기에서 같은 행 ID를 쓴다. 관계·수식·롤업의 의존성을 추적해 변경된 값만 다시 계산하고 순환·삭제된 대상을 오류로 표시한다. 공동 편집 엔진은 아직 선정하지 않았다.
- **권한**　서버에서 드라이브 권한과 문서·행·열 규칙의 교집합을 적용한다. 댓글·제안은 보기 사용자에게 명시적으로 허용하는 별도 동작이다. 검색·역링크·집계·관계·동기화 블록·실시간 전송·이력·내보내기도 같은 제한을 따른다. 제한된 사용자는 전체 원본이나 복원 ZIP을 받지 않는다. 다운로드 금지 시 변환한 미디어만 재생하고 변환할 수 없으면 원본 대체를 금지한다.
- **협업**　댓글·제안은 페이지·블록·텍스트 범위·속성 ID에 연결한다. 변경 후 위치를 재계산하고 사라진 대상은 기록으로 남긴다. 제안 수락·거절은 권한을 확인해 한 번만 반영한다. 접속자·커서는 일시 상태로 관리한다.
- **폼과 자동화**　폼은 공개한 질문만 조회하고 제출 전용 권한으로 행을 생성한다. DB 버튼·행 변경·반복 일정은 서비스 노출과 실행 주체의 현재 권한을 다시 확인한다. 실행 키로 재시도 중복을 막고 연쇄 실행의 순환을 제한한다. 가져온 자동화는 멈춘 상태로 시작한다. AI, MCP, 웹훅과 외부 실행은 별도 결정까지 연결하지 않는다.

---

## 5. PostgreSQL 핵심 데이터 모델

아래는 목표 모델이다. `docs_documents`·`docs_blocks`·`docs_changes`의 문단 저장 구조는 [추가 마이그레이션](../crates/naru-adapters/migrations/20261213000001_docs.sql)에 있다. 회원별 `docs_storage_folders`와 용량 조회 뷰 `docs_drive_entries`는 [첫 문서 마이그레이션](../crates/naru-adapters/migrations/20261213000003_docs_entry.sql)에 있다. 복원 버전의 `docs_packages`와 파일 정리 대기열 `docs_package_cleanup`은 [패키지 마이그레이션](../crates/naru-adapters/migrations/20261213000005_docs_packages.sql)에 있다. 전체 페이지 원본·제목 속성·행은 [원본 마이그레이션](../crates/naru-adapters/migrations/20261214000008_docs_databases.sql)에 있다. 보기 등 후속 항목은 설계 후보다.

| 그룹 | 테이블 | 핵심 역할 및 제약 |
| --- | --- | --- |
| **회원·세션** | `members` | `id`, `google_subject`(UNIQUE), `google_name`, `google_email`, `photo_url`, `suspended`, `withdrawn_at` |
| | `member_settings` | `member_id`(PK), `display_name`(UNIQUE, 탈퇴 30일 예약), `language`(`ko`/`en`), `theme`(`system`/`light`/`dark`) |
| | `sessions` | `id`(PK, `sid`), `member_id`, `credential_digest`(SHA-256), `login_started_at`, `last_activity_at`, `data_restored` |
| **나루닥스 문서** | `docs_documents` · `docs_blocks` · `docs_attachments` | 드라이브 파일과 루트 문서 연결, 블록 계층·순서·참조, 첨부 객체와 해시 |
| **편집·복원** | `docs_changes` · `docs_snapshots` | 문서별 순번·변경 ID 중복 방지, 드라이브 버전과 복원 시점 대응 |
| **DB** | `docs_databases` · `docs_properties` · `docs_rows` · `docs_property_values` · `docs_views` · `docs_view_rules` · `docs_forms` | 속성·행 페이지·관계·보기·폼 정의, 개인·공용 구분 |
| **협업** | `docs_access_rules` · `docs_threads` · `docs_suggestions` · `docs_notifications` · `docs_page_subscriptions` · `docs_comment_notifications` · `docs_comment_mentions` · `docs_page_reminders` | 제한 규칙, 댓글·제안 대상과 상태, 구독·알림 |
| **업무** | `docs_automations` · `docs_runs` | 반복 템플릿·내부 작업의 조건, 실행 주체·중복 방지 키·결과 |
| **카탈로그** | `categories` | `id`, `name`(UNIQUE, 규격 길이 제한), `sort_order` (초기 시드: 문서·저장소) |
| | `catalog_revision` | `singleton`(항상 참인 기본 키), `revision`(UUID). 현재 버전 한 행을 보관한다. |
| | `services` | `id`, `slug`, `name`, `category_id`(단일 카테고리), `kind`(`native`/`oss`), `visible` (전환 목표 `naru-docs`와 `drive` 모두 `native`) |
| **드라이브·공유** | `drive_items` | 폴더·파일 공통 트리(`owner_id`, `parent_id`, `kind`, `name`, `trashed_at`, `original_parent_id`) |
| | `drive_files` | 파일 메타(`item_id`, `current_revision_id`, `mime_type`, 문서 종류, `thumbnail_status`, `thumbnail_key`) |
| | `file_revisions` | 버전 이력(`file_id`, `revision_no`, `object_key`, `size_bytes`, `sha256`, `created_at` — 최근 10개·30일 보관) |
| | `docs_storage_folders` | 회원별 나루닥스 저장 폴더(`member_id` PK, `folder_item_id`) |
| | `member_file_shares` | 회원 공유(`file_id`, `grantee_member_id`, `role`(`view`/`edit`), `download_allowed`, `comment_allowed`, `suggestion_allowed`) |
| | `public_file_links` | 비회원 공개 링크(`file_id` UNIQUE, `link_key_digest` 128비트+, `enabled`, `download_allowed`) |
| **운영·감사·잡** | `admin_audit_logs` | 관리자 정지/해제·서비스 숨김/노출 감사 기록(`actor_id`, `action`, `target_type`, `target_id`, `request_id`, `occurred_at`) |
| | `expiry_object_cleanup` · `docs_package_cleanup` | [회수 예약](../crates/naru-adapters/migrations/20261214000005_retention_expiry.sql)과 재시도 시각 |
| | `deletion_events` | 백업 복원 후 탈퇴·휴지통 영구 삭제를 재적용하기 위한 삭제 원장(FK 없이 보존) |
| | `background_jobs` | 썸네일·만료 삭제·임시 파일 정리·백업·경보 등 멱등 잡 상태 테이블 |

기존 `oidc_*` 테이블은 별도 의존성 확인 전까지 유지한다. `is_litpage_doc`와 `litpage_storage_folders`는 실제 사용 데이터와 소유권을 조사해 신규 형식과 대응시킨다. 빈 DB 설치와 기존 DB 업그레이드를 모두 검증한다. 분할 업로드는 `upload_sessions`와 `upload_parts`를 사용한다.

---

## 6. API 계약 개요 (`/api/v1` 및 운영)

[현재 라우터](../crates/naru-http/src/lib.rs)와 구분해 아래에 목표 계약을 적는다. 나루닥스 복원은 구현 전이다. 실제 연결 가능 여부는 [화면별 준비 상태](04-CHECKLIST.md#화면별-준비-상태)를 따른다.

- **공통 오류 응답**: `{ "code": "ERROR_CODE", "message": "공개 안내", "requestId": "..." }` (`X-Request-Id` 헤더와 동일)
- **주요 엔드포인트 그룹**:
  - **Auth**: `GET /auth/google/start`, `GET /auth/google/callback`, `GET /auth/session`, `POST /auth/session/refresh`, `POST /auth/logout`
  - **Account**: `GET/PATCH /account/profile`, `DELETE /account`
  - **Catalog & Legal**: `GET /catalog/categories`, `GET /catalog/services`, `GET /legal/{document}` (`terms`/`privacy`/`licenses`, `?lang=ko|en`)
  - **Drive**: `GET /drive/items` (breadcrumbs 포함), `GET /drive/shared-with-me`, `POST /drive/folders`, `PATCH /drive/folders/{id}`, `POST /drive/uploads/file`, `POST /drive/uploads/folder` *(+ Cloudflare 예외 시 `/drive/uploads/sessions/*`)*, `GET /drive/files/{id}/download`, `GET /drive/files/{id}/view`, `GET /drive/files/{id}/thumbnail`
  - **Trash**: `DELETE /drive/items/{id}`, `GET /drive/trash`, `POST /drive/trash/{id}/restore`
  - **Sharing & PublicLinks**: `POST /drive/files/{id}/share-recipient-lookup`, `GET/PUT/DELETE /drive/files/{id}/shares[/{memberId}]`, `GET /drive/files/{id}/edit-content`, `POST /drive/files/{id}/revisions`, `GET/PUT/DELETE /drive/files/{id}/link`, `GET /public/links/{linkKey}[/view|/download]`
  - **나루닥스 문단 저장**　`GET /docs/documents/{id}`, `POST /docs/documents/{id}/changes`, `GET /docs/documents/{id}/live`(WebSocket).
  - **나루닥스 블록 변경**　`POST /docs/documents/{id}/blocks`에 `changeId`, `blockId`, `baseSeq`, `operation`을 보낸다. `operation.action`은 `add`, `duplicate`, `delete`, `split`(UTF-16 단위 `offset`), `move`(같은 부모 아래 대상 형제의 0부터 시작하는 문서 내 `position`), `indent`, `outdent`, `convert`(`kind`), `setChecked`(`checked`), `batch`, `undo`, `redo` 중 하나다. 승인 순번 `seq`를 반환하며 단일 블록 생성 시 `createdBlockId`도 제공한다.
    - 문서 조회 시 각 블록에 `checked`를 반환한다. `setChecked`는 목표 상태를 불리언으로 보낸다. 같은 `changeId` 재전송은 최초 승인을 반환하고 체크리스트 이외의 대상은 422로 거부한다.
    - `batch`는 `operation.ids`에 선택한 ID를 문서 순서대로 넣고 첫 ID를 `blockId`로 보낸다. `operation.command`는 `up`, `down`, `duplicate`, `delete`를 지원한다. `createdBlockId`는 `null`이다. 클라이언트는 변경 전 기준 순번으로 전체 블록을 다시 조회해 복제본 ID와 순서를 반영한다.
    - 문서 조회의 `undo`와 `redo`는 실행 가능한 대상의 `seq`·`blockId`를 반환하고 대상이 없거나 보기 전용이면 `null`을 반환한다. 취소·다시 실행 요청은 원본 `blockId`, 현재 `baseSeq`, 새 `changeId`와 `operation.action`, `operation.targetSeq`를 보낸다. 응답의 `seq`는 새 승인 순번이고 `createdBlockId`는 `null`이다.
  - **나루닥스 회원 폼**　소유자 구성은 `GET/PUT /docs/documents/{id}/forms/{source}`, 회원 질문 조회와 제출은 `GET/POST /docs/forms/{publication}`을 사용한다.
  - **나루닥스 비회원 폼**　소유자는 `POST /docs/documents/{id}/forms/{source}/link`, 비회원은 `GET/POST /public/forms`를 사용한다.
  - **나루닥스 첫 문서**　`GET /docs/home`, `POST /docs/getting-started`, `PUT /docs/documents/{id}/favorite`, `GET/PUT /docs/storage-folder`, `GET /docs/templates`, `POST /docs/documents`(선택 항목 `templateId`), `PATCH /docs/documents/{id}`. 드라이브는 파일과 연결된 `documentId`로 연다.
  - **복원 제안**　`POST /docs/documents/{id}/restore`.
  - **추가 설계 대상**　DB·보기·폼·권한·자동화, 댓글·제안·검색·알림, 가져오기·내보내기는 각 단계에서 OpenAPI와 권한별 응답을 먼저 정의한다. 실시간 메시지는 별도로 버전 관리한다.
  - **Admin**: `GET /admin/members` (**20명 고정 페이지네이션**), `PUT /admin/members/{id}/suspension`, `GET /admin/open-sources`, `PUT /admin/open-sources/{id}/visibility`, `GET/POST/PATCH/DELETE /admin/categories[/{id}]`, `GET /admin/service-assignments`, `PUT /admin/services/{id}/category`
  - **서비스 노출 관리**　기존 `/admin/open-sources`는 오픈소스 전용으로 유지한다. `GET /admin/services`와 `PUT /admin/services/{id}/visibility`에서 나루닥스 노출과 감사 기록을 지원한다.
  - **Health (운영 전용)**: `GET /livez`, `GET /readyz`

---

## 7. 백그라운드 워커·백업·관측·CI

1. **`naru-worker` 주기/비동기 작업**:
   - **만료 스위프 (매시간)**: 휴지통 30일 만료 삭제 + 탈퇴 30일 보관 만료 삭제(`Asia/Seoul` 자정 경계) + `deletion_events` 기록
   - **만료 객체 회수**　[회수 처리기](../crates/naru-adapters/src/persistence/expiry_objects.rs)는 일반 파일·썸네일·분할 업로드 조각은 매분, 복원 ZIP·첨부는 기존 문서 주기인 10초마다 대기열별 최대 64건을 처리한다. 저장소와 DB를 공유하는 Unix 워커에서만 삭제한다. 대기열 행을 잠그고 파일·썸네일·첨부·업로드 참조와 키 형식을 확인한다. 심볼릭 링크를 따라가지 않고 상위 경로를 확인한다. 이미 삭제한 대상 파일과 완료·취소로 없어진 업로드 세션 폴더는 성공으로 처리한다. 접근 실패나 참조가 남은 경우 1분 뒤 재시도한다.
   - **일반 파일 버전 정리(매분)**　[저장소 처리기](../crates/naru-adapters/src/persistence/drive_revisions.rs)는 저장 시 현재 버전을 포함해 최신 10개를 남기고 생성 후 30일이 지난 이전 버전을 정리한다. 정확히 30일이면 조회·보관한다. 워커는 새 저장이 없어도 만료된 과거 버전을 한 번에 최대 64개 고른다. 파일 잠금으로 저장과 직렬화하며 잠긴 파일은 다음 주기에 다시 확인한다. 나루닥스 문서와 복원 ZIP은 전용 처리기가 관리한다.
     - [일반 파일 정리 대기열](../crates/naru-adapters/migrations/20261214000001_drive_revision_cleanup.sql)에 과거 버전의 소유자·객체 UUID를 버전 행 삭제와 함께 커밋한다. 새 버전 저장 전에는 한 시간 뒤 회수하도록 등록하고 원본 또는 충돌 사본을 확정할 때 같은 트랜잭션에서 등록을 취소한다.
     - 워커는 주기마다 최대 64건을 한 건씩 잠근다. 버전·첨부·썸네일 참조가 남아 있거나 삭제에 실패한 경우 1분 후 재시도한다. Unix에서는 저장소 아래 디렉터리를 링크를 따라가지 않고 연 뒤 파일을 지운다. 대상 파일만 이미 없는 경우에도 큐에서 제거한다. 상위 경로 장애와 비 Unix 환경에서는 큐를 유지한다.
   - **미확정 임시 파일 정리**: 실패·취소된 업로드 임시 파일 및 만료 청크 정리
   - **비동기 썸네일 & 화면용 변환**: 업로드 확정 시 잡 등록, 중복·삭제 원본 건너뜀
   - **문서 작업**　저장 버전 생성·무결성 확인, 반복 작업·알림, 참조가 끝난 첨부와 이전 변경 기록 정리
   - **일일 백업 (매일 03:00 KST)**: 회원 정보, 드라이브 파일과 나루닥스 복원 데이터(구조·변경·DB·댓글·제안·첨부·접근 제한)를 백업한다. 공유 허용·공개 링크·개인 설정은 제외하고 복원 시 내부 작업의 재실행을 막는다. 30일 자동 만료. 복원 스크립트는 `deletion_events`를 재적용해 삭제 데이터 부활 방지
   - **운영 경보**: 가입자 80·100명 도달 경보, 전체 저장 용량 임계치 경보(업로드·가입 차단 없음)
   - **로그 30일 만료 & 성공 지표 집계 분리**: 운영 로그 30일 후 삭제, PRD 성공 지표 일별 비식별 집계는 별도 보존
2. **[PR CI](../.github/workflows/pr-ci.yml)**

   - 백엔드 작업은 Rust 포맷, Clippy, 워크스페이스 테스트를 검사한다. 나루닥스 실서버 브라우저 검사 두 묶음은 순서대로 실행한다. 두 브라우저의 동시 편집과 읽기 전용 접근은 각 시나리오 안에서 검증한다.
   - 마이그레이션 작업은 백엔드 테스트와 별도 러너에서 PostgreSQL 16을 띄운다. 러너의 루프백에만 포트를 연결하고, 다른 작업과 DB나 볼륨을 공유하지 않는다. SQLx CLI 0.8.6으로 빈 DB에 마이그레이션을 적용하고 한 번 더 실행해 이력을 확인한다.
   - 웹 작업은 의존성 잠금 파일로 설치한 뒤 ESLint, 타입 검사, 빌드, Chromium 회귀 검사를 실행한다. ESLint는 TypeScript 권장 규칙과 React 훅 호출 순서를 검사하고, 훅 의존성 누락은 경고한다.
   - 컨테이너 작업은 [Rust 빌드](../Dockerfile)에서 API와 워커 바이너리를 함께 컴파일하고 각각 별도 이미지로 복사한다. 두 이미지에서 저장 경로 쓰기 권한, Poppler와 FFprobe 설치 여부, FFmpeg의 `fd` 지원을 검사한다. [웹 빌드](../web/Dockerfile)는 Vite 산출물을 Caddy 이미지로 복사하고 [서버 설정](../web/Caddyfile)을 검사한다. 빌드 입력은 [Rust](../.dockerignore)와 [웹](../web/.dockerignore)별 허용 목록으로 제한하며, 이미지를 게시하거나 배포하지 않는다.

3. **컨테이너 실행 계약**

   - 세 이미지 모두 UID·GID 10001로 실행한다. API와 워커는 같은 DB와 쓰기 가능한 `/data/storage`를 사용한다. API가 시작할 때 마이그레이션을 실행하므로 새 DB에서는 API 준비 후 워커를 시작한다. 접속 정보와 비밀 값은 실행 시 주입한다.
   - 웹과 API는 각 컨테이너의 8080 포트를 사용한다. 웹의 `/api`, `/oidc`, `/livez`, `/readyz` 요청은 기본값 `naru-api:8080`으로 전달한다. API 주소는 `NARU_API_UPSTREAM`으로 지정할 수 있다. 문서 WebSocket도 같은 출처를 사용한다.
   - SPA 직접 접속은 `index.html`로 연결한다. HTML과 브랜드 파일은 재검증하고 해시가 붙은 `/assets/` 응답만 1년간 캐시한다. 누락된 자산은 404를 반환한다.

---

## 8. 수직 슬라이스 구현 로드맵

Slice 0~3의 기반과 드라이브·공유·관리 API를 재사용한다. 웹 1차는 #113으로 반영됐다. 다음 작업은 드라이브 목록·폴더·상세다. 기존 웹 PR 순서와 아래 단계별 검증은 [체크리스트](04-CHECKLIST.md)에서 관리한다.

| 단계 | 선행 조건과 결과 |
| --- | --- |
| 4.1 저장과 권한 | 웹 2차와 함께 문서 모델·세션·이관 샘플·권한 계약을 정한다. 실시간 병합을 작게 검증한 뒤 저장 형식을 확정한다. |
| 4.2 첫 문서 | 폴더 선택 → 빈 문서 생성 → 블록 입력 → 자동 저장 → 드라이브 재열기를 연결한다. |
| 4.3 편집과 페이지 | 공통 문서 구조 위에 복합 블록, 첨부, 탐색과 문서 관리 기능을 구현한다. |
| 4.4 DB 원본 | 행 페이지·속성·권한을 먼저 구현하고 관계·계산·연결된 보기를 검증한다. |
| 4.5 보기와 업무 | 전체 보기, 업무·반복·내부 자동화를 구현한다. 피드 댓글 등 공동 기능은 4.6에서 통합 검증한다. |
| 4.6 협업 | 실시간 편집과 재연결, 댓글·제안, 알림, 공유·복원을 모든 문서 유형에 적용한다. |
| 4.7 호환성과 전환 | 원본 대조·복원·권한 회귀·롤백을 통과한 뒤 카탈로그 전환을 준비한다. |
| 5 출시 검증 | 백업·삭제·성능·접근성·운영 검증과 스테이징 리허설을 거쳐 공개한다. |

AI 및 외부 확장은 별도 후속 단계에서 논의한다.

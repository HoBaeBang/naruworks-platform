# NaruWorks 에이전트 작업 규칙 (`AGENTS.md`)

이 파일은 NaruWorks 저장소에서 작업하는 모든 세션(백엔드·프런트엔드·디자인·인프라)이 공통으로 따르는 최상위 규칙입니다.

---

## 1. 마스터 문서와 오염 방지 규칙

- **유일한 기준 문서 (`docs/`)**: 작업 전 반드시 아래 4개 문서만 기준으로 삼습니다.
  - `docs/01-SPEC.md` — 1차 출시(MVP) 마스터 제품 스펙
  - `docs/02-DESIGN.md` — 신규 UI/UX 디자인 가이드 및 화면 맵
  - `docs/03-ARCHITECTURE.md` — Rust(`Axum`) + React(`Vite`) 아키텍처, DB·API·SSO 설계
  - `docs/04-CHECKLIST.md` — 수직 슬라이스 검증 체크리스트
- **`_legacy/` 참조 금지**: `_legacy/`에는 과거 Java·Keycloak·구 Next.js·구 FigCraft·다중 봇 문서가 보관되어 있습니다. 명시적 요청이 없는 한 현재 구현·설계의 근거로 사용하지 마세요.
- **확정 기술 스택**:
  - Backend: Rust (`axum`, `tokio`, `sqlx`, `tower-http`, `tracing`, `utoipa`) — `crates/`
  - Frontend: React + Vite + TypeScript + Tailwind CSS — `web/`
  - Database: PostgreSQL
  - 1차 문서 서비스는 `web/`과 `crates/`에 내장하는 나루닥스(`naru-docs`)다. `services/litpage/`는 기능·형식 호환성 검증에 사용한다.

---

## 2. Git 브랜치 전략 및 PR 컨벤션 (필수)

### 브랜치 규칙
- 기본 개발 브랜치는 **`develop`**, 운영 릴리즈 브랜치는 **`main`**입니다.
- 모든 작업 브랜치는 `develop`에서 **`feature/{작업내용}`** 형식으로 분기합니다.
  - 예: `feature/slice-0-bootstrap`, `feature/slice-1-auth-profile`, `feature/ui-design-system`
- `develop` 및 `main` 브랜치에 직접 커밋·푸시·강제 푸시(`--force`)하지 않습니다.
- 각 작업이 끝나면 **`feature/{작업내용}` → `develop` PR**을 생성합니다.
- **`develop` → `main` 머지는 별도 릴리즈 절차로만 진행**합니다(사전 승인 없이 `main` 대상 PR·머지 금지).

### PR 작성 규칙 (가독성과 리뷰 품질)
PR 본문만 읽고도 무엇이 어떻게 바뀌었는지 즉시 이해할 수 있어야 합니다.
- **화면·UI 변경 작업**: 변경된 화면의 **스크린샷/이미지 또는 시각적 변경 내역**을 PR 본문에 직접 첨부합니다.
- **API·백엔드·코드 작업**: **API 요청-처리-응답 프로세스(Mermaid 시퀀스/플로우 다이어그램 또는 단계별 설명)**와 변경된 엔드포인트·DB 스키마·핵심 변경 파일을 명확히 정리합니다.
- **검증 결과 필수 기재**: 아래 로컬 검증 명령 통과 여부와 직접 테스트 방법을 PR 본문에 기록합니다.
  - Rust: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`
  - Frontend: `cd web && npm run typecheck && npm run build`

---

## 3. 보안 및 운영 안전 규칙

- `.env`, `.env.*`(단 `.env.example` 제외), `*.pem`, `*.key`, OAuth 시크릿·토큰·원문 이메일 등 비밀 값은 코드·문서·로그·PR 본문에 절대 기재하지 않습니다.
- 도메인(`CO-01`), Cloudflare(`CO-02`), Google OAuth(`CO-03`)는 보관 위치만 참조합니다.
- 대화, 커밋 메시지, PR 본문, 문서는 모두 **한국어**로 작성합니다.

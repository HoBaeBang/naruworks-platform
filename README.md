# NaruWorks

> **Git·Docker를 몰라도 Google 계정 하나로 가입해, 공통 화면 안에서 오픈소스 서비스를 바로 쓰고 결과물을 나루 드라이브에 자동으로 모아 관리·공유하는 플랫폼**

## 핵심 구성 (1차 MVP)

- **통합 인증 & OIDC OP**: Google 소셜 로그인으로 승인 없이 즉시 가입·사용, 현재 기기 통합 로그아웃, 자체 OIDC Provider로 연동 오픈소스 인증 통합
- **공통 화면 틀**: 나루 화면과 연동 오픈소스 화면에 공통 헤더·푸터 제공 (한·영 지원, 라이트/다크 모드, WCAG 2.1 AA)
- **오픈소스 연동 (1차: Litpage)**: 별도 가입 없이 문서·데이터베이스 작성, 결과물을 지정한 나루 드라이브 폴더에 Markdown·CSV로 무손실 자동 저장
- **나루 드라이브**: 파일·폴더 관리, 1 GiB 업로드·폴더 통째 업로드, 썸네일 미리보기, 휴지통(30일), 회원 공유(보기/편집·충돌 사본), 비회원 보기 링크(원본 보호)
- **관리자**: 회원 목록·정지/해제, 오픈소스 노출/숨김, 카테고리·서비스 배정, 감사 기록

## 기술 스택

| 영역 | 스택 |
| --- | --- |
| **Backend** | Rust · `Axum` · `Tokio` · `SQLx` · `tower-http` · `tracing` · `utoipa` |
| **Frontend** | React · Vite · TypeScript · Tailwind CSS · TanStack Query · React Router · i18next |
| **Database** | PostgreSQL |
| **OSS (1차)** | [Litpage](services/litpage) (자체 OIDC RP 연동) |
| **Infra** | Docker Compose · Cloudflare · Caddy · GitHub Actions |

## 마스터 문서 (`docs/`)

프로젝트의 모든 기준은 아래 4개 문서만 참조합니다.

1. **[docs/01-SPEC.md](docs/01-SPEC.md)** — 1차 출시 마스터 제품 스펙 (기능·비즈니스 규칙·비기능 기준)
2. **[docs/02-DESIGN.md](docs/02-DESIGN.md)** — 신규 UI/UX 디자인 가이드 & Google Stitch 탐색 키트
3. **[docs/03-ARCHITECTURE.md](docs/03-ARCHITECTURE.md)** — 기술 스택별 역할 해설, Rust `Axum` + React 아키텍처, DB·API·SSO 설계
4. **[docs/04-CHECKLIST.md](docs/04-CHECKLIST.md)** — 수직 슬라이스별 1차 출시 검증 체크리스트

> *(참고: 이전 Java·Keycloak·구 Next.js 코드와 과거 다중 봇 문서는 오염 방지를 위해 `_legacy/` 디렉토리에 아카이브되어 있으며 현재 개발에 참조하지 않습니다.)*

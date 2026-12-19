# NaruWorks 1차 출시(MVP) 검증 체크리스트 (`04-CHECKLIST`)

> `develop`에 반영되고 해당 항목의 검증이 끝나면 `[x]`로 표시합니다. API 테스트와 실제 화면 검증은 구분합니다.
>
> 기준 문서: [01-SPEC.md](01-SPEC.md) · [02-DESIGN.md](02-DESIGN.md) · [03-ARCHITECTURE.md](03-ARCHITECTURE.md)

---

## 2026-12-14 통합 검증 결과

**검증 기준**　[#162 공동 편집 복구](https://github.com/HoBaeBang/naruworks-platform/pull/162), [#163 하위 페이지 복제](https://github.com/HoBaeBang/naruworks-platform/pull/163), [#164 페이지 상태 관리](https://github.com/HoBaeBang/naruworks-platform/pull/164)를 차례로 머지한 [`develop`의 `9b2eeec`](https://github.com/HoBaeBang/naruworks-platform/commit/9b2eeecf8b79d16b69ed52bf6f940bb3463a56a1)이다. 로컬 통합 검증에 사용한 후보 `b718f33`과 머지 결과의 Git 트리가 동일하다.

| 검증 범위 | 통과 결과 | 환경과 근거 |
| --- | --- | --- |
| Rust | 기본 시험 81건, 포맷·Clippy 통과 | 격리 PostgreSQL 16과 임시 저장소 사용. 기본 실행에서 별도 환경이 필요한 15건 제외 |
| 웹 | Chromium 61건, 린트·타입 검사·빌드 통과 | [웹 시험](../web/tests)에서 모의 API로 화면과 예외 동작 확인 |
| 실서버 브라우저 | 기본 제외 15건 중 12묶음 별도 통과 | [통합 검사](../crates/naru-http/tests/docs/browser.rs)에서 합성 회원과 격리된 Chromium 세션으로 Axum·Vite·PostgreSQL 연동 |
| PostgreSQL | 마이그레이션 25건 적용 | 빈 DB와 기존 24건 적용 DB의 페이지 상태 전환 검증은 4.1에 기록 |

[#164 머지 후 CI](https://github.com/HoBaeBang/naruworks-platform/actions/runs/49288669241)에서 백엔드, 웹, PostgreSQL 마이그레이션, Docker 빌드가 모두 통과했다. [첫 실행](https://github.com/HoBaeBang/naruworks-platform/actions/runs/49288669241/attempts/1) 때 페이지 보관 직전 열람자의 발표 본문 확인(`page-state.mjs:61`)이 한 번 실패했다. 동일 트리에서 페이지 시험을 로컬로 두 번 확인했고, 백엔드 재실행에서 실서버 12묶음이 통과했다.

**이전 검증 이력**　나머지 3건인 [Linux 한글 입력기](../web/tests/docs/ime/check.mjs), [업로드 경계](../crates/naru-http/tests/drive/check-boundaries.sh), [썸네일 응답 시간](../crates/naru-http/tests/slice3/thumbnail_latency.rs)은 [#146](https://github.com/HoBaeBang/naruworks-platform/pull/146)부터 [#160](https://github.com/HoBaeBang/naruworks-platform/pull/160)까지 반영한 [`59863a3`](https://github.com/HoBaeBang/naruworks-platform/commit/59863a30f94d40cc5b716f5ed28997f222a8e0d6)에서 별도로 통과했다. `9b2eeec`에서는 이 3건을 다시 실행하지 않았다. 실제 Google 인증과 운영 HTTPS·Cloudflare, 실기기, 배포·복구 검증은 아래에서 별도로 추적한다.

## 화면별 준비 상태

[실행 서버](../crates/naru-api/src/main.rs), [등록된 라우트](../crates/naru-http/src/lib.rs), [웹 화면](../web/src/App.tsx)을 대조했다. **웹 반영**은 화면 코드가 머지됐다는 뜻이다. **검증 환경 연결**은 기본 숨김인 나루닥스를 시험 환경에서 활성화해 확인했다는 뜻이다.

경로는 `/api/v1` 기준이다. `S-05S`는 `S-05`에 딸린 별도 보기다.

| 화면 | 판정 | API와 남은 작업 |
| --- | --- | --- |
| S-01 로그인 | 웹 반영 | `/auth/google/start`와 `/auth/google/callback`은 브라우저 이동으로 처리한다. `/auth/session`으로 상태를 확인한다. 실 Google 인증과 보호 주소 복귀를 검증해야 한다. |
| S-02 홈·공통 탐색 | 웹 반영 | `/auth/session`의 `effectiveName`·`language`·`theme`·`isAdmin`·`dataRestored`와 `/catalog/categories`·`/catalog/services`를 사용한다. 서버는 숨김 설정이 저장되는 즉시 접근을 차단한다. [#167](https://github.com/HoBaeBang/naruworks-platform/pull/167)부터 열어 둔 홈·서비스 전환·드라이브 사이드바도 2초마다 변경을 확인해 자동 갱신한다. 비활성 탭에서는 확인이 늦어질 수 있다. |
| 공통 법적 문서 | 웹 반영 | `/legal/{document}`에서 `terms`·`privacy`·`licenses`를 한·영으로 조회한다. 출시 문안 확정은 별도다. |
| S-03 저장 폴더·템플릿 선택 | 검증 환경 연결 | `/docs/storage-folder`와 드라이브 폴더 조회·생성을 연결했다. [#156](https://github.com/HoBaeBang/naruworks-platform/pull/156)에서 `/docs/templates` 검색·미리보기와 선택 폴더에 독립 사본 만들기를 검증했다. |
| S-04 나루닥스 | 검증 환경 연결 | 블록 편집, 문서·본문 검색과 역링크, 페이지 꾸미기, 드라이브 재열기와 복원 ZIP 발행을 지원한다. [#146](https://github.com/HoBaeBang/naruworks-platform/pull/146) 미디어, [#147](https://github.com/HoBaeBang/naruworks-platform/pull/147) 목차, [#152](https://github.com/HoBaeBang/naruworks-platform/pull/152) 하위 페이지, [#155](https://github.com/HoBaeBang/naruworks-platform/pull/155) 발표 모드, [#163](https://github.com/HoBaeBang/naruworks-platform/pull/163) 복제, [#164](https://github.com/HoBaeBang/naruworks-platform/pull/164) 잠금·보관·휴지통과 복원의 검증 범위는 4.3에 기록했다. |
| S-04D DB와 업무 | 일부 검증 | 전체 페이지 DB와 기본 속성, 복제, 구조 잠금, 원본별 편집 권한과 회원별 [열 제한](https://github.com/HoBaeBang/naruworks-platform/pull/174)·[행 제한](https://github.com/HoBaeBang/naruworks-platform/pull/175)을 검증했다. 세부 결과는 4.4에 기록하고 남은 항목은 4.4~4.5에서 추적한다. |
| S-04C 협업과 기록 | 일부 검증 | [#154](https://github.com/HoBaeBang/naruworks-platform/pull/154)에서 기기별 연결 종료와 자동 조회를 검증했다. [#162](https://github.com/HoBaeBang/naruworks-platform/pull/162)의 이동·삭제 경합과 분리 입력 복구는 4.1에 기록했다. 접속자·커서, 댓글·제안·권한과 버전 복원은 4.6에서 추적한다. |
| S-04F 폼 응답 | 검증 환경 연결 | [#197 회원 폼](https://github.com/HoBaeBang/naruworks-platform/pull/197)과 [#198 비회원 폼](https://github.com/HoBaeBang/naruworks-platform/pull/198)의 응답 행 저장·중복 방지, 주소 회수와 응답자별 접근 제한을 검증했다. |
| S-05 내 드라이브 | 웹 반영 | `/drive/items`의 `breadcrumbs`·`items`·`nextCursor`로 목록을 구성한다. 폴더 생성·수정·이동과 선택 파일 `/view`는 웹 2차에 반영했다. 업로드·다운로드와 휴지통은 웹 3차에서 연결했다. 나루닥스는 `documentId`로 연다. [#150](https://github.com/HoBaeBang/naruworks-platform/pull/150) 업로드 경계와 [#151](https://github.com/HoBaeBang/naruworks-platform/pull/151) 호버용 `/thumbnail`을 검증했다. |
| S-05S 공유받은 파일 | 웹 반영 | `/drive/shared-with-me`의 `effectiveRole`·`canEdit`·`downloadAllowed`에 따라 보기·편집·다운로드를 나눈다. 일반 텍스트는 `/edit-content`와 `/revisions`로 연결한다. 나루닥스는 별도 변경 경로를 사용한다. |
| S-06 휴지통 | 웹 반영 | `DELETE /drive/items/{itemId}`, `/drive/trash`, `/drive/trash/{itemId}/restore`를 사용한다. 남은 날짜와 원래 위치는 서버 값을 쓴다. 만료 배치는 아래 Slice 2 검사로 확인한다. |
| S-07 회원 공유 | 웹 반영 | 파일별 `/share-recipient-lookup`·`/shares`로 대상 확인, 목록 조회, 권한 변경과 회수를 처리한다. 변경 후 화면을 유지하고 목록을 다시 읽는다. |
| S-08 비회원 링크 | 웹 반영 | 소유자의 파일별 `/link`와 비회원의 `/public/links/{linkKey}`·`/view`·`/download`를 분리한다. [#159](https://github.com/HoBaeBang/naruworks-platform/pull/159)에서 다운로드 제한과 같은 탭의 로그인 복귀를 검증했다. [#166](https://github.com/HoBaeBang/naruworks-platform/pull/166)에서 휴지통과 탈퇴 보관 만료 뒤 같은 열람 불가 안내를 확인했다. |
| S-09 탈퇴 확인 | 웹 반영 | `DELETE /account` 후 로그인으로 이동한다. 재가입 시 복구 안내는 S-02에 표시한다. 30일 만료와 재가입은 아래 Slice 1 검사로 확인한다. |
| S-10 로그인 차단 | 웹 반영 | [#148](https://github.com/HoBaeBang/naruworks-platform/pull/148)의 정지 회원 Google 콜백은 브라우저 이동 시 `/login/blocked`로 연결하고 API에는 `403 MEMBER_SUSPENDED`를 반환한다. |
| S-11 관리 탐색 | 웹 반영 | 세션의 `isAdmin`으로 메뉴를 분기하고 각 관리 API의 권한 거부도 처리한다. 별도 통계 API는 필요하지 않다. |
| S-12 회원 관리 | 웹 반영 | `/admin/members`와 회원별 `/suspension`으로 20명 단위 조회와 정지·해제를 처리한다. |
| S-13 서비스 노출 관리 | 웹 반영 | `/admin/services`에서 나루닥스·오픈소스 노출과 감사를 처리한다. 드라이브는 제외하며 기존 `/admin/open-sources`는 오픈소스 전용이다. |
| S-14 카테고리 관리 | 웹 반영 | `/admin/categories`·`/admin/service-assignments`·`/admin/services/{serviceId}/category`로 관리한다. 배정 중인 카테고리 삭제 거부를 표시한다. |
| S-15 프로필 | 웹 반영 | `GET/PATCH /account/profile`로 읽기 전용 계정 정보, 표시 이름, 언어, 테마와 `driveUsedBytes`를 표시한다. |
| S-16 계정 설정 | 웹 반영 | S-15에서만 진입하며 S-09로 이어진다. 추가 조회 API 없이 구성할 수 있다. |

### 연동 검증 기준

- [인증](../crates/naru-http/src/routes/auth.rs)과 [카탈로그](../crates/naru-http/src/routes/catalog.rs)의 연결을 유지한다. 로그인은 전체 페이지 이동으로 시작하고 세션 조회·갱신 응답의 `X-CSRF-Token`은 메모리에서만 관리한다. 세션 만료와 정지, 일시적인 통신 오류를 구분한다.
- [드라이브](../crates/naru-http/src/routes/drive.rs)에서 선택한 파일은 [보기 응답](../crates/naru-http/src/routes/sharing.rs)의 `renderMode`에 따라 표시한다. `metadata_only`는 파일 정보만 제공한다. 목록을 읽는 동안 모든 파일의 미리보기를 미리 요청하지 않는다.
- [워커](../crates/naru-worker/src/main.rs)는 현재 DB 상태를 주기적으로 확인한다. 썸네일은 실제 변환 결과와 회원 API 응답으로 검증한다. 만료된 항목의 복원 차단과 영구 삭제는 따로 확인한다.
- 검증 기준은 [Slice 1](../crates/naru-http/tests/slice1_integration.rs), [Slice 2](../crates/naru-http/tests/slice2_drive_integration.rs), [Slice 3](../crates/naru-http/tests/slice3_sharing_admin_integration.rs)의 PostgreSQL 통합 테스트다. 실제 Google 로그인, HTTPS 쿠키, 파일 크기 경계, 브라우저별 화면 검증은 아래 체크리스트에 따로 기록한다.

### 웹 1~7차 반영 이력

아래 표는 초기 화면을 연결한 PR과 당시의 검증 범위다. 이후 실제 서버와 연결해 확인한 결과는 각 슬라이스에 기록했다.

| 순서 | 화면과 범위 | PR별 브라우저 검증 |
| --- | --- | --- |
| 1 · [#113 완료](https://github.com/HoBaeBang/naruworks-platform/pull/113) | J안 공통 스타일·종이배, S-01·02, 헤더·푸터와 법적 문서 | 로그인·취소·복귀, 세션 갱신과 로그아웃, 카탈로그 숨김, 복구 안내, 한·영 및 라이트·다크 전환 |
| 2 · [#115 완료](https://github.com/HoBaeBang/naruworks-platform/pull/115) | S-05 목록·폴더·상세 | 빈 폴더와 페이지 추가 조회, 경로 이동, 폴더 생성·수정, 단건 선택과 파일별 미리보기 |
| 3 · [#117 완료](https://github.com/HoBaeBang/naruworks-platform/pull/117) | S-05 업로드·다운로드, S-06 휴지통 | 폴더 구조·제외 사유·업로드 취소, 삭제 확인, 남은 일수와 원래 경로 복원 |
| 4 · [#119 완료](https://github.com/HoBaeBang/naruworks-platform/pull/119) | S-05S·07 회원 공유와 일반 텍스트 편집 | 보기·편집 권한, 회수, 다운로드 제한, 편집 충돌과 사본 확인 |
| 5 · [#121 완료](https://github.com/HoBaeBang/naruworks-platform/pull/121) | S-08 공개 링크와 소유자 링크 설정 | 별도 비로그인 브라우저에서 링크 열기, 다운로드 허용 전환, 비활성화와 복귀 |
| 6 · [#123 완료](https://github.com/HoBaeBang/naruworks-platform/pull/123) | S-15·16·09 프로필과 계정 | 변경값 저장 후 재접속, 표시 이름 오류, 탈퇴 확인과 재가입 복구 |
| 7 · [#125 완료](https://github.com/HoBaeBang/naruworks-platform/pull/125) | S-11~14 관리자와 내장 서비스 노출 | 일반 회원 접근 차단, 정지·해제, 카탈로그 숨김 및 재배정 화면 확인 |

나루닥스의 초기 블록 편집과 서식·검색·첨부 이력은 [#130~145 반영 기록](https://github.com/HoBaeBang/naruworks-platform/blob/229ee57ad5b9271c5194d1cc0f5af3e67ed9e873/docs/04-CHECKLIST.md#화면별-준비-상태)에서 확인할 수 있다. 현재 남은 편집기 작업은 4.1~4.7에 정리했다.

나루닥스 안의 캘린더 보기와 리마인더는 포함한다. 독립 캘린더·미리 알림·사진·메일 서비스는 추가하지 않는다.

---

## 0. 사전 결정 & 기반 준비 (Slice 0)
- [x] [J안과 01번 종이배](02-DESIGN.md)의 기준 화면·로고·화면별 연동 범위를 [#112](https://github.com/HoBaeBang/naruworks-platform/pull/112)로 `develop`에 반영
- [x] [#113](https://github.com/HoBaeBang/naruworks-platform/pull/113)에서 종이배, 공통 스타일, 로그인·홈·메뉴와 법적 문서 연결을 반영하고 [모의 API 브라우저 검사](../web/tests/home.spec.ts) 8건 통과
- [ ] 로그인·홈·드라이브를 J안과 대조하고 모바일·다크·한영 전환 및 키보드 탐색 확인
- [ ] `CO-02` Cloudflare 플랜 요청 본문 한도 확인 (분할 업로드 예외 필요 여부 확정)
- [ ] `Q-091`(감사 기록 보관 기간), `Q-092`(전체 저장 용량 경보 임계치·알림 채널) 확정
- [ ] 이용약관·개인정보처리방침 한·영 초안 및 오픈소스 라이선스 고지 문구 준비
- [x] Rust 5-크레이트 워크스페이스(`naru-core`, `naru-adapters`, `naru-http`, `naru-api`, `naru-worker`) 빌드·테스트 통과
- [x] PostgreSQL 빈 DB `sqlx migrate run` 및 초기 시드(카테고리: 문서·저장소 / 서비스: Litpage·나루 드라이브) 검증
- [x] [PR CI](../.github/workflows/pr-ci.yml)에서 Rust 포맷·Clippy·테스트(PostgreSQL 통합 테스트 포함)와 프런트엔드 타입 검사·빌드 통과
- [x] [#157](https://github.com/HoBaeBang/naruworks-platform/pull/157)에서 추가한 [독립 마이그레이션·웹 린트·세 이미지 빌드](../.github/workflows/pr-ci.yml)가 머지 후 `develop`에서도 통과했다.
  - **DB**　백엔드 테스트와 분리한 빈 PostgreSQL 16 DB로 `DATABASE_URL`을 설정한 뒤 저장소 루트에서 `sqlx migrate run --source crates/naru-adapters/migrations`를 두 번 실행한다. 두 번째에는 새로 적용하는 항목이 없어야 한다.
  - **웹**　`web/`에서 `npm ci && npm run lint && npm run typecheck && npm run build`를 실행한다. Chromium 설치 후 `npm test`로 화면 회귀를 확인한다.
  - **이미지**　루트에서 `docker build --target naru-api -t naru-api:ci .`, `docker build --target naru-worker -t naru-worker:ci .`, `docker build -t naru-web:ci web`을 실행한다. [실행 계약](03-ARCHITECTURE.md#7-백그라운드-워커백업관측ci)에 따라 비루트 사용자, 저장 경로, 미리보기 도구와 Caddy 설정을 확인한다.

---

## 1. 인증·세션·공통 셸·프로필·탈퇴 (Slice 1)

- [x] [웹 6차 브라우저 시험](../web/tests/profile.spec.ts)에서 표시 이름 검증·중복 안내, 언어·테마 저장과 재열기, 탈퇴 취소·완료·복구 안내를 모의 API로 확인했다. 실제 계정 검증은 남아 있다.

로그인·홈 회귀 검사는 `web/`에서 `npm ci` 후 `npx playwright install chromium --only-shell`, `npm test`로 실행한다. 브라우저의 API 응답을 대체하는 검사이므로 실제 Google·PostgreSQL 연동 확인과 구분한다. 푸터의 공개 문의 주소는 웹 빌드 설정 `VITE_SUPPORT_EMAIL`에서 읽는다.

- [x] PKCE `S256` 단위 테스트와 모의 Google 인증·PostgreSQL 통합 테스트로 신규 가입, `returnTo` 복귀, 로그인 상태에서 인증 재시작 시 홈 이동 검증. 외부 주소로의 리다이렉트 차단 검증
- [x] [모의 OIDC·PostgreSQL 통합 시험](../crates/naru-http/tests/slice1_integration.rs)에서 `/docs`, `/docs/{문서 UUID}`, `/profile/settings`로의 콜백 복귀와 잘못된 문서 경로의 홈 이동을 확인했다.
- [x] 정지 회원의 모의 Google 콜백에서 S-10 연결 및 로그인 복귀 확인. [모의 OIDC와 PostgreSQL 통합 시험](../crates/naru-http/tests/slice1_integration.rs)에서 세션 미발급·임시 쿠키 삭제·복구 헤더와 API 응답을 확인하고 [브라우저 시험](../web/tests/home.spec.ts)에서 한·영 전환, 모바일·키보드 복귀와 나루닥스 직접 진입 시 제자리 안내를 확인했다.
- [ ] 실제 Google OIDC 로그인으로 신규 가입 직후 승인 없이 사용 가능한지, 보호 URL·공유 링크로 복귀하는지, 로그인 상태에서 로그인 화면 접근 시 홈으로 이동하는지 확인
- [x] 세션 갱신 후 기존 쿠키 무효화, 기기별 로그아웃, CSRF 헤더 누락 시 프로필 변경 거부 검증
- [x] [모의 인증·PostgreSQL 통합 시험](../crates/naru-http/tests/slice1_integration.rs)에서 `cookie_secure=true`로 발급·갱신·삭제 시 쿠키 속성, 회전 전 CSRF 거부와 새 값으로 재갱신을 확인했다.
- [ ] HTTPS에서 세션 쿠키(`naru_session` `Secure; HttpOnly; SameSite=Lax; Path=/`)와 모든 변경 요청의 `X-CSRF-Token` 검증
- [x] 단위 테스트로 세션 유휴 7일·최대 30일 만료 경계 검증
- [x] [주입 시계와 PostgreSQL 통합 시험](../crates/naru-http/tests/slice1_integration.rs)에서 유휴 7일·절대 30일 경계 1초 전 자동 조회·갱신 성공과 경계 시점 만료·폐기를 확인했다.
- [x] [#158](https://github.com/HoBaeBang/naruworks-platform/pull/158)의 모의 세션 시험에서 프로필에 저장한 한·영과 라이트·다크 설정이 약관·개인정보처리방침을 열고 다시 연 8개 창에 적용됐다. 로그인 전 선택보다 계정 설정이 우선했다.
- [ ] 로그인·비회원 링크·차단 안내 포함 전 화면 한·영 전환, 로그인 후 계정 언어 우선 적용
- [ ] 공통 헤더(로고·서비스 전환·카테고리·회원 메뉴·관리자 전용 '관리') 및 공통 푸터(약관/개인정보 새 창, 이메일, 라이선스 팝업, `Dev. Aslan0`) 확인. [Chromium 시험](../web/tests/home.spec.ts)에서 로그인과 S-10 푸터의 라이선스 창을 키보드로 열고 Escape 또는 닫기 버튼으로 닫으면 호출 버튼에 초점이 복귀하는지 확인했다.
- [x] 프로필 변경 API와 탈퇴 후 보관 기간 내 재가입 시 복구 표시값(`dataRestored`) 검증
- [ ] 프로필에서 Google 정보 읽기 전용, 표시 이름 규칙(한·영·숫자, 가중치 2~20, 중복·빈 값 불가), 언어·테마 계정 저장 및 법적 문서 적용, 드라이브 사용량 표시(한도 제외) 확인
- [x] [#153](https://github.com/HoBaeBang/naruworks-platform/pull/153)의 [만료 통합 검사](../crates/naru-http/tests/retention_expiry.rs)에서 서울 자정 기준 30일 보관과 이름 예약·해제, 만료 후 새 회원 UUID 발급과 복구 표시 해제를 확인했다. 탈퇴 즉시 받은 공유를 회수했고 만료 직전 재가입해도 복구되지 않았다. 본인이 부여한 공유는 보관 중 보기만 허용했고 재가입 후 기존 권한이 복구됐다.
- [ ] 실제 계정으로 프로필 → 계정 설정 → 탈퇴 완료 안내 → 로그인 이동을 확인한다. 보관 중 재가입 시 복구 안내가 나오고 만료 후 신규 가입 시에는 나오지 않는지 확인한다.

---

## 2. 나루 드라이브 핵심 & 휴지통 (Slice 2)

**FR-DRV-003 검증 기록**　격리 환경에서 업로드 한도와 취소·복구를 검증했다. 운영 프록시의 요청 크기 한도(`CO-02`)는 별도 확인 대상이다.

- [웹 3차 검사](../web/tests/transfers.spec.ts)는 `web/`에서 `npx playwright test transfers.spec.ts`로 실행한다. Chromium과 모의 API로 폴더 내 1 B 파일 전송, 빈 파일·1 GiB 초과 파일의 상대 경로와 사유, 전부 제외한 뒤 재선택을 확인한다. 단일 요청과 프록시 `413` 후 분할 전송에서 진행률 없이 취소하고 다시 선택할 수 있다. 서버의 `FILE_TOO_LARGE` 응답은 분할로 우회하지 않는다.
- [2 KiB 통합 검사](../crates/naru-http/tests/slice2_drive_integration.rs)는 테스트용 PostgreSQL의 `DATABASE_URL`을 준비한 뒤 루트에서 `cargo test -p naru-http --test slice2_drive_integration`으로 실행한다. 파트 누락, 신고 크기 불일치, 같은 길이의 내용 교체, 조립 중 기록 변경, 중복 완료와 취소 경합을 검증한다.
- [실제 한도 검사](../crates/naru-http/tests/drive/check-boundaries.sh)는 평소 검사에서 제외한다. Docker, Python 3, OpenSSL, `ps`와 임시 공간 2 GiB 이상을 준비하고 루트에서 `bash crates/naru-http/tests/drive/check-boundaries.sh`를 실행한다. 별도 PostgreSQL 16 컨테이너, 합성 세션과 임시 저장소로 실제 Axum 경로를 호출한다. 단일·분할 전송 중 연결을 끊고 분할 세션은 취소한 뒤 목록과 임시 파일을 확인한다.
- 2026-12-14 `59863a3` 통합 검증 시 macOS 실측에서 0 B는 `422`, 1 B와 1 GiB는 `201`, 1 GiB + 1 B는 `413`이었다. [별도 클라이언트](../crates/naru-http/tests/drive/boundaries.py)가 시작 위치에 따라 서로 다른 합성 데이터를 64 KiB씩 생성하고 전송하면서 SHA-256을 계산한다. RSS 측정 후 실제 저장 객체를 64 KiB씩 읽어 1 B와 1 GiB 모두 전송·저장 해시가 일치함을 확인했다. 첫 경계 요청 직전과 전송 중 8 MiB 간격, 각 응답 시점에 `ps`로 Axum 서버 PID의 RSS만 측정했다. 기준 19,600 KiB, 최대 관측 21,488 KiB, 증가 1,888 KiB였다. 증가분이 65,536 KiB를 초과하면 실패한다. 표본 사이의 순간 최대치는 측정하지 않는다.

- [x] `FR-DRV-001·002` · `FR-DOC-003`　[#229](https://github.com/HoBaeBang/naruworks-platform/pull/229)의 [내 드라이브](assets/drive-docs-tree/desktop.png)와 [공유받은 파일](assets/drive-docs-tree/mobile.png)에서 루트 하나만 보이고, 펼친 뒤 ‘나루닥스 시작하기 → 나의 첫 프로젝트 → 참석자 초대’로 직접 이동한다. [통합 시험](../crates/naru-http/tests/docs/drive_outline.rs)과 [실서버 시험](../web/tests/docs/drive-outline.mjs)에서 단건 선택·상세·폴더 이동·키보드와 모바일 폭, 빈 문서·재시도, 숨긴 행과 자손·보관·휴지통·공유 회수·지연 응답, 최근 문서와 유휴 기한 유지를 확인한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_drive_outline`과 `cargo test -p naru-http --test docs_sync browser_live_drive_outline -- --ignored`를 실행한다.
- [x] #115에서 경로·목록 추가 조회, 빈 폴더, 생성·중복·이름 변경·루트 이동, 세션 만료, 모바일 상세 확인
- [x] [드라이브 화면 시험](../web/tests/drive.spec.ts)과 [실서버 시험](../web/tests/drive-browser.mjs)에서 폴더 경로, 내 드라이브·공유받은 파일·휴지통 탭, 체크박스 없는 단건 조작과 목록 5열을 확인했다. [서비스 전환과 사이드바](../web/tests/docs/visibility.mjs)도 대조했다.
- [x] 폴더 생성·이름 변경·이동(빈 이름·동일 위치 중복·자기 하위 이동 거부) *(백엔드 API·PG E2E 검증 완료)*
- [x] 업로드 한도를 2,048 B로 낮춘 통합 테스트에서 스트리밍 업로드·다운로드, 빈 파일(`422`)·한도 초과(`413`) 거부, 임시 파일 정리 검증
- [x] 실제 한도에서 1 B ~ `1,073,741,824 B`(1 GiB) 허용, `0 B`(`422`)·`1,073,741,825 B`(`413`) 거부, 업로드 중 서버 RSS 표본 증가 ≤ 64 MiB 실측
- [x] 폴더 업로드 API에서 하위 구조 보존, 빈 파일·한도 초과 파일 제외, 이름 충돌 시 `(1)`·`(2)` 자동 부여 검증
- [x] 폴더 업로드 화면에서 0 B·1 GiB 초과 파일만 제외하고 사유와 목록을 안내하는지 확인
- [x] 단일·분할 업로드 화면에서 진행률 없이 ‘업로드 중’과 취소만 표시했다. 중단·실패 뒤 부분 파일이 노출되지 않고 임시 파일이 정리되는지 별도로 확인했다.
- [x] [웹 2차 모의 API 검사](../web/tests/drive.spec.ts)로 선택한 파일의 상세 영역에서 텍스트·이미지·PDF 보기, 미지원 형식의 메타데이터 표시, 변환 실패와 다운로드 제한 처리 확인
- [x] `FR-DRV-008`　[내 드라이브](assets/thumbnails/drive.png)·[공유받은 파일](assets/thumbnails/shared.png) 마우스 호버와 터치 생략을 검증했다.
  - [PostgreSQL 16 통합 검사](../crates/naru-http/tests/slice3/preview.rs)는 전용 시험 DB와 Poppler·FFmpeg를 준비하고 `cargo test -p naru-http --test slice3_sharing_admin_integration`으로 실행한다. 이미지·PDF 첫 쪽·동영상 첫 장면, 다운로드 제한·권한 회수·휴지통, 손상 파일 재시도, 새 버전·충돌 사본, 이전 썸네일 정리 실패와 중복 처리를 확인한다.
  - [Chromium 검사](../web/tests/thumbnails.spec.ts)는 `web/`에서 `npx playwright test thumbnails.spec.ts`로 실행한다. 모의 API로 목록 선요청 차단, 행 전환과 늦은 응답 무시, 미준비·문서의 형식 아이콘, 공유 회수와 터치 생략을 확인한다.
- [x] 휴지통 이동·목록·다운로드 차단·단건 복원 API 검증(원폴더 소멸 시 루트 복원)
- [x] 삭제 확인창과 휴지통 5열(수정일 없음) 확인. 휴지통 이동 직후 회원 공유·공개 링크 차단 및 복원 후 재개 검증
  - [공통 휴지통 시험](../web/tests/drive-browser.mjs)을 아래 회원 공유·공개 링크 연동 시험에서 실행한다. 상단 탭과 두 목록의 데이터 5열, 삭제 취소·확정, 남은 일수와 원래 위치를 확인한다. 이동 직후 회원의 저장·읽기·다운로드와 비회원의 링크 조회·열람·다운로드가 차단되고, 링크 중단·삭제와 같은 안내가 표시되는지 확인한다. 단건 복원 후 기존 편집 권한과 저장 내용, 같은 주소의 이미지 열람과 다운로드 제한을 다시 검사한다.
- [x] `Asia/Seoul` 자정 기준으로 휴지통 이동일·탈퇴일을 1일째로 세어 30일 보관 뒤 만료 처리한다. [만료 통합 검사](../crates/naru-http/tests/retention_expiry.rs)에서 탈퇴 보관 중에도 휴지통 기한이 계속 흐르는지, 나중에 만료되는 하위 항목의 복원, 원장 기록과 삭제의 원자성, 동시 실행과 객체 회수 재시도를 확인했다. Unix 외 환경에서는 저장 객체를 삭제하지 않고 대기열에 보존한다.

---

## 3. 공유·비회원 링크·관리자 (Slice 3)

### API와 저장소 검증

- [x] 활동 회원의 전체 이메일 완전 일치(대소문자 무시) 조회, 본인 공유 거부, 보기·편집 권한 변경 검증
- [x] 「공유받은 파일」 [목록·권한 시험](../crates/naru-http/tests/docs_sync.rs)과 [브라우저 시험](../web/tests/sharing.spec.ts)에서 자동 조회 시 유휴 기한 유지와 공유 회수 후 미리보기·자동 조회 종료를 확인했다.
- [x] 「공유받은 파일」 조회, 편집 충돌 시 원본 폴더에 `이름 (충돌 사본)` 생성, 원본 소유자 소유권·충돌 편집자 접근 및 최근 10개 버전 유지 검증
- [x] [#149](https://github.com/HoBaeBang/naruworks-platform/pull/149)의 [일반 파일 버전 통합 검사](../crates/naru-http/tests/drive_revision_retention.rs)에서 최신 10개와 30일 보관 경계, 새 저장 없이 만료된 버전의 조회 제외와 정리를 확인했다. 현재 버전·공유·충돌 사본·복원 ZIP 보호, 저장 롤백, 배치 상한, 저장소 복구 후 재시도도 검증했다.
- [x] 공개 링크 생성·활성화·비활성화와 다운로드 허용 전환, 열 수 없는 링크의 동일 오류 응답 검증
- [x] 다운로드 금지 회원·비회원 및 소유자 탈퇴 보관 중 공유의 원본 다운로드 `403` 차단과 화면용 보기 허용 검증
- [x] 관리자 API에서 비관리자 접근 거부, 회원 목록 20명 고정 페이지, 본인 정지 차단, 회원 정지·해제와 열린 세션 갱신 차단 검증
- [x] 오픈소스 숨김·노출 후 카탈로그 반영과 정지·해제·숨김·노출 감사 기록 검증
- [x] 카테고리 중복·길이 제한, 서비스 재배정 및 배정된 카테고리 삭제 차단 검증

### 공개 링크와 미리보기 추가 검증

- [x] API 요청 추적 로그에서 공개 링크 원문과 쿼리를 제외하고 라우트 패턴만 기록하는지 검증(디버그·트레이스 포함)
- [x] 1 GiB 희소 파일에서 처음 256 KiB만 읽고, 한글이 경계에 걸린 경우 불완전한 문자를 표시하지 않는지 검증
- [x] 다운로드 금지 회원·비회원의 이미지 축소본과 PDF 첫째·둘째 쪽을 디코딩해 변환 결과 확인. 손상 이미지와 없는 쪽 요청 시 원본 반환 없이 오류 처리 검증

### 화면과 서비스 연동 검증

- [x] [웹 4차 브라우저 시험](../web/tests/sharing.spec.ts)에서 회원 공유 설정·변경·회수, 다운로드 제한, 연속 저장과 충돌 사본 안내, 권한 회수 후 본문 숨김을 모의 API로 확인했다.
- [x] 격리 서버의 합성 회원 2명으로 기본 보기 권한, 편집 전환, 공유 창 유지와 목록 갱신, 「공유받은 파일」에서 텍스트 파일 즉시 편집을 확인했다.
  - [회원 공유 브라우저 시험](../web/tests/member-sharing-live.mjs)은 [기존 연동 시험 환경](../crates/naru-http/tests/docs/browser.rs)에서 합성 회원 두 명의 Chromium 세션을 분리한다. 소유자가 올린 텍스트 파일에 보기 권한을 부여하고 다운로드·편집 차단을 확인한다. 공유 창을 유지한 채 편집으로 변경한 뒤 수신자의 저장 내용이 소유자에게 보이는지, 회수 후 열어 둔 편집기의 저장과 다시 읽기가 차단되는지 확인한다.
  - 같은 편집 회원이 두 탭에서 동일한 원본을 열고 서로 다른 본문을 순서대로 저장한다. 뒤늦게 저장한 탭의 충돌 사본 안내와 파일명을 확인한 후 소유자와 편집자가 새로 고침해 원본과 사본에 각각 다른 내용이 보존됐는지 확인한다.
  - 전용 PostgreSQL 16 시험 DB와 웹 의존성·Chromium을 준비한 뒤 저장소 루트에서 `cargo test -p naru-http --test docs_sync browser_live_member_sharing -- --ignored --test-threads=1`로 실행한다. 실제 Axum·Vite 서버와 임시 스키마·저장소를 사용한다.
- [x] [공개 링크 브라우저 시험](../web/tests/public.spec.ts)에서 소유자 설정·복사·비활성화·삭제, 비회원 전용 열람, 한영 전환, PDF 이동과 다운로드 제한, 열람 불가 안내를 모의 API로 확인했다.
- [x] 소유자와 비회원의 Chromium 세션을 분리해 주소 복사, 다운로드 허용 전환, 만료·비밀번호 설정 없는 읽기 전용 화면과 편집 차단, 다운로드 제한 이미지·PDF 표시를 확인했다.
  - [공개 링크 연동 시험](../web/tests/public-links-live.mjs)은 위 시험 환경에 Poppler의 `pdftoppm`을 준비하고 `cargo test -p naru-http --test docs_sync browser_live_public_links -- --ignored --test-threads=1`로 실행한다. 소유자의 복사 결과는 시험 페이지 메모리에서만 보관한다. 세션이 없는 별도 Chromium 컨텍스트로 열어 이미지 축소본, [PDF 쪽 이동](assets/public-links/visitor-header.png), 다운로드 금지·허용·재차단과 편집 차단을 확인한다.
- [x] 공개 링크 끄기·파일의 휴지통 이동·링크 삭제 시 비회원에게 같은 열람 불가 안내가 표시됐다.
- [x] [#166](https://github.com/HoBaeBang/naruworks-platform/pull/166)의 [공개 링크 연동 시험](../web/tests/public-links-live.mjs)에서 파일 영구 삭제와 탈퇴 보관 만료 후 기존 주소에 같은 열람 불가 안내가 표시됐다. 조회·보기·다운로드는 모두 404를 반환했고 탈퇴 보관 중에는 보기만 가능했다. [만료 처리 시험](../crates/naru-http/tests/docs/public_expiry.rs)은 실제 처리기에 서울 자정 직전과 정각을 전달해 30일 경계, 삭제 원장과 저장 객체 회수를 확인했다.
- [x] 비회원 링크 헤더에 로그인 버튼 표시, 로고·카테고리·서비스 전환 클릭 시 로그인 화면 이동 확인
  - [좁은 화면](assets/public-links/visitor-mobile.png)에서 한영 전환과 헤더 네 경로의 로그인 화면 이동을 확인했다. 실제 Google 계정은 사용하지 않았다.
  - [공개 링크 로그인 복귀 검사](../web/tests/public-login.spec.ts)는 `web/`에서 `npx playwright test public-login.spec.ts`로 실행한다. 모의 로그인 성공 후 같은 탭에서 원래 링크로 한 번만 돌아가며 계정 언어를 우선 적용하는지 확인한다. 로그인 요청·쿼리·영구 저장소에 공유 키가 남지 않는지, 인증 취소·계정 정지·다른 탭·5분 만료·손상·불일치 시 복귀가 차단되는지 확인한다.
- [x] [웹 7차 브라우저 시험](../web/tests/admin.spec.ts)에서 일반 회원 홈 이동, [회원 목록](assets/admin/members.png) 20명 고정 페이지, 정지 취소·확인과 해제, [서비스 노출 전환](assets/admin/services.png), [카테고리](assets/admin/categories.png) 중복·삭제 차단과 재배정을 모의 API로 확인했다.
- [x] PostgreSQL 통합 시험에서 나루닥스 숨김·노출, 감사 기록, 기존 오픈소스 API 호환, 드라이브 제외, 일반 회원 및 CSRF 거부, 홈 타일 중복 방지를 확인했다.
- [x] 정지 후 **5분 이내**에 세션 갱신과 나루닥스 진입을 차단했다. [실서버 시험](../web/tests/docs/visibility.mjs)에서 정지 취소·확정, 문서 직접 접근 거부와 본문 미노출, 브라우저 시계를 4분 5초 진행한 뒤 자동 갱신 거부, 해제 후 활동 상태와 [감사 기록](../crates/naru-http/tests/docs/browser.rs)을 확인했다. 보관 중 복구 시 정지 유지는 [모의 OIDC 시험](../crates/naru-http/tests/slice1_integration.rs), 기존 연결 종료는 [기기별 시험](../web/tests/docs/devices.mjs)에서 확인했다.
- [x] [#160](https://github.com/HoBaeBang/naruworks-platform/pull/160)의 [나루닥스 실서버 시험](../web/tests/docs/visibility.mjs)에서 관리자 화면으로 숨김·재노출한 뒤 일반 회원의 홈·서비스 전환·드라이브 사이드바, 직접 진입 차단, 같은 파일과 본문 복구 및 감사 기록을 확인했다. 기존 타일로 진입하거나 열린 생성 화면에서 저장하면 서버가 거부하고 메뉴를 갱신한다. `cargo test -p naru-http --test docs_sync browser_live_visibility -- --ignored`로 재현한다.
- [x] [실서버 시험](../web/tests/docs/visibility.mjs)에서 카테고리 추가·이름 변경, 나루닥스 배정, 삭제 차단 후 원본 유지, 기존 카테고리로 재배정 후 삭제를 검증했다. 관리자 저장 직후 카탈로그 갱신과 다른 회원의 재조회 뒤 헤더·홈 필터를 비교했다. 위와 같은 명령으로 재현한다.
- [x] [#167](https://github.com/HoBaeBang/naruworks-platform/pull/167)의 [실서버 시험](../web/tests/docs/visibility.mjs)에서 서비스 숨김 직후 서버의 접근 차단과 다른 회원이 열어 둔 홈·서비스 전환·드라이브 사이드바의 자동 갱신을 확인했다. 서비스 재배정과 카테고리 이름 변경도 열린 헤더와 홈 필터에 반영됐다. 화면은 2초마다 카탈로그 버전을 확인하고 변경 시 서비스와 카테고리 목록을 다시 받는다. 응답 시간과 비활성 탭의 타이머 지연에 따라 반영이 늦어질 수 있어 탭 복귀·네트워크 재연결 때도 확인한다.
  - [세션 시험](../crates/naru-http/tests/docs_sync.rs)과 [홈 브라우저 시험](../web/tests/home.spec.ts)에서 자동 조회와 세션 만료 처리를 확인했다. 일반 목록 조회는 사용자 활동으로 기록한다. 버전 확인과 `poll=true` 목록 자동 조회는 유휴 7일 기한을 연장하지 않는다. 세션과 버전이 일치하는 두 목록만 함께 반영한다.

---

## 4. 나루닥스 내장 편집기 (Slice 4)

[제품 범위](01-SPEC.md#23-나루닥스-naru-docs)와 [기술 설계](03-ARCHITECTURE.md#44-나루닥스-문서와-드라이브)를 기준으로 한다. 4.1~4.3의 완료 항목은 격리된 시험 환경에서 검증한 범위다. 데이터베이스·협업·이관과 운영 전환은 4.4~4.7에 별도로 기록한다.

### 4.1 문서 모델과 동시 편집 검증

[저장 계약과 실험 결과](03-ARCHITECTURE.md#441-공동-편집-시험과-저장-계약)에 브라우저에서 확인한 동작과 미검증 범위를 구분했다. 다음 명령으로 결과를 재현한다.

- **편집·병합**　`web/`에서 `npm ci`, `npx playwright install chromium --only-shell`, `npm run typecheck`, `npx playwright test tests/docs --repeat-each=10`을 차례로 실행한다. 세 시나리오를 각각 10회 확인한다. `npm test`에도 각 시나리오가 포함된다.
- **두 브라우저와 실제 서버**　위 웹 의존성과 Chromium, 테스트용 PostgreSQL의 `DATABASE_URL`을 준비한다. 루트에서 `cargo test -p naru-http --test docs_sync browser_live -- --ignored --nocapture --test-threads=1`을 실행한다. [통합 검사](../crates/naru-http/tests/docs/browser.rs)가 임시 스키마·회원·세션·문서를 만들고 Axum과 Vite를 띄운다. 실제 워커로 발행을 검증하려면 `cargo build --locked -p naru-worker` 후 `DOCS_TEST_WORKER_BIN`에 빌드한 실행 파일의 절대 경로를 지정하고 아래 저장 시험도 실행한다. [CI](https://github.com/HoBaeBang/naruworks-platform/actions/runs/50508119920)는 시험을 네 그룹으로 나누고 `Backend Test`에서 전체 통과 목록을 대조한다.
- **이관 자료**　Node.js 26에서 저장소 루트의 `node --test web/tests/docs/litpage-compat.mjs`로 [합성 표본과 실제 내보내기](03-ARCHITECTURE.md#442-litpage-내보내기-대조)를 대조한다. `node --import ./web/tests/docs/litpage-compat/local.mjs --test web/tests/docs/litpage-export.mjs`로 기존 표본도 확인한다. 별도 서비스 설치나 외부 계정 없이 메모리 SQLite와 가상 첨부를 사용한다.
- **문단 저장과 구독**　테스트용 PostgreSQL에 `DATABASE_URL`을 연결하고 저장소 루트에서 `cargo test -p naru-http --test docs_sync`를 실행한다. DB 연결 설정이 없으면 통합 검사를 건너뛴다.

- [x] 문단 단위 PostgreSQL 저장, 중복 승인, 동시 변경 충돌, 일반 파일 편집 차단, WebSocket 재접속과 공유 회수·기기별 세션 삭제·정지 시 연결 종료를 [통합 시험](../crates/naru-http/tests/docs_sync.rs)으로 확인한다.
- [x] [HTTP·WebSocket 재접속 시험](../crates/naru-http/tests/docs/recovery.rs)에서 일반 텍스트의 같은 위치 동시 삽입, 범위 보정, 겹치는 삭제 거부, 서버 재시작 뒤 중복 승인과 변경 문단 복구, 공유 회수 후 재시도 차단을 확인한다.
- [x] `FR-DOC-001`　[기기별 브라우저 시험](../web/tests/docs/devices.mjs)에서 세션 갱신 후 재연결·저장, 로그아웃한 기기의 두 탭 본문 제거, 다른 기기 연결과 저장 유지, 서비스 숨김·재노출, 정지 후 5분 이내 차단과 직접 진입 시 제자리 안내를 확인했다. [HTTP·WebSocket 시험](../crates/naru-http/tests/docs_sync.rs)에서 로그아웃한 세션의 재접속·편집 거부와 자동 변경 조회·구독의 유휴 7일 기한 유지를 확인했다.
- [ ] 문서·문단 저장 구조에 블록 트리·행·첨부 ID, 참조, 하위 접근 규칙과 복원 버전을 추가한다. 서식·트리 변경의 병합과 권한별 변경 전송을 검증한다.
- [x] `DOC-C5`　[#162](https://github.com/HoBaeBang/naruworks-platform/pull/162)의 [내장 편집기 실서버 시험](../web/tests/docs/concurrency.mjs)에서 같은 블록의 이동과 삭제가 각각 먼저 승인되는 경우를 확인했다. 뒤늦은 요청은 409로 거절됐고 다중 선택과 본문 승인 대기 중인 명령도 최신 순서에서 다시 실행되지 않았다. 두 기기의 분리 입력을 역순으로 전달하고 응답 유실 뒤 기존 변경 ID·범위로 재전송했다. 재열기 후 본문과 순번이 일치했고 삭제된 블록의 부활·중복 반영·루트 변경이 없었다. 겹친 수정과 원격 삭제 때 미승인 원문을 보류하고 공유 회수 후 화면에서 제거했다.
- [x] [공동 편집 시험 화면](assets/docs/live.png)에서 ProseMirror를 실제 서버에 연결해 같은 위치의 한글 조합, 연결 복구, 승인 응답 유실 후 재시도, 최신 상태 재열기, 겹친 수정 보류와 공유 회수 후 본문 제거를 검증했다.
- [ ] 운영 편집기에서 복원 버전 재열기와 미승인 변경 복구를 확인하고 실기기 한글 조합 중에도 검증한다.
- [x] `DOC-IO`　[Litpage 합성 원본과 내보내기 표본](03-ARCHITECTURE.md#442-litpage-내보내기-대조)을 대조해 블록·속성·보기·관계·댓글·권한·첨부의 보존 범위와 누락·미지원 타입을 기록했다. [개발 브랜치 필수 검사 4건](https://github.com/HoBaeBang/naruworks-platform/actions/runs/50534941580)이 통과했다. 별도 [대조 시험](../web/tests/docs/litpage-compat.mjs)에서 실제 출력 경로·바이트와 나루닥스의 판독 결과, 첨부 손상·누락을 확인했다. 전체 이관과 재저장은 4.7에 남겨 둔다.
- [x] [#157](https://github.com/HoBaeBang/naruworks-platform/pull/157)에서 빈 PostgreSQL 16에 마이그레이션 24건을 순서대로 적용하고 재실행 시 추가 적용이 없음을 확인했다. 기존 설치를 재현한 별도 DB에서는 Litpage의 카테고리·숨김 설정을 유지했고 같은 카테고리에 `native` 나루닥스가 비노출 상태로 한 번만 등록됐다.
- [x] [#164](https://github.com/HoBaeBang/naruworks-platform/pull/164)에서 빈 PostgreSQL 16에 마이그레이션 25건을 적용했다. 기존 24건을 적용하고 하위 페이지와 본문을 넣은 DB에 [25번째 마이그레이션](../crates/naru-adapters/migrations/20261214000006_docs_page_state.sql)으로 상태 열을 추가해 기존 페이지가 `active`로 시작하고 제목·위치·본문이 유지됨을 확인했다.
- [ ] 기존 설치의 서비스 전환·롤백 절차를 정리하고 4.7에서 실제 카탈로그·권한·감사 기록을 대조한다.

### 4.2 첫 문서 생성부터 드라이브 재열기까지

[4.1 통합 검사](#41-문서-모델과-동시-편집-검증)의 임시 PostgreSQL 스키마에서만 나루닥스를 활성화한다. [새 문서](assets/first/create.png) → [편집](assets/first/editor.png) → [모바일 재열기](assets/first/mobile.png)를 확인한다. 운영 노출과 기존 문서 이관은 4.7에서 진행한다.

- [x] [#195](https://github.com/HoBaeBang/naruworks-platform/pull/195) `FR-DOC-002` · `DOC-C2`　[첫 방문](assets/docs-start/start.png)에서 한·영 계정별로 폴더 확인 후 제목 없이 한 번만 생성하고 열었다. 취소·빈 문서·일반 템플릿과 드라이브·공유·직접 주소에서는 안내 문서가 생성되지 않음을 확인했다.
- [x] [#195](https://github.com/HoBaeBang/naruworks-platform/pull/195) `DOC-C1`　[홈 통합 검사](../crates/naru-http/tests/docs/home.rs)로 이전 스키마의 문서·제목 보존, 회원 분리, 중복 요청·실패 롤백, 권한 회수·서비스 숨김·상위 폴더 삭제를 검증했다. 영구 삭제 후 자동 생성되지 않고, 도움말 사본이 원본과 독립적인지 확인했다.
- [x] [#195](https://github.com/HoBaeBang/naruworks-platform/pull/195) `DOC-B3·B4` · `DOC-C1`　[브라우저 검사](../web/tests/docs/getting-started.mjs)로 문장과 체크 항목 편집·자동 저장, 모바일 트리, 보드 이동과 표 값 수정, 캘린더·타임라인, 차트와 대시보드 합계, 최근 문서·즐겨찾기와 재열기를 검증했다. 격리된 PostgreSQL에서 `cargo test -p naru-http --test docs_sync docs_home`과 `cargo test -p naru-http --test docs_sync browser_live_getting_started -- --ignored`를 실행했다.
- [x] `FR-DOC-002`　S-03에서 기본 폴더 제안·생성·선택·취소를 확인한다. 변경은 신규 문서만 대상으로 하며 기존 문서·공유받은 문서에는 폴더 선택을 강제하지 않는다.
- [x] `FR-DOC-003` · `FR-DRV-005`　S-04에서 제목과 여러 줄의 본문을 저장한다. S-05에서 같은 문서 ID·제목·본문·승인 순번을 확인하고 언어·테마 변경 후 새로고침한다. 공통 저장 처리의 응답 유실 재시도와 충돌 보류는 4.1에서 검증한다.
- [x] [편집 화면](assets/packages/editor.png)과 [모바일 화면](assets/packages/mobile.png)에서 소유자 복원 ZIP을 확인한다. 실제 브라우저에서 다운로드, 저장 승인 응답 유실 후 같은 ID 재시도, 모의 충돌 응답에 따른 보류와 ZIP 비활성화를 확인한다.
- [x] [패키지 통합 시험](../crates/naru-http/tests/docs/packages.rs)에서 승인 후 라우터와 저장소를 다시 구성하고 저장 경로 오류·재시도, 늦은 작업과 중복 발행, 제목 변경, 10개 보관과 파일 정리를 확인한다. ZIP의 JSON·Markdown·CSV와 SHA-256을 대조하고 비소유자·서비스 숨김 상태에서 다운로드가 차단되는지 확인한다.
  - [발행 무결성 시험](../crates/naru-http/tests/docs/package_integrity.rs)과 [개발 브랜치 검사](https://github.com/HoBaeBang/naruworks-platform/actions/runs/50515434420)에서 기존 ZIP 교체·누락, 첨부 손상, 발행본 정보 변경 시 새 버전을 보류하는지 대조했다. 미지원 블록과 열 수 없는 동기화 원본은 읽기용 사본의 안내와 `manifest.json`의 누락 건수를 확인했다. ZIP 재가져오기나 Litpage 원본 전체의 무손실 검증은 4.7에 남아 있다.
- [x] [#157](https://github.com/HoBaeBang/naruworks-platform/pull/157)의 격리 컨테이너에서 PostgreSQL만 중단하자 Caddy 경유 `/livez`는 200을 유지하고 `/readyz`는 503을 반환했다. DB 재시작 후 API와 웹을 재시작하지 않아도 두 경로 모두 200으로 복구됐다.
- [ ] 실제 배포 환경에서 API·워커 중단과 재기동을 검증한다. 이후 블록·DB 표·협업 기록·첨부가 추가될 때마다 패키지를 확장하고 ZIP 가져오기와 버전 복원을 검증한다.

#### 모바일 읽기와 편집

- [x] [#237](https://github.com/HoBaeBang/naruworks-platform/pull/237) PR과 develop 검사 각각 4건, 별도 검증 11건 통과. S-04 첫 화면을 [시작하기 시험](../web/tests/docs/getting-started.mjs)으로 확인한다. 트리를 닫고 320·360·390·416·738·816px에서 가로 넘침이 없고 첫 `.doc-body` 상단이 180px 이내인지 측정한다. 공통 헤더·푸터, 저장·보류·미저장, 한영·다크, 44px 도구, 키보드와 대화상자 초점, 소유자·편집·보기 권한과 회수, 900/901px 전환을 대조한다.
- [x] [#238](https://github.com/HoBaeBang/naruworks-platform/pull/238) PR과 develop 검사 각각 4건, 독립 검증 11건 통과. [독립 탐색 시험](../web/tests/docs/adaptive-tree.mjs)으로 599/600·839/840·900/901px, 본문 559/560px, 960↔360·738↔360·816↔416px 전환에서 직접 고정·접기, 본문 위치·선택 방향·한글 조합·저장 대기와 검색·트리 위치를 확인한다. 배경 차단, 바깥 터치, 하위 창·Esc 초점 복귀, 미저장 이동 차단과 [권한 회수](../web/tests/docs/tree-filter.mjs)도 확인한다.
- [x] [#240](https://github.com/HoBaeBang/naruworks-platform/pull/240) PR과 develop 검사, 독립 검증 10건 통과. [화면을 접은 첫 배치](../web/tests/docs/fold-reflow.mjs)를 확인한다. 고정 트리가 보이는 창에서 [블록](../web/tests/docs/blocks.mjs)·[미디어](../web/tests/docs/media.mjs)를 390px로 좁힌 직후와 크기 변경 이벤트의 첫 배치에서 가로 넘침이 없어야 한다. 840→839·960→320·1440→416·960→738·960→816px에서도 트리 여백이 사라지고 더보기 버튼과 하단 탐색을 사용할 수 있는지 확인한다.
- [x] [#239](https://github.com/HoBaeBang/naruworks-platform/pull/239) PR 검사와 develop 재검사, 독립 검증 10건 통과. [하단 탐색 시험](../web/tests/docs/mobile-nav.mjs)으로 좁은 창의 네 버튼과 44px 터치 영역, 회전·분할 후 본문과 푸터 접근, 검색 범위와 초점, 창을 닫을 때의 복귀, 저장 위치 변경 취소와 실제 생성을 확인한다. 입력·선택·찾기·발표·대화상자와의 겹침, 미승인·미저장 차단, [읽기 전용·권한 회수](../web/tests/docs/tree-filter.mjs)와 [영문 다크 알림에서 행 이동](../web/tests/docs/database-notices.mjs)도 확인한다.
  - [창 크기 변경 시험](https://github.com/HoBaeBang/naruworks-platform/actions/runs/50531349758)에서 738×819px를 839×520px로 바꾼 직후 본문 160px 지점으로 직접 이동하면 그 위치를 유지했다. 맨 아래로 내리면 [푸터](assets/docs-fold-footer/after.png)가 하단 탐색 위에 보였다. `browser_live_getting_started`에서 재현한다. 실기기 확인은 남아 있다.
- [x] [#241](https://github.com/HoBaeBang/naruworks-platform/pull/241) PR과 develop 검사, 독립 검증 11건 통과. [모바일 입력 시험](../web/tests/docs/mobile-input.mjs)에서 네 명령과 44px 터치 영역, 키보드 초점 복귀, 한글 조합 중 접기·펼치기와 명령 잠금, 승인 대기·저장 후 재열기, 가시 영역 축소 모의 시험과 커서 아래 한 줄을 확인한다. [Linux 한글 입력기](../web/tests/docs/ime/check.mjs)에서 조합과 커서·전송 여부를 확인한다. 영문 다크 화면과 [저장 응답 유실·동시 편집·계정 전환](../web/tests/docs/reconnect-edits.mjs), 읽기 전용과 [잠금·권한 회수](../web/tests/docs/page-state.mjs)도 대조한다.
  - [초점 복귀 직후 커서 이동](https://github.com/HoBaeBang/naruworks-platform/actions/runs/50520888815)은 macOS의 ⌘↑와 Linux의 Ctrl+Home으로 검증했다. 도구에서 Esc로 돌아와 즉시 이동한 뒤 두 프레임이 지나도 선택 양 끝이 문단 시작에 있고 본문이 그대로였다.
- [x] [#242](https://github.com/HoBaeBang/naruworks-platform/pull/242) PR과 develop 검사, 독립 검증 16건 통과. [모바일 DB 시험](../web/tests/docs/mobile-database.mjs)으로 320·360·390·416·738·816px와 데스크톱 전환에서 인라인·전체 페이지의 제목과 상태, 검색·필터, 보기 선택, 44px 버튼, 더보기와 초점 복귀, 단일 행 추가와 재열기를 확인한다. 영문 다크 화면, 열람자, [저장된 공용 보기와 집계](../web/tests/docs/database-groups.mjs), [선택지 변경과 전체 표 유지](../web/tests/docs/database-options.mjs), [다른 세션의 권한 회수](../web/tests/docs/database-views.mjs)와 [상태 열 회수 후 요약·검색](../web/tests/docs/database-cards.mjs)도 대조한다.
- [x] [#243](https://github.com/HoBaeBang/naruworks-platform/pull/243) PR과 develop 검사, 모의 환경 연동 48건·독립 검증 14건 통과. [전체 표 전환 시험](../web/tests/docs/fold-table.mjs)에서 320·360·416·738·816·840·960px를 오가며 인라인과 전체 페이지의 제목 고정, 끝·중간 열, 직접 이동과 일시적인 스크롤 제한, 행 위치 오차 1px 이내를 확인한다. 요약 전환, 긴 제목, 검색·정렬, 양방향 키보드 초점과 [저장된 그룹·집계의 영문 다크 모드와 행·열 권한 회수](../web/tests/docs/database-groups.mjs)도 대조한다.
- [x] [댓글·공유·속성 상세](../web/tests/docs/detail-panel.mjs)에서 839↔840px 전환과 가시 영역 축소, 입력 유지, 닫기·Esc 후 호출 버튼과 대체 도구로의 초점 복귀를 확인했다.
  - [댓글 권한 회수](../web/tests/docs/page-threads.mjs)로 작성란이 사라지고 공유까지 회수하면 대화가 닫혔다. [열 숨김](../web/tests/docs/database-columns.mjs) 후 늦은 응답에도 값과 초안이 돌아오지 않았다. [개발 브랜치 검사](https://github.com/HoBaeBang/naruworks-platform/actions/runs/50513563769)와 별도로 소유자가 공유 창에 검색어를 입력한 상태에서 관리자가 서비스를 숨겼을 때 창과 입력란이 제거되는지 확인했다.
- [ ] 실기기 검증은 모의 시험과 따로 기록한다. 폴드 7·8 바깥·안쪽 화면에서 Chrome·삼성 인터넷의 주소창 표시와 숨김, 분할 화면·큰 글꼴·회전, 삼성 키보드와 Gboard의 한글 입력을 확인한다. iOS Safari에서도 키보드와 터치 동작을 확인한다.

### 4.3 블록 편집기와 페이지

- [x] `DOC-A1`　[블록 편집](assets/blocks/blocks.png)에서 Enter 분할, [명령 메뉴](assets/blocks/menu.png)와 슬래시로 추가·복제·변환, 손잡이 드래그와 키보드 이동, [모바일](assets/blocks/mobile.png)에서 삭제를 확인했다.
- [x] `DOC-A1`　[브라우저 시험](../web/tests/docs/blocks.mjs)에서 [슬래시 검색](assets/slash/desktop.png)의 즉시 입력, 한·영 이름과 별칭, 방향키 순환·Enter·취소, 비활성 항목·결과 없음, 조합 중 Enter, 다른 탭의 본문 보존과 [모바일 너비](assets/slash/mobile.png)를 확인했다.
- [x] `DOC-A2`　본문·제목 1~4·글머리 목록·인용을 지원한다. [API 통합 시험](../crates/naru-http/tests/docs/blocks.rs)에서 권한, 마지막 블록 삭제 거부, 이모지 분할 경계, 중복 요청, 순서와 복원 ZIP을 검증했다.
- [x] [브라우저 시험](../web/tests/docs/blocks.mjs)에서 두 탭 동기화와 재열기를 확인했다. 응답을 지연하고 연속 Enter로 두 문단을 입력한 뒤 첫 응답이 유실돼도 중복 없이 저장되는지 검증했다. 실행 명령은 `cargo test -p naru-http --test docs_sync browser_live -- --ignored --nocapture --test-threads=1`이다.
- [x] `DOC-A1`　[브라우저 시험](../web/tests/docs/selection.mjs)에서 [키보드 범위 선택](assets/selection/desktop.png), [모바일 비연속 선택](assets/selection/mobile.png), 이동·복제·삭제 취소와 확정, 재열기, 원격 순서 변경 시 선택 해제를 확인했다.
- [x] [다중 선택 API 시험](../crates/naru-http/tests/docs/selection.rs)에서 읽기 권한의 변경 거부, 잘못된 대상·전체 삭제·이동 경계 차단, 오래된 요청의 충돌, 동시 복제 재전송과 삭제 후 순서 정합성을 확인했다.
- [x] `DOC-A1`　[브라우저 시험](../web/tests/docs/nesting.mjs)에서 [Tab·Shift+Tab](assets/nesting/desktop.png)과 [모바일 메뉴](assets/nesting/mobile.png)의 들여쓰기·내어쓰기, 자식을 포함한 형제 이동, 두 탭 동기화, 재열기, 부모 복제·삭제 후 자식 보존을 확인했다.
- [x] [중첩 API 시험](../crates/naru-http/tests/docs/nesting.rs)에서 이동 경계·기준 순번 충돌, 부모와 자식 동시 선택 시 중복 복제 방지, 삭제 후 자식 승격, 분할·재전송과 복원 ZIP의 부모 ID를 대조했다.
- [x] `DOC-A1`　[브라우저 시험](../web/tests/docs/history.mjs)에서 [단축키와 버튼](assets/history/desktop.png), [모바일](assets/history/mobile.png), 저장 직전 실행 취소, 새로고침 후 다시 실행, 응답 유실 재전송, [동시 편집 시 중단](assets/history/conflict.png)을 확인했다.
- [x] [이력 API 시험](../crates/naru-http/tests/docs/history.rs)에서 본문·분할·중첩·복제·일괄 삭제·순서 복원, 권한과 세션 경계, 오래된 요청 거부, 새 입력 뒤 다시 실행 차단과 50건 보관을 확인했다.
- [x] `DOC-A1`　[마크다운 규칙](../crates/naru-core/src/application/docs_markdown.rs)과 [API 시험](../crates/naru-http/tests/docs/markdown.rs)에서 블록·인라인 기호, 권한·중복 요청·기준 순번, 이모지 경계, 기존 밑줄·체크 상태 보존과 실행 취소·다시 실행을 검증했다.
- [x] `DOC-A1`　[브라우저 시험](../web/tests/docs/markdown.mjs)에서 [마크다운 변환](assets/markdown/desktop.png), [모바일 표시](assets/markdown/mobile.png), 응답이 늦을 때 연속 입력·문단 분할, 원문 복원, 두 탭 반영과 재열기, 조합 이벤트·붙여넣기 제외를 확인했다.
- [x] `DOC-A1`　[붙여넣기 API 시험](../crates/naru-http/tests/docs/paste.rs)에서 이모지 경계, 기존 링크 분리, 권한·재전송·기준 순번, 잘못된 서식·멘션 거절, 실행 취소와 다시 실행을 검증했다.
- [x] `DOC-A1`　[브라우저 시험](../web/tests/docs/paste.mjs)에서 [선택 영역 교체와 중첩 서식](assets/paste/desktop.png), [좁은 화면](assets/paste/mobile.png), 여러 문단 복사, 평문 붙여넣기, 용량 초과 시 원문 보존, 연속 입력과 두 탭 동기화·재열기를 확인했다.
- [x] `DOC-A1`　[브라우저 시험](../web/tests/docs/attachments.mjs)에서 [파일 드롭](assets/attachments/desktop.png), 메뉴 첨부, [좁은 화면](assets/attachments/mobile.png), 전송 취소와 충돌 복구, 두 탭 동기화, 실행 취소·다시 실행, 재열기와 한글 파일명·원본 다운로드를 확인했다.
- [x] `DOC-A1`　[바꾸기 API 시험](../crates/naru-http/tests/docs/replace.rs)에서 단건·전체 교체, 빈 문구로 삭제, 이모지 경계와 서식 유지, 원문 포함 여부, 권한·재전송·기준 순번, 표 셀 용량 초과 시 전체 취소와 실행 취소·다시 실행을 확인했다.
- [x] `DOC-A1`　[브라우저 시험](../web/tests/docs/find.mjs)에서 [본문과 표 검색](assets/find/desktop.png), [좁은 화면](assets/find/mobile.png), 단축키 순환, 열람자 검색, 두 브라우저 결과 동기화, 수식 원문 선택, 충돌 후 재편집과 재열기를 확인했다.
- [x] `DOC-A1`　[Linux 한글 입력기 시험](../web/tests/docs/ime/check.mjs)에서 IBus 두벌식으로 [조합](assets/ime/composition.png)·받침 삭제·문장 중간 입력, 이모지 앞 [첫 Enter로 확정](assets/ime/commit.png)과 [다음 Enter로 문단 분할](assets/ime/split.png), 저장·재열기와 커서 위치를 확인했다.
- [ ] `DOC-A1`　macOS·Windows 기본 입력기와 모바일 실기기에서 조합 확정과 문단 분할, 이모지 경계의 커서 이동을 확인한다.
- [x] `DOC-A2`　[블록 API 시험](../crates/naru-http/tests/docs/content.rs)에서 번호 목록 연속 입력, 체크 상태 권한·재전송·복제·실행 취소, 토글의 첫 자식 생성, 구분선 입력 차단과 복원 ZIP을 확인했다.
- [x] `DOC-A2`　[브라우저 시험](../web/tests/docs/content.mjs)에서 [다섯 가지 블록](assets/content/desktop.png), [모바일 화면](assets/content/mobile.png), [접힌 토글](assets/content/collapsed.png)의 하위 내용 동기화와 다른 탭의 체크 상태 반영을 확인했다.
- [x] `DOC-A2`　[서식 API 시험](../crates/naru-http/tests/docs/inline.rs)에서 권한·재전송·오래된 요청·이모지 경계·링크 주소 검증, 본문 삽입과 분할·복제·실행 취소·다시 실행, 복원 ZIP의 JSON을 대조했다.
- [x] `DOC-A2`　[브라우저 시험](../web/tests/docs/inline.mjs)에서 [선택 도구](assets/inline/desktop.png), 단축키·글자색·배경색과 서식 조합, 두 탭의 링크 반영, [모바일 링크 편집](assets/inline/mobile.png)과 재열기를 확인했다.
- [x] `DOC-A2`　[멘션 API 시험](../crates/naru-http/tests/docs/mentions.rs)에서 날짜 유효성, 페이지 검색과 접근 제한, 상위 폴더 휴지통·제목 불일치, 재전송·실행 취소·다시 실행·분할과 복원 ZIP을 확인했다.
- [x] `DOC-A2`　[브라우저 시험](../web/tests/docs/mentions.mjs)에서 [날짜·페이지 삽입](assets/mentions/desktop.png), 대상 재선택, 두 탭 동기화, 원문 열기와 [모바일 멘션 해제](assets/mentions/mobile.png) 후 실행 취소·재열기를 확인했다.
- [x] `DOC-A2`　[일반 표 API 시험](../crates/naru-http/tests/docs/table.rs)에서 권한, 셀·행·열 경계와 형식, 중복 저장과 기준 순번 충돌, 본문 보호, 복제·삭제·이동·실행 취소·다시 실행과 복원 ZIP을 검증했다.
- [x] `DOC-A2`　[브라우저 시험](../web/tests/docs/table.mjs)에서 [표 생성](assets/table/desktop.png), [셀 입력과 행·열 추가](assets/table/editor.png), [모바일 편집](assets/table/mobile.png), 삭제 확인, 두 탭 동기화와 충돌 시 초안 유지, 실행 취소와 재열기를 확인했다.
- [x] `DOC-A2`　[원문 블록 API 시험](../crates/naru-http/tests/docs/source.rs)에서 코드 언어·크기·권한, 중복 저장과 기준 순번 충돌, 원문 보호, 복제·본문 변환·실행 취소·다시 실행과 복원 ZIP을 검증했다.
- [x] `DOC-A2`　[브라우저 시험](../web/tests/docs/source.mjs)에서 [코드 구문 강조와 수식·Mermaid 표시](assets/source/desktop.png), [원문 편집](assets/source/editor.png), 오류 수정·저장·재열기, 다이어그램 이동과 [모바일 미리보기](assets/source/mobile.png)를 확인했다.
- [x] `DOC-A2`　[다중 서식 API 시험](../crates/naru-http/tests/docs/format_ranges.rs)에서 보기 전용 권한, 재전송과 기준 순번 충돌, 이모지 경계, 대상 중복·누락, 원문 블록 보호와 일괄 실행 취소·다시 실행을 확인했다.
- [x] `DOC-A2`　[브라우저 시험](../web/tests/docs/ranges.mjs)에서 [여러 문단의 부분 선택](assets/ranges/desktop.png), 역방향 드래그와 단축키, Shift 클릭과 링크, 두 탭 동기화, [모바일 문단 선택](assets/ranges/mobile.png)과 [배경색 저장 후 재열기](assets/ranges/result.png)를 확인했다.
- [x] `DOC-A3`　[목차 API 시험](../crates/naru-http/tests/docs/toc.rs)으로 편집 권한·순번 충돌·재전송, 빈 본문과 자식 제한, 실행 취소·다시 실행, 다중 복제, 복원 ZIP의 JSON·CSV·Markdown을 확인했다.
- [x] `DOC-A3`　[목차 브라우저 시험](../web/tests/docs/toc.mjs)으로 [제목 단계와 문서 순서](assets/toc/desktop.png), 검색·메뉴·빈 상태, 중복 제목과 접힌 토글 탐색, 보기 전용 탭의 변경 반영, 충돌 시 초안 보존과 [모바일 재열기](assets/toc/mobile.png)를 확인했다.
- [x] [#209](https://github.com/HoBaeBang/naruworks-platform/pull/209) `NW-4.2` · `DOC-A3`　[다단과 탭 통합 시험](../crates/naru-http/tests/docs/layout.rs)으로 기존 문서 이행, 계층과 ID, 경합·재전송, 권한 회수·잠금, 블록 및 페이지 복제, 실행 취소와 ZIP을 검증했다. [실서버 시험](../web/tests/docs/layout.mjs)으로 [본문 편집과 탭 이동](assets/docs-layout/desktop.png), 추가·이름 변경·병합·해제, 두 기기 경합·보기 전용, 응답 유실, [모바일 다크 화면](assets/docs-layout/mobile.png)을 확인했다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_layout_migration_history_and_export`와 `cargo test -p naru-http --test docs_sync browser_live_layout -- --ignored`를 실행했다.
- [x] [#210](https://github.com/HoBaeBang/naruworks-platform/pull/210) `NW-4.2` · `DOC-A3`　[동기화 블록 통합 시험](../crates/naru-http/tests/docs/synced.rs)으로 이행, 재전송, 원본 위키 검증 취소, 권한 회수와 행 제한, 잠금·휴지통·삭제, 참조 연결 차단, 서식 보존 해제·복제와 ZIP을 확인했다. [실서버 시험](../web/tests/docs/synced.mjs)에서 [페이지 간 양방향 편집](assets/docs-synced/desktop.png), 원본 이동, 응답 유실, 경합과 초안 보호, 보기 전용, 잠금 해제, [모바일 영어 다크 모드](assets/docs-synced/mobile.png)를 검증했다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_synced`와 `cargo test -p naru-http --test docs_sync browser_live_synced -- --ignored`를 실행했다.
- [x] `DOC-A4`　[일반 파일 첨부 시험](../crates/naru-http/tests/docs/attachments.rs)에서 파일명과 크기, 편집·다운로드 권한, 재전송, 삭제와 복원, 복제 시 중복 제거, ZIP의 원본과 해시, 원본 누락 시 직전 리비전 보존을 확인했다.
- [x] `DOC-A4`　[이미지 API 시험](../crates/naru-http/tests/docs/attachments.rs)에서 파일 헤더 판별, WebP 축소, 권한 회수, 손상 파일, 설명 검증, 복제본의 독립 편집과 실행 취소·다시 실행, 복원 ZIP을 대조했다.
- [x] `DOC-A4`　[브라우저 시험](../web/tests/docs/images.mjs)에서 [본문 미리보기](assets/images/desktop.png)와 [캡션·대체 텍스트 편집](assets/images/edit.png), 보기 전용 탭 반영, 충돌 시 초안 유지, [모바일 너비 재열기](assets/images/mobile.png), 미리보기 실패 후 원본 자동 요청 차단과 명시적 다운로드를 확인했다.
- [x] `DOC-A4`　[PDF API 시험](../crates/naru-http/tests/docs/attachments.rs)에서 헤더 판별, 첫째·둘째 쪽 PNG의 크기와 픽셀, 잘못된 번호와 없는 쪽, 손상·크기·해시 불일치, 다운로드 제한과 공유 회수, 삭제·실행 취소·복제와 복원 ZIP의 원본을 확인했다.
- [x] `DOC-A4`　[브라우저 시험](../web/tests/docs/pdf.mjs)에서 [첫 쪽](assets/pdf/desktop.png), 보기 전용 탭의 독립적인 쪽 이동, 본문 동기화와 [모바일 재열기 후 둘째 쪽](assets/pdf/mobile.png)을 확인했다. 지연·변환 실패·접근 거부 응답을 모의해 다시 시도, 이전 쪽 숨김과 원본 자동 요청 차단을 확인하고 직접 다운로드한 원본을 대조했다.
- [x] `DOC-A4`　[웹 북마크 API 시험](../crates/naru-http/tests/docs/bookmarks.rs)에서 제목·주소 검증, 권한과 변경 재전송, 오래된 순번 거부, 일반 입력·서식·바꾸기·자식 중첩 차단, 복제·실행 취소·다시 실행과 ZIP의 JSON·Markdown·CSV를 대조했다.
- [x] `DOC-A4`　[브라우저 시험](../web/tests/docs/bookmarks.mjs)에서 [카드 생성](assets/bookmarks/desktop.png), [제목과 주소 편집](assets/bookmarks/edit.png), 보기 전용 탭 반영, [모바일 너비 재열기](assets/bookmarks/mobile.png), 외부 자동 요청 없음과 모의 충돌 시 초안 보존을 확인했다.
- [x] `DOC-A4`　[미디어 API 시험](../crates/naru-http/tests/docs/attachments.rs)에서 WebM·MP3 판별, 확장자 위장, 중복 전송, 권한 제한, 파일 손상, 설명 검증, 복제·실행 취소·다시 실행과 복원 ZIP을 확인했다.
- [x] `DOC-A4`　[브라우저 시험](../web/tests/docs/media.mjs)에서 슬래시 검색과 첨부, [본문 재생](assets/media/desktop.png)·일시 정지·탐색·정지, 설명 동기화, [모바일 너비](assets/media/mobile.png), 요청 취소와 손상 응답 재시도, 접근 거부를 확인했다. 실제 재생 중 다운로드를 금지하면 플레이어가 사라지고 재진입해도 원본을 요청하지 않았다.
- [x] `DOC-C1·DOC-A3`　[페이지 API 시험](../crates/naru-http/tests/docs/pages.rs)으로 루트 호환, 하위 페이지 첫 문단·제목·이동, 중복·순환·교차 요청 거부, 페이지별 이력·바꾸기, 전체 ZIP 순서·첨부 원본을 검증했다. 같은 순번에서 형제 페이지를 서로의 하위로 옮긴 두 요청 중 한 건만 승인되고 다른 건은 409로 거절됐다. 전체 트리를 다시 읽어 순환·유실 없이 승인 순번이 1만 증가했음을 확인했다.
- [x] `DOC-C1·DOC-A3`　[브라우저 시험](../web/tests/docs/pages.mjs)으로 [트리와 경로](assets/docs-pages/tree.png), 키보드 이동, 두 기기의 미승인 입력 보존, 보기 전용·권한 회수, [모바일 영어 다크 화면](assets/docs-pages/mobile.png)에서 직접 주소 재열기를 확인했다.
- [x] `DOC-C1`　[#163](https://github.com/HoBaeBang/naruworks-platform/pull/163)의 [복제 API 시험](../crates/naru-http/tests/docs/page_copy.rs)과 [브라우저 시험](../web/tests/docs/pages.mjs)에서 같은 부모 아래 원본 바로 다음에 [사본과 모든 자손](assets/docs-pages/duplicate.png)이 생기는 것을 확인했다. 새 페이지·블록 ID로 중첩과 순서, 서식·표·미디어·첨부 참조와 문서 권한을 유지하고 이력은 분리했다. 중복 재전송은 한 번만 승인됐고 실패 시 형제 위치가 복구됐다. 사본 이동·편집·재열기 후 원본이 유지됐으며 루트·타 문서·열람자·공유 회수 후의 복제는 차단됐다.
- [x] `DOC-C1`　[#164](https://github.com/HoBaeBang/naruworks-platform/pull/164)의 [상태 API 시험](../crates/naru-http/tests/docs/page_state.rs)과 [브라우저 시험](../web/tests/docs/page-state.mjs)에서 편집자의 [잠금·해제](assets/docs-pages/locked.png), [보관·휴지통과 복원](assets/docs-pages/restore.png)을 검증했다. 상위 상태로 자손 편집·업로드·이력 변경과 이동 대상 우회를 막고, 잠금·보관·휴지통 상태의 자손이 하나라도 있으면 상위 페이지 복제 전체를 거절했다. 상태 해제 뒤에는 복제할 수 있었다. 비활성 페이지는 일반 트리·이전 주소의 본문·열린 발표·Markdown·CSV에서 제외했고, 복원 ZIP에는 상태와 첨부 원본을 보존했다. 보이는 형제 사이 이동과 복원 뒤 순서·ID·이력, 재연결과 공유 회수도 확인했다.
- [x] `DOC-C1`　[#236](https://github.com/HoBaeBang/naruworks-platform/pull/236)의 PR·개발 브랜치 CI와 총괄 독립 검증 7건 통과. [트리의 하위 제목 검색](assets/docs-tree-filter/desktop.png)과 [영문 모바일 다크](assets/docs-tree-filter/mobile.png)에서 접힌 가지·종류·공백·동명과 경로·초기화·한글 조합·키보드 열기를 확인한다. [실서버 시험](../web/tests/docs/tree-filter.mjs)은 다른 기기의 제목 변경·이동·보관·행 숨김·공유 회수와 트리 제목 필터의 검색어 미전송·미저장을 대조한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync browser_live_tree_filter -- --ignored`로 확인한다.
- [x] `DOC-C1`　[꾸미기](https://github.com/HoBaeBang/naruworks-platform/actions/runs/50519119189)와 [문서 검색](https://github.com/HoBaeBang/naruworks-platform/actions/runs/50517347155)의 개발 브랜치 검사와 실제 서버 연동 시험에서 소유자·편집자·보기 회원의 결과를 대조했다.
  - [꾸미기 API](../crates/naru-http/tests/docs/page_style.rs)와 [화면 시험](../web/tests/docs/page-style.mjs)에서 아이콘·커버·글꼴·폭 저장과 초기화, 보기 회원의 설정 변경 차단, 다른 탭의 변경과 충돌, 재열기를 확인했다. 자손 복제 후 사본만 초기화하고 원본을 보관해도 ZIP에 원본 설정이 남았다.
  - [검색 API](../crates/naru-http/tests/docs/search.rs)와 [홈·트리 시험](../web/tests/docs/page-search.mjs)에서 제목·본문·일반 표, 종류 필터, 역링크 출처와 대상, 50건 상한, DB 속성값 제외를 확인했다. 행 숨김 후 지연 응답으로 제목이 되살아나지 않았고 공유 회수 후 최근 문서·즐겨찾기에서 사라졌다.
- [x] `DOC-C2`　S-03에서 한·영 문서 템플릿을 검색하고 읽기 전용으로 미리 본다. 취소 시 파일이 생기지 않고, 선택한 제목·폴더로 만든 독립 사본만 편집·재열기·복원 ZIP에 반영되는지 확인했다. [권한·롤백·ZIP 시험](../crates/naru-http/tests/docs/templates.rs)과 [브라우저 시험](../web/tests/docs/templates.mjs)에서 중복 제출 방지, 초점 복귀, [모바일 다크 화면](assets/templates/mobile.png)을 함께 확인했다.
- [x] `DOC-C2`　[발표 브라우저 시험](../web/tests/docs/presentation.mjs)으로 [데스크톱](assets/presentation/desktop.png)과 [모바일](assets/presentation/mobile.png)에서 구분선과 중첩, 긴 본문, 읽기 전용 표시, 키보드·터치 전환, 초점 복귀, 다른 탭 변경과 권한 회수·로그아웃을 확인했다. 서비스 숨김은 [실제 서버 시험](../crates/naru-http/tests/docs_sync.rs)과 브라우저의 연결 종료·404 응답 재현을 함께 대조했다.

### 4.4 DB 원본·속성·계산·권한

[#169](https://github.com/HoBaeBang/naruworks-platform/pull/169)에서 [전체 페이지 DB와 행](../web/tests/docs/database.mjs)의 생성, 제목·본문 수정, 모바일 재열기와 응답 유실 후 재전송을 검증했다. [PostgreSQL 시험](../crates/naru-http/tests/docs/database.rs)에서 문서 간 분리, 권한, 잠금·보관·휴지통과 복원 ZIP의 연결 ID 보존을 확인했다. 이 범위는 `DOC-B1`과 `DOC-B2`의 일부다.

[#170](https://github.com/HoBaeBang/naruworks-platform/pull/170)에서 [기본 속성의 추가·개명·삭제와 행 값 편집](../web/tests/docs/properties.mjs), 숫자 정밀도와 빈 값·0·체크 해제 구분, 다른 기기와 충돌할 때 입력 보존을 검증했다. [통합 시험](../crates/naru-http/tests/docs/properties.rs)에서 원본·행별 조회 범위, 드라이브 권한, 잠금·비활성 행의 값 보호와 복원 ZIP을 확인했다. 나머지 속성과 계산은 아래 항목에서 추적한다.

[#171](https://github.com/HoBaeBang/naruworks-platform/pull/171)에서 [구조 잠금 중 행 추가와 제목·본문·값 편집](../web/tests/docs/structure.mjs), 속성 변경 차단과 잠금 해제 후 초안 재시도를 검증했다. [통합 시험](../crates/naru-http/tests/docs/structure.rs)에서 원본별 잠금의 독립성, 권한 회수와 페이지 상태 전파, 경합과 복원 ZIP을 확인했다.

[#172](https://github.com/HoBaeBang/naruworks-platform/pull/172)에서 [데이터 포함과 구조만 복제](../web/tests/docs/database-copy.mjs), 두 화면의 독립 편집과 모바일 상위 가지 복제를 검증했다. [통합 시험](../crates/naru-http/tests/docs/database_copy.rs)에서 원본·속성·행의 새 ID 연결, 구조 잠금 보존, 첨부와 복원 ZIP, 실패 시 전체 취소를 확인했다.

[#173](https://github.com/HoBaeBang/naruworks-platform/pull/173)에서 [공유 편집자의 내용과 구조 편집 구분](../web/tests/docs/database-access.mjs), 다른 화면에서 권한을 바꿀 때 초안 보호와 공유 회수 후 입력 정리를 검증했다. [통합 시험](../crates/naru-http/tests/docs/database_access.rs)에서 소유자의 잠금 복구, 상위 가지 보호, 경합, 복제와 복원 ZIP의 원본별 설정 보존을 확인했다.

[#174](https://github.com/HoBaeBang/naruworks-platform/pull/174)에서 [공유 회원별 열 숨김·읽기 전용과 상속 복원](../web/tests/docs/database-columns.mjs), 미승인 셀 입력 정리와 다른 열의 초안 보존을 검증했다. [통합 시험](../crates/naru-http/tests/docs/database_columns.rs)에서 원본·행·증분 응답 필터링, 재전송과 동시 변경, 재공유·복제 시 제한 유지와 소유자 ZIP을 확인했다.

[#175](https://github.com/HoBaeBang/naruworks-platform/pull/175)에서 [회원별 행 숨김·읽기 전용과 상속 복원](../web/tests/docs/database-rows.mjs), 모바일 상세 표시와 권한 변경 시 미승인 본문 정리를 검증했다. [통합 시험](../crates/naru-http/tests/docs/database_rows.rs)에서 하위 페이지·중첩 DB로의 제한 전파, 숨긴 첨부 접근 차단과 데이터 포함 복제 시 행 제한 유지를 확인했다. 이 범위는 `DOC-B6`의 일부다.

[#177](https://github.com/HoBaeBang/naruworks-platform/pull/177)에서 [단일 선택·다중 선택·상태](../web/tests/docs/database-options.mjs)의 표·모바일 행 편집, 선택지 순서와 이름 변경, 동시 편집과 숨긴 열의 초안 폐기를 검증했다. [통합 시험](../crates/naru-http/tests/docs/database_options.rs)에서 사용 중인 선택지 삭제 차단, 권한 회수 후 재전송, 복제와 복원 ZIP의 연결을 확인했다. 이 범위는 `DOC-B2`의 일부다.

[#178](https://github.com/HoBaeBang/naruworks-platform/pull/178)에서 [날짜·기간·URL·이메일·전화번호](../web/tests/docs/database-fields.mjs)의 표와 모바일 행 편집, 시간대가 다른 기기에서 윤일 유지, 외부 요청 방지, 동시 편집과 열 숨김 시 초안 정리를 검증했다. [통합 시험](../crates/naru-http/tests/docs/database_fields.rs)에서 형식 오류와 권한 제한, 변경 재전송, 두 복제 방식과 복원 ZIP의 값 보존을 확인했다. 이 범위는 `DOC-B2`의 일부다.

[#179](https://github.com/HoBaeBang/naruworks-platform/pull/179)에서 [자동 번호와 생성·수정 기록](../web/tests/docs/database-records.mjs)의 표·모바일 표시, 행 편집과 열 재생성, 숨긴 열 삭제 후 수정 정보 보호를 검증했다. [통합 시험](../crates/naru-http/tests/docs/database_records.rs)에서 이전 이력 이행, 읽기 전용 보호, 동시 생성과 재전송, 복제·복원·탈퇴 처리를 확인했다. 이 범위는 `DOC-B2`의 일부다.

[#180](https://github.com/HoBaeBang/naruworks-platform/pull/180)에서 [담당자 속성](../web/tests/docs/database-assignees.mjs)의 회원 검색과 동명이인 구별, 모바일 지정·해제, 동시 변경 시 재선택과 열 숨김 시 초안 폐기를 검증했다. [통합 시험](../crates/naru-http/tests/docs/database_assignees.rs)에서 문서·행·열 권한, 후보 참조 재사용 제한, 복제와 복원 ZIP을 확인했다. 이 범위는 `DOC-B2`의 일부다.

[#181](https://github.com/HoBaeBang/naruworks-platform/pull/181)에서 [위치·장소](../web/tests/docs/database-locations.mjs)의 표와 모바일 행 편집, 한글 장소명과 선택적 좌표 보존, 동시 변경과 열 숨김 시 초안 폐기를 검증했다. [통합 시험](../crates/naru-http/tests/docs/database_fields.rs)에서 이전 자료 이행, 좌표 경계와 오류 처리, 권한·재전송, 복제와 복원 ZIP을 확인했다. 이 범위는 `DOC-B2`의 일부다.

[#182](https://github.com/HoBaeBang/naruworks-platform/pull/182)에서 [원본 표와 모바일 행 상세의 속성 순서 변경](../web/tests/docs/database-order.mjs), 두 기기의 동시 편집, 응답 유실 후 재전송과 권한 회수 처리를 검증했다. [통합 시험](../crates/naru-http/tests/docs/database_order.rs)에서 기존 순서 이행, 제목 열 고정, 잠금과 권한, 복제와 복원 ZIP의 순서·값 보존을 확인했다.

[#183](https://github.com/HoBaeBang/naruworks-platform/pull/183)에서 [직속 부모의 인라인 DB와 전체 페이지 전환](../web/tests/docs/database-inline.mjs), 두 표의 행·셀 편집, 모바일 상세와 다른 기기의 입력 충돌, 본문 미승인 변경 보호를 검증했다. [통합 시험](../crates/naru-http/tests/docs/database_inline.rs)에서 원본·상위 페이지 잠금, 이동 전 요청과 재전송, 권한, 복제와 복원 ZIP의 표시 방식·값 보존을 확인했다.

[#184](https://github.com/HoBaeBang/naruworks-platform/pull/184)에서 [여러 원본 연결·전환·이동·해제](../web/tests/docs/database-sources.mjs), 원본 표와 연결 표의 수정 동기화, 모바일 재열기와 미승인 변경 보호를 검증했다. [통합 시험](../crates/naru-http/tests/docs/database_sources.rs)에서 원본 페이지 이동 후 연결 유지, 순환·권한·재전송 차단, 복제와 복원 ZIP의 원본·연결 보존을 확인했다.

[#185](https://github.com/HoBaeBang/naruworks-platform/pull/185)에서 [첨부 속성](../web/tests/docs/database-files.mjs)의 원본·인라인·연결한 표와 모바일 행 상세에서 파일 추가·교체·제거와 동시 편집을 검증했다. [통합 시험](../crates/naru-http/tests/docs/database_files.rs)에서 파일 크기와 문서 용량 제한, 권한 회수와 재전송, 두 복제 방식과 복원 ZIP의 원본 보존을 확인했다. 이 범위는 `DOC-B2`의 일부다.

[#186](https://github.com/HoBaeBang/naruworks-platform/pull/186)에서 [양방향 관계](../web/tests/docs/database-relations.mjs)의 양쪽 속성 생성·개명·삭제, 행 검색과 다중 선택·해제, 모바일 상세 및 다른 기기와의 동기화를 검증했다. [통합 시험](../crates/naru-http/tests/docs/database_relations.rs)에서 양쪽 권한과 잠금, 숨긴 연결 보존, 동시 편집·재전송, 두 복제 방식과 복원 ZIP을 확인했다. 이 범위는 `DOC-B2`와 `DOC-B6`의 일부다.

[#187](https://github.com/HoBaeBang/naruworks-platform/pull/187)에서 [수식과 관계 롤업](../web/tests/docs/database-calculations.mjs)의 입력, 다른 기기로 변경 전파, 숨긴 값 보호와 참조 오류 표시를 검증했다. [통합 시험](../crates/naru-http/tests/docs/database_calculations.rs)에서 순환·삭제·정밀도·깊이 오류, 권한과 재전송, 영향 없는 결과 보존, 두 방식의 복제와 복원 ZIP을 확인했다. 이 범위는 `DOC-B2`와 `DOC-B6`의 일부다.

[#188](https://github.com/HoBaeBang/naruworks-platform/pull/188)에서 [행 검증과 버튼](../web/tests/docs/database-actions.mjs)의 검증·취소·만료, 버튼 설정·실행 확인·일시 정지와 실행 이력, 다른 기기의 계산 갱신과 권한 회수를 검증했다. [통합 시험](../crates/naru-http/tests/docs/database_actions.rs)에서 잠금과 권한, 동시 실행·재전송, 속성 삭제, 두 복제 방식과 복원 ZIP의 검증·실행 기록을 확인했다. 예약 실행과 행 변경 자동화는 4.5에서 별도로 추적한다.

[#189](https://github.com/HoBaeBang/naruworks-platform/pull/189)의 [통합 시험](../crates/naru-http/tests/docs/database_views.rs)에서 체크박스 값 변경·지우기, 자동 번호와 생성·수정자·시각의 개별 열 개명·삭제, 롤업 개명·삭제 후 다시 조회해 보기의 참조가 정리되는지 확인했다. #169~#188에서 확인한 유형별 동작과 합쳐 `DOC-B2`를 완료했다. 제목은 행 휴지통·복원으로, 읽기 전용 기록은 자동 갱신과 수동 변경 차단으로 검증했다.

- [x] `DOC-B1`　인라인·전체 페이지 전환, 행 본문·배치, 여러 원본 연결과 이동, 데이터 포함·제외 복제, 구조 잠금 상태의 행 입력을 확인한다.
- [x] `DOC-B2`　스펙의 모든 속성에 대해 입력·수정·삭제·재열기를 검증한다. 양방향 관계와 수식·롤업의 변경 전파, 순환 참조·삭제·접근 제한을 확인한다.
- [ ] `DOC-B6`　행·열 권한을 다르게 설정한 사용자로 조회·수정해 보고 집계·수식·검색·내보내기·실시간 응답·이력에서 제한한 값이 노출되지 않는지 확인한다.

### 4.5 전체 보기와 업무 관리

[#189](https://github.com/HoBaeBang/naruworks-platform/pull/189)에서 [개인·공용 표 보기](../web/tests/docs/database-views.mjs)의 검색·복합 필터·다중 정렬, 인라인·연결 표와 모바일 재열기, 다른 기기의 편집 및 권한 변경 반영을 검증했다. [조회 시험](../web/tests/docs/tableQuery.spec.ts)과 [통합 시험](../crates/naru-http/tests/docs/database_views.rs)에서 숨긴 값 제외, 개인 설정 보호, 동시 수정·재전송과 두 복제 방식·복원 ZIP을 확인했다. 이 범위는 `DOC-B3`와 `DOC-B6`의 일부다.

[#190](https://github.com/HoBaeBang/naruworks-platform/pull/190)에서 [그룹·집계·조건부 색](../web/tests/docs/database-groups.mjs)의 개인·공용 저장과 두 기기 갱신, 빈 그룹과 값 이동, 모바일 다크 모드의 색 대비를 확인했다. [조회 시험](../web/tests/docs/tableQuery.spec.ts)과 [통합 시험](../crates/naru-http/tests/docs/database_views.rs)에서 긴 십진수·빈 값·오류, 이행과 복제·ZIP, 제한된 조건 제외를 검증했다. [실서버 시험](../web/tests/docs/database-views.mjs)은 권한 확인 응답을 보류해 재조회 중 표 가림과 완료 뒤 검색·초기화도 확인한다. `DOC-B3`·`DOC-B4`·`DOC-B6`는 후속 검증이 남아 있다.

[#191](https://github.com/HoBaeBang/naruworks-platform/pull/191)에서 [목록·갤러리·보드](../web/tests/docs/database-cards.mjs)의 행 상세와 속성 편집, 개인·공용 보기 재열기, 끌기와 키보드·모바일 카드 이동을 검증했다. [통합 시험](../crates/naru-http/tests/docs/database_views.rs)과 실서버에서 두 기기 경합, 재전송, 이동 중 권한 회수와 숨긴 첨부 제외, 기준 열·선택지 삭제, 복제와 ZIP을 확인했다. `DOC-B3`·`DOC-B4`·`DOC-B6`는 후속 검증이 남아 있다.

[#192](https://github.com/HoBaeBang/naruworks-platform/pull/192)에서 [월간 캘린더와 타임라인](../web/tests/docs/database-calendar.mjs)의 개인·공용 보기, 날짜·기간 이동과 다른 기기의 표 반영을 검증했다. [날짜 시험](../web/tests/docs/schedule.spec.ts)에서 윤일과 월·연도 경계를, [통합 시험](../crates/naru-http/tests/docs/database_views.rs)과 실서버에서 시간대, 이동 중 권한 회수, 기준 열 삭제, 경합·재전송과 두 복제 방식·복원 ZIP을 확인했다. `DOC-B3`·`DOC-B4`·`DOC-B6`는 후속 검증이 남아 있다.

[#193](https://github.com/HoBaeBang/naruworks-platform/pull/193)에서 [막대·선·도넛·숫자 차트](../web/tests/docs/database-charts.mjs)의 개인·공용 저장과 재열기, 원본·인라인·연결한 표의 동기화, 모바일 행·열 권한 회수를 검증했다. [수치 시험](../web/tests/docs/chart.spec.ts)과 [통합 시험](../crates/naru-http/tests/docs/database_views.rs)에서 긴 십진수와 비중, 삭제한 지표의 재선택, 이행·복제와 복원 ZIP을 확인했다. `DOC-B3`·`DOC-B4`·`DOC-B6`는 후속 검증이 남아 있다.

[#194](https://github.com/HoBaeBang/naruworks-platform/pull/194)에서 [대시보드 검사](../web/tests/docs/database-dashboard.mjs)로 인라인 표의 위젯 구성과 집계, 개인·공용 보기, 연결 표의 순서·필터 공유와 두 기기 갱신을 확인했다. 열 권한 회수 중 초안 제거와 지표 삭제 후 재선택도 검증했다.

- [x] [#196](https://github.com/HoBaeBang/naruworks-platform/pull/196) `DOC-B3·B4`　[차트 만들기 검사](../web/tests/docs/chart-creator.mjs)에서 원본·인라인·연결한 표의 진입, 네 가지 유형과 실제 집계, 빈 표·행 수, 키보드·Esc·모바일 다크 모드, 검색·필터·정렬 유지와 공용 검색어 제외를 확인했다. 개인·공용 저장과 재열기, 중복 제출과 오류 재시도, 구조·페이지 잠금, 읽기 전용 임시 적용, 행 회수도 확인했다.
- [x] [#196](https://github.com/HoBaeBang/naruworks-platform/pull/196) `DOC-B3·B4`　[기존 차트 검사](../web/tests/docs/database-charts.mjs)에서 음수 도넛, 열 권한 변경 중 검색어·이름 초안과 미리보기 제거, 지표 삭제 시 열려 있던 만들기 창의 종료를 검증했다. 격리된 PostgreSQL과 Chromium에서 `cargo test -p naru-http --test docs_sync -- --ignored --exact browser::browser_live_chart_creator browser::browser_live_database_charts --test-threads=1`을 실행했다.
- [x] [#197](https://github.com/HoBaeBang/naruworks-platform/pull/197) `DOC-B3·B4`　S-04F [회원 폼 검사](../web/tests/docs/database-forms.mjs)에서 원본·인라인·연결한 표의 구성, 미리보기, 게시·중지, 모바일 다크 모드 영어 제출, 응답 유실 후 재시도와 한 행의 실시간 반영·재열기를 확인했다. [통합 시험](../crates/naru-http/tests/docs/database_forms.rs)에서 질문과 선택지 제한, 동시 제출, 변경 이력, 권한 회수와 전체 롤백을 검증했다. 격리된 PostgreSQL에서 `cargo test -p naru-http --test docs_sync docs_database_forms`와 `cargo test -p naru-http --test docs_sync browser_live_database_forms -- --ignored`를 실행했다.
- [x] [#198](https://github.com/HoBaeBang/naruworks-platform/pull/198) `DOC-B3·B4`　S-04F [비회원 폼 검사](../web/tests/docs/public-forms.mjs)에서 명시적 발급·복사·회수·재발급, 모바일 한영 전환, 제출 대기 중 회수와 원본 재열기를 확인했다. [로그인 복귀](../web/tests/public-login.spec.ts)와 [통합 시험](../crates/naru-http/tests/docs/public_forms.rs)으로 회원 이력 분리, 원본·다른 응답 보호, 중복 방지·접수 한도·권한·복제와 복원 ZIP을 검증했다. 격리된 PostgreSQL에서 `cargo test -p naru-http --test docs_sync docs_public_forms`와 `cargo test -p naru-http --test docs_sync browser_live_public_forms -- --ignored`를 실행했다.
- [x] [#199](https://github.com/HoBaeBang/naruworks-platform/pull/199) `DOC-B3·B4`　[지도 보기와 핀](../web/tests/docs/database-map.mjs)에서 개인·공용 재열기, 원본·인라인·연결한 표의 편집, 겹친 핀과 좌표 없는 행, 키보드와 영문 모바일 다크 모드, 잠금과 행·열 제한, 외부 요청 차단을 확인했다. [경계 시험](../web/tests/docs/map.spec.ts)과 [보기 통합 시험](../crates/naru-http/tests/docs/database_views.rs)에서 날짜변경선과 극점, 열 삭제, 이전 자료 이행, 복제·복원 ZIP을 검증했다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_database_view`와 `cargo test -p naru-http --test docs_sync browser_live_database_map -- --ignored`를 실행했다.
- [x] [#200](https://github.com/HoBaeBang/naruworks-platform/pull/200) `DOC-B3·B4`　[피드 보기와 회원 반응](../web/tests/docs/database-feed.mjs)에서 개인·공용 재열기, 원본·인라인·연결한 표, 검색·필터·정렬·그룹·집계·색, 행 상세, 키보드와 모바일 한영 전환, 응답 유실·두 기기 동기화와 권한 회수를 확인했다. [반응 통합 시험](../crates/naru-http/tests/docs/database_feed.rs)과 [보기 시험](../crates/naru-http/tests/docs/database_views.rs)에서 이전 자료 이행, 경합과 늦은 재전송, 잠금·숨김 계산 참조·삭제·복제와 복원 ZIP을 검증했다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_database_feed`와 `cargo test -p naru-http --test docs_sync browser_live_database_feed -- --ignored`를 실행했다. 피드 댓글은 행 페이지와 같은 대화를 사용한다.
- [x] `DOC-B3`　[#189](https://github.com/HoBaeBang/naruworks-platform/pull/189)부터 [#201](https://github.com/HoBaeBang/naruworks-platform/pull/201)까지 위 검증과 아래 위키 시험에서 표·보드·목록·갤러리·캘린더·타임라인·차트·대시보드·폼·지도·피드와 위키 홈을 열었다. 개인·공용 보기, 검색·필터·그룹·정렬·집계·조건부 색 저장을 확인했다.
- [x] `DOC-B4`　보드 상태 변경, 달력·타임라인 일정 이동, 차트·위젯·지도 핀·행 반응에 이어 [피드 댓글](../web/tests/docs/feed-comments.mjs)도 [개발 브랜치 검사](https://github.com/HoBaeBang/naruworks-platform/actions/runs/50509877892)와 실제 서버에서 확인했다. 다른 기기가 행에 반응해도 댓글과 답글 초안이 남았다. 등록 응답을 두 번 잃은 뒤 같은 변경 ID로 재전송해도 글과 구독 알림이 한 건씩만 남았다. 댓글 허용을 제안 허용으로 바꾸면 지연 응답 뒤에도 읽기 전용이며 다시 허용해도 초안은 비어 있다.
- [x] [#197](https://github.com/HoBaeBang/naruworks-platform/pull/197)·[#198](https://github.com/HoBaeBang/naruworks-platform/pull/198) `DOC-B4`　S-04F 회원·비회원 응답을 행으로 저장하고 중복 제출 방지, 링크 회수, 다른 응답과 DB 원본 접근 차단을 검증했다.
- [x] [#202](https://github.com/HoBaeBang/naruworks-platform/pull/202) `DOC-B5`　[작업 연결 시험](../web/tests/docs/database-tasks.mjs)에서 하위·선행 작업 추가와 해제, 캘린더·타임라인 이동, 한영·키보드·모바일 다크 모드, 두 기기와 응답 유실·권한 회수를 확인했다. [통합 시험](../crates/naru-http/tests/docs/database_tasks.rs)으로 이행 전후 조회, 다중 선행과 연쇄 이동, 기간 보존, 순환·중복·잠금·범위 초과 시 롤백, 열 변경·삭제·복원·두 복제 방식과 ZIP을 확인했다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_database_tasks`와 `cargo test -p naru-http --test docs_sync browser_live_database_tasks -- --ignored`를 실행했다.
- [x] [#203](https://github.com/HoBaeBang/naruworks-platform/pull/203) `DOC-B5`　[내 작업·스프린트 실서버 시험](../web/tests/docs/database-sprints.mjs)에서 현재 문서의 담당 작업 검색과 열기, 원본·인라인·연결한 표의 스프린트 생성·일정 수정·시작·종료, 미배정과 이동, 완료율, 두 기기와 권한 회수, 한영·키보드·모바일 다크 모드를 확인했다. [통합 시험](../crates/naru-http/tests/docs/database_sprints.rs)에서 이행, 동명이인과 회원 정보 보호, 경합·재전송, 잠금·숨김·읽기 전용, 삭제·복원·두 복제 방식과 ZIP을 검증했다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_database_sprints`와 `cargo test -p naru-http --test docs_sync browser_live_database_sprints -- --ignored`를 실행했다.
- [x] [#204](https://github.com/HoBaeBang/naruworks-platform/pull/204) `DOC-B5`　[행 템플릿 실서버 시험](../web/tests/docs/database-row-templates.mjs)에서 원본·인라인·연결 표의 생성·편집·미리보기·삭제, 독립 행 열기, 두 기기, 권한 회수, 응답 유실, 한영·키보드·모바일 다크 모드를 확인했다. [통합 시험](../crates/naru-http/tests/docs/database_row_templates.rs)으로 이행, 날짜·시각과 일곱 종류의 기본값, 수식, 참조 보호, 잠금·숨김·읽기 전용, 경합·재전송·전체 롤백, 두 복제 방식과 ZIP을 검증했다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_database_row_templates`와 `cargo test -p naru-http --test docs_sync browser_live_database_row_templates -- --ignored`를 실행했다.
- [x] [#205](https://github.com/HoBaeBang/naruworks-platform/pull/205) `DOC-B5`　[반복 예약 실서버 시험](../web/tests/docs/database-row-repeat.mjs)으로 원본·인라인·연결 표의 매일·매주·매월 예약, 다음 실행, 변경·일시 정지·재개·해제, 실패·재시도, 다른 기기와 접근 회수, 한영·키보드·모바일 다크 모드를 검증했다. [통합 시험](../crates/naru-http/tests/docs/database_row_repeat.rs)에서 이행, 워커 경합과 재기동, 누락 회차, 서비스·회원·공유·잠금·보관·휴지통·열 제한, 원자성과 두 복제 방식·ZIP 제외를 확인했다. 격리 PostgreSQL 16에서 `cargo build -p naru-worker`, `DOCS_TEST_WORKER_BIN="$PWD/target/debug/naru-worker" cargo test -p naru-http --test docs_sync docs_database_row_repeat`, `cargo test -p naru-http --test docs_sync browser_live_database_row_repeat -- --ignored`를 실행했다.
- [x] [#206](https://github.com/HoBaeBang/naruworks-platform/pull/206) `NW-4.5-16` · `DOC-B6`　[행 자동화 실서버 시험](../web/tests/docs/database-automations.mjs)으로 원본·인라인·연결 표의 규칙 생성·수정·일시 정지·재개·삭제, 두 기기의 변경과 권한 회수, 실패·재시도·이력, 한영·키보드·모바일 다크 모드를 확인했다. [통합 시험](../crates/naru-http/tests/docs/database_automations.rs)으로 이전 자료 이행, 직접 추가·버튼·폼·수동 및 반복 템플릿, 실제 속성 변경과 비우기, 일정 연동 행 제외, 경합·재전송·순환 차단, 등록자와 편집자 권한·잠금, 규칙 순서·실패 격리·오래된 재시도 차단, 두 복제 방식과 ZIP 제외를 확인했다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_database_automations`와 `cargo test -p naru-http --test docs_sync browser_live_database_automations -- --ignored`를 실행했다.
- [x] [#207](https://github.com/HoBaeBang/naruworks-platform/pull/207) `NW-4.5-17` · `DOC-B6`　[실서버 시험](../web/tests/docs/database-scheduled.mjs)에서 행 추가 시 템플릿으로 새 행 생성, 템플릿 변경 후 재승인·삭제 보호, 날짜 도래와 한국 시간, 원본·인라인·연결 표와 두 기기, 열 권한 회수, 한영·키보드·모바일 다크 모드를 확인했다. [통합 시험](../crates/naru-http/tests/docs/database_scheduled.rs)에서 기존 규칙·이력 이행, 속성 변경 시 새 행 생성, 경합·워커 재기동, 권한·잠금·서비스 중지, 중복·순환과 오래된 재시도 차단, 복제·ZIP 제외를 확인했다. 격리 PostgreSQL 16에서 `cargo build -p naru-worker`, `DOCS_TEST_WORKER_BIN="$PWD/target/debug/naru-worker" cargo test -p naru-http --test docs_sync docs_database_scheduled`, `cargo test -p naru-http --test docs_sync browser_live_database_scheduled -- --ignored`를 실행했다.
- [x] [#208](https://github.com/HoBaeBang/naruworks-platform/pull/208) `NW-4.5-18` · `DOC-B6`　[실서버 시험](../web/tests/docs/database-notices.mjs)에서 행 추가·속성 변경·날짜 도래에 따른 규칙 저장자와 담당자 알림, 두 기기의 읽음·미확인 수와 행 열기, 열 제한 재확인, 한영·키보드·모바일 다크 모드를 확인했다. [통합 시험](../crates/naru-http/tests/docs/database_notices.rs)에서 기존 규칙·이력 이행, 회원별 읽음 격리와 동시 요청, 담당 변경, 공유·계정·서비스·잠금·행과 열 제한, 실패 격리·재시도와 중복·순환 방지, 실제 워커 재기동, 복제·ZIP 제외를 검증했다. 격리 PostgreSQL 16에서 `cargo build -p naru-worker`, `DOCS_TEST_WORKER_BIN="$PWD/target/debug/naru-worker" cargo test -p naru-http --test docs_sync docs_database_notices`, `cargo test -p naru-http --test docs_sync browser_live_database_notices -- --ignored`를 실행했다.
- [x] [#211](https://github.com/HoBaeBang/naruworks-platform/pull/211) · [#212](https://github.com/HoBaeBang/naruworks-platform/pull/212) `DOC-B6`　[통합 시험](../crates/naru-http/tests/docs/database_notices.rs)에서 같은 표의 행 생성·속성 변경 버튼을 재전송하고, 자동화의 순환 차단, 열 권한 회수로 실패한 알림의 재시도와 실행 이력, 날짜 알림 일시 정지·재개와 동시 실행을 확인했다. [실서버 시험](../web/tests/docs/database-notices.mjs)에서 두 기기의 담당자 알림과 읽음 상태, 두 번째 기기의 열 권한 복원 후 집계, [자동화로 기록한 포장비](assets/docs-database-notices/combined.png)와 [행을 숨긴 뒤의 합계·미확인 수](assets/docs-database-notices/hidden.png), 행·열 제한에 따른 검색과 이력 제외를 검증했다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_database_notices_buttons_and_schedule`과 `cargo test -p naru-http --test docs_sync browser_live_database_notices -- --ignored`를 실행했다.
- [x] [#201](https://github.com/HoBaeBang/naruworks-platform/pull/201) `DOC-C2·B3`　[위키 홈](assets/docs-wiki/home.png)과 [영문 모바일 담당 페이지](assets/docs-wiki/mobile.png)에서 전환·해제 전 안내, 원문과 트리 보존, 키보드 취소, 두 기기의 배정·검증·취소와 만료 표시를 확인했다. [위키 통합 시험](../crates/naru-http/tests/docs/wiki.rs)과 [실서버 시험](../web/tests/docs/wiki.mjs)으로 기존 문서 이행, 권한 회수와 재부여, 잠금·보관·휴지통·숨긴 행, 재전송·사본·복원 ZIP을 검증했다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_wiki`와 `cargo test -p naru-http --test docs_sync browser_live_wiki -- --ignored`를 실행했다.

### 4.6 실시간 협업과 검토

- [x] `DOC-C3`　[#213](https://github.com/HoBaeBang/naruworks-platform/pull/213) 개발 브랜치 검증 통과. [회원 공유 통합 시험](../crates/naru-http/tests/docs/review_access.rs)에서 기존 공유 이행, 나루닥스 보기 회원의 댓글·제안 권한, 이전 요청·재공유의 기본 거부, 다운로드 금지, 일반 파일·공개 링크, 계정·세션·서비스·휴지통과 행·열 제한을 확인한다. [실서버 시험](../web/tests/docs/review-access.mjs)에서 문서 소유자의 회원 검색·초대, 키보드와 모바일 영문 다크 모드, 두 보기 기기의 변경·회수와 지연 응답 폐기를 검증한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_review_access`와 `cargo test -p naru-http --test docs_sync browser_live_review_access -- --ignored`를 실행한다. 댓글·제안 작성과 권한 요청·승인·거절은 별도로 검증한다.
- [x] `DOC-C3`　[#214](https://github.com/HoBaeBang/naruworks-platform/pull/214) 개발 브랜치 검증 통과. [권한 요청 통합 시험](../crates/naru-http/tests/docs/access_requests.rs)에서 직접 주소의 비노출, 신청 한도·만료·취소·재전송, 동시 처리, 명시적 다운로드 동의, 기존 공유·행·열 제한, 계정·세션·서비스·휴지통과 재공유를 확인한다. [실서버 시험](../web/tests/docs/access-requests.mjs)에서 소유자의 거절·승인, 신청자 두 기기의 결과 확인과 추가 권한, 키보드·영문 모바일 다크 모드를 검증한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_access_requests`와 `cargo test -p naru-http --test docs_sync browser_live_access_requests -- --ignored`를 실행한다.
- [x] `DOC-C3`　[#230](https://github.com/HoBaeBang/naruworks-platform/pull/230) 양쪽 CI와 독립 검증 10건 통과. [소유자 버전 기록](assets/docs-versions/desktop.png)에서 최신 승인·발행 대기·현재 및 과거 발행본, 제목·댓글만 변경한 경우와 삭제된 문단을 구분한다. [통합 시험](../crates/naru-http/tests/docs/versions.rs)에서 세션·소유권·행열 제한·서비스 숨김·휴지통·다른 문서, 최근 10개와 30일, 저장 파일과 메타데이터 손상·누락·한도, 첨부·주소 비노출을 확인한다. [실서버 시험](../web/tests/docs/versions.mjs)에서 [모바일 다크](assets/docs-versions/mobile.png)와 키보드, 늦은 응답·세션 변경과 원본 불변을 검증한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_versions`와 `cargo test -p naru-http --test docs_sync browser_live_versions -- --ignored`를 실행한다. 복원 실행과 조회 분석은 별도다.
- [x] `DOC-C3`　[#231](https://github.com/HoBaeBang/naruworks-platform/pull/231) 양쪽 CI와 독립 검증 21건 통과. [일반 문단 복원](assets/docs-restore-text/desktop.png)에서 이전·현재 발행본 검토와 소유자 동의를 확인한다. [통합 시험](../crates/naru-http/tests/docs/restore_paragraph.rs)으로 동일 위치의 독립 문단만 복원하며 제한 대상·세션·권한·손상·발행 대기·중복 승인·워커 실패 후 재시도와 원본의 다른 내용 보존을 확인한다. [실서버 시험](../web/tests/docs/restore-paragraph.mjs)에서 한국어 키보드와 [영문 모바일 다크](assets/docs-restore-text/mobile.png), 초안·지연·다른 기기 갱신·충돌 사본과 이전·새 발행본 재열기를 확인한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_restore_paragraph`와 `cargo test -p naru-http --test docs_sync browser_live_restore_paragraph -- --ignored`를 실행한다.
- [x] `DOC-C3`　[#232](https://github.com/HoBaeBang/naruworks-platform/pull/232) 양쪽 CI와 독립 검증 12건 통과. [소유자 문서 조회 분석](assets/docs-readership/desktop.png)의 현재 공유 인원과 24시간·7일·30일 고유 열람 인원을 비교한다. [통합 시험](../crates/naru-http/tests/docs/readership.rs)으로 경계 시각·여러 기기·재공유·공유 제한과 회수·정지·탈퇴·서비스·휴지통, 수치 외 정보 비노출 및 자동 조회의 방문·유휴 시각 불변을 확인한다. [실서버 시험](../web/tests/docs/readership.mjs)에서 두 기기, 응답 지연·재시도·세션 교체, 키보드와 [모바일 영문 다크](assets/docs-readership/mobile.png)를 확인한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_readership`와 `cargo test -p naru-http --test docs_sync browser_live_readership -- --ignored`를 실행한다.
- [x] `DOC-C3`　[#233](https://github.com/HoBaeBang/naruworks-platform/pull/233) 양쪽 CI와 독립 검증 12건 통과. [공개 읽기 링크](assets/docs-public-reading/owner.png)의 기본 비공개와 소유자 미리보기·명시 동의·발급·복사·교체·회수를 확인한다. [통합 시험](../crates/naru-http/tests/docs/public_reading.rs)에서 루트 공개 범위·한도, 세션·CSRF·동시 발급·제목과 본문 변경, 휴지통·서비스·소유자 상태와 탈퇴 보관, 원본 차단을 확인한다. [실서버 시험](../web/tests/docs/public-reading.mjs)에서 지연 응답과 열린 탭의 내용 제거, 한영 키보드·[모바일 다크](assets/docs-public-reading/mobile.png)·[차단 화면](assets/docs-public-reading/blocked.png), 푸터와 로그인 이동 시 주소 비노출을 확인한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_public_reading`과 `cargo test -p naru-http --test docs_sync browser_live_public_reading -- --ignored`를 실행한다.
- [x] `DOC-C3`　[#234](https://github.com/HoBaeBang/naruworks-platform/pull/234) 양쪽 CI와 독립 검증 15건 통과. [소유자 탈퇴 보관 중 회원 보기](assets/docs-retained-view/desktop.png)에서 첫 화면의 일반 문장만 읽고 원본과 편집·댓글·제안·다운로드가 차단되는지 확인한다. [통합 시험](../crates/naru-http/tests/docs/retained_view.rs)은 공유·세션·서비스·휴지통·재가입·서울 자정 만료를, [실서버 시험](../web/tests/docs/retained-view.mjs)은 실제 탈퇴 후 한영·키보드·[모바일 다크](assets/docs-retained-view/mobile.png), 지연 응답·회수·다른 기기 세션 교체와 공개 설정·방문 기록 미생성을 확인한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_retained_view`와 `cargo test -p naru-http --test docs_sync browser_live_retained_view -- --ignored`를 실행한다.
- [x] `DOC-C3`　[#235](https://github.com/HoBaeBang/naruworks-platform/pull/235) 양쪽 CI와 독립 검증 19건 통과. [다운로드 금지 회원의 나루닥스 화면용 보기](assets/docs-screen-view/desktop.png)와 [영어 모바일 다크](assets/docs-screen-view/mobile.png)에서 첫 화면 일반 문장만 표시하는지 확인한다. [통합 시험](../crates/naru-http/tests/docs/retained_view.rs)에서 활동 소유자와 탈퇴 보관 상태, 다운로드 허용과 편집, 계정·서비스·휴지통, 원본 차단과 방문 미기록을 구분한다. [실서버 시험](../web/tests/docs/retained-view.mjs)은 제목·본문 변경과 이전 응답 제거, 세션 교체와 공유 회수를 확인한다. [조회 분석](../web/tests/docs/readership.mjs)은 원문 열람 기준 표시를 확인한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_screen_view`와 `cargo test -p naru-http --test docs_sync browser_live_screen_view -- --ignored`를 실행한다.
- [ ] `DOC-C3`　회원 초대·요청·승인·거절·회수, 보기·댓글·편집 범위, 공개 읽기 링크, 변경 내역·조회 분석, 버전 미리보기·복원, 휴지통과 소유자 탈퇴 상태를 확인한다. 페이지 추가·삭제나 상위 페이지 이동, DB·첨부·제안 등을 포함한 전체 복원과 보관 중 하위 페이지 열람은 미완료다.
  - [일반 문서 전체 복원](https://github.com/HoBaeBang/naruworks-platform/actions/runs/50522649233)과 [중첩 블록·표](https://github.com/HoBaeBang/naruworks-platform/actions/runs/50533149902)는 같은 페이지 구성을 유지한 문서에서 확인했다. [저장 시험](../crates/naru-http/tests/docs/restore_version.rs) `docs_restore_version`과 [실서버 시험](../web/tests/docs/restore-version.mjs) `browser_live_restore_version`은 소유자 검토, 제목·순서·꾸미기·체크·서식·표 셀 복원, 동시 승인과 중복 요청, 미지원·손상 거부, 재발행 뒤 재열기를 다룬다.
- [x] `DOC-C4`　[#215](https://github.com/HoBaeBang/naruworks-platform/pull/215) 개발 브랜치 검증 통과. [스레드 통합 시험](../crates/naru-http/tests/docs/threads.rs)에서 루트·하위·행 페이지의 권한과 답글·반응·해결·재개, 상위 제한, 동시 처리·재전송, 이행 전후 복원 ZIP의 최신성·접근 제한과 계정 영구 삭제, 사본 분리를 검증한다. [실서버 시험](../web/tests/docs/page-threads.mjs)에서 피드와 행 페이지 간 대화 공유, 두 기기·권한 회수·응답 유실, 키보드·영문 모바일 다크 모드를 확인한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_page_threads`와 `cargo test -p naru-http --test docs_sync browser_live_page_threads -- --ignored`를 실행한다.
- [x] `DOC-C4`　[#216](https://github.com/HoBaeBang/naruworks-platform/pull/216) 개발 브랜치 검증 통과. [본문 선택 댓글 통합 시험](../crates/naru-http/tests/docs/range_threads.rs)으로 한글·이모지의 범위와 문서 버전, 동시 편집·재전송·재정렬·변경·삭제, 숨긴 행·잠금·동기화 참조, 이행 전후 복원 ZIP을 검증한다. [실서버 시험](../web/tests/docs/range-threads.mjs)으로 두 기기에서 중복 문구 이동·강조, 오래된 초안 차단과 지연 응답, 단축키와 영문 모바일 다크 모드를 검증한다.
- [x] `DOC-C4`　[#217](https://github.com/HoBaeBang/naruworks-platform/pull/217) 개발 브랜치 검증 통과. [행 속성 댓글 통합 시험](../crates/naru-http/tests/docs/property_threads.rs)에서 상위 행·열·잠금·구조와 공유 권한, 교차 요청·재전송·동시 등록, 개명·정렬·값 변경·삭제, 사본과 복원 ZIP을 확인한다. [실서버 시험](../web/tests/docs/property-threads.mjs)에서 두 기기의 행·피드 대화와 속성 이동, 숨김 이전의 지연 응답 차단, 키보드와 영문 모바일 다크 모드를 검증한다.
- [x] `DOC-C4`　[#218](https://github.com/HoBaeBang/naruworks-platform/pull/218) 개발 브랜치 검증 통과. [본문 삽입·삭제 제안 통합 시험](../crates/naru-http/tests/docs/suggestions.rs)에서 권한 분리, 상위 행과 잠금, 동시 수락·거절, 재전송·위치 보정·겹침, 서식·되돌리기·위키 검증, 사본과 복원 ZIP을 확인한다. [실서버 시험](../web/tests/docs/text-suggestions.mjs)에서 두 기기의 등록·검토·원문 이동, 회수 후 지연 응답 폐기, 한글·이모지·키보드와 영문 모바일 다크 모드를 검증한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_text_suggestions`와 `cargo test -p naru-http --test docs_sync browser_live_text_suggestions -- --ignored`를 실행한다.
- [x] `DOC-C4`　[#219](https://github.com/HoBaeBang/naruworks-platform/pull/219) 개발 브랜치 검증 통과. [본문 서식 제안 통합 시험](../crates/naru-http/tests/docs/format_suggestions.rs)에서 기본 일곱 서식의 지정·해제, 검토 중인 선택과 겹치는 변경, 권한 회수·상위 잠금·숨김, 결정 경합·재전송, 기존 제안·선택 댓글·서식·위키·이력과 복원 ZIP을 확인한다. [실서버 시험](../web/tests/docs/format-suggestions.mjs)에서 두 기기의 미리보기, 실제 수락과 거절, 한글·이모지·키보드와 영문 모바일 다크 모드를 확인한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_format_suggestions`와 `cargo test -p naru-http --test docs_sync browser_live_format_suggestions -- --ignored`를 실행한다.
- [x] `DOC-C4`　본문 선택·페이지·속성·피드 댓글을 작성하고 답글·반응·해결·재개, 삽입·삭제·서식 제안과 수락·거절, 원문 변경 후 위치 보존을 검증했다. 위 #215~#219의 개발 브랜치 검증과 댓글·제안 통합 21건이 통과했다. 본문 선택은 한 블록 안에서 지원하며 위치가 불분명하면 기록으로 남긴다. 서식 제안은 기본 일곱 종류 중 한 번에 한 종류를 지정·해제한다. 여러 블록을 잇는 변경과 링크·멘션 자체의 수정 제안은 제외한다.
  - [제안·알림 검사](https://github.com/HoBaeBang/naruworks-platform/actions/runs/50529687486)에서 다른 문단 변경 뒤 [삽입 초안과 재전송](../web/tests/docs/text-suggestions.mjs), 기록 전환 뒤 [서식·색 유지](../web/tests/docs/format-suggestions.mjs), 대상 변경과 권한 회수 차단, [알림 이동 뒤 늦은 응답 무시](../web/tests/docs/page-subscriptions.mjs)를 확인했다.
- [x] `DOC-C4`　[#220](https://github.com/HoBaeBang/naruworks-platform/pull/220) 개발 브랜치 검증 통과. [구독 통합 시험](../crates/naru-http/tests/docs/page_subscriptions.rs)과 [알림함 시험](../crates/naru-http/tests/docs/database_notices.rs)에서 구독·해제, 댓글·답글과 자동화의 통합 집계, 작성자 제외, 권한·계정 상태, 공유 회수 경합과 재공유, 복제·복원 ZIP 제외를 확인한다. [실서버 시험](../web/tests/docs/page-subscriptions.mjs)에서 두 기기의 읽음·이동·늦은 응답 폐기, 키보드와 영문 모바일 다크 모드를 확인한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync -- docs_page_subscriptions docs_database_notices`와 `cargo test -p naru-http --test docs_sync browser_live_page_subscriptions -- --ignored`를 실행한다.
- [x] `DOC-C4`　[#221](https://github.com/HoBaeBang/naruworks-platform/pull/221) 개발 브랜치 검증 통과. [댓글·답글 회원 멘션 통합 시험](../crates/naru-http/tests/docs/comment_mentions.rs)에서 이름 전체·동명이인, 작성과 열람 권한, 상위 행·열 제한, 공유 회수 경합·재공유, 사라진 회원, 구독·자기 알림·재전송 중복 방지, 사본과 이행 전후 복원 ZIP을 확인한다. [실서버 시험](../web/tests/docs/comment-mentions.mjs)에서 한 명 선택·제거, 두 기기의 이동·읽음, 한영·키보드·모바일 다크를 확인한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_comment_mentions`와 `cargo test -p naru-http --test docs_sync browser_live_comment_mentions -- --ignored`를 실행한다.
- [x] `DOC-C4`　[#222](https://github.com/HoBaeBang/naruworks-platform/pull/222) 개발 브랜치 검증 통과. [공유 편집자 멘션 통합 시험](../crates/naru-http/tests/docs/editor_mentions.rs)에서 소유자 전용 선택, 복수 편집자와 보기 회원, 숨긴 상위 행·속성, 빈 대상과 공유 변경·회수 경합, 재전송·구독 중복 방지, 이행·사본·복원 ZIP을 확인한다. [실서버 시험](../web/tests/docs/editor-mentions.mjs)에서 한영·키보드·모바일 다크, 알림 이동, 다른 기기에서 회수한 뒤 답글 보존을 확인한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_editor_mentions`와 `cargo test -p naru-http --test docs_sync browser_live_editor_mentions -- --ignored`를 실행한다.
- [x] `DOC-C4`　[#223](https://github.com/HoBaeBang/naruworks-platform/pull/223) 개발 브랜치 검증 통과. [페이지 리마인더 통합 시험](../crates/naru-http/tests/docs/page_reminder.rs)에서 현재 회원의 1회 설정·변경·취소, 시간대와 UTC·일광 절약 시간, 동시 변경·재전송, 상위 행 숨김·보관·휴지통, 계정·서비스 제한, 회수·재공유, 이행과 사본·복원 ZIP 제외를 확인한다. [실서버 시험](../web/tests/docs/page-reminder.mjs)에서 두 기기의 시각·읽음·루트 페이지 열기, 한영·키보드·모바일 다크를 확인한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_page_reminder`와 `cargo test -p naru-http --test docs_sync browser_live_page_reminder -- --ignored`를 실행한다.
- [x] `DOC-C4`　#220~#223의 개발 브랜치 검증과 격리 PostgreSQL 16에서 알림 서버 시험 18건·실서버 화면 시험 5건을 다시 확인했다. 개인 한 명 또는 소유자가 선택한 공유 편집자 그룹에 보내며, 구독과 멘션이 겹쳐도 한 건만 알린다. 알림함의 페이지별 본인 1회 리마인더는 서울·뉴욕 기기에서 예약 시간대와 UTC 시점을 유지한다. 공유 회수 후 미발송과 재공유 시 이전 알림 폐기를 확인했다. 조직 그룹·반복 예약·외부 발송은 제외한다. 위 네 항목의 시험과 `cargo test -p naru-http --test docs_sync browser_live_database_notices -- --ignored`로 재현한다.
- [x] `DOC-C5`　[#224](https://github.com/HoBaeBang/naruworks-platform/pull/224)의 [페이지 접속자 통합 시험](../crates/naru-http/tests/docs/presence.rs)에서 다른 문서·루트·하위 페이지 분리, 상위 행 숨김과 보관·휴지통, 기기별 로그아웃, 공유 회수, 이름 보호와 기존 순번 메시지 호환을 확인한다. [실서버 시험](../web/tests/docs/presence.mjs)에서 회원 수와 연결 수, 재연결·탭 종료·권한 회수, 한영·키보드·모바일 다크를 검증한다. [세 문단 드래그 시험](../web/tests/docs/ranges.mjs)에서 커서를 놓은 뒤 첫 명단이 도착해도 양 끝 문구의 좌표와 선택이 유지되는지 확인한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_live_presence`와 `cargo test -p naru-http --test docs_sync -- --ignored browser_live_presence browser_live_toc`를 실행한다. 한 API 인스턴스의 접속자 표시 범위이며 커서와 선택 영역은 별도다.
- [x] `DOC-C5`　[#225](https://github.com/HoBaeBang/naruworks-platform/pull/225)의 [본문 커서 통합 시험](../crates/naru-http/tests/docs/presence.rs)에서 문서와 문단 순번·UTF-16 경계·다른 페이지·상위 행·여러 탭·만료와 기존 연결 호환을 검증한다. [실서버 시험](../web/tests/docs/cursors.mjs)에서 한글 조합·이모지와 서식, 양방향 드래그·키보드, 스크롤·모달·탭 숨김, 미승인 원문·재접속과 공유 회수, 한영·모바일 다크를 확인한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_live_`와 `cargo test -p naru-http --test docs_sync browser_live_cursors -- --ignored`를 실행한다. 한 API 서버의 본문 위치만 대상이며 DB 속성·특수 블록은 제외한다.
- [x] `DOC-C5`　[#226](https://github.com/HoBaeBang/naruworks-platform/pull/226)의 [재연결 실서버 시험](../web/tests/docs/reconnect-edits.mjs)에서 권한 조회가 늦어도 두 기기의 행 페이지 본문과 표 속성이 재연결과 재열기 후 일치하는지 확인한다. 승인 대기 중 추가 입력, 응답 유실과 재전송, 같은 속성 수정 시 초안 검토, 조합 중 세션 교체를 검증한다. [서버 시험](../crates/naru-http/tests/docs/browser.rs)에서 변경 순번과 이력, 파일 중복 여부를 대조한다. 격리 PostgreSQL 16과 Chromium에서 `cargo test -p naru-http --test docs_sync browser_live_reconnect_edits -- --ignored`를 실행한다.
- [x] `DOC-C5`　[#227](https://github.com/HoBaeBang/naruworks-platform/pull/227)의 [문단 충돌 사본 통합 시험](../crates/naru-http/tests/docs/conflicts.rs)에서 겹침 거절·재시도와 중복 요청, 원본 폴더·소유자와 공유 범위, 권한 회수·재공유, 하위 행 차단을 확인한다. [실서버 화면 시험](../web/tests/docs/conflict-copy.mjs)에서 [한국어](assets/docs-conflict/desktop.png)와 [영어 모바일 다크](assets/docs-conflict/mobile.png) 안내, 승인 대기 중 추가 입력, 응답 유실과 키보드로 새 탭 열기를 검증한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_conflict_copy`와 `cargo test -p naru-http --test docs_sync browser_live_conflict_copy -- --ignored`를 실행한다. 일반 문단의 텍스트만 대상이다. DB 행과 하위 페이지는 아래 항목에서 검증한다.
- [x] `DOC-C5`　[#228](https://github.com/HoBaeBang/naruworks-platform/pull/228)의 [행 충돌 사본 통합 시험](../crates/naru-http/tests/docs/row_conflicts.rs)에서 행 아래 일반 문단의 중복 요청, 상위 행 제한·경로 이동·원본 공유 회수·휴지통과 영구 삭제, 자동 공유 해제와 별도 재공유 보존, 기존 일반 사본 이행을 확인한다. [실서버 시험](../web/tests/docs/row-conflict-copy.mjs)에서 [모바일 편집자](assets/docs-row-conflict/mobile.png)가 키보드로 사본을 연 뒤 행을 숨기면 열린 탭의 본문이 사라지고, 행을 다시 보여도 [소유자 사본](assets/docs-row-conflict/owner.png)이 자동 공유되지 않는지 확인한다. 격리 PostgreSQL 16에서 `cargo test -p naru-http --test docs_sync docs_row_conflict_copy`와 `cargo test -p naru-http --test docs_sync browser_live_row_conflict_copy -- --ignored`를 실행한다.
- [x] `DOC-C5`　단일 API 서버에서 #224·#225의 페이지 접속자와 본문 커서·선택, #162·#226의 두 기기 본문·DB 편집과 재연결 후 일치 및 정상 입력의 중복 사본 방지, #227·#228의 실제 겹침 거절 후 일반 문단과 행 아래 문단의 권한을 제한한 사본을 확인했다. 사본에는 해당 문단의 미승인 텍스트만 저장한다. DB 속성 충돌은 초안을 검토하며, 여러 서버 사이의 접속자 표시·DB 속성과 특수 블록의 커서·일반 문단 이외의 충돌 사본은 이 검증 범위에 포함하지 않는다.

### 4.7 호환성 검증과 전환 준비

- [ ] `DOC-IO`　텍스트·Markdown·CSV·TSV·ZIP 가져오기, 열 매핑·병합, Markdown·CSV·첨부 내보내기를 검증한다. 누락·손상은 명시하고 미지원 블록의 원본과 기존 AI 결과를 보존한다. 가져온 자동화의 임의 실행을 막는다.
  - [빈 문단에 파일 가져오기](https://github.com/HoBaeBang/naruworks-platform/actions/runs/50524412772)와 [기존 일반 표에 행 추가](https://github.com/HoBaeBang/naruworks-platform/actions/runs/50527768170)는 `browser_live_editor`에서 [미리보기·취소·재전송](../web/tests/docs/file-import.mjs)과 [매핑·동시 수정·실행 취소](../web/tests/docs/table-import.mjs)를 확인했다. [파일 한도](../web/tests/docs/fileImport.spec.ts)와 [열 연결](../web/tests/docs/tableImport.spec.ts)은 `npm test`에 포함된다. Markdown 서식 변환, 기존 행 병합·DB 관계 복원, ZIP 재가져오기와 미지원 원본·AI 결과·권한의 보존은 남아 있다.
- [ ] `FR-DOC-003`　탭·동기화·Mermaid·미디어가 있는 문서, 수식·관계·보기·행과 열 권한이 있는 DB, 댓글·제안이 있는 문서를 각각 편집 → 저장 → 재열기 두 차례 반복한다. ID·순서·내용·참조·권한·첨부 해시 손실 0건과 외부 수정 감지를 검증한다.
- [ ] `FR-DOC-001` · `FR-ADM-003`　기존 카탈로그에서 전환 후 타일 중복 없이 카테고리와 노출 상태를 유지한다. 숨김 시 홈·탐색·직접 진입·열린 편집과 자동화를 차단하고 기존 드라이브 파일 유지, 감사와 롤백을 검증한다.
- [ ] J안·종이배 기준으로 S-03·04·04D·04C·04F를 PC·모바일, 한·영, 라이트·다크에서 대조한다. 실제 브라우저로 읽기·댓글·편집 모드와 입력·포커스 복구를 확인한다.

**추후 논의**　외부 임베드, 별도 팀 공간·공개 사이트·하위 페이지 권한 예외, D의 AI 및 외부 확장 등은 [제품 스펙](01-SPEC.md#호환성과-추후-논의)을 따른다. 이 항목들은 4단계의 완료 조건에 포함하지 않는다.

## 5. 품질·운영·보안·전면 전환 (Slice 5)
- [x] 준비된 썸네일의 로컬 응답을 동시 접속 20명으로 측정했다.
  - [준비된 썸네일 수동 시험](../crates/naru-http/tests/slice3/thumbnail_latency.rs)은 로컬 전용 PostgreSQL 16 시험 DB를 지정하고 `cargo test -p naru-http --test slice3_sharing_admin_integration prepared_thumbnail_latency -- --ignored --nocapture`로 실행한다. 임시 스키마와 저장소에서 합성 회원 20명(소유자 1명·다운로드 제한 보기 19명)의 세션을 분리하고, 같은 이미지에 대한 동시 요청 20건을 50회 반복했다. 로컬 디버그 빌드에서 WebP 48,426바이트 본문이 일치한 1,000건의 p95(950번째)는 25.035ms였다. 5xx·10초 시간초과·기타 오류는 각각 0건이다.
  - 최초 생성과 비교용 조회를 마친 뒤 프로세스 내부 Axum 라우터 호출부터 응답 본문 수신 완료까지 측정했다. 실제 네트워크·브라우저 표시·운영 환경 성능은 별도 검증 대상이다. 일상 CI에는 지연 시간 기준을 적용하지 않는다.
- [ ] 운영 조건에서 최근 60초 활성 세션 20명으로 5xx·타임아웃 오류율 ≤ 0.1%, 나루닥스를 포함한 화면 이동 p95 ≤ 2초, 준비된 썸네일 표시 p95 ≤ 3초를 검증한다.
- [ ] 환경·접근성: PC/모바일 반응형(최신 Chrome·Safari), 라이트·다크 모드 모두 **WCAG 2.1 AA** 점검 통과
- [ ] 보안·로그: 코드·문서·로그에 비밀 값·토큰·원문 이메일·공개 링크 키 노출 0건, 운영 로그 30일 만료 및 성공 지표 집계 분리 보관
- [ ] 백업·복원　매일 백업(회원·드라이브 파일과 나루닥스 복원 데이터 포함, 공유 허용·공개 링크·개인 설정 제외, 30일 만료) 및 복원 시 `deletion_events` 삭제 원장 재적용 검증
- [ ] 운영 경보: 가입자 80·100명 도달 경보 및 전체 저장 용량 경보 발송 확인(가입·업로드 차단 없음)
- [ ] 스테이징 전환·롤백 리허설 통과 → 쓰기 동결 → Cloudflare(`CO-01·02`)·Google OAuth(`CO-03`) 전환 → `/livez`·`/readyz` 및 핵심 경로 확인 후 개방
- [ ] *(출시 후 30일)* 월 가용률 99% 및 `01-SPEC.md` 성공 지표 10개 관찰

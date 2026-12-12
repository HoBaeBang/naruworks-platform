# NaruWorks UI/UX 디자인 시스템 & 화면 가이드 (`02-DESIGN`)

> **확정 디자인 톤**: **B v2 — 네이티브 데스크톱 파인더 (Native Desktop Neutral)**  
> **레퍼런스 감성**: macOS Finder · Craft.do (AI 클리셰 제거, 저채도 클래식 마린 블루 + 2-Pane 풀블리드 구조)  
> **현재 상태**: ✅ 톤·시안 확정 완료 (Stitch 기준 화면 7종 확보 → React + Tailwind CSS 프로덕션 디자인 시스템 구현 기준서)

---

## 1. 공통 디자인 원칙 (전 화면 필수 적용)

1. **콘텐츠 우선 (Quiet Chrome)**: 나루 드라이브의 파일과 Litpage 문서는 매일 오래 보는 도구입니다. 장식·그림자·과한 채도보다 여백·정렬·`1px` 구조적 경계와 명확한 정보 계층을 우선합니다.
2. **반응형 웹 (PC + 모바일)**:
   - 브레이크포인트: Mobile `360px~767px` · Tablet `768px~1199px` · Desktop `1200px+` (콘텐츠 집중 화면 최대 `1440px`, 2-Pane 드라이브는 풀블리드)
   - 모바일 터치 타깃 최소 `44×44px`, 드라이브 좌측 사이드바는 모바일에서 드로어(Sheet)로 전환
3. **라이트 & 다크 모드 (계정 저장)**:
   - `system` / `light` / `dark` 지원 (나루 전 화면 + 법적 문서 적용, Litpage 자체 에디터 테마는 제외)
   - **모든 색상 하드코딩 금지**: 반드시 아래 섹션 3의 CSS 시맨틱 토큰(`--nw-*`)으로만 바인딩
4. **접근성 WCAG 2.1 AA**:
   - 일반 텍스트 명암비 **4.5:1 이상**, 큰 텍스트·아이콘·보더 **3:1 이상** (라이트·다크 모두 충족)
   - 키보드 포커스 링(`focus-visible`, `2px solid var(--nw-focus-ring)`) 명확화, `prefers-reduced-motion` 존중
5. **한·영 이중 언어 (i18n)**:
   - 한글과 영어 문구 길이 차이(영어 약 20~30% 증가)를 견디는 유연한 버튼·탭·헤더 레이아웃
   - 폰트 스택: `Pretendard`, `Inter`, `-apple-system`, `BlinkMacSystemFont`, `sans-serif` (테이블 파일 크기·날짜·페이지 번호에는 `font-variant-numeric: tabular-nums` 필수)

---

## 2. 확정 비주얼 톤 & Stitch 기준 시안

### 확정 톤 요약: B v2 — 네이티브 데스크톱 파인더 (Native Desktop Neutral)
- **핵심 인상**: 비개발자·지인 사용자에게도 친숙한 macOS Finder 계열의 단정하고 차분한 개인용 클라우드 워크스페이스.
- **v1 대비 개선된 비주얼 가드레일 (Anti-AI-Slop 규칙)**:
  - ❌ 형광 블루(`#0066FF`), AI 보라/인디고(`#4F46E5`), 형광 민트 필 배지 **사용 금지**
  - ❌ 메인 드라이브 영역을 둥둥 떠있는 대형 화이트 카드·진한 그림자로 감싸는 배치 **금지** → **2-Pane 풀블리드**(`#F2F3F5` 사이드바 + `#FFFFFF` 메인 + `1px` 수직 구분선)
  - ❌ 스펙에 없는 사이드바 좌하단 저장 용량 게이지/바 **금지** (`S-15` 프로필에서만 한도 미표시로 노출)
  - ❌ 헤더 중복 9점 앱 런처 아이콘(`⋮⋮⋮`) **금지** → `NaruWorks / 서비스 전환 ▾` 단일 패턴 사용
  - ❌ 드라이브 다중 선택 체크박스 컬럼, 업로드 퍼센트 진행률 바 **금지**

### Stitch 확정 프로젝트 & 레퍼런스 화면
- **Stitch Project**: `NaruWorks - Final (B v2 Native Neutral)` (`projects/17515771485550296759`)
- **Design Systems**:
  - Light: `assets/ddb145b9f5d64ad48980f70432bf2540`
  - Dark: `assets/8f4a578f09f7460a8ae137161c740a95`
- **확정 기준 화면 7종**:
  - `S-05` 나루 드라이브 (Desktop Light): `projects/17515771485550296759/screens/a45456b71e624d3c9c5cef7fd2896cb6` — [시안 이미지](./assets/design-b-v2/s05-drive-light.png)
  - `S-05` 나루 드라이브 (Desktop Dark): `projects/17515771485550296759/screens/fe46c5aeb30a44e1a552cef5e4c4476b` — [시안 이미지](./assets/design-b-v2/s05-drive-dark.png)
  - `S-05` 나루 드라이브 (Mobile Light, `390px`): `projects/17515771485550296759/screens/31818054fbc6486080021a47489f8a5a` — [시안 이미지](./assets/design-b-v2/s05-drive-mobile.png)
  - `S-02` 서비스 목록 홈 (Desktop Light): `projects/17515771485550296759/screens/76f720e67aba4a0e8eb3543f9205bf18` — [시안 이미지](./assets/design-b-v2/s02-home-light.png)
  - `S-01` 로그인 (Desktop Light): `projects/17515771485550296759/screens/f4eab658e7654439b0318d9668a6eed5` — [시안 이미지](./assets/design-b-v2/s01-login-light.png)
  - `S-07` 회원 공유 (Desktop Light): `projects/17515771485550296759/screens/7e0b636209bc4e98ad1d3fa85ff56a8c` — [시안 이미지](./assets/design-b-v2/s07-sharing-light.png)
  - `S-15` 프로필 (Desktop Light): `projects/17515771485550296759/screens/29be97cca1104b5fa3b02bf7dbd2ee7f` — [시안 이미지](./assets/design-b-v2/s15-profile-light.png)

---

## 3. 확정 디자인 토큰 (CSS Variables · Light / Dark)

프런트엔드(`web/src/styles/tokens.css`)는 아래 시맨틱 토큰을 단일 원천(Single Source of Truth)으로 사용합니다.

```css
:root,
[data-theme="light"] {
  color-scheme: light;

  /* Surfaces */
  --nw-bg-canvas: #FFFFFF;        /* 메인 작업 영역·헤더·푸터 */
  --nw-bg-sidebar: #F2F3F5;       /* 좌측 2-Pane 사이드바·홈 서비스 타일 */
  --nw-bg-surface: #FFFFFF;       /* 버튼·드롭다운·모달·로그인 카드·토스트 */
  --nw-bg-row-alt: #FAFAFB;       /* 테이블 짝수 행 미세 배경 */
  --nw-bg-hover: #F4F6F9;         /* 리스트·메뉴 호버 */
  --nw-bg-selected: #EBF1FA;      /* 단건 선택 행 배경 */
  --nw-bg-accent-soft: #E5ECF7;   /* 사이드바 활성·헤더 활성 탭 */

  /* Borders */
  --nw-border-subtle: #E5E7EB;    /* 기본 1px 구조 구분선·테이블 행 보더 */
  --nw-border-strong: #D1D5DB;    /* 보조 버튼·입력창·프리뷰 카드·토스트 보더 */

  /* Text */
  --nw-text-primary: #1D1D1F;     /* 본문·제목·파일명 (명암비 ~16.8:1) */
  --nw-text-secondary: #5F6368;   /* 메타 정보·설명·비활성 메뉴 (명암비 ~6.1:1) */
  --nw-text-muted: #767A80;       /* 테이블 헤더·푸터·보조 안내 (명암비 ≥4.5:1) */
  --nw-text-on-accent: #FFFFFF;   /* Primary CTA 텍스트 */

  /* Brand & Accent (Low-saturation Classic Marine Blue) */
  --nw-accent-primary: #2457A7;   /* Primary CTA·활성 텍스트·링크 (명암비 ~7.2:1) */
  --nw-accent-hover: #1D498D;     /* Primary CTA 호버 */
  --nw-focus-ring: #2457A7;       /* 키보드 포커스 링 */

  /* File & Semantic Status */
  --nw-icon-folder: #5B92CC;      /* 차분한 스카이 블루 폴더 선형 아이콘 */
  --nw-status-shared: #2E7D32;    /* '• 공유됨' 6px 상태 도트 */
  --nw-status-danger: #C62828;    /* 삭제·정지·오류 액션 */
  --nw-status-danger-bg: #FDECEC; /* 위험 안내 배경 */
  --nw-status-warn: #B45309;      /* 제외 안내·주의 */

  /* Elevation (극도로 절제 — 플로팅 레이어 전용) */
  --nw-shadow-popover: 0 6px 20px rgba(17, 24, 39, 0.08);
  --nw-shadow-toast: 0 2px 8px rgba(17, 24, 39, 0.06);

  /* Shape & Layout */
  --nw-radius-sm: 4px;            /* 아웃라인 태그(Litpage) */
  --nw-radius-md: 8px;            /* 버튼·입력창·사이드바 활성·토스트 */
  --nw-radius-lg: 12px;           /* 홈 서비스 타일·로그인 카드·모달 */
  --nw-header-height: 52px;
  --nw-sidebar-width: 220px;
}

[data-theme="dark"] {
  color-scheme: dark;

  /* Surfaces */
  --nw-bg-canvas: #1B1D21;        /* 메인 작업 영역·헤더·푸터 */
  --nw-bg-sidebar: #16181C;       /* 좌측 2-Pane 사이드바·홈 서비스 타일 */
  --nw-bg-surface: #22252B;       /* 버튼·드롭다운·모달·로그인 카드·토스트 */
  --nw-bg-row-alt: #1F2126;       /* 테이블 짝수 행 미세 배경 */
  --nw-bg-hover: #252930;         /* 리스트·메뉴 호버 */
  --nw-bg-selected: #233044;      /* 단건 선택 행 배경 */
  --nw-bg-accent-soft: #223047;   /* 사이드바 활성·헤더 활성 탭 */

  /* Borders */
  --nw-border-subtle: #2C2F36;    /* 기본 1px 구조 구분선 */
  --nw-border-strong: #3C404A;    /* 보조 버튼·입력창·프리뷰 카드·토스트 보더 */

  /* Text */
  --nw-text-primary: #F2F2F5;     /* 본문·제목·파일명 (명암비 ~14.9:1) */
  --nw-text-secondary: #A1A5AE;   /* 메타 정보·설명 (명암비 ~6.7:1) */
  --nw-text-muted: #868B96;       /* 테이블 헤더·푸터 (명암비 ≥4.6:1) */
  --nw-text-on-accent: #FFFFFF;   /* Primary CTA 텍스트 */

  /* Brand & Accent */
  --nw-accent-primary: #4C82D4;   /* Primary CTA (흰 글자 대비 ≥4.5:1) */
  --nw-accent-hover: #5E91DE;     /* Primary CTA 호버 */
  --nw-accent-text: #73A1E8;      /* 다크 배경 위 텍스트 링크·활성 메뉴 */
  --nw-focus-ring: #73A1E8;

  /* File & Semantic Status */
  --nw-icon-folder: #73A5DC;
  --nw-status-shared: #66BB6A;
  --nw-status-danger: #EF5350;
  --nw-status-danger-bg: #2E1B1D;
  --nw-status-warn: #F59E0B;

  /* Elevation */
  --nw-shadow-popover: 0 8px 24px rgba(0, 0, 0, 0.36);
  --nw-shadow-toast: 0 4px 12px rgba(0, 0, 0, 0.28);
}
```

---

## 4. 타이포그래피 · 스페이싱 · 핵심 컴포넌트 규격

### 타이포그래피 스케일
| 용도 | 크기 / 행간 | 굵기 | 비고 |
| --- | --- | --- | --- |
| 페이지 타이틀 (`안녕하세요, 호배님`) | `24px / 1.3` | `600` | `-0.02em` |
| 섹션·카드 제목 (`Litpage`, `나루 드라이브`) | `16px / 1.4` | `600` | `-0.01em` |
| 본문·파일명·내비게이션 | `13.5px~14px / 1.5` | `400~500` | 활성 항목 `600` |
| 버튼·브레드크럼·드롭다운 | `13px / 1.4` | `500~600` | 한·영 길이 확장 대응 `white-space: nowrap` |
| 테이블 헤더·메타·푸터 | `12px / 1.4` | `400~500` | 숫자·크기·날짜 `tabular-nums` 필수 |

### 핵심 공통 컴포넌트 규격
1. **글로벌 헤더 (`52px`, `border-bottom: 1px solid var(--nw-border-subtle)`)**
   - 좌측: 미니멀 기하학 브랜드 마크 + `NaruWorks` 워드마크 + `/` 구분자 + 서비스 전환 드롭다운(`나루 드라이브 ▾` / `서비스 전환 ▾`) + 카테고리 텍스트 링크(`문서`, `저장소`)
   - 우측: 컴팩트 원형 아바타(`28×28px`) + 사용자 표시 이름 드롭다운(프로필·관리자 메뉴·로그아웃)
2. **글로벌 푸터 (`44px`, `border-top: 1px solid var(--nw-border-subtle)`)**
   - 좌측: `이용약관` · `개인정보처리방침` · `오픈소스 라이선스` · `문의: aslanhobae@gmail.com`
   - 우측: `Dev. Aslan0`
3. **버튼 3종 (`height: 34px` 데스크톱 / `44px` 모바일, `border-radius: 8px`)**
   - **Primary**: `background: var(--nw-accent-primary)`, `color: #FFFFFF`, 그림자 없음 (`파일 올리기`, `확인`)
   - **Secondary**: `background: var(--nw-bg-surface)`, `border: 1px solid var(--nw-border-strong)`, `color: var(--nw-text-primary)` (`폴더 올리기`, `새 폴더`, `취소`)
   - **Danger**: `background: var(--nw-status-danger)`, `color: #FFFFFF` (삭제·회원 정지·탈퇴 최종 확인)
4. **나루 드라이브 2-Pane & 파일 테이블 (`S-05`, `S-05S`, `S-06`)**
   - 좌측 사이드바 `220px` (`--nw-bg-sidebar`), 3개 메뉴(`내 드라이브`, `공유받은 파일`, `휴지통`)만 배치
   - 테이블은 **체크박스 없음(단건 클릭 선택)**, 행 높이 `42px`, 짝수 행 미세 배경(`--nw-bg-row-alt`), 선택 행(`--nw-bg-selected`)
   - Litpage 문서는 `1px` 중립 아웃라인 태그(`Litpage`), 공유 여부는 `6px` 원형 도트 + 텍스트(`• 공유됨` / `비공개`)
   - PC 이미지 행 호버 시 `220px` 폭 프리뷰 카드(`1px solid var(--nw-border-strong)`, `--nw-shadow-popover`)
   - 업로드 진행 상태는 우하단 미니멀 토스트(`업로드 중… | 취소`, 퍼센트 바 없음)
5. **서비스 목록 홈 (`S-02`) & 로그인 (`S-01`)**
   - `S-02`: `max-width: 880px` 중앙 정렬, 카테고리별 2컬럼 네이티브 타일(`--nw-bg-sidebar`, `1px` 보더, `12px` 라운드, 우하단 담백한 `열기 ›` 텍스트 액션) + 하단 1줄 프로필 안내 바
   - `S-01`: 헤더 없이 푸터만 유지, 우상단 한·영 전환 토글, 중앙 `max-width: 400px` 카드 내 Google 단독 로그인 버튼(`44px` 높이)
6. **회원 공유 (`S-07`) & 프로필 (`S-15`) & 모바일 드라이브 (`S-05` Mobile)**
   - `S-07`: `max-width: 760px` 중앙 정렬, 상단 대상 파일 요약 바(`--nw-bg-sidebar`), 전체 이메일 완전 일치 검색 + `보기`/`편집` 세그먼트 + 보기 권한 시 `다운로드 허용` 토글, 실시간 갱신 공유 회원 리스트
   - `S-15`: `max-width: 720px` 중앙 정렬, 읽기 전용 Google 계정 정보 · 표시 이름 저장 · 한·영/테마 세그먼트 · **드라이브 사용량 숫자 단독 표시(한도/게이지 없음)** · 하단 `계정 설정 ›` 링크 행
   - `S-05` Mobile (`360px~767px`): 햄버거 메뉴로 3메뉴 사이드바를 드로어 전환, 모든 버튼·행 메뉴 `44×44px` 터치 타깃, 2줄 파일 메타 리스트(`종류 · 크기 · 수정일 · • 공유됨`), 하단 고정 업로드 토스트

---

## 5. 구현 대상 전체 화면 맵 (16개 화면 + 공통 상태)

모든 화면은 **PC 웹 + 모바일 웹(반응형)**, **라이트/다크**, **한국어/영어**를 지원합니다.

| ID | 화면명 | 헤더 / 푸터 | 핵심 UI 요소 (`01-SPEC.md` 기준) |
| --- | --- | :---: | --- |
| `S-01` | 로그인 | 푸터만 | Google 로그인 버튼(단독), 한·영 언어 전환, 오류/취소 안내 *(Stitch 확정)* |
| `S-02` | 서비스 목록 홈 | 공통 헤더·푸터 | 카테고리별(문서·저장소) 2열 네이티브 서비스 타일, 재가입 데이터 복구 안내 모달 *(Stitch 확정)* |
| `S-03` | 저장 폴더 선택 | 공통 헤더·푸터 | 오픈소스 첫 진입·변경 공용, 기본값(`/litpage`) 제시, 폴더 선택/새 폴더/취소/확인 |
| `S-04` | Litpage 연동 셸 | 공통 헤더·푸터 | 나루 공통 헤더·푸터(언어 동기화, 테마는 Litpage 자체 유지), 정지 회원 직접 진입 시 제자리 차단 안내 |
| `S-05` | 나루 드라이브 | 공통 헤더·푸터 | 왼쪽 3메뉴(내 드라이브·공유받은 파일·휴지통), 단건 선택(체크박스 없음), 5열 테이블(이름·종류·크기·수정일·공유 여부), 업로드 중 상태+취소(진행률 없음), 초과/0B 제외 안내, PC 호버 썸네일, 링크 생성·복사 오버레이, 삭제 확인 모달 *(Stitch Desktop Light·Dark / Mobile 확정)* |
| `S-05S` | 공유받은 파일 | 공통 헤더·푸터 | 공유받은 항목 목록, 편집 권한 즉시 편집 진입, 보기 권한 열람(다운로드 금지 시 화면용 전용 뷰어) |
| `S-06` | 휴지통 | 공통 헤더·푸터 | 단건 복원(원폴더 없으면 루트 복원), 5열 테이블(이름·종류·크기·남은 기간·원래 위치, 수정일 없음) |
| `S-07` | 회원 공유 | 공통 헤더·푸터 | 전체 이메일 완전 일치 검색, 권한 선택(기본: 보기 / 편집), 보기 시 다운로드 허용 토글, 공유 목록 실시간 갱신(닫아도 화면 유지) *(Stitch 확정)* |
| `S-08` | 비회원 링크 보기 | 비회원 헤더·푸터 | 헤더 로그인 버튼(로고·메뉴 클릭 시 로그인 이동), 한·영 전환, 파일 이름·크기·보기 영역(다운로드 금지 시 화면용만), 불가 링크 단일 차단 카드 |
| `S-09` | 탈퇴 확인 | 공통 헤더·푸터 | 30일 보관(Asia/Seoul 자정 경계)·공유 보기 전용 전환·받은 공유 즉시 회수 안내, 확인/취소, 완료 안내 후 로그인 이동 |
| `S-10` | 로그인 차단 안내 | 푸터만 | 정지 회원 재로그인 차단 안내, 한·영 전환, 로그인 화면 돌아가기 버튼 |
| `S-11` | 관리 대시보드/탭 | 공통 헤더·푸터 | 관리자 전용(비관리자 홈 리다이렉트), 회원·오픈소스·카테고리 관리 탐색 |
| `S-12` | 관리자 회원 목록 | 공통 헤더·푸터 | 3열(표시 이름·이메일·정지 여부), **20명 고정 페이지네이션**(검색·정렬 없음), 정지 확인 모달·해제 |
| `S-13` | 관리자 오픈소스 관리 | 공통 헤더·푸터 | 2열(오픈소스 이름·노출 상태), 노출/숨김 전환 |
| `S-14` | 관리자 카테고리 관리 | 공통 헤더·푸터 | 카테고리 추가·이름 변경(중복 차단)·삭제(배정 서비스 있으면 차단 모달), 서비스 배정 변경 |
| `S-15` | 프로필 | 공통 헤더·푸터 | Google 정보(읽기 전용), 표시 이름 변경, 언어(한·영), 테마(시스템·밝게·어둡게), 드라이브 사용량(한도 미표시), 계정 설정 링크 *(Stitch 확정)* |
| `S-16` | 계정 설정 | 공통 헤더·푸터 | 회원 탈퇴 진입 메뉴(프로필 내부 링크로만 접근) |
| `공통` | 법적 문서·팝업 | — | 이용약관·개인정보처리방침(새 창, 한·영, 나루 테마 적용), 오픈소스 라이선스 고지(같은 창 팝업) |

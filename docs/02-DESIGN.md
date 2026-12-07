# NaruWorks 신규 UI/UX 디자인 가이드 & Stitch 탐색 키트 (`02-DESIGN`)

> **진행 방식**: Google Stitch(`stitch.withgoogle.com`)로 비주얼 톤앤매너를 빠르게 탐색·선택한 뒤, 확정된 디자인을 기반으로 **React + Tailwind CSS 프로덕션 디자인 시스템 & 전 화면 컴포넌트**로 일관성 있게 완성합니다.  
> **현재 상태**: 톤 선택 대기 (아래 3개 후보 중 택1)

---

## 1. 공통 디자인 원칙 (모든 톤에 필수 적용)

1. **콘텐츠 우선(Quiet Chrome)**: 나루 드라이브의 파일과 Litpage 문서는 매일 오래 보는 도구입니다. 장식보다 여백·정렬·명확한 정보 계층을 우선합니다.
2. **반응형 웹 (PC + 모바일)**:
   - 브레이크포인트: Mobile `360px~767px` · Tablet `768px~1199px` · Desktop `1200px+` (본문 최대 `1440px`)
   - 모바일 터치 타깃 최소 `44×44px`
3. **라이트 & 다크 모드 (계정 저장)**:
   - `system` / `light` / `dark` 지원 (나루 화면 + 법적 문서 적용, Litpage 제외)
   - 모든 색상은 하드코딩 금지, CSS 변수(시맨틱 토큰)로 바인딩
4. **접근성 WCAG 2.1 AA**:
   - 일반 텍스트 명암비 **4.5:1 이상**, 큰 텍스트·아이콘·보더 **3:1 이상** (라이트·다크 모두 충족)
   - 키보드 포커스 링(`focus-visible`) 명확화, `prefers-reduced-motion` 존중
5. **한·영 이중 언어 (i18n)**:
   - 한글과 영어 문구 길이 차이(영어 약 20~30% 길어짐)를 견디는 유연한 버튼·탭·헤더 레이아웃
   - 추천 폰트: 한글 `Pretendard` 또는 `IBM Plex Sans KR` + 영문·숫자 `Inter` 또는 `IBM Plex Sans` (테이블 파일 크기/날짜에는 `tabular-nums` 적용)

---

## 2. Google Stitch용 신규 디자인 톤 후보 3가지

아래 3가지 톤의 프롬프트를 **Google Stitch**에 그대로 붙여넣어 시안을 생성한 뒤, 가장 마음에 드는 톤을 선택해 주세요.  
*(※ 비교를 쉽게 하려면 3개 톤 모두 **「나루 드라이브 메인 화면(데스크톱 라이트/다크)」**과 **「서비스 목록 홈 화면」**으로 먼저 생성해 비교하는 것이 가장 효과적입니다.)*

---

### 후보 A — 클린 모던 워크스페이스 (Linear · Notion 계열 · ⭐ 1순위 추천)
- **인상**: 정교하고 군더더기 없는 모던 SaaS 워크스페이스. Litpage 문서 편집기와 시각적 이질감이 가장 적음.
- **팔레트 제안**:
  - Light: 배경 `#FFFFFF`, 서브 서페이스 `#F7F8FA`, 보더 `#E5E7EB`, 텍스트 `#111827` / `#6B7280`, 포인트 **Indigo `#4F46E5`**
  - Dark: 배경 `#0F1115`, 서브 서페이스 `#161920`, 보더 `#262B36`, 텍스트 `#F3F4F6` / `#9CA3AF`, 포인트 `#818CF8`
- **형태 언어**: 얇은 `1px` 보더, 절제된 그림자, `8px` 라운드, 컴팩트하고 단정한 파일 리스트 테이블.

```text
[Google Stitch 프롬프트 — 후보 A: 나루 드라이브 (Desktop Light)]
Design a clean, modern SaaS cloud drive web application called "NaruWorks" inspired by Linear and Notion.
Style: Crisp white canvas (#FFFFFF), subtle cool gray sidebar (#F7F8FA), hairline 1px borders (#E5E7EB), deep slate text (#111827), and a refined Indigo primary accent (#4F46E5). Minimal shadows, 8px border radius, high readability, WCAG 2.1 AA contrast.

Layout:
1. Top Global Header (56px height): Left has "NaruWorks" minimal wordmark logo, Category links ("문서", "저장소"), and a Service Switcher dropdown ("Litpage", "나루 드라이브"). Right has user avatar dropdown menu.
2. Left Sidebar (240px width): 3 navigation items — "내 드라이브" (active), "공유받은 파일", "휴지통". Clean minimal icons.
3. Main Content Area:
   - Breadcrumb bar ("내 드라이브 > 프로젝트") on the left; Primary button "파일 올리기", Secondary button "폴더 올리기", and "새 폴더" button on the right.
   - Clean data table with NO multi-select checkboxes (single-row click selection only). Columns: 이름, 종류, 크기, 수정일, 공유 여부, and row action menu (···).
   - Include a subtle row showing a Litpage document badge and a shared badge.
   - Show a clean hover-style floating preview card on one image file row.
4. Minimal Global Footer: Links for "이용약관", "개인정보처리방침", "오픈소스 라이선스", "문의: aslanhobae@gmail.com", and "Dev. Aslan0".
Language: Korean UI labels, clean Pretendard / Inter typography with tabular numbers.
```

---

### 후보 B — 소프트 클라우드 유틸리티 (Apple iCloud · Craft 계열)
- **인상**: 친근하고 부드러운 개인용 클라우드 감성. Git·Docker를 모르는 일반 지인 사용자에게 진입장벽이 가장 낮음.
- **팔레트 제안**:
  - Light: 배경 `#F5F6F8`, 카드 `#FFFFFF`, 보더 `#E8EBF0`, 텍스트 `#1D1D1F` / `#6E6E73`, 포인트 **Cobalt Blue `#0066FF`**
  - Dark: 배경 `#111317`, 카드 `#1C1F26`, 보더 `#2C313C`, 텍스트 `#F5F5F7` / `#A1A1A6`, 포인트 `#4D94FF`
- **형태 언어**: 넉넉한 여백, `12px~16px` 부드러운 라운드 카드, 컬러풀하고 직관적인 파일 타입 아이콘, 플로팅 서페이스.

```text
[Google Stitch 프롬프트 — 후보 B: 나루 드라이브 & 홈 (Desktop Light)]
Design a friendly, polished personal cloud workspace web app called "NaruWorks" inspired by Apple iCloud Drive and Craft.do.
Style: Soft cool off-white canvas (#F5F6F8), pure white elevated cards (#FFFFFF) with soft diffused shadows, 14px rounded corners, crisp Apple-like typography, Cobalt Blue primary accent (#0066FF), and vibrant distinct file-type icons (folder, PDF, image, Litpage doc).

Layout:
1. Top Global Header (60px height): Clean glass-like white bar with "NaruWorks" logo, pill-style Category tabs ("문서", "저장소"), Service Switcher button, and circular user profile avatar.
2. Left Sidebar (248px): Soft pill-shaped active states for "내 드라이브", "공유받은 파일", "휴지통".
3. Main Workspace inside a rounded white card:
   - Breadcrumbs + generous toolbar with "파일 올리기" (primary cobalt button), "폴더 올리기", "새 폴더".
   - Clean single-selection file list (no checkboxes) with colorful file icons, Columns: 이름, 종류, 크기, 수정일, 공유 여부.
   - Include a subtle non-intrusive uploading status pill at the bottom-right showing "업로드 중..." with a "취소" button (no percentage bar).
4. Clean light Footer: "이용약관 · 개인정보처리방침 · 오픈소스 라이선스 · aslanhobae@gmail.com · Dev. Aslan0".
Language: Korean UI labels, approachable and airy spacing, WCAG 2.1 AA contrast.
```

---

### 후보 C — 모던 먹빛 미니멀 (Naru Editorial — 웜 한지 + 딥 잉크 & 청자 틸)
- **인상**: '나루(사람과 서비스가 건너는 길목)' 브랜드 정체성을 살린 차분하고 독창적인 에디토리얼 워크스페이스. 흔한 파란 SaaS와 차별화됨.
- **팔레트 제안**:
  - Light: 배경 `#FAF9F6`(웜 아이보리), 서페이스 `#FFFFFF` / `#F2F0EB`, 보더 `#E4E1D8`, 텍스트 `#17191C`(먹빛), 포인트 **Deep Teal `#0F766E`**
  - Dark: 배경 `#121417`, 서페이스 `#1A1D22`, 보더 `#2A2F37`, 텍스트 `#F1EFEA`, 포인트 `#2DD4BF`
- **형태 언어**: 정제된 `10px` 라운드, 따뜻한 뉴트럴 톤의 대비, 절제된 에디토리얼 타이포그래피.

```text
[Google Stitch 프롬프트 — 후보 C: 서비스 목록 홈 & 드라이브 (Desktop Light)]
Design an editorial, calm minimalist service hub web application called "NaruWorks" ("나루" means ferry/crossing in Korean).
Style: Warm paper off-white background (#FAF9F6), crisp white content cards (#FFFFFF), subtle warm stone borders (#E4E1D8), deep charcoal ink text (#17191C), and a refined Deep Teal accent (#0F766E). Calm, trustworthy, distinct from generic blue SaaS tools. WCAG 2.1 AA contrast.

Layout:
1. Top Global Header (58px): Minimal geometric bridge/ferry mark + "NaruWorks" wordmark, Category links ("문서", "저장소"), Service Switcher, User menu.
2. Service Home Main Area (max-width 1120px centered):
   - Calm greeting header ("안녕하세요, 호배님").
   - Category section "문서": Large refined card for "Litpage" with short description ("문서와 데이터베이스를 만들고 나루 드라이브에 자동 저장") and "열기" button.
   - Category section "저장소": Large refined card for "나루 드라이브" with short description ("모든 서비스 결과물과 파일을 한곳에서 관리·공유") and "열기" button.
3. Clean Minimal Footer: "이용약관 · 개인정보처리방침 · 오픈소스 라이선스 · aslanhobae@gmail.com · Dev. Aslan0".
Language: Korean UI labels, refined IBM Plex Sans KR typography, generous breathing room.
```

---

## 3. Stitch 탐색 후 핸드오프 방법

호배님이 Stitch에서 마음에 드는 톤을 고르신 뒤 아래 중 편한 방법으로 넘겨주시면 됩니다.
1. **Stitch Export `.zip` (HTML/CSS + `DESIGN.md`)** 또는 **스크린샷 이미지** 전달
2. 전달받은 비주얼을 분석해 이 문서(`02-DESIGN.md`)에 **확정 디자인 토큰(CSS 변수 · 라이트/다크 팔레트 · 타이포 · 스페이싱 · 컴포넌트 규격)**을 기록하고, 바로 React + Tailwind 코드로 전 화면을 구현합니다.

---

## 4. 구현 대상 전체 화면 맵 (16개 화면 + 공통 상태)

모든 화면은 **PC 웹 + 모바일 웹(반응형)**, **라이트/다크**, **한국어/영어**를 지원합니다.

| ID | 화면명 | 헤더 / 푸터 | 핵심 UI 요소 (`01-SPEC.md` 기준) |
| --- | --- | :---: | --- |
| `S-01` | 로그인 | 푸터만 | Google 로그인 버튼(단독), 한·영 언어 전환, 오류/취소 안내 |
| `S-02` | 서비스 목록 홈 | 공통 헤더·푸터 | 카테고리별(문서·저장소) 서비스 카드, 재가입 데이터 복구 안내 모달 |
| `S-03` | 저장 폴더 선택 | 공통 헤더·푸터 | 오픈소스 첫 진입·변경 공용, 기본값(`/litpage`) 제시, 폴더 선택/새 폴더/취소/확인 |
| `S-04` | Litpage 연동 셸 | 공통 헤더·푸터 | 나루 공통 헤더·푸터(언어 동기화, 테마는 Litpage 자체 유지), 정지 회원 직접 진입 시 제자리 차단 안내 |
| `S-05` | 나루 드라이브 | 공통 헤더·푸터 | 왼쪽 3메뉴(내 드라이브·공유받은 파일·휴지통), 단건 선택(체크박스 없음), 5열 테이블(이름·종류·크기·수정일·공유 여부), 업로드 중 상태+취소(진행률 없음), 초과/0B 제외 안내, PC 호버 썸네일, 링크 생성·복사 오버레이, 삭제 확인 모달 |
| `S-05S` | 공유받은 파일 | 공통 헤더·푸터 | 공유받은 항목 목록, 편집 권한 즉시 편집 진입, 보기 권한 열람(다운로드 금지 시 화면용 전용 뷰어) |
| `S-06` | 휴지통 | 공통 헤더·푸터 | 단건 복원(원폴더 없으면 루트 복원), 5열 테이블(이름·종류·크기·남은 기간·원래 위치, 수정일 없음) |
| `S-07` | 회원 공유 | 공통 헤더·푸터 | 전체 이메일 완전 일치 검색, 권한 선택(기본: 보기 / 편집), 보기 시 다운로드 허용 토글, 공유 목록 실시간 갱신(닫아도 화면 유지) |
| `S-08` | 비회원 링크 보기 | 비회원 헤더·푸터 | 헤더 로그인 버튼(로고·메뉴 클릭 시 로그인 이동), 한·영 전환, 파일 이름·크기·보기 영역(다운로드 금지 시 화면용만), 불가 링크 단일 차단 카드 |
| `S-09` | 탈퇴 확인 | 공통 헤더·푸터 | 30일 보관(Asia/Seoul 자정 경계)·공유 보기 전용 전환·받은 공유 즉시 회수 안내, 확인/취소, 완료 안내 후 로그인 이동 |
| `S-10` | 로그인 차단 안내 | 푸터만 | 정지 회원 재로그인 차단 안내, 한·영 전환, 로그인 화면 돌아가기 버튼 |
| `S-11` | 관리 대시보드/탭 | 공통 헤더·푸터 | 관리자 전용(비관리자 홈 리다이렉트), 회원·오픈소스·카테고리 관리 탐색 |
| `S-12` | 관리자 회원 목록 | 공통 헤더·푸터 | 3열(표시 이름·이메일·정지 여부), **20명 고정 페이지네이션**(검색·정렬 없음), 정지 확인 모달·해제 |
| `S-13` | 관리자 오픈소스 관리 | 공통 헤더·푸터 | 2열(오픈소스 이름·노출 상태), 노출/숨김 전환 |
| `S-14` | 관리자 카테고리 관리 | 공통 헤더·푸터 | 카테고리 추가·이름 변경(중복 차단)·삭제(배정 서비스 있으면 차단 모달), 서비스 배정 변경 |
| `S-15` | 프로필 | 공통 헤더·푸터 | Google 정보(읽기 전용), 표시 이름 변경, 언어(한·영), 테마(시스템·밝게·어둡게), 드라이브 사용량(한도 미표시), 계정 설정 링크 |
| `S-16` | 계정 설정 | 공통 헤더·푸터 | 회원 탈퇴 진입 메뉴(프로필 내부 링크로만 접근) |
| `공통` | 법적 문서·팝업 | — | 이용약관·개인정보처리방침(새 창, 한·영, 나루 테마 적용), 오픈소스 라이선스 고지(같은 창 팝업) |

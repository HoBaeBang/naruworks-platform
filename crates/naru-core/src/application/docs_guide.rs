use super::{Language, Paragraph, block, field};

pub struct Guide {
    pub title: &'static str,
    pub blocks: Vec<Paragraph>,
    pub pages: Vec<(&'static str, Vec<Paragraph>)>,
    pub project: &'static str,
    pub columns: [&'static str; 4],
    pub statuses: [&'static str; 3],
    pub priorities: [&'static str; 3],
    pub tasks: [(&'static str, &'static str); 3],
    pub views: [&'static str; 5],
}

pub fn guide(language: Language) -> Guide {
    let t = |ko, en| if language == Language::Ko { ko } else { en };
    let text = |ko, en| block("paragraph", t(ko, en));
    let heading = |ko, en| block("heading2", t(ko, en));
    Guide {
        title: t("나루닥스 시작하기", "Getting started with Naru Docs"),
        blocks: vec![
            text(
                "나루닥스에서는 글과 업무를 한곳에 모을 수 있어요. 아래 문장을 내 계획으로 바꿔 보세요.",
                "Keep notes and tasks together in Naru Docs. Rewrite the next sentence with your own plan.",
            ),
            field(
                t("이번 주 목표", "This week"),
                t(
                    "팀과 첫 워크숍을 연다.",
                    "I’ll run our first team workshop.",
                ),
            ),
            block(
                "checklist",
                t(
                    "문장을 고치고 위쪽의 ‘저장됨’ 확인하기",
                    "Edit the sentence and look for “Saved” above",
                ),
            ),
            block(
                "checklist",
                t(
                    "빈 줄에서 /로 블록을 추가하고, 글자를 선택해 굵게 만들기",
                    "Type / on a blank line to add a block. Select text and make it bold.",
                ),
            ),
            text(
                "페이지 트리에서 자세한 사용법을 열 수 있어요. 아래 표에서 보드로 바꿔 카드를 옮기거나 ‘차트 만들기’로 예상 시간을 비교해 보세요.",
                "Open the page tree for more tips. Switch to the board to move a card, or use “Create chart” below to compare estimated hours.",
            ),
            text("", ""),
        ],
        pages: vec![
            (
                t("문서 작성", "Writing documents"),
                vec![
                    heading("첫 회의록 쓰기", "Write your first meeting notes"),
                    text(
                        "경로 옆 ‘하위 페이지 만들기’를 눌러 회의 날짜를 제목으로 입력하세요. 페이지 트리에서 제목을 선택하면 다시 열 수 있어요.",
                        "Select “Add subpage” beside the path. Use the meeting date as the title and open it again from the page tree.",
                    ),
                    text(
                        "Enter로 문단을 나누고, 결정한 내용을 선택한 뒤 Ctrl 또는 ⌘와 B를 함께 누르세요. 링크를 붙일 때는 K를 사용하세요.",
                        "Press Enter for a new paragraph. Select a decision and press Ctrl or ⌘ with B for bold, or K to add a link.",
                    ),
                    field(
                        t("결정 사항", "Decision"),
                        t(
                            "워크숍은 금요일에 열기로 했다.",
                            "We’ll hold the workshop on Friday.",
                        ),
                    ),
                    block(
                        "checklist",
                        t("참석자에게 일정 알리기", "Send the date to attendees"),
                    ),
                ],
            ),
            (
                t("블록 활용", "Working with blocks"),
                vec![
                    heading("메모 정리하기", "Organize your notes"),
                    text(
                        "빈 문단에서 /를 입력하고 블록 이름을 검색하세요. 방향키와 Enter로 고르고 Esc로 닫을 수 있어요.",
                        "Type / in an empty paragraph and search for a block. Use the arrow keys and Enter to choose or Esc to close.",
                    ),
                    block(
                        "callout",
                        t(
                            "강조할 안내는 이 상자에 적으세요.",
                            "Use this callout for an important note.",
                        ),
                    ),
                    block(
                        "bullet",
                        t(
                            "블록 왼쪽 손잡이를 선택하고 도구 모음에서 위나 아래로 옮겨 보세요.",
                            "Select the handle to the left of this block and use the toolbar to move it up or down.",
                        ),
                    ),
                    text("", ""),
                ],
            ),
            (
                t("데이터베이스 활용", "Using databases"),
                vec![
                    text(
                        "페이지 트리에서 바로 아래 ‘나의 첫 프로젝트’를 열고 ‘보기 선택’에서 실습할 보기를 고르세요. 휴대폰에서는 경로 왼쪽 버튼으로 트리를 펼칠 수 있어요.",
                        "Open “My first project” just below this page in the page tree. Use “Select view” to try the examples. On a phone, tap the button beside the path to show the tree.",
                    ),
                    heading("업무와 보드", "Tasks and board"),
                    text(
                        "‘나의 첫 프로젝트’에서 제목을 눌러 업무별 메모를 남기세요. ‘보기 선택’에서 보드를 고르고 카드의 ‘이동’으로 상태를 바꿔 보세요. 기본 표에도 반영돼요.",
                        "In “My first project”, open a task title to add notes. Choose the board in “Select view” and use Move on a card to change its status. The default table updates too.",
                    ),
                    heading("일정과 타임라인", "Calendar and timeline"),
                    text(
                        "표에서 일정의 시작일과 종료일을 바꾸세요. 캘린더에서 겹치는 날짜를 찾고 타임라인에서 업무 기간을 비교해 보세요.",
                        "Edit start and end dates in the table. Check the calendar for overlaps and compare task durations on the timeline.",
                    ),
                    heading("차트와 대시보드", "Charts and dashboard"),
                    text(
                        "표에서 ‘차트 만들기’를 누르세요. 막대 차트에서 상태별 예상 시간 합계를 미리 보고 이름을 정해 ‘차트 저장’을 누르세요. 대시보드에서는 예상 시간과 건수를 함께 볼 수 있어요.",
                        "Select “Create chart” above the table. Preview the total estimated hours by status in a bar chart. Name it and choose “Save chart”. The dashboard shows both hours and task counts.",
                    ),
                ],
            ),
            (
                t("공유와 협업", "Sharing and collaboration"),
                vec![
                    heading("팀과 함께 쓰기", "Work with your team"),
                    text(
                        "내 드라이브의 저장 폴더에서 문서의 공유 메뉴를 열고 회원을 선택하세요. 함께 작성할 사람에게 편집 권한을 주세요.",
                        "Open the file’s sharing menu in My Drive and select a member. Grant edit access to coauthors.",
                    ),
                    text(
                        "편집 권한 없이 나루닥스를 열려면 다운로드 권한이 필요해요. 공유하기 전에 하위 페이지와 업무 내용까지 확인하세요.",
                        "Members without edit access need download permission to open Naru Docs. Review subpages and task details before sharing.",
                    ),
                    text(
                        "작업이 끝나면 드라이브에서 공유를 해제하세요. 이미 내려받은 사본은 회수할 수 없어요.",
                        "Remove access in Drive when the work ends. Copies already downloaded stay with the recipient.",
                    ),
                ],
            ),
            (
                t("자주 묻는 질문", "FAQ"),
                vec![
                    heading("문서는 어디에 저장되나요?", "Where is my document?"),
                    text(
                        "처음에 고른 내 드라이브 폴더에 저장돼요. 나루닥스 홈의 최근 문서에서 별을 눌러 즐겨찾기에 고정해 보세요.",
                        "Look in the My Drive folder you chose. Star a recent document on the Naru Docs home page to keep it in Favorites.",
                    ),
                    heading("저장 보류가 표시되면요?", "What if saving is paused?"),
                    text(
                        "페이지를 닫기 전에 작성한 내용을 따로 복사하고 연결 상태와 편집 권한을 확인하세요.",
                        "Before closing, copy your work somewhere safe and check your connection and edit access.",
                    ),
                    heading("이 안내를 다시 볼 수 있나요?", "Can I start over?"),
                    text(
                        "나루닥스 홈의 도움말에서 새 사본을 만드세요. 현재 문서는 그대로 남아요.",
                        "Create a fresh copy from Help on the Naru Docs home page. Your current document stays as it is.",
                    ),
                ],
            ),
        ],
        project: t("나의 첫 프로젝트", "My first project"),
        columns: [
            t("상태", "Status"),
            t("우선순위", "Priority"),
            t("일정", "Schedule"),
            t("예상 시간", "Estimated hours"),
        ],
        statuses: [
            t("할 일", "To do"),
            t("진행 중", "In progress"),
            t("완료", "Done"),
        ],
        priorities: [t("높음", "High"), t("보통", "Medium"), t("낮음", "Low")],
        tasks: [
            (
                t("참석자 초대", "Invite attendees"),
                t(
                    "초대할 팀원을 적어 보세요.",
                    "List the people you want to invite.",
                ),
            ),
            (
                t("워크숍 자료 준비", "Prepare workshop materials"),
                t(
                    "준비할 자료와 링크를 모으세요.",
                    "Collect the materials and links here.",
                ),
            ),
            (
                t("장소 예약", "Book a room"),
                t(
                    "회의실 위치와 예약 시간을 적으세요.",
                    "Record the room and booking time.",
                ),
            ),
        ],
        views: [
            t("보드", "Board"),
            t("캘린더", "Calendar"),
            t("타임라인", "Timeline"),
            t("차트", "Chart"),
            t("대시보드", "Dashboard"),
        ],
    }
}

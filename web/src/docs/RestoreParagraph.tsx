import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { ApiError, change, get } from '../api';
import type { Scope } from '../drive/model';

export type RestoreEditor = {
  pageId?: string;
  title: string;
  ready: (seq: number) => boolean;
};
type Version = {
  id: string;
  number: number;
  snapshotSeq: number;
  threadSeq: number;
  title: string;
};
type Review = {
  sessionId: string;
  documentId: string;
  revision: string;
  blockId?: string;
  added?: number;
  removed?: number;
  pageId: string | null;
  position: number;
  baseSeq: number;
  current: string;
  previousText: string;
  currentText: string;
  review: string;
};
type List = {
  sessionId: string;
  documentId: string;
  headSeq: number;
  threadSeq: number;
  title: string;
  current: string;
  versions: Version[];
};
type Props = {
  documentId: string;
  path: string;
  version: Version;
  current?: Version;
  scope: Scope;
  editor: RestoreEditor;
  paragraph?: { block: string; previous: string };
  label: (ko: string, en: string) => string;
  cancel: () => void;
};

export function RestoreParagraph({
  documentId,
  path,
  version,
  current,
  scope,
  editor,
  paragraph,
  label,
  cancel,
}: Props) {
  const block = paragraph?.block;
  const previous = paragraph?.previous;
  const endpoint = path + '/' + version.id + (block ? '/paragraphs/' + block : '/restore');
  const { sessionId, expire } = scope;
  const [data, review] = useState<Review>();
  const [problem, fail] = useState<string>();
  const [pending, send] = useState(false);
  const [approved, approve] = useState<number>();
  const [changeId] = useState(() => crypto.randomUUID());
  const back = useRef<HTMLButtonElement>(null);
  const active = useRef<AbortController | null>(null);
  const ready = useRef<() => boolean>(() => false);
  const available = !!data && current?.id === data.current && editor.ready(data.baseSeq);
  useLayoutEffect(() => {
    // 세션·CSRF 조회가 지연되는 동안 새 입력, 원격 승인, 페이지 이동이 있었는지 다시 본다.
    ready.current = () =>
      !!data && current?.id === data.current && !document.hidden && editor.ready(data.baseSeq);
    return () => {
      ready.current = () => false;
    };
  });
  useEffect(() => {
    back.current?.focus();
    back.current?.scrollIntoView({ block: 'nearest' });
    const controller = new AbortController();
    active.current = controller;
    const signal = AbortSignal.any([controller.signal, AbortSignal.timeout(15000)]);
    async function read() {
      try {
        const result = await get<Review>(endpoint, signal);
        const latest = await get<List>(path, signal);
        signal.throwIfAborted();
        if (result.sessionId !== sessionId || latest.sessionId !== sessionId)
          throw new ApiError(401, 'SESSION_CHANGED');
        const publication = latest.versions.find((entry) => entry.id === latest.current);
        if (
          result.documentId !== documentId ||
          result.revision !== version.id ||
          result.blockId !== block ||
          (block
            ? (result.pageId ?? undefined) !== editor.pageId || result.previousText !== previous
            : !Number.isInteger(result.added) || !Number.isInteger(result.removed)) ||
          latest.documentId !== documentId ||
          latest.current !== result.current ||
          result.baseSeq !== latest.headSeq ||
          !publication ||
          publication.snapshotSeq !== latest.headSeq ||
          publication.title !== latest.title ||
          publication.threadSeq !== latest.threadSeq ||
          !latest.versions.some((entry) => entry.id === version.id)
        ) {
          throw new ApiError(409, 'STALE');
        }
        review(result);
      } catch (error) {
        if (controller.signal.aborted) return;
        if (error instanceof ApiError && error.status === 401) expire();
        fail(error instanceof ApiError ? error.code : 'UNAVAILABLE');
      }
    }
    void read();
    return () => controller.abort();
  }, [endpoint, sessionId, documentId, editor.pageId, block, previous, path, version.id, expire]);

  async function confirm() {
    if (!data || pending || !ready.current() || !active.current) return;
    const signal = active.current.signal;
    send(true);
    fail(undefined);
    try {
      const response = await change(
        sessionId,
        endpoint,
        {
          method: 'POST',
          signal: AbortSignal.any([signal, AbortSignal.timeout(20000)]),
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            changeId,
            confirm: true,
            current: data.current,
            baseSeq: data.baseSeq,
            review: data.review,
          }),
        },
        () => !signal.aborted && ready.current(),
      );
      const result: { seq: number } = await response.json();
      if (!signal.aborted) approve(result.seq);
    } catch (error) {
      if (signal.aborted) return;
      if (error instanceof ApiError && (error.status === 401 || error.code === 'SESSION_CHANGED'))
        expire();
      fail(error instanceof ApiError ? error.code : 'RETRY');
    } finally {
      if (!signal.aborted) send(false);
    }
  }
  function reason() {
    switch (problem) {
      case 'RESTORE_UNCHANGED':
        return label('제목과 본문이 현재 문서와 같습니다.', 'The title and content are unchanged.');
      case 'NAME_CONFLICT':
        return label(
          '같은 폴더에 이전 제목을 쓰는 항목이 있습니다.',
          'The previous title is already in use in this folder.',
        );
      case 'RESTORE_UNSUPPORTED':
        return label(
          '전체 복원을 지원하지 않는 문서입니다. 두 버전의 페이지 구성이 같고 모두 활성 상태여야 합니다. DB, 첨부, 서식, 중첩 블록, 참조, 위키, 본문 주석·제안은 지원하지 않습니다.',
          'Full restoration requires the same active pages. Databases, attachments, formatting, nested blocks, references, wikis, text comments and suggestions are unsupported.',
        );
      case 'PARAGRAPH_UNCHANGED':
        return label('현재 본문과 같습니다.', 'The text is unchanged.');
      case 'PARAGRAPH_UNAVAILABLE':
        return label(
          '문단이 없어졌거나 위치·형식·잠금·참조 또는 검토 상태 때문에 복원할 수 없습니다.',
          'This paragraph was removed, moved, formatted, locked, referenced or marked for review.',
        );
      case 'VERSION_UNAVAILABLE':
        return label('두 발행 파일을 확인하지 못했습니다.', 'Could not verify both publications.');
      case 'RETRY':
        return label(
          '승인 결과를 받지 못했습니다. 최신 승인 상태를 확인해 주세요.',
          'No confirmation received. Check the latest approval.',
        );
      default:
        return label(
          '변경된 내용이나 저장 상태를 확인하고 다시 검토해 주세요.',
          'Check for recent edits or unsaved changes and review again.',
        );
    }
  }
  return (
    <section
      className="version-restore"
      aria-label={
        block
          ? label('문단 복원 검토', 'Review restoration')
          : label('문서 전체 복원 검토', 'Review full document restoration')
      }
    >
      <button type="button" ref={back} onClick={cancel} disabled={pending}>
        {label('미리보기로 돌아가기', 'Back to preview')}
      </button>
      <h3>
        {block
          ? label('한 문단만 복원', 'Restore one paragraph')
          : label('문서 전체 복원', 'Restore full document')}
      </h3>
      {approved ? (
        <p role="status">
          {label(
            '승인 #' + approved + '로 저장했습니다. 버전 발행 상태는 목록에서 확인하세요.',
            'Saved as approval #' + approved + '. Check the list for publication status.',
          )}
        </p>
      ) : (
        <>
          {data && available && current && (
            <>
              {block ? (
                <strong>
                  {editor.title} ·{' '}
                  {label('블록 ' + (data.position + 1), 'Block ' + (data.position + 1))}
                </strong>
              ) : (
                <strong>
                  {label(
                    `블록 ${data.added}개 복구 · ${data.removed}개 삭제`,
                    `${data.added} blocks reinstated · ${data.removed} removed`,
                  )}
                </strong>
              )}
              <p>
                {block
                  ? label(
                      '이 문단의 본문만 새 변경으로 저장합니다. 제목, 다른 블록과 댓글은 그대로 유지됩니다.',
                      'Save just this text as a new edit. The title, other blocks and comments stay the same.',
                    )
                  : label(
                      '문서 제목과 모든 페이지의 제목·순서·본문을 이 버전으로 바꿉니다. 댓글과 공유 권한은 유지됩니다. 실행 취소 기록이 초기화되며 직전 발행본은 버전 기록에서 다시 열 수 있습니다.',
                      'Replace the document title and all page titles, order and content. Comments and sharing stay in place. Undo history resets. You can reopen the previous publication in version history.',
                    )}
              </p>
              <div>
                <b>
                  {label('현재 버전 ', 'Current version ')}
                  {current.number} · #{data.baseSeq}
                </b>
                <p>{data.currentText || label('빈 문단', 'Empty paragraph')}</p>
              </div>
              <div>
                <b>
                  {label('복원할 버전 ', 'Restore from version ')}
                  {version.number} · #{version.snapshotSeq}
                </b>
                <p>{data.previousText}</p>
              </div>
            </>
          )}
          {pending ? (
            <p role="status">{label('저장 중…', 'Saving…')}</p>
          ) : problem || (data && !available) ? (
            <p role="alert">{reason()}</p>
          ) : (
            !data && (
              <p role="status">
                {label('두 발행본을 확인하고 있습니다.', 'Checking both publications…')}
              </p>
            )
          )}
          {available && !pending && (!problem || problem === 'RETRY') && (
            <button type="button" className="version-confirm" onClick={confirm}>
              {problem
                ? label('같은 요청 다시 보내기', 'Retry this request')
                : block
                  ? label('이 문단만 복원', 'Restore this paragraph')
                  : label('이 버전으로 문서 전체 복원', 'Restore this entire version')}
            </button>
          )}
        </>
      )}
    </section>
  );
}

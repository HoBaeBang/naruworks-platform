import { ApiError, change, get, getSession } from '../api';
import { difference, Paragraph } from './paragraph';

export type Snapshot = {
  driveFileId: string;
  title: string;
  isOwner: boolean;
  headSeq: number;
  canEdit: boolean;
  blocks: { blockId: string; text: string }[];
};
type Pending = { paragraph: Paragraph; after: string; payload: string; approved?: number };

export type State = '저장 중' | '저장됨' | '보기 전용' | '연결 종료' | '저장 보류' | '재연결 중';
export function mountEditor(
  editor: HTMLElement,
  id: string,
  sessionId: string,
  onOpen: (snapshot: Snapshot) => void,
  report: (state: State) => void,
  onRemote?: (target: number) => void,
  dirtyTitle?: () => boolean,
) {
  const path = '/docs/documents/' + encodeURIComponent(id);
  const abort = new AbortController();
  const paragraphs = new Map<string, Paragraph>();
  let socket: WebSocket | undefined;

  let head = -1,
    target = -1;
  let canEdit = false,
    busy = false,
    stopped = false,
    conflict = false;
  let pending: Pending | undefined;
  let scheduleId: number, reconnectId: number;
  let retry = 300;

  function deny() {
    if (stopped) return;
    stopped = true;
    abort.abort();
    socket?.close();
    window.clearTimeout(scheduleId);
    window.clearTimeout(reconnectId);
    for (const p of paragraphs.values()) p.view.destroy();
    paragraphs.clear();
    pending = undefined;
    editor.replaceChildren();
    report('연결 종료');
  }

  async function read(after: number) {
    const session = await getSession(abort.signal);
    if (!session || (sessionId && session.sessionId !== sessionId))
      throw new ApiError(401, 'SESSION_CHANGED');
    sessionId = session.sessionId;
    const snapshot = await get<Snapshot>(
      path + (after < 0 ? '' : '?afterSeq=' + after),
      abort.signal,
    );
    if (head >= 0 && snapshot.canEdit !== canEdit) throw new ApiError(403, 'ACCESS_CHANGED');
    return snapshot;
  }

  function schedule(delay = 110) {
    if (stopped || conflict) return;
    clearTimeout(scheduleId);
    scheduleId = window.setTimeout(sync, delay);
  }

  function fatal(error: unknown) {
    return (
      error instanceof ApiError &&
      ([401, 403, 404].includes(error.status) || error.code === 'SESSION_CHANGED')
    );
  }

  function hold() {
    conflict = true;
    report('저장 보류');

    for (const p of paragraphs.values()) p.view.setProps({ editable: () => false });
  }

  // 한 번에 한 요청만 보낸다. 응답을 받지 못한 경우 같은 ID와 본문을 재전송한다.
  async function sync() {
    if (stopped || conflict || busy) return;
    const blocks = [...paragraphs.values()];
    if (blocks.some((p) => p.composing)) {
      schedule();
      return;
    }
    busy = true;
    let delay = 100;
    try {
      const local = blocks.find((p) => p.dirty);
      if (!pending && local) {
        const after = local.text;
        pending = {
          paragraph: local,
          after,
          payload: JSON.stringify({
            changeId: crypto.randomUUID(),
            blockId: local.id,
            baseSeq: local.seq,
            ...difference(local.base, after),
          }),
        };
      }
      const op = pending;
      if (op && !op.approved) {
        report('저장 중');
        const response = await change(sessionId, path + '/changes', {
          method: 'POST',
          signal: abort.signal,
          headers: { 'Content-Type': 'application/json' },
          body: op.payload,
        });
        op.approved = (await response.json()).seq;
      }
      if (op || head < target) {
        const snapshot = await read(head);
        if (stopped || blocks.some((p) => p.composing)) return;
        if (op && (!op.approved || snapshot.headSeq < op.approved)) return;
        const updates = new Map(snapshot.blocks.map((b) => [b.blockId, b.text]));
        for (const p of blocks) {
          const remote = updates.get(p.id);
          if (op?.paragraph === p) {
            if (remote === undefined) {
              hold();
              return;
            }
            // 전송 중 추가로 입력한 글자는 그대로 두고 다음 저장의 기준만 갱신한다.
            if (p.text !== op.after) {
              if (remote !== op.after) {
                hold();
                return;
              }
              p.base = remote;
              p.seq = snapshot.headSeq;
            } else p.replace(remote, snapshot.headSeq);
            pending = undefined;
          } else if (!p.dirty) {
            p.replace(remote ?? p.base, snapshot.headSeq);
          }
        }
        head = snapshot.headSeq;
      }
      report(
        blocks.some((p) => p.dirty)
          ? '저장 중'
          : socket?.readyState !== WebSocket.OPEN
            ? '재연결 중'
            : canEdit
              ? '저장됨'
              : '보기 전용',
      );
      retry = 300;
    } catch (error) {
      if (stopped) return;
      if (fatal(error)) deny();
      else if (error instanceof ApiError && error.status < 500) hold();
      else {
        report('재연결 중');
        delay = retry;
        retry = Math.min(5000, retry * 2);
      }
    } finally {
      busy = false;
      if (!stopped && (pending || head < target || blocks.some((p) => p.dirty))) schedule(delay);
    }
  }

  function connect() {
    if (stopped) return;
    const url = new URL('/api/v1' + path + '/live', location.href);
    url.protocol = location.protocol === 'https:' ? 'wss:' : 'ws:';
    const ws = new WebSocket(url);
    socket = ws;
    ws.onmessage = (event) => {
      if (stopped || ws !== socket) return;
      const seq = JSON.parse(event.data).headSeq;
      target = Math.max(target, seq);
      onRemote?.(target);
      if (!conflict) schedule();
    };
    ws.onclose = async () => {
      if (stopped || ws !== socket) return;
      // 0건 변경이라도 세션·권한을 재확인한다. 한글 조합 중에도 회수는 즉시 반영한다.
      try {
        const snapshot = await read(head);
        target = Math.max(target, snapshot.headSeq);
        if (!conflict) schedule();
      } catch (error) {
        if (fatal(error)) {
          deny();
          return;
        }
      }
      if (stopped) return;
      if (!conflict) report('재연결 중');
      reconnectId = window.setTimeout(connect, 800);
    };
  }

  async function start() {
    try {
      const doc = await read(-1);
      if (stopped) return;
      onOpen(doc);
      head = target = doc.headSeq;
      canEdit = doc.canEdit;
      for (const b of doc.blocks) {
        paragraphs.set(
          b.blockId,
          new Paragraph(editor, b.blockId, b.text, head, canEdit, () => {
            if (!stopped) {
              report('저장 중');
              schedule();
            }
          }),
        );
      }
      connect();
    } catch {
      deny();
    }
  }
  function unsaved() {
    return (
      !stopped &&
      (dirtyTitle?.() || pending || [...paragraphs.values()].some((p) => p.dirty || p.composing))
    );
  }
  function unload(e: BeforeUnloadEvent) {
    if (unsaved()) e.preventDefault();
  }
  function leave(e: MouseEvent) {
    if (
      !e.metaKey &&
      !e.ctrlKey &&
      e.target instanceof Element &&
      e.target.closest('a[href]') &&
      unsaved()
    ) {
      if (
        !window.confirm(
          document.documentElement.lang === 'en'
            ? 'Leave without saving your changes?'
            : '저장되지 않은 변경 사항을 두고 이동할까요?',
        )
      ) {
        e.preventDefault();
        e.stopPropagation();
      }
    }
  }
  window.addEventListener('beforeunload', unload);
  window.addEventListener('pagehide', deny);
  document.addEventListener('click', leave, true);
  void start();
  return () => {
    window.removeEventListener('beforeunload', unload);
    window.removeEventListener('pagehide', deny);
    document.removeEventListener('click', leave, true);
    deny();
  };
}

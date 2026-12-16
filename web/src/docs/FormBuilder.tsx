import { useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { useTranslation } from 'react-i18next';
import { ArrowUp, ArrowDown, Copy, ClipboardList, Eye, X } from 'lucide-react';
import { useQuery } from '@tanstack/react-query';
import { ApiError, change, get } from '../api';
import { Feedback, Modal } from '../Common';
import { Responses, type Prompt } from './MemberForm';
import type { Page, Property } from './editor';

type Question = Omit<Prompt, 'options'> & { id: string; options: NonNullable<Property['options']> };
type Definition = { title: string; description: string; questions: Question[] };
type Settings = {
  linkVersion: string;
  linkEnabled: boolean;
  version: string;
  publication: string | null;
  definition: Definition;
};
type Props = { path: string; sessionId: string; source: Page; ready: boolean };
const kinds = [
  'text',
  'number',
  'checkbox',
  'select',
  'multiSelect',
  'status',
  'date',
  'email',
  'url',
  'phone',
];

function useLabel() {
  const en = useTranslation().i18n.language === 'en';
  return (ko: string, english: string) => (en ? english : ko);
}

export function FormBuilder(props: Props) {
  const l = useLabel();
  const [open, show] = useState(false);
  const [busy, pending] = useState(false);
  const { path, sessionId } = props;
  const query = useQuery({
    queryKey: ['form-settings', sessionId, path],
    queryFn: ({ signal }) => get<Settings | null>(path, signal),
    enabled: open,
    retry: false,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
    gcTime: 0,
  });
  const title = l('회원 폼', 'Member form');
  return (
    <>
      <button className="drive-btn" disabled={!props.ready} onClick={() => show(true)}>
        <ClipboardList size={16} aria-hidden />
        {title}
      </button>
      {open &&
        createPortal(
          <Modal title={title} close={() => !busy && show(false)}>
            {query.isError ? (
              <Feedback text={l('폼을 열 수 없습니다.', 'Could not open the form.')} />
            ) : query.isPending || query.isFetching ? (
              <Feedback text={l('여는 중…', 'Loading…')} />
            ) : (
              <Builder {...props} initial={query.data} busy={busy} pending={pending} />
            )}
          </Modal>,
          document.body,
        )}
    </>
  );
}

function Builder({
  source,
  path,
  sessionId,
  ready,
  initial,
  busy,
  pending,
}: Props & {
  initial: Settings | null;
  busy: boolean;
  pending: (value: boolean) => void;
}) {
  const l = useLabel();
  const title: Question = {
    id: source.titlePropertyId!,
    label: l('제목', 'Title'),
    kind: 'title',
    required: true,
    options: [],
  };
  const fields: Question[] = [
    title,
    ...(source.properties ?? [])
      .filter((p) => kinds.includes(p.kind))
      .map((p) => ({
        id: p.id,
        label: p.name,
        kind: p.kind,
        required: false,
        options: p.options ?? [],
      })),
  ];
  const [saved, setSaved] = useState(initial);
  const [definition, set] = useState<Definition>(
    () =>
      initial?.definition ?? {
        title: '',
        description: '',
        questions: [title],
      },
  );
  const [linkMessage, inform] = useState('');
  const [confirmLink, confirm] = useState(false);
  const [preview, see] = useState(false);
  const [feedback, notify] = useState('');
  const [error, fail] = useState('');
  const writing = useRef(false);
  const { questions } = definition;
  const remaining = fields.filter((f) => questions.every((q) => q.id !== f.id));
  function changed(q: Question) {
    const field = fields.find((f) => f.id === q.id);
    return (
      !field ||
      field.kind !== q.kind ||
      field.options.length !== q.options.length ||
      field.options.some((option, i) => {
        const previous = q.options[i];
        return (
          option.id !== previous.id || option.name !== previous.name || option.stage !== previous.stage
        );
      })
    );
  }
  const stale = questions.some(changed);
  const accepting = saved?.publication && !saved.definition.questions.some(changed);
  const valid = definition.title.trim() && !stale && questions.every((q) => q.label.trim());
  const published = saved?.publication;
  function update(patch: Partial<Definition>) {
    notify('');
    fail('');
    confirm(false);
    inform('');
    set({ ...definition, ...patch });
  }
  function move(i: number, offset: number) {
    const next = [...questions];
    next.splice(i + offset, 0, ...next.splice(i, 1));
    update({ questions: next });
  }
  async function save(action: 'draft' | 'publish' | 'stop') {
    if (writing.current || !ready) return;
    writing.current = true;
    pending(true);
    fail('');
    notify('');
    try {
      const result = await change(sessionId, path, {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          version: saved?.version,
          publish: action === 'publish',
          definition: action === 'stop' ? undefined : definition,
        }),
      });
      const next: Settings = await result.json();
      setSaved(next);
      if (action !== 'stop') set(next.definition);
      confirm(false);
      inform('');
      notify(
        action === 'stop'
          ? l('접수를 중지하고 기존 주소를 폐기했습니다.', 'Closed. The old link has expired.')
          : action === 'publish'
            ? l('회원에게 게시했습니다.', 'Published for members.')
            : l('초안을 저장했습니다.', 'Draft saved.'),
      );
    } catch (e) {
      fail(
        e instanceof ApiError && e.status === 409
          ? l('구성이 변경되었습니다. 폼을 다시 열어 주세요.', 'Settings changed. Reopen the form.')
          : l(
              '저장하지 못했습니다. 질문을 확인하고 다시 시도해 주세요.',
              'Could not save. Check the questions and retry.',
            ),
      );
    } finally {
      writing.current = false;
      pending(false);
    }
  }
  async function link(action: 'issue' | 'copy' | 'revoke') {
    if (!saved || !ready || writing.current) return;
    writing.current = true;
    pending(true);
    notify('');
    fail('');
    inform('');
    try {
      const response = await change(sessionId, path + '/link', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ version: saved.version, linkVersion: saved.linkVersion, action }),
      });
      const result: { key: string | null; linkVersion: string } = await response.json();
      setSaved({ ...saved, linkEnabled: !!result.key, linkVersion: result.linkVersion });
      confirm(false);
      if (action === 'copy' && result.key) {
        await navigator.clipboard.writeText(location.origin + '/forms#' + result.key);
        inform(l('비회원 주소를 복사했습니다.', 'Guest link copied.'));
      } else if (action === 'issue') {
        inform(l('새 주소를 발급했습니다.', 'New link issued.'));
      } else {
        inform(l('비회원 주소를 회수했습니다.', 'Guest link revoked.'));
      }
    } catch {
      inform(
        l(
          '비회원 주소를 처리하지 못했습니다. 폼을 다시 열어 확인해 주세요.',
          'Could not process the link. Reopen the form and try again.',
        ),
      );
    } finally {
      writing.current = false;
      pending(false);
    }
  }
  if (preview && !stale)
    return (
      <div className="form-builder">
        <div className="form-line">
          <button className="drive-btn" onClick={() => see(false)}>
            {l('구성으로 돌아가기', 'Back to settings')}
          </button>
          <small>
            {l('미리보기에서는 응답을 저장하지 않습니다.', 'Preview responses are never saved.')}
          </small>
        </div>
        <Responses
          form={{
            ...definition,
            questions: questions.map((q) => ({ ...q, options: q.options.map((o) => o.name) })),
          }}
        />
      </div>
    );
  return (
    <fieldset className="form-builder" disabled={busy}>
      <div className="form-line">
        <strong className="form-audience">
          {accepting ? l('접수 중', 'Open') : l('접수 안 함', 'Closed')}
        </strong>
        {published && (
          <>
            {accepting && (
              <button
                className="drive-btn"
                onClick={async () => {
                  try {
                    await navigator.clipboard.writeText(location.origin + '/docs/forms#' + published);
                    notify(l('주소를 복사했습니다.', 'Link copied.'));
                  } catch {
                    fail(l('클립보드 권한을 확인해 주세요.', 'Check clipboard permissions.'));
                  }
                }}
              >
                <Copy size={15} aria-hidden />
                {l('주소 복사', 'Copy link')}
              </button>
            )}
            <button className="drive-btn" disabled={!ready} onClick={() => void save('stop')}>
              {l('접수 중지', 'Close form')}
            </button>
          </>
        )}
      </div>
      <p>
        {l(
          '주소를 받은 회원은 아래 질문에 답할 수 있습니다. 원본 표와 다른 응답은 공유되지 않습니다.',
          'Members with the link can answer these questions. This does not share the table or other responses.',
        )}
      </p>
      {published && saved && (
        <section className="guest-link">
          <strong>
            {l('비회원 응답', 'Guest responses')} ·{' '}
            {saved.linkEnabled && accepting ? l('허용', 'On') : l('차단', 'Off')}
          </strong>
          <p>
            {l(
              '비회원 주소가 있는 누구나 로그인 없이 게시된 질문을 보고 답할 수 있습니다. 다시 게시하거나 접수를 중지하면 이 주소는 폐기됩니다.',
              'Anyone with the guest link can view and answer published questions without signing in. Republishing or closing the form revokes this link.',
            )}
          </p>
          <div className="form-line">
            {saved.linkEnabled && (
              <>
                {accepting && (
                  <button className="drive-btn" disabled={!ready} onClick={() => void link('copy')}>
                    <Copy size={15} aria-hidden />
                    {l('비회원 주소 복사', 'Copy guest link')}
                  </button>
                )}
                <button className="drive-btn" disabled={!ready} onClick={() => void link('revoke')}>
                  {l('주소 회수', 'Revoke link')}
                </button>
              </>
            )}
            {accepting && !confirmLink && (
              <button
                className="drive-btn"
                disabled={!ready || saved.definition !== definition}
                onClick={() => confirm(true)}
              >
                {saved.linkEnabled
                  ? l('주소 재발급', 'Replace link')
                  : l('비회원 응답 허용', 'Allow guest responses')}
              </button>
            )}
          </div>
          {saved.definition !== definition && (
            <small>
              {l(
                '변경 내용을 게시한 뒤 새 주소를 발급하세요.',
                'Publish changes before issuing a new link.',
              )}
            </small>
          )}
          {confirmLink && accepting && (
            <>
              <p>
                {saved.linkEnabled
                  ? l(
                      '기존 주소가 즉시 폐기됩니다. 새 주소를 발급할까요?',
                      'Replace the current link immediately?',
                    )
                  : l(
                      '질문과 선택지를 비회원에게 공개할까요?',
                      'Share questions and choices with guests?',
                    )}
              </p>
              <div className="form-line">
                <button className="drive-btn" onClick={() => confirm(false)}>
                  {l('취소', 'Cancel')}
                </button>
                <button
                  className="drive-btn primary"
                  disabled={!ready}
                  onClick={() => void link('issue')}
                >
                  {l('비회원 주소 발급', 'Issue guest link')}
                </button>
              </div>
            </>
          )}
          {linkMessage && <small role="status">{linkMessage}</small>}
        </section>
      )}
      <label>
        {l('폼 제목', 'Form title')}
        <input
          maxLength={200}
          value={definition.title}
          onChange={(e) => update({ title: e.target.value })}
        />
      </label>
      <label>
        {l('안내 문구', 'Instructions')}
        <textarea
          maxLength={2048}
          rows={2}
          value={definition.description}
          onChange={(e) => update({ description: e.target.value })}
        />
      </label>
      {stale && (
        <p role="alert">
          {l(
            '원본 속성이 변경되었습니다. 해당 질문을 제거한 뒤 다시 추가해 주세요.',
            'Source fields changed. Remove and re-add the affected questions.',
          )}
        </p>
      )}
      {questions.map((q, i) => {
        const name = fields.find((f) => f.id === q.id)?.label ?? l('삭제된 속성', 'Removed field');
        const patch = (value: Partial<Question>) =>
          update({ questions: questions.map((item) => (item === q ? { ...q, ...value } : item)) });
        return (
          <section key={q.id}>
            <div className="form-line">
              <strong>
                {i + 1}. {name}
              </strong>
              <label className="form-check">
                <input
                  type="checkbox"
                  checked={q.required}
                  disabled={q.kind === 'title'}
                  onChange={(e) => patch({ required: e.target.checked })}
                />
                {l('필수', 'Required')}
              </label>
              <button aria-label={name + l(' 위로', ' up')} disabled={!i} onClick={() => move(i, -1)}>
                <ArrowUp size={16} />
              </button>
              <button
                aria-label={name + l(' 아래로', ' down')}
                disabled={i === questions.length - 1}
                onClick={() => move(i, 1)}
              >
                <ArrowDown size={16} />
              </button>
              {q.kind !== 'title' && (
                <button
                  aria-label={name + l(' 제거', ' remove')}
                  onClick={() => update({ questions: questions.filter((item) => item !== q) })}
                >
                  <X size={16} />
                </button>
              )}
            </div>
            <input
              aria-label={name + l(' 질문 문구', ' question label')}
              maxLength={200}
              value={q.label}
              onChange={(e) => patch({ label: e.target.value })}
            />
            {!!q.options.length && <small>{q.options.map((option) => option.name).join(' · ')}</small>}
          </section>
        );
      })}
      <select
        aria-label={l('질문 추가', 'Add question')}
        disabled={!remaining.length || questions.length >= 100}
        value=""
        onChange={(e) => {
          const next = remaining.find((f) => f.id === e.target.value);
          if (next) update({ questions: [...questions, next] });
        }}
      >
        <option value="" disabled>
          {remaining.length
            ? l('＋ 질문 추가', '＋ Add question')
            : l('추가할 속성이 없습니다', 'No more fields available')}
        </option>
        {remaining.map((f) => (
          <option key={f.id} value={f.id}>
            {f.label}
          </option>
        ))}
      </select>
      {feedback && <p role="status">{feedback}</p>}
      {error && <p role="alert">{error}</p>}
      <div className="form-line">
        <button className="drive-btn" disabled={!valid} onClick={() => see(true)}>
          <Eye size={16} aria-hidden />
          {l('미리보기', 'Preview')}
        </button>
        {!published && (
          <button className="drive-btn" disabled={!ready || !valid} onClick={() => void save('draft')}>
            {l('초안 저장', 'Save draft')}
          </button>
        )}
        <button
          className="drive-btn primary"
          disabled={!ready || !valid}
          onClick={() => void save('publish')}
        >
          {published ? l('변경 게시', 'Publish changes') : l('회원에게 게시', 'Publish for members')}
        </button>
      </div>
    </fieldset>
  );
}

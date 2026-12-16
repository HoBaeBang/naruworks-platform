import { useState, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import { useQuery } from '@tanstack/react-query';
import { CheckCircle2 } from 'lucide-react';
import { ApiError, change, get } from '../api';
import { Feedback } from '../Common';
import { fieldError } from './propertyFields';
import type { PropertyKind } from './commands';
import './forms.css';

export type Prompt = {
  kind: PropertyKind | 'title';
  label: string;
  required: boolean;
  options: string[];
};
export type Prompts = { title: string; description: string; questions: Prompt[] };
type Answer = string | boolean | number[] | null;
type Request = { path: string; sessionId: string; version: string; expire: () => void };
function useLabel() {
  const en = useTranslation().i18n.language === 'en';
  return (ko: string, english: string) => (en ? english : ko);
}

type GuestRequest = { version: string; send: (body: string) => Promise<void> };
export function Responses({ form, request }: { form: Prompts; request?: Request | GuestRequest }) {
  const l = useLabel();
  const [busy, setBusy] = useState(false);
  const [error, fail] = useState('');
  const [finished, finish] = useState<'done' | 'denied' | 'stale'>();
  const [requestId] = useState(() => crypto.randomUUID());
  const sending = useRef(false);
  if (finished === 'done')
    return (
      <section className="member-form received" role="status">
        <CheckCircle2 size={38} aria-hidden />
        <h2>{l('응답을 제출했습니다.', 'Response submitted.')}</h2>
      </section>
    );
  if (finished)
    return (
      <Feedback
        text={
          finished === 'denied'
            ? l('현재 응답할 수 없는 폼입니다.', 'This form is unavailable.')
            : l('폼이 변경되었습니다. 다시 열어 주세요.', 'This form changed. Please reopen it.')
        }
      />
    );

  async function submit(element: HTMLFormElement) {
    if (!request || sending.current) return;
    const data = new FormData(element);
    const answers: Answer[] = [];
    for (const [index, q] of form.questions.entries()) {
      const name = String(index);
      const input = String(data.get(name) ?? '').trim();
      const message =
        q.required && !input
          ? l('필수 질문에 답해 주세요.', 'An answer is required.')
          : input && q.kind !== 'title'
            ? fieldError(q.kind, input, l)
            : '';
      if (message) {
        fail(q.label + ' · ' + message);
        element.querySelector<HTMLElement>('[name="' + name + '"]')?.focus();
        return;
      }
      answers.push(
        q.kind === 'checkbox'
          ? data.has(name)
          : !input
            ? null
            : q.options.length
              ? data.getAll(name).map(Number)
              : input,
      );
    }
    fail('');
    sending.current = true;
    setBusy(true);
    try {
      const body = JSON.stringify({ version: request.version, requestId, answers });
      if ('send' in request) await request.send(body);
      else
        await change(request.sessionId, request.path, {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body,
        });
      finish('done');
    } catch (e) {
      if (e instanceof ApiError && e.status === 429)
        fail(l('잠시 후 다시 제출해 주세요.', 'Please wait a minute and try again.'));
      else if (e instanceof ApiError && e.status === 413)
        fail(
          l(
            '응답이 너무 깁니다. 내용을 줄여 주세요.',
            'Response too long. Please shorten your answers.',
          ),
        );
      else if (
        'expire' in request &&
        e instanceof ApiError &&
        (e.status === 401 || e.code === 'SESSION_CHANGED')
      )
        request.expire();
      else if (e instanceof ApiError && [403, 404, 409].includes(e.status))
        finish(e.status === 409 ? 'stale' : 'denied');
      else
        fail(
          l(
            '제출하지 못했습니다. 입력 내용을 확인하고 다시 시도해 주세요.',
            'Could not submit. Check your answers and retry.',
          ),
        );
    } finally {
      sending.current = false;
      setBusy(false);
    }
  }

  return (
    <form
      className="member-form"
      onSubmit={(event) => {
        event.preventDefault();
        void submit(event.currentTarget);
      }}
    >
      <div>
        <strong className="form-audience">
          {request && 'send' in request
            ? l('비회원 응답', 'Guest response')
            : l('회원 전용', 'Members only')}
        </strong>
        <h2>{form.title}</h2>
        <p>{form.description}</p>
        <small>{l('* 표시는 필수 질문입니다.', '* Required question')}</small>
      </div>
      {form.questions.map(({ label, kind, required, options }, i) => {
        const name = String(i);
        const title = label + (required ? ' *' : '');
        if (kind === 'multiSelect')
          return (
            <fieldset key={i}>
              <legend>{title}</legend>
              {options.map((text, index) => (
                <label className="form-check" key={index}>
                  <input type="checkbox" name={name} value={index} /> {text}
                </label>
              ))}
            </fieldset>
          );
        if (kind === 'checkbox')
          return (
            <label key={i} className="form-check">
              <input type="checkbox" name={name} required={required} /> {title}
            </label>
          );
        return (
          <label key={i}>
            {title}
            {options.length ? (
              <select name={name} required={required} defaultValue="">
                <option value="">{l('선택해 주세요', 'Choose an option')}</option>
                {options.map((text, index) => (
                  <option key={index} value={index}>
                    {text}
                  </option>
                ))}
              </select>
            ) : (
              <input
                name={name}
                required={required}
                type={
                  kind === 'date' || kind === 'email' || kind === 'url'
                    ? kind
                    : kind === 'phone'
                      ? 'tel'
                      : 'text'
                }
                inputMode={kind === 'number' ? 'decimal' : undefined}
                maxLength={kind === 'title' ? 200 : kind === 'number' ? 128 : 2048}
              />
            )}
          </label>
        );
      })}
      {error && <p role="alert">{error}</p>}
      <button className="action" type="submit" disabled={!request || busy}>
        {busy ? l('제출 중…', 'Submitting…') : l('응답 제출', 'Submit response')}
      </button>
    </form>
  );
}

export default function MemberForm({
  publication,
  sessionId,
  expire,
}: Omit<Request, 'version' | 'path'> & { publication: string }) {
  const path = '/docs/forms/' + publication;
  const l = useLabel();
  const query = useQuery({
    queryKey: ['member-form', sessionId, publication],
    queryFn: ({ signal }) => get<Prompts & { version: string }>(path, signal),
    gcTime: 0,
    retry: false,
    refetchInterval: 5000,
  });
  if (query.isPending) return <Feedback text={l('폼을 여는 중…', 'Opening form…')} />;
  if (query.isError)
    return <Feedback text={l('현재 응답할 수 없는 폼입니다.', 'This form is unavailable.')} />;
  return (
    <Responses
      key={query.data.version}
      form={query.data}
      request={{ path, sessionId, expire, version: query.data.version }}
    />
  );
}

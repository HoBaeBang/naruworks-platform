import { useEffect, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { PageControls, AssigneeChoice } from './editor';

type Props = {
  view: PageControls;
  rowId: string;
  propertyId: string;
  disabled: boolean;
  selected: string;
  choose: (choice: string) => void;
};

export function AssigneePicker({ view, rowId, propertyId, disabled, selected, choose }: Props) {
  const { i18n } = useTranslation();
  const label = (ko: string, en: string) => i18n.language === 'en' ? en : ko;
  const [name, type] = useState('');
  const [results, show] = useState<AssigneeChoice[]>();
  const [busy, wait] = useState(false);
  const [failed, fail] = useState(false);
  const controller = useRef<AbortController | null>(null);
  useEffect(() => () => controller.current?.abort(), []);
  const valid = Boolean(name.trim()) && !/[@＠]/.test(name);
  async function search(self: boolean) {
    if (disabled || busy || (!self && !valid)) return;
    const current = new AbortController();
    controller.current = current;
    choose('');
    show(undefined);
    fail(false);
    wait(true);
    try {
      const items = await view.assignees(rowId, propertyId, self ? null : name.trim(), current.signal);
      if (current.signal.aborted) return;
      show(items);
      if (self && items.length === 1) choose(items[0].choice);
    } catch {
      if (!current.signal.aborted) fail(true);
    } finally {
      if (!current.signal.aborted) wait(false);
    }
  }
  return (
    <fieldset className="db-assignee" disabled={disabled || busy}>
      <label>
        {label('회원 표시 이름', 'Member display name')}
        <input autoFocus autoComplete="off" spellCheck={false} maxLength={100} value={name}
          onChange={(e) => { type(e.target.value); show(undefined); choose(''); fail(false); }}
          onKeyDown={(e) => {
            if (e.key === 'Enter' && !e.nativeEvent.isComposing) {
              e.preventDefault();
              void search(false);
            }
          }} />
      </label>
      <div className="drive-controls">
        <button className="drive-btn" type="button" onClick={() => void search(true)}>
          {label('나에게 지정', 'Assign to me')}
        </button>
        <button className="drive-btn" type="button" disabled={!valid} onClick={() => void search(false)}>
          {label('담당자 찾기', 'Find assignee')}
        </button>
      </div>
      <p>{label('표시 이름 전체로 찾습니다. 이름이 같으면 뒤의 코드를 확인하세요. 공유 권한은 바뀌지 않습니다.',
        'Search by exact display name. Check the code for matching names. Sharing permissions stay the same.')}</p>
      {busy && <p role="status">{label('찾는 중', 'Searching')}</p>}
      {failed && <p role="alert">{label('권한을 확인하고 다시 시도해 주세요.', 'Check permissions and try again.')}</p>}
      {results?.length === 0 && <p role="status">{label('지정할 수 있는 회원이 없습니다.', 'No eligible member found.')}</p>}
      {results?.map((item) => (
        <label className="db-person" key={item.choice}>
          <input type="radio" name="assignee" checked={selected === item.choice} onChange={() => choose(item.choice)} />
          {item.label}
        </label>
      ))}
    </fieldset>
  );
}

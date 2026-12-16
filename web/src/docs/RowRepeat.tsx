import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Repeat2 } from 'lucide-react';
import type { DatabaseChange, RowRepeat, RowTemplate } from './commands';

function useLabels() {
  const en = useTranslation().i18n.language === 'en';
  const label = (ko: string, english: string) => en ? english : ko;
  return {
    label,
    periods: { daily: label('매일', 'Daily'), weekly: label('매주', 'Weekly'), monthly: label('매월', 'Monthly') },
    weekdays: en ? ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday']
      : ['월요일', '화요일', '수요일', '목요일', '금요일', '토요일', '일요일'],
    states: { active: label('실행 중', 'Active'), paused: label('일시 정지됨', 'Paused'), failed: label('실행 실패', 'Failed') },
  };
}

function clock(minute: number) {
  return [Math.floor(minute / 60), minute % 60].map(n => String(n).padStart(2, '0')).join(':');
}

export function RepeatSummary({ repeat, show }: { repeat?: RowRepeat; show?: () => void }) {
  const { label, periods, weekdays, states } = useLabels();
  return <div className="row-repeat">
    {repeat && <>
      <strong><Repeat2 size={16} aria-hidden />{periods[repeat.frequency]}
        {repeat.frequency === 'weekly' && ' ' + weekdays[repeat.day - 1]}
        {repeat.frequency === 'monthly' && ' ' + label(repeat.day + '일', 'day ' + repeat.day)}
        {' ' + clock(repeat.minute)} KST</strong>
      <span>{states[repeat.state]}</span>
      {repeat.nextAt && <p>{repeat.failure ? label('실패한 회차', 'Failed occurrence') : label('다음 실행', 'Next run')} · {repeat.nextAt}</p>}
      {repeat.lastAt && <p>{label('최근 생성', 'Last created')} · {repeat.lastAt}</p>}
      {repeat.failure && <p role="alert">{repeat.failure === 'save'
        ? label('행을 저장하지 못했습니다. 다시 시도해 주세요.', 'Could not save the row. Try again.')
        : label('등록자의 권한과 원본·템플릿 상태를 확인한 뒤 다시 시도하세요.',
          'Check the scheduler’s permissions, source and template before retrying.')}</p>}
    </>}
    {show && <button type="button" className="drive-btn" onClick={show}>
      <Repeat2 size={16} aria-hidden />{label('반복 예약', 'Schedule repeat')}</button>}
  </div>;
}

type Props = {
  template: RowTemplate; owner: boolean; blocked: boolean; error: boolean;
  submit: (change: DatabaseChange) => void; back: () => void;
};

export function RepeatEditor({ template, owner, blocked, submit, error, back }: Props) {
  const { label, periods, weekdays } = useLabels();
  const { repeat, id: templateId } = template;
  const [frequency, set] = useState<RowRepeat['frequency']>(repeat?.frequency ?? 'daily');
  const [day, choose] = useState(repeat?.day ?? 0);
  const [time, at] = useState(clock(repeat?.minute ?? 540));
  const [removing, remove] = useState(false);
  const manage = !repeat || repeat.mine || owner;
  const transition = (value: 'pause' | 'resume' | 'retry' | 'remove') =>
    submit({ action: 'changeRowRepeat', templateId, transition: value });
  const [hours, minutes] = time.split(':').map(Number);
  const minute = hours * 60 + minutes;
  const unchanged = repeat?.state === 'active' && repeat.mine &&
    repeat.frequency === frequency && repeat.day === day && repeat.minute === minute;
  function save() {
    if (blocked || !manage) return;
    if (removing) transition('remove');
    else if (Number.isInteger(minute) && !unchanged) submit({ action: 'setRowRepeat', frequency, minute, day, templateId });
  }
  return <form className="page-form db-form row-templates" onSubmit={e => { e.preventDefault(); save(); }}>
    <strong>{template.name}</strong>
    {repeat && <RepeatSummary repeat={repeat} />}
    {!manage && <p>{label('등록자와 문서 소유자만 예약을 변경할 수 있습니다.',
      'Only the scheduler and document owner can change this schedule.')}</p>}
    {removing ? <p>{label('반복 예약을 해제할까요? 템플릿과 기존 행은 유지됩니다.',
      'Remove this schedule? The template and existing rows will stay.')}</p> : manage && <>
      {repeat && <div className="drive-controls">
        <button type="button" className="drive-btn" disabled={blocked} onClick={() => remove(true)}>
          {label('예약 해제', 'Remove schedule')}</button>
        {repeat.state === 'active' && <button type="button" className="drive-btn" disabled={blocked} onClick={() => transition('pause')}>
          {label('일시 정지', 'Pause')}</button>}
        {repeat.state === 'paused' && <button type="button" className="drive-btn" disabled={blocked} onClick={() => transition('resume')}>
          {label('예약 재개', 'Resume')}</button>}
        {repeat.state === 'failed' && <button type="button" className="drive-btn" disabled={blocked} onClick={() => transition('retry')}>
          {label('다시 시도', 'Retry')}</button>}
      </div>}
      <label>{label('반복 주기', 'Frequency')}
        <select value={frequency} disabled={blocked} onChange={e => {
          set(e.target.value as RowRepeat['frequency']);
          choose(e.target.value === 'daily' ? 0 : 1);
        }}>
          {Object.entries(periods).map(([value, text]) => <option value={value} key={value}>{text}</option>)}
        </select></label>
      {frequency !== 'daily' && <label>{frequency === 'weekly' ? label('요일', 'Weekday') : label('매월 실행일', 'Day of month')}
        <select value={day} disabled={blocked} onChange={e => choose(Number(e.target.value))}>
          {(frequency === 'weekly' ? weekdays : Array.from({ length: 31 }, (_, i) => label(i + 1 + '일', String(i + 1))))
            .map((text, i) => <option key={i} value={i + 1}>{text}</option>)}
        </select></label>}
      <label>{label('실행 시각 · 한국 시간', 'Run time · KST')}
        <input type="time" value={time} disabled={blocked} required onChange={e => at(e.target.value)} /></label>
      {frequency === 'monthly' && day > 28 && <p>{label('지정한 날짜가 없는 달은 말일에 실행합니다.',
        'In shorter months, the last day is used.')}</p>}
      <p>{label('탭을 닫아도 실행됩니다. 여러 회차를 놓치면 한 행만 생성합니다.',
        'Runs even with the tab closed. Missed runs create one row in total.')}</p>
      <p>{label('저장·재개하면 내 권한으로 다음 회차부터 실행합니다.',
        'Saving or resuming schedules future runs under your permissions.')}</p>
      {repeat?.failure && <p>{label('다시 시도하면 기존 등록자의 권한으로 실패한 회차를 곧 실행합니다.',
        'Retry queues the failed run with the original scheduler’s permissions.')}</p>}
    </>}
    {error && <p role="alert">{label('예약 상태와 권한을 확인해 주세요.', 'Check schedule status and permissions.')}</p>}
    <div className="drive-controls">
      <button type="button" className="drive-btn" onClick={removing ? () => remove(false) : back}>
        {removing ? label('취소', 'Cancel') : label('돌아가기', 'Back')}</button>
      {manage && <button className="drive-btn primary" disabled={blocked || (!removing && (unchanged || !time))}>
        {removing ? label('해제 확인', 'Confirm removal') : label('예약 저장', 'Save schedule')}</button>}
    </div>
  </form>;
}

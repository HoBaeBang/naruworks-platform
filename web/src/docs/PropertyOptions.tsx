import { ArrowUp, Plus, X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { stageNames, type OptionDraft, type Stage } from './commands';
import type { Property } from './editor';

function useLabels() {
  const { i18n } = useTranslation();
  const label = (ko: string, en: string) => i18n.language === 'en' ? en : ko;
  const stages = stageNames[i18n.language === 'en' ? 'en' : 'ko'];
  return { label, stages };
}

export function OptionEditor({ items, status, disabled, update }: {
  items: OptionDraft[];
  status: boolean;
  disabled: boolean;
  update: (next: OptionDraft[]) => void;
}) {
  const { label, stages } = useLabels();
  function replace(index: number, changes: Partial<OptionDraft>) {
    update(items.map((o, i) => i === index ? { ...o, ...changes } : o));
  }
  return (
    <fieldset className="db-options" disabled={disabled}>
      <legend>{label('선택지', 'Options')}</legend>
      {items.map((o, i) => (
        <div className="db-option" key={o.id ?? i}>
          <input
            aria-label={label('선택지 이름 ', 'Option name ') + (i + 1)}
            placeholder={label('선택지 이름', 'Option name')}
            value={o.name}
            maxLength={80}
            required
            onChange={(e) => replace(i, { name: e.target.value })}
          />
          {status && (
            <select
              aria-label={label('진행 단계 ', 'Stage ') + (i + 1)}
              value={o.stage}
              onChange={(e) => replace(i, { stage: e.target.value as Stage })}
            >
              {Object.entries(stages).map(([value, text]) => (
                <option key={value} value={value}>{text}</option>
              ))}
            </select>
          )}
          <button type="button" className="drive-btn"
            aria-label={label('선택지 위로 ', 'Move up ') + (i + 1)}
            disabled={!i}
            onClick={() => {
              const next = [...items];
              [next[i - 1],next[i]] = [next[i],next[i - 1]];
              update(next);
            }}>
            <ArrowUp size={16} aria-hidden />
          </button>
          <button type="button" className="drive-btn"
            aria-label={label('선택지 삭제 ', 'Remove option ') + (i + 1)}
            onClick={() => update(items.filter((_, j) => j !== i))}>
            <X size={16} aria-hidden />
          </button>
        </div>
      ))}
      <button
        className="drive-btn"
        type="button"
        onClick={() => update([...items, status ? { name: '', stage: 'todo' } : { name: '' }])}
      >
        <Plus size={15} aria-hidden />{label('선택지 추가', 'Add option')}
      </button>
    </fieldset>
  );
}

export function OptionPicker({ property, selected, disabled, update }: {
  property: Property;
  selected: string[];
  disabled: boolean;
  update: (next: string[]) => void;
}) {
  const { label, stages } = useLabels();
  const multi = property.kind === 'multiSelect';
  const items = property.options ?? [];
  return (
    <fieldset className="db-options" disabled={disabled}>
      <legend>{property.name}</legend>
      {!items.length && <p>{label('등록된 선택지가 없습니다.', 'No options available.')}</p>}
      {items.map((o) => (
        <label key={o.id}>
          <input
            type={multi ? 'checkbox' : 'radio'}
            name="option"
            checked={selected.includes(o.id)}
            onChange={(e) => update(!multi ? [o.id] : e.target.checked
              ? [...selected, o.id] : selected.filter((id) => id !== o.id))}
          />
          {o.name}
          {o.stage && <span className="db-tag" data-stage={o.stage}>{stages[o.stage]}</span>}
        </label>
      ))}
    </fieldset>
  );
}

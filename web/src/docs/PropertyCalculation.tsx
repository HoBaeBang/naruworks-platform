import { useTranslation } from 'react-i18next';
import type { Property } from './editor';

type Label = (ko: string, en: string) => string;
export type Calculation = { expression: string; inputIds: string[] };

const aggregates = {
  count: ['연결된 행 개수', 'Count rows'], sum: ['합계', 'Sum'], average: ['평균', 'Average'],
  min: ['최소', 'Minimum'], max: ['최대', 'Maximum'],
} as const;

export function CalculationCell({ value }: { value?: string }) {
  const { i18n } = useTranslation();
  const label: Label = (ko, en) => i18n.language === 'en' ? en : ko;
  const errors: Record<string, string> = {
    '#REF!': label('참조 삭제됨', 'Missing reference'),
    '#DIV/0!': label('0으로 나눌 수 없음', 'Division by zero'),
    '#CYCLE!': label('순환 참조', 'Circular reference'),
    '#DEPTH!': label('참조 깊이 초과', 'Too many dependencies'),
    '#RANGE!': label('계산 범위 초과', 'Number out of range'),
  };
  if (!value) return <div className="db-empty">{label('비어 있음', 'Empty')}</div>;
  const error = errors[value];
  return <div className={error ? 'db-calculation-error' : 'db-calculation-value'}>{error ?? value}</div>;
}

export function CalculationEditor({ properties, rollup, draft, disabled, update }: {
  properties: Property[]; rollup: boolean; draft: Calculation; disabled: boolean; update: (draft: Calculation) => void;
}) {
  const { i18n } = useTranslation();
  const label: Label = (ko, en) => i18n.language === 'en' ? en : ko;
  const { expression, inputIds } = draft;
  const relations = properties.filter(p => p.kind === 'relation' && p.canRollup);
  const numeric = properties.filter(p => ['number', 'autoNumber', 'formula', 'rollup'].includes(p.kind));
  const fields = relations.find(p => p.id === inputIds[0])?.options ?? [];
  const select = (title: string, index: number, choices: { id: string; name: string }[]) => {
    const current = inputIds[index];
    const missing = current && !choices.some(c => c.id === current);
    return (
      <label key={index}>
        {title}
        <select required disabled={disabled} value={missing ? '' : current ?? ''} onChange={e => {
          const ids = [...inputIds];
          ids[index] = e.target.value;
          if (rollup && index === 0) ids.length = 1;
          update({ expression, inputIds: ids });
        }}>
          <option value="">{missing ? label('참조를 다시 선택하세요', 'Select another reference') : label('속성 선택', 'Select property')}</option>
          {choices.map(p => (
            <option key={p.id} value={p.id} disabled={p.id !== current && inputIds.includes(p.id)}>{p.name}</option>
          ))}
        </select>
      </label>
    );
  };
  return (
    <>
      {rollup ? (
        <>
          {select(label('관계 속성', 'Relation'), 0, relations)}
          {!relations.length && <small>{label('먼저 다른 표와 양방향 관계를 만들어 주세요.', 'Create a two-way relation to another table first.')}</small>}
          <label>
            {label('집계 방식', 'Aggregate')}
            <select disabled={disabled} value={expression} onChange={e => update({
              expression: e.target.value, inputIds: inputIds.slice(0, e.target.value === 'count' ? 1 : 2),
            })}>
              {Object.entries(aggregates).map(([op, [ko, en]]) => <option key={op} value={op}>{label(ko, en)}</option>)}
            </select>
          </label>
          {expression !== 'count' && select(label('상대 표의 숫자 속성', 'Numeric property on related table'), 1, fields)}
          <small>{label(
            '예를 들어 프로젝트에 연결한 업무의 비용을 합산할 수 있습니다. 개수는 연결된 행을 셉니다. 나머지는 빈 값을 건너뛰며 숫자가 없으면 합계는 0, 평균·최소·최대는 빈 값입니다.',
            'For example, sum the costs of linked tasks. Count includes every linked row. Other aggregates skip blanks. With no numbers, the sum is 0 and average, minimum and maximum are empty.',
          )}</small>
        </>
      ) : (
        <>
          {inputIds.map((_, index) => select(label('참조 속성 $', 'Reference $') + (index + 1), index, numeric))}
          <div className="drive-controls">
            <button type="button" className="drive-btn" disabled={disabled || inputIds.length >= Math.min(16, numeric.length)}
              onClick={() => update({ expression, inputIds: [...inputIds, ''] })}>
              {label('참조 추가', 'Add reference')}
            </button>
            {!!inputIds.length && <button type="button" className="drive-btn" disabled={disabled}
              onClick={() => update({ expression, inputIds: inputIds.slice(0, -1) })}>
              {label('마지막 참조 제거', 'Remove last reference')}
            </button>}
          </div>
          <label>
            {label('계산식', 'Expression')}
            <input required disabled={disabled} spellCheck={false} autoComplete="off" maxLength={512}
              value={expression} placeholder="($1 + $2) * 1.1" onChange={e => update({ expression: e.target.value, inputIds })} />
          </label>
          <small>{label(
            '단가와 수량을 차례로 참조하면 $1 * $2로 금액을 구합니다. 숫자와 + - * / 및 괄호를 사용하세요. 선택한 참조는 모두 식에 넣으세요. 값이 비면 결과도 비어 있습니다.',
            'Choose unit price and quantity, then enter $1 * $2. Use numbers, + - * / and parentheses. Include every selected reference. A blank input gives a blank result.',
          )}</small>
        </>
      )}
      <small>{label(
        '정수부 최대 128자리입니다. 입력과 연산 결과는 소수 12자리까지 반올림합니다. 정확히 절반이면 0에서 먼 쪽을 택합니다.',
        'Up to 128 integer digits. Inputs and operations round to 12 decimal places, with ties away from zero.',
      )}</small>
    </>
  );
}

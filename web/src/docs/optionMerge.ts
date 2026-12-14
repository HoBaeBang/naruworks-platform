import type { OptionDraft } from './commands';

type Saved = OptionDraft & { id: string };
type Definition<T> = { name: string; options: T[] };

// 양쪽에서 서로 다른 항목을 수정했다면 두 변경을 모두 유지한다.
// 같은 값, 삭제 또는 순서가 충돌할 때만 사용자에게 어느 쪽을 적용할지 묻는다.
export function mergeDefinition(
  original: Definition<Saved>,
  local: Definition<OptionDraft>,
  latest: Definition<Saved>,
  preferLocal: boolean,
) {
  let conflict = false;
  function field<T>(base: T, mine: T, remote: T) {
    if (mine === base) return remote;
    if (base === remote || mine === remote) return mine;
    conflict = true;
    return preferLocal ? mine : remote;
  }
  const name = field(original.name, local.name, latest.name);
  const before = new Map(original.options.map((o) => [o.id, o]));
  const mine = new Map(local.options.map((o) => [o.id, o]));
  const remote = new Map(latest.options.map((o) => [o.id, o]));
  const kept = new Map<string, OptionDraft>();
  for (const [id, base] of before) {
    const a = mine.get(id);
    const b = remote.get(id);
    if (a && b) {
      kept.set(id, {
        id,
        name: field(base.name, a.name, b.name),
        stage: field(base.stage, a.stage, b.stage),
      });
    } else {
      const remaining = a ?? b;
      if (!remaining || (remaining.name === base.name && remaining.stage === base.stage)) continue;
      conflict = true;
      // 서버에서 삭제된 ID를 재사용할 수 없다. 사용자 선택 시 새 항목으로 추가한다.
      if (preferLocal && a) kept.set(id, { name: a.name, stage: a.stage });
      if (!preferLocal && b) kept.set(id, b);
    }
  }
  const order = (items: OptionDraft[]) =>
    items.filter((o) => o.id && mine.has(o.id) && remote.has(o.id)).map((o) => o.id).join(',');
  const localOrder = order(local.options);
  const remoteOrder = order(latest.options);
  const chosen = field(order(original.options), localOrder, remoteOrder);
  const useLocal = chosen !== remoteOrder;
  const primary = useLocal ? local.options : latest.options;
  const secondary = useLocal ? latest.options : local.options;
  const options: OptionDraft[] = [];
  for (const o of primary) {
    if (!o.id || !before.has(o.id)) options.push(o);
    else if (kept.has(o.id)) options.push(kept.get(o.id)!);
  }
  // 반대편에서 추가된 항목은 다음 공통 항목 바로 앞에 끼워 넣는다.
  let at = options.length;
  for (const o of [...secondary].reverse()) {
    if (o.id && kept.has(o.id)) {
      const item = kept.get(o.id)!;
      if (options.includes(item)) at = options.indexOf(item);
      else options.splice(at, 0, item);
    } else if (!o.id || !before.has(o.id)) options.splice(at, 0, o);
  }
  return { name, options, conflict };
}

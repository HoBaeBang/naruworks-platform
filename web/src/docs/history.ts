export type HistoryAction = 'undo' | 'redo';
export type HistoryTarget = { blockId: string; seq: number };
export type HistoryControls = {
  superseded?: 'history' | 'block';
  undo: boolean;
  redo: boolean;
  run: (action: HistoryAction) => void;
};

// 제목 입력과 브라우저 기본 단축키는 본문 편집기 바깥에서 그대로 유지한다.
export function bindHistory(editor: HTMLElement, run: HistoryControls['run'], signal: AbortSignal) {
  editor.addEventListener(
    'keydown',
    (event) => {
      if (
        event.target instanceof HTMLInputElement ||
        event.isComposing ||
        event.keyCode === 229 ||
        event.altKey ||
        !(event.ctrlKey || event.metaKey)
      )
        return;
      const key = event.key.toLowerCase();
      const z = key === 'z' || event.code === 'KeyZ';
      const y = key === 'y' || event.code === 'KeyY';
      if (!z && !y) return;
      event.preventDefault();
      event.stopPropagation();
      run(y || event.shiftKey ? 'redo' : 'undo');
    },
    { capture: true, signal },
  );
  editor.addEventListener(
    'beforeinput',
    (event) => {
      if (
        event.target instanceof HTMLInputElement ||
        event.isComposing ||
        !['historyUndo', 'historyRedo'].includes(event.inputType)
      )
        return;
      event.preventDefault();
      event.stopPropagation();
      run(event.inputType === 'historyUndo' ? 'undo' : 'redo');
    },
    { capture: true, signal },
  );
}

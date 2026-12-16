import type { Step } from './advice';

// Pasted strings are text only. No remote requests, HTML interpolation or generated shell commands.
export function add<K extends keyof HTMLElementTagNameMap>(
  parent: HTMLElement,
  tag: K,
  value: string,
  style = '',
) {
  const child = document.createElement(tag);
  child.textContent = value;
  child.className = style;
  parent.append(child);
  return child;
}
export function instructions(parent: HTMLElement, step: Step, sample: boolean) {
  const body = add(parent, 'div', '', 'instructions');
  add(body, 'p', step.text);
  if (!step.command || sample) return;
  const line = add(body, 'div', '', 'command row');
  const code = add(line, 'code', step.command);
  const action = add(line, 'button', 'Copy', 'pill');
  action.type = 'button';
  action.setAttribute('aria-live', 'polite');
  action.onclick = async () => {
    try {
      await navigator.clipboard.writeText(code.textContent!);
      action.textContent = 'Copied ✓';
    } catch {
      window.getSelection()?.selectAllChildren(code);
      action.textContent = '⌘C / Ctrl+C';
    }
    setTimeout(() => (action.textContent = 'Copy'), 2000);
  };
}

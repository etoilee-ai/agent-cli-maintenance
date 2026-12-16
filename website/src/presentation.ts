import { t } from './locale.ts';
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
export function instructions(
  parent: HTMLElement,
  step: Step,
  sample: boolean,
  copyLabel = t('Copy', '复制'),
) {
  const body = add(parent, 'div', '', 'instructions');
  if (step.text) add(body, 'p', step.text);
  if (!step.command || sample) return;
  const line = add(body, 'div', '', 'command row');
  const code = add(line, 'code', step.command);
  const action = add(line, 'button', copyLabel, 'pill');
  if (copyLabel !== t('Copy', '复制')) line.classList.add('copy-next');
  action.type = 'button';
  action.setAttribute('aria-live', 'polite');
  action.onclick = async () => {
    try {
      await navigator.clipboard.writeText(code.textContent!);
      action.textContent = t('Copied ✓', '已复制 ✓');
    } catch {
      window.getSelection()?.selectAllChildren(code);
      action.textContent = '⌘C / Ctrl+C';
    }
    setTimeout(() => (action.textContent = copyLabel), 2000);
  };
}

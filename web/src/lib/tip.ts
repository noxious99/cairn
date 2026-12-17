// Quick tooltips for icon buttons: the label plus its shortcut, shown on hover
// or keyboard focus. Also gives the button its accessible name.
//
//   <button use:tip={{ label: 'Archive', key: KEYS.archive }}><Icon name="archive" /></button>

import { keyLabel } from './shortcuts';

type Tip = { label: string; key?: string };

let bubble: HTMLDivElement | null = null;
let showTimer: ReturnType<typeof setTimeout> | undefined;

function el(): HTMLDivElement {
  if (!bubble) {
    bubble = document.createElement('div');
    bubble.className = 'tip';
    bubble.setAttribute('role', 'tooltip');
    document.body.append(bubble);
  }
  return bubble;
}

function show(target: HTMLElement, t: Tip) {
  const b = el();
  b.replaceChildren(t.label);
  if (t.key) {
    const k = document.createElement('kbd');
    k.textContent = keyLabel(t.key);
    b.append(k);
  }
  b.style.visibility = 'hidden';
  b.classList.add('on');
  const r = target.getBoundingClientRect();
  const w = b.offsetWidth;
  const h = b.offsetHeight;
  const below = r.bottom + 6 + h < innerHeight;
  b.style.left = `${Math.max(6, Math.min(innerWidth - w - 6, r.left + r.width / 2 - w / 2))}px`;
  b.style.top = `${below ? r.bottom + 6 : r.top - h - 6}px`;
  b.style.visibility = '';
}

function hide() {
  clearTimeout(showTimer);
  bubble?.classList.remove('on');
}

export function tip(node: HTMLElement, initial: Tip) {
  let t = initial;
  const label = () => node.setAttribute('aria-label', t.key ? `${t.label} (${keyLabel(t.key)})` : t.label);
  label();
  const enter = (e: PointerEvent | FocusEvent) => {
    if (e instanceof PointerEvent && e.pointerType === 'touch') return;
    if (e instanceof FocusEvent && !node.matches(':focus-visible')) return;
    clearTimeout(showTimer);
    showTimer = setTimeout(() => show(node, t), bubble?.classList.contains('on') ? 0 : 350);
  };
  node.addEventListener('pointerenter', enter);
  node.addEventListener('focus', enter);
  node.addEventListener('pointerleave', hide);
  node.addEventListener('blur', hide);
  node.addEventListener('click', hide);
  return {
    update(next: Tip) {
      t = next;
      label();
    },
    destroy() {
      hide();
      node.removeEventListener('pointerenter', enter);
      node.removeEventListener('focus', enter);
      node.removeEventListener('pointerleave', hide);
      node.removeEventListener('blur', hide);
      node.removeEventListener('click', hide);
    },
  };
}

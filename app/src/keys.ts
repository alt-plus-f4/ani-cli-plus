// Keyboard shortcuts: one listener for the whole window, and a stack of layers on top of it. The screen you are on
// is the top layer, so its keys win; App's global keys sit underneath. A handler that returns false passes the key on.
import { useEffect, useRef } from "react";

export type Handler = (e: KeyboardEvent) => void | boolean;
type Layer = { map: { current: Record<string, Handler> }; modal: boolean };

export const isMac = typeof navigator !== "undefined" && /Mac/i.test(navigator.userAgent);
const layers: Layer[] = [];

/** "mod+k", "shift+arrowdown", "?", "space": mod is ⌘ on macOS and Ctrl elsewhere. */
export function comboOf(e: KeyboardEvent): string {
  let key = e.key.toLowerCase();
  if (key === " ") key = "space";
  if (key === "esc") key = "escape";
  const parts: string[] = [];
  if (isMac ? e.metaKey : e.ctrlKey) parts.push("mod");
  if (e.altKey) parts.push("alt");
  // shift only counts for named keys; for symbols it is already in the character ("?" not "shift+/")
  if (e.shiftKey && key.length > 1) parts.push("shift");
  parts.push(key);
  return parts.join("+");
}

function isTyping(t: EventTarget | null) {
  const el = t as HTMLElement | null;
  return !!el && (el.isContentEditable || /^(input|textarea|select)$/i.test(el.tagName));
}
function isControl(t: EventTarget | null) {
  const el = t as HTMLElement | null;
  return !!el?.closest?.("button, a, input, select, textarea, [role=option], [role=tab]");
}

function dispatch(e: KeyboardEvent) {
  if (e.defaultPrevented || e.isComposing) return;
  const combo = comboOf(e);
  const typing = isTyping(e.target);
  const modal = !!document.querySelector('[aria-modal="true"]');
  for (let i = layers.length - 1; i >= 0; i--) {
    const layer = layers[i];
    if (modal && !layer.modal) continue;
    const h = layer.map.current[combo];
    if (!h) continue;
    // while typing, only ⌘/Ctrl combos and Escape reach shortcuts
    if (typing && !combo.startsWith("mod+") && combo !== "escape") continue;
    // Enter and Space on a focused control press that control, as usual
    if ((combo === "enter" || combo === "space") && isControl(e.target)) continue;
    if (h(e) === false) continue;
    e.preventDefault();
    return;
  }
}
if (typeof window !== "undefined") window.addEventListener("keydown", dispatch);

/** Adds a layer of shortcuts while the component is mounted. `modal`: still active while a dialog is open. */
export function useKeys(map: Record<string, Handler>, modal = false) {
  const ref = useRef(map);
  ref.current = map;
  useEffect(() => {
    const layer = { map: ref, modal };
    layers.push(layer);
    return () => {
      const i = layers.indexOf(layer);
      if (i >= 0) layers.splice(i, 1);
    };
  }, [modal]);
}

// ---------------------------------------------------------------- arrow keys between cards and episode tiles
export function inGrid() {
  return !!(document.activeElement as HTMLElement | null)?.closest?.("[data-grid]");
}

/** Moves focus to the next card in a grid, by where cards are drawn (so it follows the wrapping layout). */
export function moveInGrid(dir: "left" | "right" | "up" | "down"): boolean {
  const cur = (document.activeElement as HTMLElement | null)?.closest<HTMLElement>("[data-cell]");
  const grid = cur?.closest<HTMLElement>("[data-grid]");
  if (!cur || !grid) return false;
  const cells = [...grid.querySelectorAll<HTMLElement>("[data-cell]")];
  const i = cells.indexOf(cur);
  let next: HTMLElement | undefined;
  if (dir === "left") next = cells[i - 1];
  else if (dir === "right") next = cells[i + 1];
  else {
    const r = cur.getBoundingClientRect();
    const cx = r.left + r.width / 2;
    const rows = cells.filter((c) => {
      const t = c.getBoundingClientRect().top;
      return dir === "down" ? t > r.top + 4 : t < r.top - 4;
    });
    if (rows.length) {
      const tops = rows.map((c) => c.getBoundingClientRect().top);
      const rowTop = dir === "down" ? Math.min(...tops) : Math.max(...tops);
      const row = rows.filter((c) => Math.abs(c.getBoundingClientRect().top - rowTop) < 4);
      next = row.reduce((a, b) => {
        const da = Math.abs(a.getBoundingClientRect().left + a.offsetWidth / 2 - cx);
        const db = Math.abs(b.getBoundingClientRect().left + b.offsetWidth / 2 - cx);
        return db < da ? b : a;
      });
    }
  }
  if (!next) return dir === "up" || dir === "down" ? leaveGrid(grid, dir) : true;
  focusCell(next);
  return true;
}

/** Past the top or bottom row: go on to the grid above or below, if there is one. */
function leaveGrid(grid: HTMLElement, dir: "up" | "down"): boolean {
  const grids = [...document.querySelectorAll<HTMLElement>("[data-grid]")];
  const other = grids[grids.indexOf(grid) + (dir === "down" ? 1 : -1)];
  const cells = other ? [...other.querySelectorAll<HTMLElement>("[data-cell]")] : [];
  const target = dir === "down" ? cells[0] : cells[cells.length - 1];
  if (target) focusCell(target);
  return true;
}

/** Nothing focused yet: start at the first card on the screen. */
export function focusFirstCell(): boolean {
  const first = document.querySelector<HTMLElement>("[data-grid] [data-cell]");
  if (!first) return false;
  focusCell(first);
  return true;
}

function focusCell(el: HTMLElement) {
  el.focus({ preventScroll: true });
  el.scrollIntoView({ block: "nearest", behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth" });
}

/** How a combo is written on screen: "mod+1" → "⌘1" on macOS, "Ctrl 1" elsewhere. */
export function label(combo: string): string {
  const names: Record<string, string> = {
    mod: isMac ? "⌘" : "Ctrl",
    shift: isMac ? "⇧" : "Shift",
    alt: isMac ? "⌥" : "Alt",
    escape: "Esc",
    enter: "↵",
    space: "Space",
    arrowleft: "←",
    arrowright: "→",
    arrowup: "↑",
    arrowdown: "↓",
  };
  const parts = combo.split("+").map((p) => names[p] ?? (p.length > 1 ? p[0].toUpperCase() + p.slice(1) : p.toUpperCase()));
  return isMac ? parts.join("") : parts.join(" ");
}

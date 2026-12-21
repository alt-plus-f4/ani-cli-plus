// System-wide hotkeys, the same keys the Raycast commands had: from any app they open the floating search
// palette (its own small window) in search, Continue watching or My List mode. The main app stays closed.
import { useEffect } from "react";
import { register, unregisterAll } from "@tauri-apps/plugin-global-shortcut";
import { loadSettings, type HotkeyAction } from "./api";
import { isMac } from "./keys";

export const HOTKEY_ACTIONS: { action: HotkeyAction; label: string }[] = [
  { action: "search", label: "Search" },
  { action: "continue", label: "Continue watching" },
  { action: "list", label: "My MAL list" },
];

/**
 * Registers the hotkeys from Settings (in the palette window, which is always loaded) and again whenever
 * Settings change them: localStorage is shared, so the main window's changes arrive as a "storage" event.
 */
export function useGlobalHotkeys(onAction: (action: HotkeyAction) => void, onError: (message: string) => void) {
  useEffect(() => {
    let current = "";
    const apply = async () => {
      const keys = loadSettings().hotkeys;
      const sig = JSON.stringify(keys);
      if (sig === current) return;
      current = sig;
      await unregisterAll().catch(() => {});
      for (const { action, label } of HOTKEY_ACTIONS) {
        const hk = keys[action]?.trim();
        if (!hk) continue;
        try {
          await register(hk, (e) => {
            if (e.state === "Pressed") onAction(action);
          });
        } catch {
          onError(`${hotkeyLabel(hk)} (${label}) is taken by another app. Remove it there, or pick another key in Settings.`);
        }
      }
    };
    void apply();
    window.addEventListener("ani:settings", apply);
    window.addEventListener("storage", apply);
    return () => {
      window.removeEventListener("ani:settings", apply);
      window.removeEventListener("storage", apply);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
}

/** A pressed key combo as a Tauri accelerator, or null while only modifiers are down. */
export function acceleratorOf(e: KeyboardEvent): string | null {
  const code = e.code;
  let key: string | null = null;
  if (/^Key[A-Z]$/.test(code)) key = code.slice(3);
  else if (/^Digit\d$/.test(code)) key = code.slice(5);
  else if (/^F\d{1,2}$/.test(code)) key = code;
  else if (code === "Space") key = "Space";
  if (!key) return null;
  const mods: string[] = [];
  // written the way the keys are: Control is the Control key on every system, ⌘ is Command (Super on Windows/Linux)
  if (e.ctrlKey) mods.push("Control");
  if (e.metaKey) mods.push(isMac ? "Command" : "Super");
  if (e.altKey) mods.push("Alt");
  if (e.shiftKey) mods.push("Shift");
  if (!mods.length && !key.startsWith("F")) return null; // a bare letter would steal typing everywhere
  return [...mods, key].join("+");
}

export function hotkeyLabel(acc: string): string {
  if (!acc) return "Off";
  const names: Record<string, string> = isMac
    ? { CommandOrControl: "⌘", Command: "⌘", Control: "⌃", Alt: "⌥", Shift: "⇧", Space: "Space" }
    : { CommandOrControl: "Ctrl", Control: "Ctrl", Super: "Win", Alt: "Alt", Shift: "Shift", Space: "Space" };
  const parts = acc.split("+").map((p) => names[p] ?? p);
  return isMac ? parts.join("") : parts.join(" + ");
}

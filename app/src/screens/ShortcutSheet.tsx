import { useEffect, useRef } from "react";
import { loadSettings } from "../api";
import { HOTKEY_ACTIONS, hotkeyLabel } from "../hotkey";
import { label, useKeys } from "../keys";
import { Icon } from "../ui";

/** Every shortcut, in one place: the sheet below shows these, and Settings links to it. */
export const SHORTCUTS: { group: string; keys: [string[], string][] }[] = [
  {
    group: "Anywhere",
    keys: [
      [["mod+k", "/"], "Quick search"],
      [["mod+1", "mod+2", "mod+3", "mod+4", "mod+5"], "Home, Anime, Movies, Series, My List"],
      [["mod+,"], "Settings"],
      [["escape", "mod+["], "Back"],
      [["mod+."], "Stop the player"],
      [["mod+r"], "Refresh this screen"],
      [["arrowup", "arrowdown", "arrowleft", "arrowright"], "Move between cards and episodes"],
      [["?"], "These shortcuts"],
    ],
  },
  {
    group: "Home",
    keys: [
      [["p", "space"], "Play the featured title"],
      [["arrowleft", "arrowright"], "Previous or next featured title"],
      [["i"], "Featured title's details"],
      [["r"], "Resume what you watched last"],
    ],
  },
  {
    group: "Details",
    keys: [
      [["p", "space"], "Play the next episode"],
      [["s"], "Switch Sub and Dub"],
      [["q"], "Next quality"],
      [["d"], "Download the next episode"],
      [["f"], "Skip filler on or off"],
      [["[", "]"], "Previous or next range or season"],
    ],
  },
  {
    group: "Quick search",
    keys: [
      [["enter"], "Play"],
      [["mod+enter"], "Open episodes"],
      [["tab"], "Anime, movies or series"],
      [["arrowup", "arrowdown"], "Pick a result"],
    ],
  },
];

export default function ShortcutSheet({ onClose }: { onClose: () => void }) {
  useKeys({ escape: onClose, "?": onClose }, true);
  const close = useRef<HTMLButtonElement>(null);
  useEffect(() => close.current?.focus(), []);
  return (
    <div className="scrim" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="palette g sheet" role="dialog" aria-modal="true" aria-labelledby="sheet-title">
        <div className="palette-input" style={{ justifyContent: "space-between" }}>
          <h2 id="sheet-title" style={{ fontSize: 20 }}>
            Keyboard shortcuts
          </h2>
          <button ref={close} className="btn small" onClick={onClose} aria-label="Close" style={{ width: 38, padding: 0 }}>
            <Icon name="close" size={16} />
          </button>
        </div>
        <div className="sheet-body">
          <section>
            <h3 className="eyebrow muted" style={{ margin: "0 0 10px" }}>
              From any app
            </h3>
            {HOTKEY_ACTIONS.map(({ action, label: what }) => (
              <div key={action} className="sheet-row">
                <span>{what}</span>
                <span className="sheet-keys">
                  <kbd>{hotkeyLabel(loadSettings().hotkeys[action])}</kbd>
                </span>
              </div>
            ))}
          </section>
          {SHORTCUTS.map((g) => (
            <section key={g.group}>
              <h3 className="eyebrow muted" style={{ margin: "0 0 10px" }}>
                {g.group}
              </h3>
              {g.keys.map(([combos, what]) => (
                <div key={what} className="sheet-row">
                  <span>{what}</span>
                  <span className="sheet-keys">
                    {combos.map((c) => (
                      <kbd key={c}>{label(c)}</kbd>
                    ))}
                  </span>
                </div>
              ))}
            </section>
          ))}
        </div>
      </div>
    </div>
  );
}

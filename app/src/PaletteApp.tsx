// The floating search window behind ⌃⇧3 / ⌃⇧4 / ⌃⇧5. It is loaded once when ani starts and stays hidden,
// so a hotkey only has to show it: the list is drawn from the cache before the window appears.
import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { emitTo } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { enable, isEnabled } from "@tauri-apps/plugin-autostart";
import { download as startDownload, errorText, play as startPlay, type HotkeyAction } from "./api";
import { useGlobalHotkeys } from "./hotkey";
import { Ctx, type AppCtx, type Route } from "./ui";
import QuickSearch from "./screens/QuickSearch";

export default function PaletteApp() {
  const [mode, setMode] = useState<HotkeyAction>("search");
  const [opened, setOpened] = useState(0); // a fresh palette (and fresh data) on every hotkey press
  const [note, setNote] = useState<string | null>(null);
  const hiding = useRef(false);

  const hide = () => {
    if (hiding.current) return;
    hiding.current = true;
    setNote(null);
    void invoke("hide_palette").finally(() => (hiding.current = false));
  };
  const show = (action: HotkeyAction) => {
    setMode(action);
    setOpened((n) => n + 1);
    void invoke("show_palette");
  };
  // a hotkey another app holds: say so the next time the palette opens, never pop up on its own
  useGlobalHotkeys(show, (m) => setNote(m));

  // click anywhere else and it goes away, like Raycast
  useEffect(() => {
    const off = getCurrentWindow().onFocusChanged(({ payload: focused }) => {
      if (!focused) hide();
    });
    return () => void off.then((f) => f());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // the hotkeys need ani running: on the very first start, start it with the computer (Settings can turn it off)
  useEffect(() => {
    if (localStorage.getItem("ani.autostart.set")) return;
    localStorage.setItem("ani.autostart.set", "1");
    isEnabled()
      .then((on) => (on ? undefined : enable()))
      .catch(() => {});
  }, []);

  const ctx: AppCtx = useMemo(
    () => ({
      route: { name: "home" },
      // anything bigger than the palette opens in the main window
      go: (r: Route) => {
        void emitTo("main", "ani:open", r);
        void invoke("open_main");
        void getCurrentWindow().hide();
      },
      back: () => {},
      play: (id, title, episode, _poster, o) => {
        startPlay(id, title, episode, o).catch((e) => {
          setNote(errorText(e));
          void invoke("show_palette");
        });
      },
      download: (id, title, episodes, _poster, o) => void startDownload(id, title, episodes, o),
      toast: (m) => setNote(m),
      openSearch: () => show("search"),
      openHelp: () => {},
      stopPlayer: () => {},
    }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [],
  );

  return (
    <Ctx.Provider value={ctx}>
      <QuickSearch key={opened} mode={mode} standalone note={note} onClose={hide} />
    </Ctx.Provider>
  );
}

import { showHUD } from "@raycast/api";
import { aniJson } from "./lib";

/** Force-closes a stuck ani player (a black, frozen window that won't quit). */
export default async function Command() {
  try {
    const r = await aniJson<{ closed: number }>(["--kill-player"]);
    await showHUD(r.closed ? `Closed ${r.closed} player${r.closed > 1 ? "s" : ""}` : "No ani player is open");
  } catch (e) {
    await showHUD(`Could not close the player: ${e instanceof Error ? e.message : String(e)}`);
  }
}

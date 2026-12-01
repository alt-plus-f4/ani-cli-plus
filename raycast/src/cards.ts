import { useEffect, useRef, useState } from "react";
import { CineInfo, Info, Result, aniJson } from "./lib";

/**
 * Poster cards for the grid. Raycast can't draw over a grid image, so `ani --card-json` bakes the kind and rating
 * badges into the poster, plus a second "hover" version (darkened, play button, title, year ★ rating) that the
 * selected item shows. ani caches both PNGs; this keeps what it already has for the rest of the session.
 */
export interface Card {
  card?: string;
  hover?: string;
  rating?: string;
  year?: string;
}

const cards = new Map<string, Card>();
const listeners = new Set<() => void>();

// a search brings up to ~20 results: a few ani processes at a time, not 40 at once
const MAX_JOBS = 4;
let running = 0;
const queue: (() => Promise<void>)[] = [];
function pump() {
  while (running < MAX_JOBS && queue.length) {
    const job = queue.shift()!;
    running++;
    job().finally(() => {
      running--;
      pump();
    });
  }
}

const isCineKind = (r: Result) => r.kind === "movie" || r.kind === "series";

async function load(r: Result): Promise<Card> {
  let rating = "";
  let year = "";
  try {
    if (isCineKind(r)) {
      const i = await aniJson<CineInfo>(["--cine-json", r.id]);
      rating = i?.imdbRating ?? "";
      year = i?.year ?? "";
    } else {
      const i = await aniJson<Info | null>(["--info-json", r.title]);
      if (i?.averageScore != null) rating = (i.averageScore / 10).toFixed(1);
      if (i?.seasonYear) year = String(i.seasonYear);
    }
  } catch {
    // no rating: the card is drawn without it
  }
  year ||= r.hint?.match(/\b(19|20)\d{2}\b/)?.[0] ?? "";
  if (!r.poster) return { rating, year };
  try {
    const png = await aniJson<{
      card: string;
      hover: string;
    } | null>([
      "--card-json",
      JSON.stringify({
        title: r.title,
        poster: r.poster,
        kind: r.kind ?? "anime",
        rating,
        year,
      }),
    ]);
    return { ...png, rating, year };
  } catch {
    return { rating, year };
  }
}

/** the card of every result, filled in as they are drawn (missing ones show the plain poster meanwhile) */
export function useCards(
  results: Result[],
  enabled: boolean,
): Map<string, Card> {
  const [, bump] = useState(0);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    const l = () => mounted.current && bump((n) => n + 1);
    listeners.add(l);
    return () => {
      mounted.current = false;
      listeners.delete(l);
    };
  }, []);
  const ids = results.map((r) => r.id).join("\n");
  useEffect(() => {
    if (!enabled) return;
    for (const r of results) {
      if (cards.has(r.id)) continue;
      cards.set(r.id, {});
      queue.push(async () => {
        cards.set(r.id, await load(r));
        listeners.forEach((f) => f());
      });
    }
    pump();
  }, [ids, enabled]);
  return cards;
}

/**
 * The image a card shows: the hover version while selected, the plain one otherwise. One clean swap, no in-between
 * frames: Raycast loads every new image source before drawing it, so flipping through frames blanks the cell each
 * step and flickers.
 */
export function useCardImage(
  card: Card | undefined,
  selected: boolean,
): string | undefined {
  return selected && card?.hover ? card.hover : card?.card;
}

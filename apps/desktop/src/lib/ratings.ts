import { keepPreviousData, useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { create } from "zustand";
import { api, rpc } from "./bridge";
import { act, qc, toast, useApp } from "./state";
import type { Card, Mine, TitleInfo, User } from "./types";
import { locale, tr } from "./i18n";

export const words = ["", tr("Terrible"), tr("Very Bad"), tr("Bad"), tr("Below Average"), tr("Average"), tr("Decent"), tr("Good"), tr("Great"), tr("Excellent"), tr("Masterpiece")];
export const kindName = (c: Pick<Card, "kind" | "series">) => c.kind === "tv" ? tr("Series") : c.kind === "anime" ? (c.series ? tr("Anime") : tr("Anime film")) : tr("Film");
/** The catalogue sends genres and states in English, and they are stored that way; only what is shown is translated. */
const genres: Record<string, string> = { Action: tr("Action"), Adventure: tr("Adventure"), Animation: tr("Animation"), Comedy: tr("Comedy"), Crime: tr("Crime"), Documentary: tr("Documentary"), Drama: tr("Drama"), Family: tr("Family"), Fantasy: tr("Fantasy"), History: tr("History"), Horror: tr("Horror"), Music: tr("Music"), Mystery: tr("Mystery"), Romance: tr("Romance"), "Sci-Fi": tr("Sci-Fi"), Thriller: tr("Thriller"), War: tr("War"), Western: tr("Western"), Kids: tr("Kids"), News: tr("News"), Reality: tr("Reality"), Soap: tr("Soap"), Talk: tr("Talk"), Politics: tr("Politics"), Historical: tr("Historical"), Isekai: tr("Isekai"), Magic: tr("Magic"), "Martial Arts": tr("Martial Arts"), Mecha: tr("Mecha"), Military: tr("Military"), Parody: tr("Parody"), Police: tr("Police"), Psychological: tr("Psychological"), Samurai: tr("Samurai"), School: tr("School"), "Slice of Life": tr("Slice of Life"), Space: tr("Space"), Sports: tr("Sports"), "Super Power": tr("Super Power"), Supernatural: tr("Supernatural"), Vampire: tr("Vampire") };
const states: Record<string, string> = { Released: tr("Released"), "Returning Series": tr("Returning Series"), Ended: tr("Ended"), Canceled: tr("Canceled"), "In Production": tr("In Production"), "Post Production": tr("Post Production"), Planned: tr("Planned"), Rumored: tr("Rumored"), Airing: tr("Airing"), "Not yet released": tr("Not yet released"), Finished: tr("Finished") };
export const genreName = (g: string) => genres[g] ?? g;
export const stateName = (s: string) => states[s] ?? s;
export const sourceName = (key: string) => key.startsWith("tmdb") ? "TMDB" : key.startsWith("kitsu") ? "Kitsu" : "";
/** TMDB pictures are stored without a size, so each place asks only for what it shows. */
export const pic = (p: string | null | undefined, size: string) => !p ? undefined : p.startsWith("tmdb:") ? `https://image.tmdb.org/t/p/${size}${p.slice(5)}` : p;
export const localDay = (d = new Date()) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
export const dayText = (d: string) => new Date(`${d}T12:00`).toLocaleDateString(locale(), { day: "numeric", month: "short", year: "numeric" });

export type Kind = "" | "movie" | "tv" | "anime";
export interface Page { items: Card[]; more: boolean; notes: string[] }
export interface Entry { card: Card; entry: Mine; yours: number | null; runtime: number | null }
export interface Filters { q: string; genre: string; show: string; sort: string }
export interface Stats {
  watched: number; rated: number; movies: number; tv: number; anime: number; average: number | null; masterpieces: number; favorites: number; spread: number[];
  genre: string | null; genres: { name: string; count: number }[]; decade: number | null; decades: { decade: number; count: number }[];
  film_minutes: number; films_without_length: number; tracked_seconds: number; years: { year: number; count: number }[]; year: number | null; months: number[]; undated: number; best: Card[];
}
/** Where you were on the Ratings page, so coming back from a title returns to the same spot. */
export const useBrowse = create<{ tab: string; kind: Kind; q: string; view: "grid" | "list"; filters: Filters; friend: string | null }>(() => ({ tab: "discover", kind: "", q: "", view: "grid", filters: { q: "", genre: "", show: "", sort: "" }, friend: null }));
/** The one rating window. `media` links it to a file someone just watched. */
export const useRating = create<{ card: Card | null; media: string | null; log: boolean; prefill: string }>(() => ({ card: null, media: null, log: false, prefill: "" }));
export const rate = (card: Card, media: string | null = null) => useRating.setState({ card, media, log: false });

const MIN = 60_000;
export const useCatalog = () => useQuery({ queryKey: ["cat", "status"], queryFn: () => api<{ tmdb: boolean }>("cat.status") });
export const useTitle = (key: string) => useQuery({ queryKey: ["cat", "title", key], queryFn: () => api<TitleInfo>("cat.title", { key }), staleTime: 10 * MIN, placeholderData: () => { const card = findCard(key); return card ? { card, released: null, runtime: null, seasons: null, episodes: null, language: "", status: "", cast: [], makers: [], link: null, related: [], recommended: [], watches: [], friends: [] } : undefined; } });
/** A card already on screen somewhere, so a title page opens with its picture instead of a blank. */
function findCard(key: string): Card | undefined {
  for (const [, d] of qc.getQueriesData<{ pages?: Page[] }>({ queryKey: ["cat"] })) for (const p of d?.pages ?? []) { const c = p.items?.find((x) => x.key === key); if (c) return c; }
  return undefined;
}
const pages = (key: unknown[], method: string, params: object, enabled: boolean, staleTime: number) => ({
  queryKey: ["cat", ...key], enabled, staleTime, gcTime: 15 * MIN, initialPageParam: 1, placeholderData: keepPreviousData,
  queryFn: ({ pageParam }: { pageParam: number }) => api<Page>(method, { ...params, page: pageParam }), getNextPageParam: (last: Page, all: Page[]) => (last.more && all.length < 25 ? all.length + 1 : undefined),
});
export const useShelf = (id: string, kind: Kind, enabled: boolean) => useInfiniteQuery({ ...pages(["shelf", id, kind], "cat.shelf", { id, kind }, enabled, 30 * MIN), placeholderData: undefined });
export const useSearch = (q: string, kind: Kind) => useInfiniteQuery(pages(["search", q, kind], "cat.search", { q, kind }, q.length > 1, 30 * MIN));
export const useLibrary = (user: string | null, kind: Kind, f: Filters) => useInfiniteQuery({
  queryKey: ["lib", "list", user, kind, f], initialPageParam: 0, placeholderData: keepPreviousData, queryFn: ({ pageParam }) => api<{ items: Entry[]; total: number; genres: string[] }>("lib.list", { user, kind, ...f, offset: pageParam }),
  getNextPageParam: (last, all) => { const n = all.reduce((a, p) => a + p.items.length, 0); return n < last.total && last.items.length ? n : undefined; },
});
export const useStats = (year: number | null) => useQuery({ queryKey: ["lib", "stats", year], queryFn: () => api<Stats>("lib.stats", { year }), placeholderData: keepPreviousData });
export interface FriendsData { people: { user: User; watched: number; rated: number; average: number | null }[]; recent: { user: User; card: Card; entry: Mine; at: number }[] }
export const useFriendRatings = () => useQuery({ queryKey: ["lib", "friends"], queryFn: () => api<FriendsData>("lib.friends") });
export const useCompare = (user: string) => useQuery({ queryKey: ["lib", "compare", user], queryFn: () => api<{ user: User; both: number; gap: number | null; items: { card: Card; yours: number | null; theirs: number | null; favorite: boolean }[] }>("lib.compare", { user }) });
export const useMediaTitle = (media: string | null | undefined) => useQuery({ queryKey: ["cat", "media", media], enabled: !!media, staleTime: 30 * MIN, queryFn: () => api<{ card: Card | null; options: Card[]; asked: boolean }>("cat.media", { media }) });
export const useFrame = (media: string | null | undefined, enabled: boolean) => useQuery({ queryKey: ["frame", media], enabled: !!media && enabled, staleTime: Infinity, gcTime: 5 * MIN, queryFn: () => rpc<string | null>("media.frame", { id: media }) });

export type Patch = Partial<{ rating: number | null; watched: boolean; again: boolean; day: string | null; favorite: boolean; wanted: boolean; review: string; visibility: string }>;
/** Saves on the host, then updates every copy of this title on screen. Nothing is shown as saved before it is. */
export async function save(card: Card, patch: Patch, done?: string): Promise<Mine | undefined> {
  const mine = await act(() => api<Mine>("lib.save", { key: card.key, ...patch }), done);
  if (mine) {
    const fix = (c: Card) => (c.key === card.key ? { ...c, mine } : c);
    qc.setQueriesData<{ pages?: Page[] }>({ queryKey: ["cat"], predicate: (q) => ["shelf", "search"].includes(String(q.queryKey[1])) }, (d) => d?.pages ? { ...d, pages: d.pages.map((p) => ({ ...p, items: p.items.map(fix) })) } : d);
    qc.setQueriesData<TitleInfo>({ queryKey: ["cat", "title"] }, (d) => d && { ...d, card: fix(d.card), related: d.related.map(fix), recommended: d.recommended.map(fix) });
    void qc.invalidateQueries({ queryKey: ["cat", "title", card.key] }); void qc.invalidateQueries({ queryKey: ["lib"] });
  }
  return mine;
}
export const toggleWanted = (c: Card) => void save(c, { wanted: !c.mine?.wanted }, c.mine?.wanted ? tr("Removed from your watchlist.") : tr("Added to your watchlist."));
export const toggleWatched = (c: Card) => {
  if (c.mine?.watched && (c.mine.rating || c.mine.times > 1)) { toast(tr("Open the rating to remove it, so nothing is lost by accident.")); rate(c); return; }
  void save(c, c.mine?.watched ? { watched: false } : { watched: true, day: localDay() }, c.mine?.watched ? tr("Marked as not watched.") : tr("Marked as watched."));
};
export const openTitle = (c: Pick<Card, "key">) => useApp.getState().go({ p: "title", key: c.key });
export const suggestTo = (c: Card, room: string, minutes: number | null) => act(() => api("watch.add", { room, title: c.title, kind: c.kind, genre: c.genres[0] ?? "", year: c.year, minutes, note: "" }), tr("Suggested to the room."));

/** One evening, or one sitting of it. People are ids; the names come beside the list. */
export interface Sitting { id: string; room: string; name: string; kind: string; season: number | null; episode: number | null; duration: number; started: number; last: number; rough: boolean; card: Card | null; seconds: number | null; average: number | null; people: { user: string; seconds: number; completed: boolean; rating: number | null; review?: string; times?: number }[] }
export interface Shared { card: Card | null; name: string; times: number; average: number | null; rated: number; gap: number; ratings: { user: string; rating: number }[] }
export interface GroupFilter { q: string; genre: string; user: string; year: string; kind: Kind }
const when = (f: GroupFilter) => ({ q: f.q, genre: f.genre, user: f.user, kind: f.kind, ...(f.year ? { from: new Date(Number(f.year), 0, 1).getTime(), to: new Date(Number(f.year) + 1, 0, 1).getTime() } : {}) });
export const useSittings = (f: GroupFilter) => useInfiniteQuery({
  queryKey: ["lib", "group", "list", f], initialPageParam: 0, placeholderData: keepPreviousData, queryFn: ({ pageParam }) => api<{ items: Sitting[]; total: number; all: number; genres: string[]; first: number | null; people: User[] }>("group.list", { ...when(f), offset: pageParam }),
  getNextPageParam: (last, all) => { const n = all.reduce((a, p) => a + p.items.length, 0); return n < last.total && last.items.length ? n : undefined; },
});
export interface GroupStats { sessions: number; seconds: number; titles: number; spread: number[]; best: Shared[]; split: Shared[]; between: { a: string; b: string; both: number; gap: number; far: { name: string; gap: number } | null }[]; people: User[] }
export const useGroupStats = (f: GroupFilter) => useQuery({ queryKey: ["lib", "group", "stats", f], queryFn: () => api<GroupStats>("group.stats", when(f)), placeholderData: keepPreviousData });
export const useSitting = (id: string | null) => useQuery({ queryKey: ["lib", "group", "one", id], enabled: !!id, queryFn: () => api<{ play: Sitting; people: User[]; others: Sitting[] }>("group.get", { id }) });

type Shown = { card: Card | null; name: string };
export interface Year {
  year: number; me: User; seconds: number; lengths: number; films: number; tv: number; anime: number; titles: number; unmatched: number; logged: number; rewatches: number; rewatched: (Shown & { times: number }) | null; months: number[]; busiest: number | null; longest: { at: number; seconds: number; plays: number } | null;
  genres: { name: string; count: number }[]; cast: { name: string; count: number }[]; directors: { name: string; count: number }[]; credited: number; spread: number[]; best: (Shown & { rating: number })[];
  together: { seconds: number; sessions: number; friends: { user: User; seconds: number; sessions: number }[]; best: Shared[]; split: Shared | null; people: User[] }; undated: number; rough: number; since: number | null; earliest: number | null; logged_years: string[];
}
/** Months begin when they do where you live, not where the host is. */
export const useYear = (year: number) => useQuery({ queryKey: ["lib", "year", year], placeholderData: keepPreviousData, queryFn: () => api<Year>("lib.wrapped", { year, edges: Array.from({ length: 13 }, (_, i) => new Date(year, i, 1).getTime()) }) });

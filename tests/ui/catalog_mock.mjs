// Stands in for TMDB and Kitsu: invented titles, original artwork drawn in code. Nothing here is a real film.
import { createServer } from "node:http";
const A = "Amber,Silent,Paper,Glass,Salt,Northern,Hollow,Crimson,Last,Second,Winter,Copper,Violet,Broken,Distant,Little".split(","), B = "Harbor,Orchard,Signal,Meridian,Lantern,Archive,Tide,Cartographer,Garden,Engine,Parade,Station,Letters,Horizon,Choir,Kingdom".split(",");
const G = [[28, "Action"], [12, "Adventure"], [35, "Comedy"], [18, "Drama"], [878, "Science Fiction"], [9648, "Mystery"], [10749, "Romance"], [53, "Thriller"], [14, "Fantasy"], [99, "Documentary"]];
const lang = ["en", "en", "en", "ko", "ar", "fr"], ar = ["ميناء العنبر", "بستان الصمت", "إشارة بعيدة", "رسائل الشتاء"];
const all = Array.from({ length: 220 }, (_, i) => {
  const tv = i % 3 === 1, anime = i % 5 === 2, l = anime ? "ja" : lang[i % 6], name = l === "ar" ? ar[i % 4] : `${i % 4 === 0 ? "The " : ""}${A[(i * 7) % 16]} ${B[(i * 5 + (i >> 4)) % 16]}`, g = [G[i % 10], G[(i * 3 + 1) % 10]].filter((x, k, a) => a.findIndex((y) => y[0] === x[0]) === k); if (anime) g.unshift([16, "Animation"]);
  const y = 2026 - ((i * i) % 47), d = `${y}-${String((i % 12) + 1).padStart(2, "0")}-14`;
  return { id: 1000 + i, media_type: tv ? "tv" : "movie", [tv ? "name" : "title"]: name, [tv ? "original_name" : "original_title"]: name, [tv ? "first_air_date" : "release_date"]: d, genre_ids: g.map((x) => x[0]), genres: g.map(([id, name]) => ({ id, name })), original_language: l, poster_path: i % 41 === 40 ? null : `/p${i}.jpg`, backdrop_path: `/b${i}.jpg`, vote_average: 5.4 + ((i * 13) % 40) / 10, vote_count: 900, popularity: 300 - i,
    overview: "A keeper of old maps finds a coastline nobody has drawn, and a town that remembers her. To leave, she has to give back the one thing she never meant to take." };
});
const names = ["Mira Halden", "Tomas Reyl", "Noor Saleh", "Ida Brandt", "Kenji Aral", "Lina Ferro", "Samir Dahl", "Yuna Seo", "Otto Vance"], film = all.filter((x) => x.media_type === "movie"), show = all.filter((x) => x.media_type === "tv"), isA = (x) => x.original_language === "ja";
all.unshift({ ...film[0], id: 900, title: "The Salt Road", original_title: "The Salt Road", release_date: "2021-09-03", poster_path: "/p500.jpg", backdrop_path: "/b500.jpg", vote_average: 7.8 });
film.unshift(all[0]);
export let failing = false; export const fail = (on) => { failing = on; };
const series = Array.from({ length: 20 }, (_, i) => ({ id: `${i + 1}`, type: "anime", attributes: { titles: { en: `${A[(i * 3) % 16]} ${B[(i * 7) % 16]}` }, startDate: `${2026 - i}-04-02`, subtype: "TV", averageRating: `${88 - i}.10`, episodeCount: 12, synopsis: "A lighthouse, a storm, and somebody who has to stay awake.", posterImage: { medium: `https://media.kitsu.app/w342/p${i}.jpg` } } }));
export function start(port = 0, { anime = false } = {}) {
  const s = createServer((q, r) => {
    const u = new URL(q.url, "http://x"), p = u.pathname, f = u.searchParams, send = (v, c = 200) => { r.writeHead(c, { "content-type": "application/json" }); r.end(JSON.stringify(v)); };
    if (failing) return send({}, 500);
    if (p.startsWith("/t") && q.headers.authorization !== "Bearer test-token") return send({}, 401);
    const page = Number(f.get("page") ?? 1), list = (l) => send({ page, total_pages: Math.ceil(l.length / 20), results: l.slice((page - 1) * 20, page * 20) });
    if (p === "/t/authentication") return send({ success: true });
    if (p.startsWith("/t/search")) { const t = f.get("query").toLowerCase(), l = p.endsWith("movie") ? film : p.endsWith("tv") ? show : all; return list(l.filter((x) => (x.name ?? x.title).toLowerCase().includes(t))); }
    if (p.startsWith("/t/trending")) return list((p.includes("/movie/") ? film : p.includes("/tv/") ? show : all).slice(3));
    if (p.startsWith("/t/discover") || /top_rated|popular/.test(p)) { let l = p.includes("/tv") ? show : film; const w = f.get("with_original_language"), g = f.get("with_genres"); if (w) l = l.filter((x) => x.original_language === w); if (g) l = l.filter((x) => x.genre_ids.includes(Number(g))); if (/vote_average/.test(f.get("sort_by") ?? "") || p.includes("top_rated")) l = [...l].sort((a, b) => b.vote_average - a.vote_average); return list(l); }
    const m = p.match(/^\/t\/(movie|tv)\/(\d+)$/), x = m && all.find((y) => y.id === Number(m[2])); if (!x) return p.startsWith("/k") ? send({ data: anime ? series : [], included: [], links: {} }) : send({}, 404);
    const same = (x.media_type === "tv" ? show : film).filter((y) => y.id !== x.id && isA(y) === isA(x)), k = x.id % 30;
    send({ ...x, runtime: x.media_type === "movie" ? 84 + (x.id % 60) : undefined, episode_run_time: [24 + (x.id % 30)], ...(x.media_type === "tv" ? { number_of_seasons: 1 + (x.id % 4), number_of_episodes: 12 * (1 + (x.id % 4)) } : {}), status: x.media_type === "tv" ? "Returning Series" : "Released", external_ids: { imdb_id: `tt${x.id}` }, created_by: [{ name: names[x.id % 9] }],
      credits: { cast: names.map((name, i) => ({ name, character: ["Asta", "The Pilot", "Rami", "Warden", "Child", "Voice", "Clerk", "Guard", "Doctor"][i] })), crew: [{ name: names[(x.id + 4) % 9], job: "Director" }] }, recommendations: { results: same.slice(k, k + 20) }, similar: { results: same.slice(k + 20, k + 34) } });
  });
  return new Promise((ok) => s.listen(port, "127.0.0.1", () => ok({ port: s.address().port, stop: () => s.close() })));
}
/** Answers a request for artwork with a drawing: a horizon, a light and a title, varied by number. */
export function draw(url) {
  const [, w, kind, n] = url.match(/\/(w\d+|original)\/([pb])(\d+)\.jpg/) ?? []; if (!kind) return null;
  const i = Number(n), h = (i * 47) % 360, W = kind === "p" ? 600 : 1920, H = kind === "p" ? 900 : 1080, x = W * (0.3 + ((i * 17) % 45) / 100), y = H * (0.22 + ((i * 11) % 22) / 100), R = W * (0.09 + (i % 5) / 40), wave = (b, a, f) => `M0 ${b} ${Array.from({ length: 25 }, (_, k) => `L${(k * W) / 24} ${(b + Math.sin(k * f + i) * a + Math.sin(k * 0.37 + i * 2) * a * 0.7).toFixed(0)}`).join(" ")} V${H} H0Z`;
  const t = all.find((v) => v.poster_path === `/p${n}.jpg`), name = (t?.name ?? t?.title ?? "").split(" "), txt = kind === "p" ? name.map((s, k) => `<text x="44" y="${H - 60 - (name.length - 1 - k) * 74}" font-family="Georgia,serif" font-size="70" fill="#fff" fill-opacity=".94">${s}</text>`).join("") : "";
  const shape = i % 3 === 0 ? `<circle cx="${x}" cy="${y}" r="${R}" fill="hsl(${h + 40} 80% 80%)"/>` : i % 3 === 1 ? `<path d="M${x} ${y - R * 1.4} L${x + R * 1.3} ${y + R} L${x - R * 1.3} ${y + R}Z" fill="hsl(${h + 30} 75% 74%)"/>` : Array.from({ length: 5 }, (_, k) => `<rect x="${x - R + k * R * 0.5}" y="${y - R + ((k * 7) % 3) * R * 0.4}" width="${R * 0.28}" height="${R * 2.4}" fill="hsl(${h + 30} 75% ${60 + k * 6}%)"/>`).join("");
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${W} ${H}" width="${w === "original" ? W : w.slice(1)}" height="${Math.round(((w === "original" ? W : Number(w.slice(1))) * H) / W)}"><defs><linearGradient id="s" x2="0" y2="1"><stop stop-color="hsl(${h} 45% 13%)"/><stop offset=".62" stop-color="hsl(${h + 25} 52% 36%)"/><stop offset="1" stop-color="hsl(${h + 45} 60% 52%)"/></linearGradient></defs><rect width="${W}" height="${H}" fill="url(#s)"/>${shape}<path d="${wave(H * 0.6, H * 0.03, 0.8)}" fill="hsl(${h + 10} 42% 22%)"/><path d="${wave(H * 0.72, H * 0.035, 0.55)}" fill="hsl(${h} 45% 13%)"/><path d="${wave(H * 0.85, H * 0.03, 1.1)}" fill="hsl(${h - 10} 50% 7%)"/>${txt}</svg>`;
}

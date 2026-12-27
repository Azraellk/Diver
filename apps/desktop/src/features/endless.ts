// The endless mix. It picks from songs that play in full, by how much you like
// their artists and genres, and keeps adjusting as you listen and skip.
import { useEffect } from "react";
import { api, type Listing, type OnlineTrack, type Taste, type Track } from "../ipc";
import { useStore } from "../store";

export type Mood = "Familiar" | "Balanced" | "New";

/** Named as Audius names them. */
const GENRES = [
  "Electronic",
  "Hip-Hop/Rap",
  "House",
  "Pop",
  "Lo-Fi",
  "R&B/Soul",
  "Alternative",
  "Techno",
  "Ambient",
  "Trap",
  "Drum & Bass",
  "Rock",
];

/** Leaves out what keeps being skipped. */
export const fits = (t: Track, taste: Taste) => !taste.avoid.includes(t.artist) && !taste.tired.includes(t.path);

/** How well a genre suits the user, by the artists in it. 1 is neutral. */
function suits(mix: Listing, taste: Taste): number {
  const artists = new Set(mix.songs.map((s) => s.artist));
  const liked = taste.artists.filter((a) => artists.has(a.name)).length;
  const skipped = taste.avoid.filter((a) => artists.has(a)).length;
  return (1 + 2 * liked) / (1 + skipped);
}

/** The genre mixes that could be loaded, best first. */
export async function mixes(taste: Taste): Promise<Listing[]> {
  const loaded = await Promise.allSettled(GENRES.map((g) => api.mix(g)));
  const all = loaded.flatMap((l) => (l.status === "fulfilled" && l.value.songs.length ? [l.value] : []));
  const failed = loaded.find((l) => l.status === "rejected");
  if (!all.length && failed) throw failed.reason;
  return all.sort((a, b) => suits(b, taste) - suits(a, taste));
}

interface Session {
  mood: Mood;
  /** The user's own songs. */
  own: Track[];
  /** Every song added so far. Playing anything else ends the mix. */
  songs: Set<string>;
  busy: boolean;
}

let session: Session | null = null;

async function more(s: Session, most: number): Promise<Track[]> {
  const taste = await api.taste();
  const known = new Set(taste.artists.map((a) => a.name));
  let problem: unknown;
  const online = await mixes(taste).catch((e: unknown) => {
    problem = e;
    return [];
  });
  // How much likelier a song by an artist you like is, and one of your files.
  const [favourite, file] = { Familiar: [12, 3], Balanced: [4, 1], New: [0, 0] }[s.mood] as [number, number];
  const chances = new Map<string, { t: Track; chance: number }>();
  const add = (t: Track, chance: number) => {
    const total = known.has(t.artist) ? chance * favourite : chance;
    if (total > 0 && !s.songs.has(t.path) && fits(t, taste)) chances.set(t.path, { t, chance: total });
  };
  for (const mix of online) for (const t of mix.songs) add(t, suits(mix, taste));
  // Many files together count about as much as a few genres.
  for (const t of s.own) add(t, file * Math.min(1, 200 / s.own.length));

  const found: Track[] = [];
  const perArtist = new Map<string, number>();
  while (found.length < most && chances.size) {
    const all = [...chances.values()];
    let left = Math.random() * all.reduce((sum, c) => sum + c.chance, 0);
    const picked = (all.find((c) => (left -= c.chance) <= 0) ?? all[0])?.t;
    if (!picked) break;
    chances.delete(picked.path);
    const count = perArtist.get(picked.artist) ?? 0;
    if (count >= 2) continue;
    perArtist.set(picked.artist, count + 1);
    s.songs.add(picked.path);
    found.push(picked);
  }
  if (!found.length && problem) throw problem;
  return found;
}

const onlineOnly = (songs: Track[]) => songs.filter((t): t is OnlineTrack => "cover" in t);

/** Starts a new endless mix. */
export async function startEndless(own: Track[], mood: Mood, learn: (songs: OnlineTrack[]) => void) {
  const s: Session = { mood, own, songs: new Set(), busy: false };
  const songs = await more(s, 12);
  if (!songs.length) throw new Error("No songs were found for a mix. Try another choice.");
  learn(onlineOnly(songs));
  session = s;
  await api.play(songs.map((t) => t.path), null);
}

/** Keeps an endless mix going, and in step with what is being skipped. */
export function useEndless() {
  const { player, taste, byPath, learn } = useStore();
  const left = player.total - player.index - 1;

  useEffect(() => {
    const s = session;
    if (!s || !player.path || s.busy) return;
    // The user's own copy of a song may play in its place, so look ahead too.
    if (!player.queue.some((p) => s.songs.has(p))) {
      session = null;
      return;
    }
    if (left > 4) return;
    s.busy = true;
    void more(s, 8)
      .then(async (songs) => {
        if (session !== s) return;
        learn(onlineOnly(songs));
        if (songs.length) await api.queueAdd(songs.map((t) => t.path), false);
      })
      // Tried again when the next song starts.
      .catch(() => undefined)
      .finally(() => (s.busy = false));
  }, [player.path, left, learn]);

  useEffect(() => {
    const s = session;
    if (!s || !taste.avoid.length) return;
    // Take out waiting songs by artists that keep being skipped.
    const drop = player.queue
      .map((path, i) => ({ path, place: player.index + i }))
      .slice(1)
      .filter(({ path }) => s.songs.has(path) && taste.avoid.includes(byPath.get(path)?.artist ?? ""));
    void (async () => {
      for (const { place } of drop.reverse()) await api.queueRemove(place);
    })().catch(() => undefined);
    // Only when the taste changes; the queue is read as it is then.
  }, [taste]);
}

import { useEffect, useRef, useState } from "react";
import { Button, Cover, Icon, IconButton } from "../components/ui";
import { api, errorText, type Results } from "../ipc";
import { useStore } from "../store";
import { Grid, Heading, SongList, rowOf, type View } from "./library";
import { Skeleton, onlineGroups } from "./online";

type Status = { kind: "idle" | "loading" } | { kind: "done"; found: Results } | { kind: "failed"; why: string };

const GROUPS = [
  { from: "artists", kind: "artist", title: "Artists" },
  { from: "albums", kind: "album", title: "Albums" },
  { from: "playlists", kind: "playlist", title: "Playlists" },
] as const;

interface Props {
  text: string;
  setText: (t: string) => void;
  /** Changes each time Ctrl+K is pressed. */
  focus: number;
  go: (v: View) => void;
}

export function SearchPage({ text, setText, focus, go }: Props) {
  const { library, learn, prefs, setPrefs, keys } = useStore();
  const input = useRef<HTMLInputElement>(null);
  const [status, setStatus] = useState<Status>({ kind: "idle" });
  const [again, setAgain] = useState(0);
  const query = text.trim();

  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, [focus]);

  useEffect(() => {
    if (!query) {
      setStatus({ kind: "idle" });
      return;
    }
    let live = true;
    setStatus({ kind: "loading" });
    // Wait for a short pause in typing, and ignore answers to older text.
    const timer = window.setTimeout(() => {
      api.search(query).then(
        (found) => {
          if (!live) return;
          learn([...found.songs, ...found.free]);
          setStatus({ kind: "done", found });
        },
        (e) => live && setStatus({ kind: "failed", why: errorText(e) }),
      );
    }, 280);
    return () => {
      live = false;
      window.clearTimeout(timer);
    };
  }, [query, again, learn]);

  const searches = useRef(prefs.searches);
  searches.current = prefs.searches;
  const remember = () => {
    const same = query.toLowerCase();
    const [last, ...older] = searches.current;
    if (!query || last?.toLowerCase() === same) return;
    // Typing on, from "lex" to "lex amarni", is still the same search.
    const kept = last && !same.startsWith(last.toLowerCase()) ? [last, ...older] : older;
    setPrefs({ searches: [query, ...kept.filter((s) => s.toLowerCase() !== same)].slice(0, 10) });
  };
  // Results that stay on screen, or are used, count as a search.
  useEffect(() => {
    if (status.kind !== "done") return;
    const timer = window.setTimeout(remember, 1500);
    return () => window.clearTimeout(timer);
  }, [status]);

  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const own = words.length
    ? library.tracks.filter((t) => {
        const all = `${t.title} ${t.artist} ${t.album}`.toLowerCase();
        return words.every((w) => all.includes(w));
      })
    : [];
  const found = status.kind === "done" ? status.found : null;
  const empty = found && !found.songs.length && !found.free.length && GROUPS.every((g) => !found[g.from].length);

  return (
    <>
      <label className="focus-within:border-accent mb-7 flex items-center gap-3 rounded-2xl border border-white/12 bg-white/6 px-5">
        <Icon name="search" size={20} />
        <input
          ref={input}
          type="search"
          value={text}
          maxLength={150}
          aria-label="Search songs, artists, albums and playlists"
          placeholder="Search songs, artists, albums and playlists"
          onChange={(e) => setText(e.target.value)}
          className="placeholder:text-mist w-full bg-transparent py-3.5 text-lg outline-none"
        />
        <kbd className="text-mist shrink-0 text-xs">Ctrl K</kbd>
      </label>

      {own.length > 0 && (
        <section className="mb-8">
          <Heading title="In your files" />
          <SongList rows={own.slice(0, 5).map(rowOf)} />
        </section>
      )}
      {!query && !prefs.searches.length && <p className="text-mist">Type a song, artist, album or playlist.</p>}
      {!query && prefs.searches.length > 0 && (
        <section aria-label="Recent searches">
          <header className="mb-3 flex items-center">
            <h2 className="font-display mr-auto text-3xl">Recent searches</h2>
            <Button onClick={() => setPrefs({ searches: [] })}>Clear all</Button>
          </header>
          <ul>
            {prefs.searches.map((s) => (
              <li key={s} className="row group flex items-center rounded-xl pr-2 hover:bg-white/6">
                <button
                  type="button"
                  onClick={() => {
                    setText(s);
                    input.current?.focus();
                  }}
                  className="flex min-w-0 flex-1 items-center gap-3 px-3 py-2.5 text-left"
                >
                  <span className="text-mist">
                    <Icon name="clock" size={18} />
                  </span>
                  <span className="truncate font-medium">{s}</span>
                </button>
                <span className="reveal">
                  <IconButton
                    icon="close"
                    size={15}
                    label={`Remove ${s} from recent searches`}
                    onClick={() => setPrefs({ searches: prefs.searches.filter((x) => x !== s) })}
                  />
                </span>
              </li>
            ))}
          </ul>
        </section>
      )}
      {status.kind === "loading" && <Skeleton rows={7} />}
      {status.kind === "failed" && (
        <div role="alert">
          <p className="mb-3">{status.why}</p>
          <Button onClick={() => setAgain((n) => n + 1)}>Try again</Button>
        </div>
      )}
      {empty && <p className="text-mist">Nothing found for “{query}”. Check the spelling or try fewer words.</p>}
      {found && !empty && (
        <div className="space-y-9" onClickCapture={remember}>
          <TopResult found={found} query={query} go={go} />
          {found.free.length > 0 && (
            <section>
              <Heading title="Plays in full" />
              <SongList rows={found.free.slice(0, 8).map(rowOf)} />
            </section>
          )}
          {found.songs.length > 0 && (
            <section>
              <Heading title="Tracks" />
              <p className="text-mist -mt-2 mb-3 text-[13px]">
                {prefs.youtube && keys.youtube
                  ? "These play from your files, Audius or Jamendo, and otherwise in a small YouTube player."
                  : "These play if you have the file, or if the artist shares the song for free."}
              </p>
              <SongList rows={found.songs.slice(0, 12).map(rowOf)} />
            </section>
          )}
          {GROUPS.filter((g) => found[g.from].length).map((g) => (
            <section key={g.kind}>
              <Heading title={g.title} />
              <Grid groups={onlineGroups(g.kind, found[g.from])} go={go} />
            </section>
          ))}
          <p className="text-mist text-xs">Song details from Deezer. Full songs from Audius and Jamendo.</p>
        </div>
      )}
    </>
  );
}

function TopResult({ found, query, go }: { found: Results; query: string; go: (v: View) => void }) {
  const { run } = useStore();
  // A full song that is exactly what was typed, "artist title" or the reverse, comes first.
  const words = (s: string) => s.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean).sort().join(" ");
  const exact = found.free.find((s) => words(`${s.artist} ${s.title}`) === words(query));
  const song = exact ?? found.songs[0] ?? found.free[0];
  // Typing exactly an artist's name most likely means the artist.
  const artist = found.artists.find((a) => a.name.toLowerCase() === query.toLowerCase());
  if (!artist && !song) return null;
  const open = () => {
    if (artist) go({ page: "online", kind: "artist", id: artist.id });
    else if (song) {
      const list = found.free.includes(song) ? found.free : found.songs;
      void run(api.play(list.map((s) => s.path), list.indexOf(song)));
    }
  };
  return (
    <section>
      <Heading title="Top result" />
      <button type="button" onClick={open} className="card flex w-full items-center gap-5 rounded-3xl p-4 text-left">
        <Cover
          path={artist ? undefined : song?.path}
          src={artist?.cover}
          name={artist?.name ?? song?.title ?? ""}
          size={320}
          className={`size-24 ${artist ? "rounded-full" : "rounded-2xl"}`}
        />
        <span className="min-w-0 flex-1">
          <span className="font-display block truncate text-2xl">{artist?.name ?? song?.title}</span>
          <span className="text-mist block truncate">{artist ? "Artist" : song?.artist}</span>
        </span>
        {!artist && (
          <span className="bg-accent mr-2 grid size-12 place-items-center rounded-full">
            <Icon name="play" size={24} />
          </span>
        )}
      </button>
    </section>
  );
}

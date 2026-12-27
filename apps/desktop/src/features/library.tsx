import { useEffect, useMemo, useRef, useState } from "react";
import { api, type Entry, type Listening, type Playlist, type Track } from "../ipc";
import { playlistCover, serviceOf } from "../components/covers";
import { Bars, Button, Cover, Heart, Icon, IconButton, Menu, Modal, count, time } from "../components/ui";
import { useStore } from "../store";
import { HomePage } from "./home";
import { OnlinePage } from "./online";

export type View =
  | { page: "mix"; genre: string }
  | { page: "home" | "search" | "liked" | "recent" | "playlists" | "songs" | "albums" | "artists" | "stats" | "transfer" }
  | { page: "online"; kind: "artist" | "album" | "playlist"; id: string }
  | { page: "album"; artist: string; album: string }
  | { page: "artist"; artist: string }
  | { page: "playlist"; id: number };

const ROW = 54;

export interface Row {
  key: string;
  title: string;
  artist: string;
  album: string;
  seconds: number;
  /** Shown in place of the album. */
  note?: string;
  /** Missing when the song has no file in the library. */
  path: string | null;
}

export const rowOf = (t: Track): Row => ({ ...t, key: t.path });

export function RowMenu({ path, onRemove, onClose }: { path: string | null; onRemove?: () => void; onClose: () => void }) {
  const { library, run, toast } = useStore();
  const [naming, setNaming] = useState(false);
  const [name, setName] = useState("");
  const act = (request: Promise<unknown>, done?: string) => {
    void run(request.then(() => done && toast(done)));
    onClose();
  };
  const item = "w-full truncate rounded-lg px-3 py-2 text-left hover:bg-white/10";
  return (
    <Modal title="Song options" onClose={onClose}>
      <div className="overflow-y-auto px-4 pb-5">
        {path && (
          <>
            <button type="button" className={item} onClick={() => act(api.queueAdd([path], true), "Playing next")}>
              Play next
            </button>
            <button type="button" className={item} onClick={() => act(api.queueAdd([path], false), "Added to the queue")}>
              Add to queue
            </button>
          </>
        )}
        {onRemove && (
          <button
            type="button"
            className={item}
            onClick={() => {
              onRemove();
              onClose();
            }}
          >
            Remove from this playlist
          </button>
        )}
        {path && (
          <>
            <h3 className="text-mist px-3 pt-4 pb-1 text-xs font-semibold">Add to playlist</h3>
            {naming ? (
              <form
                className="flex gap-2 px-3 py-1"
                onSubmit={(e) => {
                  e.preventDefault();
                  act(api.createPlaylist(name, [path]), "Playlist created");
                }}
              >
                <input
                  autoFocus
                  value={name}
                  maxLength={120}
                  aria-label="Playlist name"
                  placeholder="Playlist name"
                  onChange={(e) => setName(e.target.value)}
                  className="min-w-0 flex-1 rounded-lg bg-white/8 px-3 py-2 outline-none"
                />
                <button type="submit" disabled={!name.trim()} className="text-accent px-2 font-semibold">
                  Create
                </button>
              </form>
            ) : (
              <button type="button" className={`${item} text-accent`} onClick={() => setNaming(true)}>
                New playlist
              </button>
            )}
            {library.playlists.map((p) => (
              <button
                key={p.id}
                type="button"
                className={item}
                onClick={() => act(api.playlistAdd(p.id, [path]), `Added to ${p.name}`)}
              >
                {p.name}
              </button>
            ))}
          </>
        )}
      </div>
    </Modal>
  );
}

/** A song list that only draws the rows on screen, so huge libraries stay fast. */
export function SongList({ rows, onRemove }: { rows: Row[]; onRemove?: (index: number) => void }) {
  const { player, run, liked, like } = useStore();
  const box = useRef<HTMLDivElement>(null);
  const [range, setRange] = useState([0, 30] as [number, number]);
  const [menu, setMenu] = useState<number | null>(null);

  useEffect(() => {
    const scroller = box.current?.closest("[data-scroll]");
    if (!scroller) return;
    const update = () => {
      if (!box.current) return;
      const above = scroller.getBoundingClientRect().top - box.current.getBoundingClientRect().top;
      const first = Math.max(0, Math.floor(above / ROW) - 6);
      setRange([first, first + Math.ceil(scroller.clientHeight / ROW) + 12]);
    };
    update();
    scroller.addEventListener("scroll", update, { passive: true });
    const watch = new ResizeObserver(update);
    watch.observe(scroller);
    return () => {
      scroller.removeEventListener("scroll", update);
      watch.disconnect();
    };
  }, [rows]);

  const play = (index: number) => {
    const playable = rows.filter((r) => r.path);
    const start = rows.slice(0, index).filter((r) => r.path).length;
    void run(api.play(playable.map((r) => r.path ?? ""), start));
  };
  const open = menu === null ? undefined : rows[menu];

  return (
    <>
      <div ref={box} role="list" className="relative" style={{ height: rows.length * ROW }}>
        {rows.slice(range[0], range[1]).map((r, n) => {
          const i = range[0] + n;
          const current = r.path !== null && r.path === player.path;
          return (
            <div
              key={`${i}|${r.key}`}
              role="listitem"
              style={{ top: i * ROW, height: ROW - 4 }}
              className={`row group absolute inset-x-0 flex items-center rounded-xl pr-2 ${current ? "bg-accent/15" : "hover:bg-white/6"} ${r.path ? "" : "opacity-45"}`}
            >
              <button
                type="button"
                disabled={!r.path}
                onClick={() => (current ? void run(api.toggle()) : play(i))}
                className="grid h-full min-w-0 flex-1 grid-cols-[40px_minmax(0,3fr)_minmax(0,2fr)_52px] items-center gap-3 px-2 text-left disabled:opacity-100"
              >
                <span className="relative">
                  <Cover path={r.path} name={r.album || r.title} size={96} className="size-10 rounded-lg" />
                  {current && <Bars playing={player.playing} over />}
                </span>
                <span className="min-w-0">
                  <span className={`block truncate font-medium ${current ? "text-accent" : ""}`}>{r.title}</span>
                  <span className="text-mist block truncate text-[13px]">{r.artist || "Unknown artist"}</span>
                </span>
                <span className="text-mist truncate text-[13px]">
                  {r.note ?? (r.path ? r.album || serviceOf(r.path) : "Not in your library yet")}
                </span>
                <span className="text-mist text-right text-[13px] tabular-nums">
                  {r.seconds > 0 ? time(r.seconds) : ""}
                </span>
              </button>
              {r.path && (
                <span
                  className={
                    liked.has(r.path) ? "" : "opacity-0 group-focus-within:opacity-100 group-hover:opacity-100"
                  }
                >
                  <Heart on={liked.has(r.path)} title={r.title} onClick={() => r.path && like(r.path)} />
                </span>
              )}
              <span className="opacity-0 group-focus-within:opacity-100 group-hover:opacity-100">
                {(r.path || onRemove) && (
                  <IconButton icon="more" label={`Options for ${r.title}`} onClick={() => setMenu(i)} />
                )}
              </span>
            </div>
          );
        })}
      </div>
      {open && menu !== null && (
        <RowMenu path={open.path} onRemove={onRemove && (() => onRemove(menu))} onClose={() => setMenu(null)} />
      )}
    </>
  );
}

export interface Group {
  key: string;
  name: string;
  note: string;
  cover?: string;
  /** Address of an online picture. */
  src?: string;
  view: View;
}

export function Grid({ groups, go }: { groups: Group[]; go: (v: View) => void }) {
  return (
    <div className="grid grid-cols-[repeat(auto-fill,minmax(158px,1fr))] gap-4">
      {groups.map((g) => (
        <button
          key={g.key}
          type="button"
          onClick={() => go(g.view)}
          className="card tile rounded-2xl p-3 text-left [contain-intrinsic-size:auto_220px] [content-visibility:auto]"
        >
          <Cover path={g.cover} src={g.src} name={g.name} size={320} className="mb-3 aspect-square w-full rounded-xl" />
          <div className="truncate font-semibold">{g.name}</div>
          <div className="text-mist truncate text-[13px]">{g.note}</div>
        </button>
      ))}
    </div>
  );
}

/** Playlists, albums or artists, as a grid or a list. */
function Groups({ groups, go }: { groups: Group[]; go: (v: View) => void }) {
  const { prefs } = useStore();
  if (!prefs.list_view) return <Grid groups={groups} go={go} />;
  return (
    <ul className="space-y-1">
      {groups.map((g) => (
        <li key={g.key} className="[contain-intrinsic-size:auto_60px] [content-visibility:auto]">
          <button
            type="button"
            onClick={() => go(g.view)}
            className="row flex w-full items-center gap-4 rounded-xl p-2 text-left hover:bg-white/6"
          >
            <Cover path={g.cover} src={g.src} name={g.name} size={96} className="size-11 rounded-lg" />
            <span className="min-w-0 flex-1 truncate font-medium">{g.name}</span>
            <span className="text-mist max-w-[45%] truncate pr-2 text-[13px]">{g.note}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}

function ViewSwitch() {
  const { prefs, setPrefs } = useStore();
  const list = prefs.list_view;
  return (
    <IconButton
      icon={list ? "grid" : "songs"}
      label={list ? "Show as a grid" : "Show as a list"}
      onClick={() => setPrefs({ list_view: !list })}
    />
  );
}

const artistOf = (t: Track) => t.album_artist || t.artist || "Unknown artist";

function albumGroups(tracks: Track[]): Group[] {
  const groups = new Map<string, Group>();
  for (const t of tracks) {
    if (!t.album) continue;
    const artist = artistOf(t);
    const key = `${artist}\n${t.album}`;
    if (!groups.has(key)) {
      groups.set(key, {
        key,
        name: t.album,
        note: artist,
        cover: t.path,
        view: { page: "album", artist, album: t.album },
      });
    }
  }
  return [...groups.values()];
}

function artistGroups(tracks: Track[]): Group[] {
  const groups = new Map<string, { first: Track; songs: number }>();
  for (const t of tracks) {
    const known = groups.get(artistOf(t));
    if (known) known.songs++;
    else groups.set(artistOf(t), { first: t, songs: 1 });
  }
  return [...groups].map(([artist, g]) => ({
    key: artist,
    name: artist,
    note: count(g.songs, "song"),
    cover: g.first.path,
    view: { page: "artist", artist },
  }));
}

export function Heading({ title, note, children }: { title: string; note?: string; children?: React.ReactNode }) {
  return (
    <header className="mb-5 flex flex-wrap items-end gap-3">
      <div className="mr-auto min-w-0">
        <h1 className="font-display truncate text-3xl">{title}</h1>
        {note && <p className="text-mist mt-1">{note}</p>}
      </div>
      {children}
    </header>
  );
}

function Welcome({ go }: { go: (v: View) => void }) {
  const { run, acceptPrefs, prefs, scan } = useStore();
  if (scan !== null) return <p className="text-mist">Looking for music…</p>;
  return (
    <section className="card mx-auto mt-16 max-w-lg rounded-3xl p-8 text-center">
      <h1 className="font-display text-2xl">Add your music</h1>
      <p className="text-mist mx-auto mt-2 mb-6 max-w-sm">
        {prefs.folders.length
          ? "No songs were found in your folders. Add another one that has MP3, FLAC, M4A, OGG or WAV files."
          : "Choose a folder with your songs. Diver plays them from where they are and never changes the files."}
      </p>
      <div className="flex justify-center gap-3">
        <Button main onClick={() => void run(api.addFolder()).then((p) => p && acceptPrefs(p))}>
          Choose folder
        </Button>
        <Button onClick={() => go({ page: "transfer" })}>Transfer playlists</Button>
      </div>
    </section>
  );
}

/** The first four different covers of a playlist, as one picture. */
function Collage({ rows, name }: { rows: Row[]; name: string }) {
  const four = [...new Map(rows.filter((r) => r.path).map((r) => [r.album || r.title, r])).values()].slice(0, 4);
  if (four.length < 4) {
    return <Cover path={four[0]?.path} name={name} size={320} className="size-44 rounded-2xl" />;
  }
  return (
    <div className="grid size-44 shrink-0 grid-cols-2 overflow-hidden rounded-2xl">
      {four.map((r) => (
        <Cover key={r.key} path={r.path} name={r.album || r.title} size={160} className="size-22" />
      ))}
    </div>
  );
}

/** For example "1 hr 12 min". */
function duration(seconds: number): string {
  if (seconds < 60) return `${Math.round(seconds)} sec`;
  const minutes = Math.round(seconds / 60);
  const hours = Math.floor(minutes / 60);
  return hours ? `${hours.toLocaleString()} hr ${minutes % 60} min` : `${minutes} min`;
}

const SORTS = {
  added: null,
  title: (a: Row, b: Row) => a.title.localeCompare(b.title),
  artist: (a: Row, b: Row) => a.artist.localeCompare(b.artist),
  length: (a: Row, b: Row) => a.seconds - b.seconds,
};

function Stats() {
  const { byPath, run } = useStore();
  const [heard, setHeard] = useState<Listening | null>(null);
  useEffect(() => {
    void run(api.listening()).then((l) => l && setHeard(l));
  }, [run]);
  if (!heard) return null;
  const songs = heard.songs.flatMap(([path, times]) => {
    const t = byPath.get(path);
    return t ? [{ ...rowOf(t), note: count(times, "play") }] : [];
  });
  const most = heard.artists[0]?.[1] ?? 1;
  return (
    <>
      <Heading title="Your listening" note="The last 30 days. This stays on your computer." />
      {songs.length ? (
        <div className="space-y-9">
          <p>
            <span className="font-display block text-6xl">{duration(heard.seconds)}</span>
            <span className="text-mist">of music</span>
          </p>
          <section>
            <h2 className="font-display mb-4 text-2xl">Top songs</h2>
            <SongList rows={songs} />
          </section>
          <section>
            <h2 className="font-display mb-4 text-2xl">Top artists</h2>
            <ol className="space-y-3">
              {heard.artists.map(([name, times]) => (
                <li key={name}>
                  <span className="mb-1.5 flex justify-between gap-4">
                    <span className="truncate font-medium">{name}</span>
                    <span className="text-mist shrink-0 text-[13px]">{count(times, "play")}</span>
                  </span>
                  <span className="block h-1.5 rounded-full bg-white/8">
                    <span className="bg-accent block h-full rounded-full" style={{ width: `${(times / most) * 100}%` }} />
                  </span>
                </li>
              ))}
            </ol>
          </section>
        </div>
      ) : (
        <p className="text-mist">Listen to a few songs and your favourites show up here.</p>
      )}
    </>
  );
}

function PlaylistPage({ list, go }: { list: Playlist; go: (v: View) => void }) {
  const { byPath, run, toast, player } = useStore();
  const [find, setFind] = useState("");
  const [sort, setSort] = useState<keyof typeof SORTS>("added");
  const [dialog, setDialog] = useState<"rename" | "delete" | null>(null);
  const [name, setName] = useState(list.name);
  const rows = useMemo(
    () =>
      list.entries.map((e: Entry, i): Row => {
        const file = e.path ? byPath.get(e.path) : undefined;
        return { ...(file ?? e), key: String(i), path: file?.path ?? null };
      }),
    [list.entries, byPath],
  );
  // Each row's key is its place in the playlist, whatever the order shown.
  const shown = useMemo(() => {
    const words = find.toLowerCase().split(/\s+/).filter(Boolean);
    const hits = rows.filter((r) => {
      const text = `${r.title} ${r.artist} ${r.album}`.toLowerCase();
      return words.every((w) => text.includes(w));
    });
    const by = SORTS[sort];
    return by ? hits.sort(by) : hits;
  }, [rows, find, sort]);
  const playable = shown.flatMap((r) => (r.path ? [r.path] : []));
  const missing = rows.filter((r) => !r.path).length;
  const length = rows.reduce((sum, r) => sum + r.seconds, 0);
  const shuffle = async () => {
    await api.setModes(true, player.repeat);
    const from = Math.floor(Math.random() * playable.length);
    await api.play([...playable.slice(from), ...playable.slice(0, from)], null);
  };
  return (
    <>
      <header className="relative mb-6 flex items-end gap-6 overflow-hidden rounded-3xl p-5">
        <div className="absolute inset-0 opacity-35 blur-3xl" aria-hidden="true">
          <Cover path={playlistCover(list)} name={list.name} size={96} className="size-full" />
        </div>
        <button
          type="button"
          aria-label="Change picture"
          onClick={() => void run(api.pickPicture(list.id))}
          className="lift group relative rounded-2xl"
        >
          {list.picture === null ? (
            <Collage rows={rows} name={list.name} />
          ) : (
            <Cover path={playlistCover(list)} name={list.name} size={640} className="size-44 rounded-2xl" />
          )}
          <span className="reveal absolute inset-0 grid place-items-center rounded-2xl bg-black/55 font-semibold">
            Change picture
          </span>
        </button>
        <div className="relative min-w-0 flex-1 pb-1">
          <h1 className="font-display line-clamp-2 text-5xl leading-tight">{list.name}</h1>
          <p className="mt-2 text-white/75">
            {count(rows.length, "song")}
            {length > 0 && `, ${duration(length)}`}
            {missing > 0 && ` (${missing.toLocaleString()} not in your library yet)`}
          </p>
        </div>
      </header>
      <div className="relative z-20 mb-5 flex flex-wrap items-center gap-2">
        <Button main disabled={!playable.length} onClick={() => void run(api.play(playable, null))}>
          Play all
        </Button>
        <IconButton icon="shuffle" label="Shuffle play" disabled={!playable.length} onClick={() => void run(shuffle())} />
        <label className="text-mist focus-within:border-accent ml-auto flex w-52 items-center gap-2 rounded-full border border-white/10 bg-white/6 px-3.5">
          <Icon name="search" size={15} />
          <input
            type="search"
            value={find}
            aria-label="Search in this playlist"
            placeholder="Search in playlist"
            onChange={(e) => setFind(e.target.value)}
            className="text-frost placeholder:text-mist w-full min-w-0 bg-transparent py-1.5 outline-none"
          />
        </label>
        <IconButton
          icon="list"
          label="Add all to the queue"
          disabled={!playable.length}
          onClick={() => void run(api.queueAdd(playable, false).then(() => toast("Added to the queue")))}
        />
        <select
          aria-label="Sort by"
          value={sort}
          onChange={(e) => setSort(e.target.value as keyof typeof SORTS)}
          className="rounded-full border border-white/10 bg-[#1b1b21] px-3 py-1.5"
        >
          <option value="added">Order added</option>
          <option value="title">Title</option>
          <option value="artist">Artist</option>
          <option value="length">Length</option>
        </select>
        <Menu
          label="Playlist options"
          items={[
            { name: "Rename", run: () => setDialog("rename") },
            { name: "Change picture", run: () => void run(api.pickPicture(list.id)) },
            ...(list.picture === null
              ? []
              : [{ name: "Use song covers", run: () => void run(api.clearPicture(list.id)) }]),
            {
              name: "Export",
              disabled: !rows.length,
              run: () => void run(api.exportPlaylist(list.id)).then((saved) => saved && toast("Playlist exported")),
            },
            { name: "Delete", run: () => setDialog("delete") },
          ]}
        />
      </div>
      {rows.length > 0 && !shown.length ? (
        <p className="text-mist">No song in this playlist matches “{find.trim()}”.</p>
      ) : rows.length ? (
        <SongList
          rows={shown}
          onRemove={(i) => {
            const row = shown[i];
            if (row) void run(api.playlistRemove(list.id, Number(row.key)));
          }}
        />
      ) : (
        <p className="text-mist">This playlist is empty. Use a song's options to add it here.</p>
      )}
      {dialog === "rename" && (
        <Modal title="Rename playlist" onClose={() => setDialog(null)}>
          <form
            className="flex gap-3 px-6 pb-6"
            onSubmit={(e) => {
              e.preventDefault();
              void run(api.renamePlaylist(list.id, name));
              setDialog(null);
            }}
          >
            <input
              autoFocus
              value={name}
              maxLength={120}
              aria-label="Playlist name"
              onChange={(e) => setName(e.target.value)}
              className="min-w-0 flex-1 rounded-xl bg-white/8 px-4 py-2 outline-none"
            />
            <button type="submit" disabled={!name.trim()} className="bg-accent rounded-full text-white px-4 font-semibold">
              Save
            </button>
          </form>
        </Modal>
      )}
      {dialog === "delete" && (
        <Modal title={`Delete “${list.name}”?`} onClose={() => setDialog(null)}>
          <p className="text-mist px-6">The playlist is removed for good. Your music files aren't touched.</p>
          <div className="flex justify-end gap-3 p-6">
            <Button onClick={() => setDialog(null)}>Keep it</Button>
            <Button
              main
              onClick={() => {
                void run(api.deletePlaylist(list.id));
                go({ page: "playlists" });
              }}
            >
              Delete playlist
            </Button>
          </div>
        </Modal>
      )}
    </>
  );
}

export function LibraryPage({ view, search, go }: { view: View; search: string; go: (v: View) => void }) {
  const { library, byPath, run } = useStore();
  const { tracks } = library;
  const found = useMemo(() => {
    const parts = search.toLowerCase().split(/\s+/).filter(Boolean);
    if (!parts.length) return tracks;
    return tracks.filter((t) => {
      const text = `${t.title} ${t.artist} ${t.album} ${t.album_artist}`.toLowerCase();
      return parts.every((p) => text.includes(p));
    });
  }, [tracks, search]);
  const albums = useMemo(() => albumGroups(found), [found]);

  if (view.page === "home") return <HomePage go={go} />;
  if (view.page === "online") return <OnlinePage kind={view.kind} id={view.id} />;
  if (view.page === "mix") return <OnlinePage kind="mix" id={view.genre} />;
  if (view.page === "stats") return <Stats />;
  if (view.page === "recent") {
    const recent = library.recent.flatMap((p) => byPath.get(p) ?? []);
    return (
      <>
        <Heading title="Recently played" />
        {recent.length ? (
          <SongList rows={recent.map(rowOf)} />
        ) : (
          <p className="text-mist">Songs you play show up here.</p>
        )}
      </>
    );
  }
  if (view.page === "liked") {
    const liked = library.liked.flatMap((p) => byPath.get(p) ?? []);
    return (
      <>
        <Heading title="Liked songs" note={count(liked.length, "song")}>
          <Button main disabled={!liked.length} onClick={() => void run(api.play(liked.map((t) => t.path), null))}>
            Play all
          </Button>
        </Heading>
        {liked.length ? (
          <SongList rows={liked.map(rowOf)} />
        ) : (
          <p className="text-mist">Press the heart next to a song and it shows up here.</p>
        )}
      </>
    );
  }
  if (view.page === "playlists") {
    const create = async () => {
      const id = await run(api.createPlaylist("New playlist", []));
      if (id !== undefined) go({ page: "playlist", id });
    };
    const groups = library.playlists.map(
      (p): Group => ({
        key: String(p.id),
        name: p.name,
        note: count(p.entries.length, "song"),
        cover: playlistCover(p),
        view: { page: "playlist", id: p.id },
      }),
    );
    return (
      <>
        <Heading title="Playlists">
          <ViewSwitch />
          <Button main onClick={() => void create()}>
            New playlist
          </Button>
        </Heading>
        {groups.length ? <Groups groups={groups} go={go} /> : <p className="text-mist">You have no playlists yet.</p>}
      </>
    );
  }
  if (view.page === "playlist") {
    const list = library.playlists.find((p) => p.id === view.id);
    return list ? <PlaylistPage key={list.id} list={list} go={go} /> : null;
  }
  if (!tracks.length) return <Welcome go={go} />;
  if (search.trim() && !found.length) {
    return <p className="text-mist">Nothing in your library matches “{search.trim()}”.</p>;
  }

  const songs = (title: string, list: Track[], note = count(list.length, "song")) => (
    <>
      <Heading title={title} note={note}>
        <Button main onClick={() => void run(api.play(list.map((t) => t.path), null))}>
          Play all
        </Button>
      </Heading>
      <SongList rows={list.map(rowOf)} />
    </>
  );

  switch (view.page) {
    case "albums":
      return (
        <>
          <Heading title="Albums" note={count(albums.length, "album")}>
            <ViewSwitch />
          </Heading>
          <Groups groups={albums} go={go} />
        </>
      );
    case "artists":
      return (
        <>
          <Heading title="Artists">
            <ViewSwitch />
          </Heading>
          <Groups groups={artistGroups(found)} go={go} />
        </>
      );
    case "album":
      return songs(
        view.album,
        found.filter((t) => t.album === view.album && artistOf(t) === view.artist),
        view.artist,
      );
    case "artist":
      return songs(view.artist, found.filter((t) => artistOf(t) === view.artist));
    default:
      return songs("Your files", found);
  }
}

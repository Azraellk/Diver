import { useEffect, useState } from "react";
import { Button, Cover } from "../components/ui";
import { api, type Card, type Listing } from "../ipc";
import { useStore } from "../store";
import { fits } from "./endless";
import { SongList, rowOf, type Group } from "./library";

type Kind = "artist" | "album" | "playlist";

/** Cards for online artists, albums and playlists. */
export const onlineGroups = (kind: Kind, cards: Card[]): Group[] =>
  cards.map((c) => ({
    key: c.id,
    name: c.name,
    note: c.note,
    src: c.cover,
    view: { page: "online", kind, id: c.id },
  }));

export function Skeleton({ rows }: { rows: number }) {
  return (
    <div role="status" aria-label="Loading" className="space-y-1">
      {Array.from({ length: rows }, (_, i) => (
        <div key={i} className="flex h-[50px] items-center gap-3 px-2">
          <div className="skeleton size-10 rounded-lg" />
          <div className="flex-1 space-y-2">
            <div className="skeleton h-3 w-2/5 rounded" />
            <div className="skeleton h-3 w-1/4 rounded" />
          </div>
        </div>
      ))}
    </div>
  );
}

/** An online list: null while it loads, undefined if it couldn't be loaded. */
function useListing(kind: string, id: string) {
  const { run, learn } = useStore();
  const [list, setList] = useState<Listing | null | undefined>(null);
  useEffect(() => {
    let live = true;
    setList(null);
    void run(kind === "mix" ? api.mix(id) : api.listing(kind, id)).then((l) => {
      if (!live) return;
      if (l) learn(l.songs);
      setList(l);
    });
    return () => {
      live = false;
    };
  }, [kind, id, run, learn]);
  return list;
}

/** For a mix, the id is a genre. */
export function OnlinePage({ kind, id }: { kind: Kind | "mix"; id: string }) {
  const { run, toast, taste } = useStore();
  const list = useListing(kind, id);
  if (list === null) return <Skeleton rows={8} />;
  if (!list) return <p className="text-mist">This page couldn't be loaded. Go back and try again.</p>;
  const songs = kind === "mix" ? list.songs.filter((s) => fits(s, taste)) : list.songs;
  const paths = songs.map((s) => s.path);
  const save = async () => {
    const made = await run(api.createPlaylist(list.name, paths));
    if (made !== undefined) toast("Saved to your playlists");
  };
  return (
    <>
      <div className="mb-6 flex items-end gap-5">
        <Cover
          src={list.cover || undefined}
          path={songs[0]?.path}
          name={list.name}
          size={320}
          className={`size-36 ${kind === "artist" ? "rounded-full" : "rounded-2xl"}`}
        />
        <div className="min-w-0 flex-1">
          <h1 className="font-display truncate text-3xl">{list.name}</h1>
          <p className="text-mist mt-1 mb-4 truncate">{list.note}</p>
          <div className="flex gap-2">
            <Button main disabled={!paths.length} onClick={() => void run(api.play(paths, null))}>
              Play
            </Button>
            <Button disabled={!paths.length} onClick={() => void save()}>
              Save as playlist
            </Button>
          </div>
        </div>
      </div>
      <SongList rows={songs.map(rowOf)} />
    </>
  );
}

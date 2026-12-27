import { useState } from "react";
import { api, type Import } from "../ipc";
import { Button, count } from "../components/ui";
import { useStore } from "../store";

const SOURCES = [
  [
    "Spotify",
    "Export playlists as CSV with a tool such as Exportify, or ask Spotify for your account data and use its Playlist and YourLibrary JSON files.",
  ],
  ["Apple Music and iTunes", "In the desktop app, choose File, Library, Export Playlist. XML and text files both work."],
  [
    "YouTube Music, Deezer, Tidal and others",
    "Export as CSV with a playlist transfer service such as Soundiiz or TuneMyMusic.",
  ],
  ["Other desktop players", "Save the playlist as M3U, M3U8, PLS or XSPF."],
] as const;

export function TransferPage() {
  const { run, toast } = useStore();
  const [found, setFound] = useState<Import | null>(null);
  const [chosen, setChosen] = useState<Set<number>>(new Set());
  const [busy, setBusy] = useState(false);

  const pick = async () => {
    setBusy(true);
    const result = await run(api.importPick());
    setBusy(false);
    if (!result) return;
    setFound(result);
    setChosen(new Set(result.lists.keys()));
  };
  const save = async () => {
    setBusy(true);
    const saved = await run(api.importSave([...chosen].sort((a, b) => a - b)));
    setBusy(false);
    if (saved === undefined) return;
    toast(`${count(saved, "playlist")} transferred`);
    setFound(null);
  };

  return (
    <div className="mx-auto max-w-3xl">
      <h1 className="font-display text-3xl">Transfer playlists</h1>
      <p className="text-mist mt-1 mb-6 max-w-xl">
        Bring playlists from another app. Diver matches each song to a file in your library. Songs
        you don't have yet stay in the playlist and link up when you add them.
      </p>
      <Button main disabled={busy} onClick={() => void pick()}>
        Choose playlist files
      </Button>

      {found && (
        <section className="mt-6 space-y-3" aria-label="Playlists found">
          {found.problems.map((p) => (
            <p key={p} role="alert" className="rounded-2xl border border-amber-300/25 bg-amber-300/10 px-4 py-3">
              {p}
            </p>
          ))}
          {found.lists.map((l, i) => (
            <div key={i} className="card rounded-2xl px-4 py-3">
              <label className="flex items-center gap-3">
                <input
                  type="checkbox"
                  className="accent-accent size-4"
                  checked={chosen.has(i)}
                  onChange={(e) => {
                    const next = new Set(chosen);
                    if (e.target.checked) next.add(i);
                    else next.delete(i);
                    setChosen(next);
                  }}
                />
                <span className="min-w-0 flex-1 truncate font-semibold">{l.name}</span>
                <span className="text-mist text-[13px]">
                  {l.found.toLocaleString()} of {count(l.total, "song")} matched
                </span>
              </label>
              {l.missing.length > 0 && (
                <details className="text-mist mt-2 pl-7 text-[13px]">
                  <summary className="cursor-pointer">Songs not in your library yet</summary>
                  <ul className="mt-2 max-h-48 space-y-1 overflow-y-auto">
                    {l.missing.map((m, n) => (
                      <li key={n} className="truncate">
                        {m.title}
                        {m.artist && `, ${m.artist}`}
                      </li>
                    ))}
                    {l.total - l.found > l.missing.length && (
                      <li>and {(l.total - l.found - l.missing.length).toLocaleString()} more</li>
                    )}
                  </ul>
                </details>
              )}
            </div>
          ))}
          {found.lists.length > 0 && (
            <div className="flex gap-3 pt-2">
              <Button main disabled={busy || !chosen.size} onClick={() => void save()}>
                {`Transfer ${count(chosen.size, "playlist")}`}
              </Button>
              <Button onClick={() => setFound(null)}>Cancel</Button>
            </div>
          )}
        </section>
      )}

      <h2 className="font-display mt-10 mb-3 text-lg">How to get your playlist files</h2>
      <dl className="grid gap-3 sm:grid-cols-2">
        {SOURCES.map(([name, how]) => (
          <div key={name} className="card rounded-2xl p-4">
            <dt className="font-semibold">{name}</dt>
            <dd className="text-mist mt-1 text-[13px] leading-relaxed">{how}</dd>
          </div>
        ))}
      </dl>
    </div>
  );
}

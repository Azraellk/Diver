import { useEffect, useRef, useState, type ReactNode } from "react";
import { Button, Choice, Cover, Icon, Modal } from "../components/ui";
import { api, type Listing, type OnlineTrack } from "../ipc";
import { currentTick, useStore } from "../store";
import { fits, mixes, startEndless, type Mood } from "./endless";
import { SongList, rowOf, type Group, type View } from "./library";
import { onlineGroups } from "./online";

/** Loads something online without messages: null at first, undefined if it failed. */
function useQuiet<T>(load: () => Promise<T>, songs: (value: T) => OnlineTrack[]) {
  const { learn } = useStore();
  const [value, setValue] = useState<T | null | undefined>(null);
  useEffect(() => {
    let live = true;
    load().then(
      (v) => {
        if (!live) return;
        learn(songs(v));
        setValue(v);
      },
      () => live && setValue(undefined),
    );
    return () => {
      live = false;
    };
    // Loaded once, when the page opens.
  }, [learn]);
  return value;
}

/** A waveform that keeps flowing, and moves with the bass. */
function Waves() {
  const { still } = useStore();
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const canvas = ref.current;
    const c = canvas?.getContext("2d");
    if (!canvas || !c) return;
    const scale = window.devicePixelRatio || 1;
    const [width, height] = [340, 190];
    canvas.width = width * scale;
    canvas.height = height * scale;
    c.scale(scale, scale);
    const colour = c.createLinearGradient(0, 0, width, 0);
    colour.addColorStop(0, "rgba(255,38,111,0)");
    colour.addColorStop(0.3, "#ff266f");
    colour.addColorStop(0.7, "#ff0055");
    colour.addColorStop(1, "rgba(255,0,85,0)");
    let level = 0;
    const draw = (t: number) => {
      const { bass } = currentTick();
      level += (bass - level) * 0.25;
      c.clearRect(0, 0, width, height);
      c.fillStyle = colour;
      for (let i = 0; i < 38; i++) {
        const x = i / 37;
        const wave = Math.sin(x * 9 + t * 1.1) * 0.5 + Math.sin(x * 21 - t * 1.7) * 0.3 + Math.sin(x * 4 - t * 0.6) * 0.4;
        const h = 6 + Math.abs(wave) * Math.sin(x * Math.PI) * (105 + level * 60);
        c.beginPath();
        c.roundRect(i * 9, (height - h) / 2, 4.5, h, 2.25);
        c.fill();
      }
    };
    draw(2);
    if (still) return;
    const timer = window.setInterval(() => !document.hidden && draw(performance.now() / 1000), 40);
    return () => window.clearInterval(timer);
  }, [still]);
  return <canvas ref={ref} aria-hidden="true" className="hidden h-[190px] w-[340px] shrink-0 @3xl:block" />;
}

function readMood(): Mood {
  const saved = localStorage.getItem("taste");
  return saved === "Familiar" || saved === "New" ? saved : "Balanced";
}

/** What the mix has learned, and a way to start over. */
function Learned() {
  const { taste, run, toast } = useStore();
  return (
    <div className="card mt-3 rounded-2xl px-4 py-3">
      <h3 className="font-semibold">What it has learned</h3>
      <p className="text-mist text-[13px]">
        {taste.artists.length
          ? "Finishing or liking songs adds artists here. Skipping early takes them out."
          : "Nothing yet. It learns as you finish, like and skip songs."}
      </p>
      {taste.artists.length > 0 && (
        <p className="mt-2">
          <span className="text-mist text-[13px]">Plays more: </span>
          {taste.artists.slice(0, 8).map((a) => a.name).join(", ")}
        </p>
      )}
      {taste.avoid.length > 0 && (
        <p className="mt-1">
          <span className="text-mist text-[13px]">Leaves out: </span>
          {taste.avoid.slice(0, 8).join(", ")}
        </p>
      )}
      {(taste.artists.length > 0 || taste.avoid.length > 0) && (
        <div className="mt-3">
          <Button onClick={() => void run(api.forgetTaste().then(() => toast("The mix starts learning again")))}>
            Start over
          </Button>
        </div>
      )}
    </div>
  );
}

function Hero() {
  const { learn, run, library } = useStore();
  const [mood, setMood] = useState(readMood);
  const [tuning, setTuning] = useState(false);
  const [busy, setBusy] = useState(false);
  const start = async () => {
    setBusy(true);
    await run(startEndless(library.tracks, mood, learn));
    setBusy(false);
  };
  return (
    <section aria-label="Endless mix" className="mb-9 flex items-center gap-6">
      <div className="min-w-0 flex-1">
        <h1 className="font-display text-6xl leading-none @3xl:text-7xl">Endless mix</h1>
        <p className="mt-3 mb-6 max-w-sm text-white/75">
          Full songs, starting from the artists you like. It changes with what you finish, like and skip.
        </p>
        <div className="flex gap-2">
          <button
            type="button"
            disabled={busy}
            onClick={() => void start()}
            className="lift bg-accent hover:bg-accent-hover flex h-12 w-40 items-center justify-center gap-2 rounded-2xl font-semibold text-white"
          >
            <Icon name="play" />
            {busy ? "Starting…" : "Play mix"}
          </button>
          <button
            type="button"
            title="Tune the mix"
            aria-label="Tune the mix"
            onClick={() => setTuning(true)}
            className="lift grid h-12 w-14 place-items-center rounded-2xl bg-white/10 hover:bg-white/18"
          >
            <Icon name="settings" size={20} />
          </button>
        </div>
      </div>
      <Waves />
      {tuning && (
        <Modal title="Tune the mix" onClose={() => setTuning(false)}>
          <div className="overflow-y-auto px-6 pb-6">
            <Choice
              label="What to play"
              hint="Used the next time you start the mix"
              value={mood}
              options={[
                ["Familiar", "Familiar"],
                ["Balanced", "Balanced"],
                ["New", "New to me"],
              ]}
              onChange={(t) => {
                setMood(t);
                localStorage.setItem("taste", t);
              }}
            />
            <Learned />
          </div>
        </Modal>
      )}
    </section>
  );
}

/** A titled row that scrolls sideways. */
function Shelf({ title, children }: { title: string; children: ReactNode }) {
  const row = useRef<HTMLDivElement>(null);
  const move = (by: number) => row.current?.scrollBy({ left: by * row.current.clientWidth * 0.8, behavior: "smooth" });
  return (
    <section className="group/shelf">
      <header className="mb-4 flex items-center gap-1">
        <h2 className="font-display mr-auto text-3xl">{title}</h2>
        {([-1, 1] as const).map((d) => (
          <button
            key={d}
            type="button"
            aria-label={`${title}: scroll ${d < 0 ? "back" : "on"}`}
            onClick={() => move(d)}
            className="text-mist hover:text-frost grid size-9 place-items-center rounded-full opacity-0 group-hover/shelf:opacity-100 hover:bg-white/10 focus-visible:opacity-100"
          >
            <Icon name={d < 0 ? "left" : "right"} />
          </button>
        ))}
      </header>
      <div ref={row} className="-mx-1 flex gap-4 overflow-x-auto px-1 pt-1 pb-2 [scrollbar-width:none]">
        {children}
      </div>
    </section>
  );
}

const TILE = "tile w-44 shrink-0 text-left";

function Tile({ group, round, go }: { group: Group; round?: boolean; go: (v: View) => void }) {
  return (
    <button type="button" className={`${TILE} group`} onClick={() => go(group.view)}>
      <Cover
        path={group.cover}
        src={group.src}
        name={group.name}
        size={320}
        className={`mb-3 size-44 transition group-hover:brightness-115 ${round ? "rounded-full" : "rounded-2xl"}`}
      />
      <span className={`block truncate font-semibold ${round ? "text-center" : ""}`}>{group.name}</span>
      <span className={`text-mist block truncate text-[13px] ${round ? "text-center" : ""}`}>{group.note}</span>
    </button>
  );
}

function MixTile({ mix, go }: { mix: Listing; go: (v: View) => void }) {
  const { taste } = useStore();
  const [first, ...others] = mix.songs.filter((s) => s.cover && fits(s, taste));
  return (
    <button type="button" className={`${TILE} group`} onClick={() => go({ page: "mix", genre: mix.name })}>
      <span className="relative mb-3 block size-44 overflow-hidden rounded-2xl transition group-hover:brightness-115">
        <Cover path={first?.path} name={mix.name} size={320} className="absolute inset-0 size-full" />
        <span className="absolute inset-0 bg-linear-to-t from-black/85 via-black/20 to-transparent" />
        <span className="absolute bottom-3 left-3 flex -space-x-2.5">
          {others.slice(0, 3).map((s) => (
            <Cover key={s.path} path={s.path} name="" size={96} className="size-10 rounded-full ring-2 ring-black/60" />
          ))}
        </span>
      </span>
      <span className="block truncate font-semibold">{mix.name}</span>
      <span className="text-mist block truncate text-[13px]">{mix.note}</span>
    </button>
  );
}

export function HomePage({ go }: { go: (v: View) => void }) {
  const { library, byPath, run, player, prefs, keys } = useStore();
  const popular = useQuiet(api.popular, (p) => p.songs);
  const free = useQuiet(() => api.free(""), (songs) => songs);
  // Ordered by taste when the page opens, so the row holds still after that.
  const made = useQuiet(async () => mixes(await api.taste()), (all) => all.flatMap((m) => m.songs));
  const recent = library.recent.flatMap((p) => byPath.get(p) ?? []);
  const last = recent[0];

  return (
    <div className="@container">
      <Hero />
      <div className="space-y-9">
        {last && !player.path && (
          <section className="card flex items-center gap-4 rounded-2xl p-3 pr-5">
            <Cover path={last.path} name={last.album || last.title} size={160} className="size-16 rounded-xl" />
            <div className="min-w-0 flex-1">
              <h2 className="text-mist text-[13px]">Continue listening</h2>
              <p className="truncate font-semibold">{last.title}</p>
              <p className="text-mist truncate text-[13px]">{last.artist}</p>
            </div>
            <Button main onClick={() => void run(api.play(recent.map((t) => t.path), null))}>
              Continue
            </Button>
          </section>
        )}
        {made === undefined && popular === undefined && (
          <p className="text-mist">Connect to the internet to see mixes and popular albums.</p>
        )}
        {made !== undefined && (
          <Shelf title="Your mixes">
            {made === null
              ? Array.from({ length: 6 }, (_, i) => <div key={i} className="skeleton h-60 w-44 shrink-0 rounded-2xl" />)
              : made.map((m) => <MixTile key={m.name} mix={m} go={go} />)}
          </Shelf>
        )}
        {free && free.length > 0 && (
          <section>
            <h2 className="font-display mb-4 text-3xl">Trending, plays in full</h2>
            <SongList rows={free.slice(0, 8).map(rowOf)} />
          </section>
        )}
        {recent.length > 0 && (
          <section>
            <header className="mb-4 flex items-center">
              <h2 className="font-display mr-auto text-3xl">Recently played</h2>
              <Button onClick={() => go({ page: "recent" })}>Show all</Button>
            </header>
            <SongList rows={recent.slice(0, 5).map(rowOf)} />
          </section>
        )}
        {popular && (
          <p className="text-mist border-t border-white/10 pt-7 text-[13px]">
            {prefs.youtube && keys.youtube
              ? "From the charts. Songs that aren't in your files, on Audius or on Jamendo play in a small YouTube player."
              : "From the charts. These songs play if you have the files, or if the artist shares them for free."}
          </p>
        )}
        {popular && popular.albums.length > 0 && (
          <Shelf title="Top albums">
            {onlineGroups("album", popular.albums).map((g) => (
              <Tile key={g.key} group={g} go={go} />
            ))}
          </Shelf>
        )}
        {popular && popular.artists.length > 0 && (
          <Shelf title="Top artists">
            {onlineGroups("artist", popular.artists).map((g) => (
              <Tile key={g.key} group={g} round go={go} />
            ))}
          </Shelf>
        )}
        {popular && popular.playlists.length > 0 && (
          <Shelf title="Playlists to try">
            {onlineGroups("playlist", popular.playlists).map((g) => (
              <Tile key={g.key} group={g} go={go} />
            ))}
          </Shelf>
        )}
        {popular && (
          <section>
            <h2 className="font-display mb-4 text-3xl">Popular now</h2>
            <SongList rows={popular.songs.map(rowOf)} />
          </section>
        )}
      </div>
    </div>
  );
}

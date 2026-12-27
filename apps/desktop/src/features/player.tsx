import { useEffect, useRef, useState, type CSSProperties } from "react";
import { api, type Lyrics, type Repeat, type Track } from "../ipc";
import { isOnline } from "../components/covers";
import { Glass } from "../components/Glass";
import { Bars, Cover, Heart, IconButton, WindowButtons, time } from "../components/ui";
import { useStore, useTick } from "../store";
import { RowMenu } from "./library";

/** The song that is loaded. Every part of the player reads it from here. */
export function useCurrent(): Track | undefined {
  const { player, byPath } = useStore();
  return player.path ? byPath.get(player.path) : undefined;
}

/** The seek bar: an outline of the song's loudness that fills as it plays. */
function SeekBar({ path }: { path: string }) {
  const { run } = useStore();
  const ref = useRef<HTMLCanvasElement>(null);
  const [outline, setOutline] = useState<number[]>([]);
  const [drag, setDrag] = useState<number | null>(null);
  const [width, setWidth] = useState(0);
  const length = useTick((t) => t.length);
  const position = useTick((t) => Math.round(t.position * 10) / 10);
  const part = drag ?? (length > 0 ? Math.min(1, position / length) : 0);

  useEffect(() => {
    let live = true;
    setOutline([]);
    // Without an outline the bar still works; it is just flat.
    api.outline(path).then((o) => live && setOutline(o), () => undefined);
    return () => {
      live = false;
    };
  }, [path]);

  useEffect(() => {
    if (!ref.current) return;
    const watch = new ResizeObserver((e) => setWidth(e[0]?.contentRect.width ?? 0));
    watch.observe(ref.current);
    return () => watch.disconnect();
  }, []);

  useEffect(() => {
    const canvas = ref.current;
    const c = canvas?.getContext("2d");
    if (!canvas || !c || !width) return;
    const scale = window.devicePixelRatio || 1;
    const height = 34;
    canvas.width = width * scale;
    canvas.height = height * scale;
    c.scale(scale, scale);
    const bars = Math.floor(width / 4);
    const draw = () => {
      c.beginPath();
      for (let i = 0; i < bars; i++) {
        const v = outline[Math.floor((i / bars) * outline.length)] ?? 20;
        const h = Math.max(2.5, (v / 255) * height);
        c.roundRect(i * 4, (height - h) / 2, 2.4, h, 1.2);
      }
      c.fill();
    };
    c.fillStyle = "rgba(255,240,245,0.34)";
    draw();
    // The played part is cut to the exact position, so it moves smoothly.
    c.beginPath();
    c.rect(0, 0, part * width, height);
    c.clip();
    c.clearRect(0, 0, width, height);
    c.fillStyle = "#ff266f";
    draw();
  }, [outline, part, width]);

  const at = (e: React.PointerEvent) => {
    const box = e.currentTarget.getBoundingClientRect();
    return Math.min(1, Math.max(0, (e.clientX - box.left) / box.width));
  };
  const go = (seconds: number) => void run(api.seek(seconds));

  return (
    <div className="flex w-full items-center gap-3">
      <span className="w-11 text-right text-xs text-white/75 tabular-nums">
        {time(drag === null ? position : drag * length)}
      </span>
      <canvas
        ref={ref}
        role="slider"
        tabIndex={0}
        aria-label="Song position"
        aria-valuemin={0}
        aria-valuemax={Math.round(length)}
        aria-valuenow={Math.round(position)}
        aria-valuetext={time(position)}
        className="h-[34px] min-w-0 flex-1 cursor-pointer rounded"
        onPointerDown={(e) => {
          e.currentTarget.setPointerCapture(e.pointerId);
          setDrag(at(e));
        }}
        onPointerMove={(e) => drag !== null && setDrag(at(e))}
        onPointerUp={(e) => {
          go(at(e) * length);
          setDrag(null);
        }}
        onPointerCancel={() => setDrag(null)}
        onKeyDown={(e) => {
          const step = { ArrowLeft: -5, ArrowRight: 5 }[e.key];
          if (!step) return;
          e.preventDefault();
          e.stopPropagation();
          go(Math.max(0, position + step));
        }}
      />
      <span className="w-11 text-xs text-white/75 tabular-nums">{time(length)}</span>
    </div>
  );
}

function Transport() {
  const { player, run } = useStore();
  const idle = !player.path;
  const cycle: Record<Repeat, Repeat> = { Off: "All", All: "One", One: "Off" };
  const repeatName = { Off: "Repeat is off", All: "Repeating the queue", One: "Repeating this song" };
  return (
    <div className="flex items-center gap-1.5">
      <IconButton
        icon="shuffle"
        label={player.shuffle ? "Shuffle is on" : "Shuffle is off"}
        on={player.shuffle}
        onClick={() => void run(api.setModes(!player.shuffle, player.repeat))}
      />
      <IconButton icon="back" label="Previous" disabled={idle} onClick={() => void run(api.skip(false))} />
      <button
        type="button"
        aria-label={player.playing ? "Pause" : "Play"}
        disabled={idle}
        onClick={() => void run(api.toggle())}
        className="lift bg-accent hover:bg-accent-hover relative mx-1 size-11 rounded-full text-white shadow-[0_0_24px_rgb(255_0_85/0.35)]"
      >
        {/* Both icons are there, so one can turn into the other. */}
        {(["M8 5v14l11-7z", "M7 5h4v14H7zM13 5h4v14h-4z"] as const).map((d, i) => (
          <svg
            key={d}
            width="22"
            height="22"
            viewBox="0 0 24 24"
            fill="currentColor"
            aria-hidden="true"
            className={`absolute inset-0 m-auto transition duration-200 ${player.playing === (i === 1) ? "" : "scale-50 rotate-45 opacity-0"}`}
          >
            <path d={d} />
          </svg>
        ))}
      </button>
      <IconButton icon="next" label="Next" disabled={idle} onClick={() => void run(api.skip(true))} />
      <span className="relative">
        <IconButton
          icon="repeat"
          label={repeatName[player.repeat]}
          on={player.repeat !== "Off"}
          onClick={() => void run(api.setModes(player.shuffle, cycle[player.repeat]))}
        />
        {player.repeat === "One" && (
          <span className="text-accent pointer-events-none absolute top-1 right-1 text-[10px] font-bold">1</span>
        )}
      </span>
    </div>
  );
}

function Volume() {
  const { prefs, setPrefs } = useStore();
  const before = useRef(0.8);
  const muted = prefs.volume === 0;
  return (
    <div className="flex items-center">
      <IconButton
        icon={muted ? "muted" : "volume"}
        label={muted ? "Unmute" : "Mute"}
        onClick={() => {
          if (!muted) before.current = prefs.volume;
          setPrefs({ volume: muted ? before.current : 0 });
        }}
      />
      <input
        type="range"
        aria-label="Volume"
        className="slider w-20 min-w-0"
        style={{ "--part": prefs.volume } as CSSProperties}
        min={0}
        max={1}
        step={0.01}
        value={prefs.volume}
        onChange={(e) => setPrefs({ volume: Number(e.target.value) })}
      />
    </div>
  );
}

export type Side = "queue" | "lyrics" | null;

interface BarProps {
  side: Side;
  setSide: (s: Side) => void;
  onMini: () => void;
  onFull: () => void;
}

export function PlayerBar({ side, setSide, onMini, onFull }: BarProps) {
  const { liked, like } = useStore();
  const track = useCurrent();
  const toggle = (s: "queue" | "lyrics") => setSide(side === s ? null : s);
  return (
    <Glass
      as="footer"
      label="Player"
      vivid={0.85}
      className="grid min-h-[84px] shrink-0 grid-cols-[minmax(0,1fr)_minmax(0,1.7fr)_minmax(0,1fr)] items-center gap-5 px-4 py-3"
    >
      {track ? (
        <div key={track.path} className="arrive flex min-w-0 items-center gap-3">
          <button type="button" aria-label="Open the full player" onClick={onFull} className="lift shrink-0 rounded-xl">
            <Cover path={track.path} name={track.album || track.title} size={160} className="size-14 rounded-xl" />
          </button>
          <div className="min-w-0">
            <div className="truncate font-semibold">{track.title}</div>
            <div className="truncate text-[13px] text-white/75">{track.artist || "Unknown artist"}</div>
          </div>
          <Heart on={liked.has(track.path)} title={track.title} onClick={() => like(track.path)} />
        </div>
      ) : (
        <span className="text-white/75">Nothing playing</span>
      )}
      <div className="flex min-w-0 flex-col items-center gap-1">
        <Transport />
        {track && <SeekBar path={track.path} />}
      </div>
      <div className="flex min-w-0 items-center justify-end">
        <IconButton icon="words" label="Lyrics" on={side === "lyrics"} onClick={() => toggle("lyrics")} />
        <IconButton icon="list" label="Queue" on={side === "queue"} onClick={() => toggle("queue")} />
        <IconButton icon="mini" label="Mini player" onClick={onMini} />
        <IconButton icon="expand" label="Full player" disabled={!track} onClick={onFull} />
        <Volume />
      </div>
    </Glass>
  );
}

/** The song's cover. */
function Stage({ track, className }: { track: Track; className: string }) {
  const { player } = useStore();
  return (
    <div className={`relative overflow-hidden ${className}`}>
      <Cover path={track.path} name={track.album || track.title} size={640} className="size-full" />
      {player.loading && player.playing && (
        <p role="status" className="absolute inset-0 grid place-items-center bg-black/55 text-center text-[13px]">
          <span className="flex items-center gap-2">
            <Bars playing /> Finding the song…
          </span>
        </p>
      )}
    </div>
  );
}

/** Says where an online song comes from, and opens its page there. */
function Source() {
  const { player, run } = useStore();
  if (!player.source) return null;
  return (
    <button
      type="button"
      title={`Open this song on ${player.source}`}
      onClick={() => void run(api.openSource())}
      className="lift mt-2 rounded-full bg-white/10 px-2.5 py-0.5 text-xs font-semibold text-white/85 hover:bg-white/18"
    >
      From {player.source}
    </button>
  );
}

/** Hides YouTube's player, which pauses the song, or brings both back. */
function HideVideo({ short }: { short?: boolean }) {
  const { player, run } = useStore();
  if (!player.video) return null;
  const hidden = player.video_hidden;
  return (
    <button
      type="button"
      title={hidden ? "Shows the player and goes on with the song" : "Pauses the song. YouTube only lets it play while the player shows."}
      onClick={() => void run(api.showVideo(hidden))}
      className="lift mt-2 rounded-full bg-white/10 px-2.5 py-0.5 text-xs font-semibold text-white/85 hover:bg-white/18"
    >
      {hidden ? (short ? "Show" : "Show and play") : short ? "Hide" : "Hide and pause"}
    </button>
  );
}

/** Room for YouTube's player, at the smallest size its rules allow. */
function VideoSpot() {
  const { player } = useStore();
  if (!player.video || player.video_hidden) return null;
  return <div data-video-slot className="size-[200px] shrink-0 bg-black" />;
}

/** The song playing now, on the right. Always shows what the player bar shows. */
export function NowPlaying({ compact }: { compact: boolean }) {
  const { liked, like, player } = useStore();
  const track = useCurrent();
  if (!track) return null;
  const video = player.video !== null && !player.video_hidden;
  return (
    <Glass as="aside" label="Now playing" vivid={0.6} className="shrink-0 p-3.5">
      {/* With the queue or lyrics below, the video leaves no room for both. */}
      {!(compact && video) && (
        <Stage
          track={track}
          className={`mb-3 w-full rounded-lg ${video ? "h-[min(260px,calc(100vh-500px))]" : "h-[260px]"}`}
        />
      )}
      <div className="flex gap-3">
        <div key={track.path} className={`arrive flex min-w-0 flex-1 gap-2 pl-1 ${video ? "flex-col" : "items-center"}`}>
          <div className="min-w-0 flex-1">
            <div className="line-clamp-3 font-semibold break-words">{track.title}</div>
            <div className="line-clamp-2 text-[13px] text-white/75">{track.artist || "Unknown artist"}</div>
            <div className="flex flex-wrap gap-x-1.5">
              <Source />
              <HideVideo />
            </div>
          </div>
          <Heart on={liked.has(track.path)} title={track.title} onClick={() => like(track.path)} />
        </div>
        <VideoSpot />
      </div>
    </Glass>
  );
}

function QueueList() {
  const { player, byPath, run } = useStore();
  const [drag, setDrag] = useState<number | null>(null);
  const [over, setOver] = useState<number | null>(null);
  const move = (from: number, to: number) => void run(api.queueMove(from, to));
  if (!player.queue.length) {
    return <p className="p-5 text-white/75">Your queue is empty. Play a song to start one.</p>;
  }
  return (
    <ol className="space-y-1 p-3">
      {player.queue.map((path, i) => {
        const t = byPath.get(path);
        const place = player.index + i;
        const title = t?.title ?? "Unavailable song";
        return (
          <li
            key={`${place}|${path}`}
            draggable={i > 0}
            onDragStart={() => setDrag(place)}
            onDragEnd={() => {
              setDrag(null);
              setOver(null);
            }}
            onDragOver={(e) => {
              if (drag === null || i === 0) return;
              e.preventDefault();
              setOver(place);
            }}
            onDrop={() => drag !== null && drag !== place && move(drag, place)}
            className={`row group flex items-center rounded-xl pr-1 ${i === 0 ? "bg-accent/20" : "hover:bg-white/8"} ${over === place && drag !== place ? "outline-accent outline-2" : ""} ${drag === place ? "opacity-40" : ""}`}
          >
            <button
              type="button"
              className="flex min-w-0 flex-1 items-center gap-3 p-2 text-left"
              onClick={() => void run(i ? api.queueJump(place) : api.toggle())}
              onKeyDown={(e) => {
                const by = { ArrowUp: -1, ArrowDown: 1 }[e.key];
                if (!by || !e.altKey || i === 0) return;
                e.preventDefault();
                move(place, place + by);
              }}
            >
              <span className="relative shrink-0">
                <Cover path={path} name={t?.album || title} size={96} className="size-10 rounded-lg" />
                {i === 0 && <Bars playing={player.playing} over />}
              </span>
              <span className="min-w-0">
                <span className="block truncate font-medium">{title}</span>
                <span className="block truncate text-xs text-white/70">{t?.artist}</span>
              </span>
            </button>
            {i > 0 && (
              <span className="reveal flex">
                <IconButton icon="up" size={14} label={`Move ${title} up`} disabled={i === 1} onClick={() => move(place, place - 1)} />
                <IconButton
                  icon="close"
                  size={14}
                  label={`Remove ${title} from the queue`}
                  onClick={() => void run(api.queueRemove(place))}
                />
              </span>
            )}
          </li>
        );
      })}
    </ol>
  );
}

function LyricsView({ path, large }: { path: string; large?: boolean }) {
  const { run, still, prefs } = useStore();
  const [words, setWords] = useState<Lyrics | "loading" | "failed">("loading");
  const line = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    let live = true;
    setWords("loading");
    // Said here instead of in a message, since the song plays fine without.
    api.lyrics(path).then(
      (w) => live && setWords(w),
      () => live && setWords("failed"),
    );
    return () => {
      live = false;
    };
  }, [path, prefs.online_lyrics]);
  const active = useTick((t) =>
    typeof words === "object" && words.synced ? words.lines.findLastIndex(([at]) => at <= t.position + 0.1) : -1,
  );
  useEffect(() => {
    line.current?.scrollIntoView({ block: "center", behavior: still ? "auto" : "smooth" });
  }, [active, still]);

  // In the full player the top fades out, so messages go further down.
  const note = `p-5 text-white/75 ${large ? "pt-[34vh] text-lg" : ""}`;
  if (words === "loading") return <p className={note}>Looking for lyrics…</p>;
  if (words === "failed") {
    return <p className={note}>Lyrics couldn't be loaded. Check your internet connection.</p>;
  }
  if (!words.lines.length) {
    return (
      <p className={note}>
        No lyrics were found for this song.
        {!isOnline(path) && " Put an .lrc file with the same name next to it to add some."}
      </p>
    );
  }
  return (
    <div className={`px-5 ${large ? "space-y-8 py-[32vh]" : "space-y-3 py-8"}`}>
      {words.lines.map(([at, text], i) =>
        words.synced ? (
          <button
            key={i}
            type="button"
            ref={i === active ? line : undefined}
            onClick={() => void run(api.seek(at))}
            className={`font-display block text-left leading-snug ${large ? "text-4xl font-semibold" : "text-xl"} ${i === active ? "text-frost" : "text-frost/35 hover:text-frost/65"}`}
          >
            {text || "\u266a"}
          </button>
        ) : (
          <p key={i} className={`leading-relaxed ${large ? "text-2xl" : ""}`}>
            {text || "\u00a0"}
          </p>
        ),
      )}
    </div>
  );
}

export function SidePanel({ side }: { side: "queue" | "lyrics" }) {
  const { player, run } = useStore();
  return (
    <Glass
      as="aside"
      label={side === "queue" ? "Queue" : "Lyrics"}
      vivid={0.45}
      className="flex min-h-0 flex-1 flex-col overflow-hidden"
    >
      <header className="flex h-14 shrink-0 items-center justify-between pr-4 pl-5">
        <h2 className="font-display text-lg">{side === "queue" ? "Up next" : "Lyrics"}</h2>
        {side === "queue" && player.queue.length > 1 && (
          <button
            type="button"
            onClick={() => void run(api.queueClear())}
            className="rounded-full bg-white/10 px-3 py-1 text-[13px] font-semibold hover:bg-white/18"
          >
            Clear
          </button>
        )}
      </header>
      <div key={side} className="page min-h-0 flex-1 overflow-y-auto">
        {side === "queue" ? (
          <QueueList />
        ) : player.path ? (
          <LyricsView path={player.path} />
        ) : (
          <p className="p-5 text-white/75">Play a song to see its lyrics.</p>
        )}
      </div>
    </Glass>
  );
}

/** The song over the whole window: cover and controls, next to large lyrics. */
export function FullPlayer({ onExit }: { onExit: () => void }) {
  const { liked, like } = useStore();
  const track = useCurrent();
  const [side, setSide] = useState<"lyrics" | "queue">("lyrics");
  const [adding, setAdding] = useState(false);
  useEffect(() => {
    // With a dialog open, Esc closes only that.
    const key = (e: KeyboardEvent) =>
      e.key === "Escape" && !document.querySelector("[role=dialog]:not(.leaving)") && onExit();
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [onExit]);
  if (!track) return null;
  return (
    <main aria-label="Full player" className="full fixed inset-0 z-20 flex flex-col overflow-clip bg-ink">
      {/* The song's own colours, drifting slowly behind everything. */}
      <div key={track.path} aria-hidden="true" className="ambient absolute -inset-1/4">
        <Cover path={track.path} name={track.album || track.title} size={96} className="size-full blur-[90px] saturate-150" />
      </div>
      <div aria-hidden="true" className="absolute inset-0 bg-ink/55" />
      <header data-tauri-drag-region="deep" className="relative flex h-14 shrink-0 items-center gap-1 px-3">
        <IconButton icon="down" size={22} label="Close the full player" onClick={onExit} />
        <span className="flex-1" />
        <IconButton icon="words" label="Show lyrics" on={side === "lyrics"} onClick={() => setSide("lyrics")} />
        <IconButton icon="list" label="Show queue" on={side === "queue"} onClick={() => setSide("queue")} />
        <span className="w-2" />
        <WindowButtons />
      </header>
      <div className="page relative grid min-h-0 flex-1 grid-cols-[minmax(0,5fr)_minmax(0,6fr)] gap-14 pr-10 pl-14">
        <section aria-label="Song" className="mx-auto flex w-full max-w-[min(420px,50vh)] flex-col justify-center pb-10">
          <Stage track={track} className="aspect-square w-full rounded-2xl shadow-[0_24px_70px_rgb(0_0_0/0.5)]" />
          <div key={track.path} className="arrive mt-6 mb-4 flex items-center gap-1">
            <div className="min-w-0 flex-1">
              <h1 className="font-display truncate text-2xl">{track.title}</h1>
              <p className="truncate text-white/75">{track.artist || "Unknown artist"}</p>
              <div className="flex gap-1.5">
                <Source />
                <HideVideo />
              </div>
            </div>
            <Heart on={liked.has(track.path)} title={track.title} onClick={() => like(track.path)} />
            <IconButton icon="plus" label={`Add ${track.title} to a playlist`} onClick={() => setAdding(true)} />
          </div>
          <SeekBar path={track.path} />
          <div className="mt-4 flex flex-col items-center gap-3">
            <Transport />
            <Volume />
          </div>
        </section>
        <section
          aria-label={side === "lyrics" ? "Lyrics" : "Queue"}
          className="flex min-h-0 flex-col gap-4 pb-6 min-[1400px]:flex-row"
        >
          <div
            key={side}
            className={`page min-h-0 min-w-0 flex-1 overflow-y-auto [scrollbar-width:none] ${side === "lyrics" ? "faded" : ""}`}
          >
            {side === "lyrics" ? <LyricsView path={track.path} large /> : <QueueList />}
          </div>
          <div className="flex shrink-0 items-end justify-end empty:hidden">
            <VideoSpot />
          </div>
        </section>
      </div>
      {adding && <RowMenu path={track.path} onClose={() => setAdding(false)} />}
    </main>
  );
}

export function MiniPlayer({ onExit }: { onExit: () => void }) {
  const { player } = useStore();
  const track = useCurrent();
  return (
    <main className="relative z-10 h-full p-2">
      <Glass label="Mini player" vivid={1} className="flex h-full flex-col justify-between px-4 py-3">
        {track && player.video && !player.video_hidden && (
          <div className="mb-2 flex shrink-0 gap-3">
            <Stage track={track} className="h-[200px] min-w-0 flex-1 rounded-lg" />
            <VideoSpot />
          </div>
        )}
        <div data-tauri-drag-region="deep" className="flex items-center gap-2">
          {(!player.video || player.video_hidden) && (
            <Cover path={track?.path} name={track?.album || track?.title || "D"} size={160} className="size-14 rounded-xl" />
          )}
          <div key={track?.path} className="arrive min-w-0 flex-1">
            <div className="truncate font-semibold">{track?.title ?? "Nothing playing"}</div>
            <div className="truncate text-[13px] text-white/75">
              {[track?.artist, player.source].filter(Boolean).join(" · ")}
            </div>
          </div>
          <HideVideo short />
          <IconButton icon="expand" label="Full window" onClick={onExit} />
          <WindowButtons small />
        </div>
        <div className="flex justify-center">
          <Transport />
        </div>
        {track ? <SeekBar path={track.path} /> : <div className="h-[34px]" />}
      </Glass>
    </main>
  );
}

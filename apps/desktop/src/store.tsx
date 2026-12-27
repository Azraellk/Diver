import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import { rememberCovers } from "./components/covers";
import {
  api,
  errorText,
  on,
  type Library,
  type OnlineTrack,
  type Player,
  type Prefs,
  type Service,
  type Taste,
  type Tick,
  type Track,
} from "./ipc";

// Position and bass change many times a second, so they live outside React
// state and only redraw the parts that use them.
let tick: Tick = { position: 0, length: 0, bass: 0 };
const watchers = new Set<() => void>();
on("tick", (t) => {
  tick = t;
  watchers.forEach((w) => w());
});

export const currentTick = () => tick;

/** Follows one value from the tick, e.g. the lyrics line being sung. */
export function useTick<T extends number | boolean>(pick: (t: Tick) => T): T {
  return useSyncExternalStore(
    (w) => {
      watchers.add(w);
      return () => watchers.delete(w);
    },
    () => pick(tick),
  );
}

export interface Toast {
  id: number;
  text: string;
}

interface Store {
  library: Library;
  byPath: Map<string, Track>;
  liked: Set<string>;
  like: (path: string) => void;
  /** Makes online songs known, so their names and covers can be shown. */
  learn: (songs: OnlineTrack[]) => void;
  player: Player;
  prefs: Prefs;
  /** What was learned from listening, skipping and liking. */
  taste: Taste;
  /** Whether animations are off, here or in Windows. */
  still: boolean;
  /** Which services are set up. Missing until it is known. */
  keys: Partial<Record<Service, boolean>>;
  setKeySaved: (service: Service, saved: boolean) => void;
  /** A newer version that is out. */
  update: string | null;
  setUpdate: (version: string | null) => void;
  scan: number | null;
  toasts: Toast[];
  toast: (text: string) => void;
  /** Runs a request and shows a message if it fails. */
  run: <T>(request: Promise<T>) => Promise<T | undefined>;
  setPrefs: (change: Partial<Prefs>) => void;
  acceptPrefs: (prefs: Prefs) => void;
}

const Context = createContext<Store | null>(null);
const calm = window.matchMedia("(prefers-reduced-motion: reduce)");

export function useStore(): Store {
  const store = useContext(Context);
  if (!store) throw new Error("useStore needs StoreProvider");
  return store;
}

export function StoreProvider({ children }: { children: ReactNode }) {
  const [library, setLibrary] = useState<Library>({
    tracks: [],
    online: [],
    liked: [],
    playlists: [],
    recent: [],
    portrait: null,
  });
  const [seen, setSeen] = useState<Map<string, Track>>(new Map());
  const [player, setPlayer] = useState<Player | null>(null);
  const [prefs, setLocal] = useState<Prefs | null>(null);
  const [scan, setScan] = useState<number | null>(null);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [taste, setTaste] = useState<Taste>({ artists: [], avoid: [], tired: [] });
  const [keys, setKeys] = useState<Partial<Record<Service, boolean>>>({});
  const setKeySaved = useCallback(
    (service: Service, saved: boolean) => setKeys((k) => ({ ...k, [service]: saved })),
    [],
  );
  const [update, setUpdate] = useState<string | null>(null);
  const windowsStill = useSyncExternalStore(
    (w) => {
      calm.addEventListener("change", w);
      return () => calm.removeEventListener("change", w);
    },
    () => calm.matches,
  );
  const shown = useRef(new Map<string, { id: number; timer: number }>());
  const nextToast = useRef(1);
  const latest = useRef<Prefs | null>(null);
  const saving = useRef<number | undefined>(undefined);

  const toast = useCallback((text: string) => {
    // A message that is already showing stays longer instead of repeating.
    const same = shown.current.get(text);
    window.clearTimeout(same?.timer);
    const id = same?.id ?? nextToast.current++;
    const timer = window.setTimeout(() => {
      shown.current.delete(text);
      setToasts((t) => t.filter((x) => x.id !== id));
    }, 6000);
    shown.current.set(text, { id, timer });
    setToasts((t) => [...t.filter((x) => x.id !== id), { id, text }].slice(-3));
  }, []);

  const fail = useCallback(
    (e: unknown) => {
      const code = typeof e === "object" && e !== null && "code" in e ? e.code : "";
      // Settings only asks for a key while there is none that works.
      if (code === "bad_key") setKeySaved("jamendo", false);
      if (code === "bad_youtube_key") setKeySaved("youtube", false);
      toast(errorText(e));
    },
    [toast, setKeySaved],
  );

  const run = useCallback(
    async <T,>(request: Promise<T>) => {
      try {
        return await request;
      } catch (e) {
        fail(e);
        return undefined;
      }
    },
    [fail],
  );

  const learn = useCallback((songs: OnlineTrack[]) => {
    rememberCovers(songs);
    setSeen((s) => new Map([...s, ...songs.map((t) => [t.path, t] as const)]));
  }, []);

  const acceptPrefs = useCallback((p: Prefs) => {
    latest.current = p;
    setLocal(p);
  }, []);

  // Changes show at once; saving waits a moment so sliders stay smooth.
  const setPrefs = useCallback(
    (change: Partial<Prefs>) => {
      if (!latest.current) return;
      acceptPrefs({ ...latest.current, ...change });
      window.clearTimeout(saving.current);
      saving.current = window.setTimeout(() => {
        if (latest.current) void run(api.setPrefs(latest.current));
      }, 60);
    },
    [acceptPrefs, run],
  );

  useEffect(() => {
    const refresh = () =>
      void run(api.library()).then((l) => {
        if (!l) return;
        rememberCovers(l.online);
        setLibrary(l);
      });
    const learnTaste = () => void api.taste().then(setTaste, () => undefined);
    learnTaste();
    for (const s of ["jamendo", "youtube"] as const) {
      api.hasKey(s).then((saved) => setKeySaved(s, saved), () => undefined);
    }
    const stops = [
      on("taste", learnTaste),
      on("player", (p) => {
        setPlayer(p);
        const path = p.path;
        if (!path || !p.playing) return;
        setLibrary((l) =>
          l.recent[0] === path
            ? l
            : { ...l, recent: [path, ...l.recent.filter((r) => r !== path)].slice(0, 30) },
        );
      }),
      on("library", refresh),
      on("scan", setScan),
      on("toast", fail),
    ];
    void run(api.start()).then((s) => {
      if (!s) return;
      acceptPrefs(s.prefs);
      setPlayer(s.player);
      if (s.problem) toast(s.problem);
      if (!s.prefs.updates) return;
      // Nothing is said when this fails, since nobody asked for it just now.
      api.update().then(
        (version) => {
          setUpdate(version);
          if (version) toast(`Diver ${version} is out. Get it in Settings, About.`);
        },
        () => undefined,
      );
    });
    refresh();
    return () => stops.forEach((stop) => stop());
  }, [run, toast, fail, acceptPrefs]);

  const byPath = useMemo(
    () => new Map([...seen, ...[...library.online, ...library.tracks].map((t) => [t.path, t] as const)]),
    [library.tracks, library.online, seen],
  );
  const liked = useMemo(() => new Set(library.liked), [library.liked]);
  const like = useCallback(
    (path: string) => {
      const now = !liked.has(path);
      // Shown at once; the library refresh that follows confirms it.
      setLibrary((l) => ({
        ...l,
        liked: now ? [path, ...l.liked] : l.liked.filter((p) => p !== path),
      }));
      void run(api.like(path, now));
    },
    [liked, run],
  );

  if (!player || !prefs) return null;
  const still = prefs.reduce_motion || windowsStill;
  return (
    <Context.Provider
      value={{
        library,
        byPath,
        liked,
        like,
        learn,
        player,
        prefs,
        taste,
        still,
        keys,
        setKeySaved,
        update,
        setUpdate,
        scan,
        toasts,
        toast,
        run,
        setPrefs,
        acceptPrefs,
      }}
    >
      {children}
    </Context.Provider>
  );
}

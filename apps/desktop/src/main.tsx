import "./freeze";
import { useCallback, useEffect, useRef, useState, type CSSProperties } from "react";
import { createRoot } from "react-dom/client";
import { Background } from "./components/Background";
import { Glass } from "./components/Glass";
import { VideoPlayer } from "./components/VideoPlayer";
import { Rail } from "./components/Rail";
import { Avatar, Icon, IconButton, WindowButtons, useFadeOut } from "./components/ui";
import { useEndless } from "./features/endless";
import { LibraryPage, type View } from "./features/library";
import { FullPlayer, MiniPlayer, NowPlaying, PlayerBar, SidePanel, type Side } from "./features/player";
import { SearchPage } from "./features/search";
import { Settings, type SettingsPage } from "./features/settings";
import { TransferPage } from "./features/transfer";
import { api } from "./ipc";
import { StoreProvider, useStore } from "./store";
import "./theme.css";

type Page = "liked" | "playlists" | "songs" | "albums" | "artists" | "stats" | "transfer";

/** The parts of the library, shown as tabs. */
const LIBRARY: { page: Page; name: string }[] = [
  { page: "liked", name: "Liked" },
  { page: "playlists", name: "Playlists" },
  { page: "songs", name: "Your files" },
  { page: "albums", name: "Albums" },
  { page: "artists", name: "Artists" },
  { page: "stats", name: "Your listening" },
  { page: "transfer", name: "Transfer" },
];
const inLibrary = (view: View) => LIBRARY.some((l) => l.page === view.page);

function Notice({ text }: { text: string }) {
  const box = useRef<HTMLDivElement>(null);
  useFadeOut(box, "drop");
  return (
    <div ref={box} className="rise max-w-lg">
      <Glass thick className="px-5 py-3">
        {text}
      </Glass>
    </div>
  );
}

/** The queue or lyrics, sliding in and out. */
function Drawer({ side }: { side: "queue" | "lyrics" }) {
  const box = useRef<HTMLDivElement>(null);
  useFadeOut(box, "slide");
  return (
    <div ref={box} className="drawer flex min-h-0 flex-1 flex-col">
      <SidePanel side={side} />
    </div>
  );
}

function Shell() {
  const { still, run, toasts, player, prefs, library } = useStore();
  // The pages visited, and which one is open.
  const [visits, setVisits] = useState<{ views: View[]; at: number }>({ views: [{ page: "home" }], at: 0 });
  const view = visits.views[visits.at] ?? { page: "home" };
  useEndless();
  const [search, setSearch] = useState("");
  const [query, setQuery] = useState("");
  const [focus, setFocus] = useState(0);
  const [side, setSide] = useState<Side>(null);
  const [settings, setSettings] = useState<SettingsPage | null>(null);
  const [mini, setMini] = useState(false);
  const [wantFull, setFull] = useState(false);
  const full = wantFull && player.path !== null;
  const exitFull = useCallback(() => setFull(false), []);
  const page = useRef<HTMLDivElement>(null);

  const go = useCallback((v: View) => {
    setVisits(({ views, at }) =>
      JSON.stringify(views[at]) === JSON.stringify(v)
        ? { views, at }
        : { views: [...views.slice(Math.max(0, at - 48), at + 1), v], at: Math.min(at, 48) + 1 },
    );
    setSearch("");
    page.current?.scrollTo(0, 0);
  }, []);
  const step = (by: number) => {
    setVisits((v) => ({ ...v, at: v.at + by }));
    page.current?.scrollTo(0, 0);
  };
  const video = player.video !== null && !player.video_hidden;
  const changeMini = (on: boolean) => {
    void run(api.mini(on, video).then(() => setMini(on)));
  };
  useEffect(() => {
    // The small window grows while YouTube's player is in it.
    if (mini) void run(api.mini(true, video));
  }, [mini, video, run]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.code === "KeyK" && (e.ctrlKey || e.metaKey)) {
        e.preventDefault();
        setFull(false);
        go({ page: "search" });
        setFocus((n) => n + 1);
        return;
      }
      const target = e.target as HTMLElement;
      if (e.code === "Space" && !target.closest("input, button, textarea, summary")) {
        e.preventDefault();
        void run(api.toggle());
      }
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [run, go]);

  return (
    <div
      className={`h-full ${still ? "calm" : ""}`}
      style={{ "--video": video && !mini ? "372px" : "0px" } as CSSProperties}
    >
      <Background />
      <VideoPlayer />
      {full && !mini && <FullPlayer onExit={exitFull} />}
      {mini ? (
        <MiniPlayer onExit={() => changeMini(false)} />
      ) : (
        <div className={`dimmed relative z-10 h-full flex-col gap-3 p-3 ${full ? "hidden" : "flex"}`}>
          <div className="flex min-h-0 flex-1 gap-3">
            <Rail view={view} library={inLibrary(view)} go={go} onSettings={() => setSettings("Playback")} />
            <div className="flex min-w-0 flex-1 flex-col gap-2">
              <header data-tauri-drag-region="deep" className="flex h-9 shrink-0 items-center">
                <IconButton icon="left" label="Back" disabled={visits.at === 0} onClick={() => step(-1)} />
                <IconButton
                  icon="right"
                  label="Forward"
                  disabled={visits.at === visits.views.length - 1}
                  onClick={() => step(1)}
                />
                <span className="flex-1" />
                <button
                  type="button"
                  aria-label="Your profile"
                  onClick={() => setSettings("Profile")}
                  className="lift mr-2 flex h-8 max-w-48 items-center gap-2 rounded-full border border-white/12 bg-white/6 p-0.5 hover:bg-white/12"
                >
                  <Avatar name={prefs.name} portrait={library.portrait} className="size-6.5 text-xs" />
                  {prefs.name.trim() && <span className="truncate pr-3 text-[13px] font-semibold">{prefs.name}</span>}
                </button>
                <WindowButtons />
              </header>
              <div className="flex min-h-0 flex-1 gap-3">
            <Glass as="main" vivid={0.3} className="flex min-w-0 flex-1 flex-col overflow-hidden">
              <div ref={page} data-scroll className="min-h-0 flex-1 overflow-y-auto px-7 pt-7 pb-7 [overflow-anchor:none]">
              {inLibrary(view) && (
                <nav aria-label="Library" className="mb-6 flex flex-wrap gap-1.5">
                  {LIBRARY.map((l) => (
                    <button
                      key={l.page}
                      type="button"
                      aria-current={view.page === l.page ? "page" : undefined}
                      onClick={() => go({ page: l.page })}
                      className={`lift rounded-full px-4 py-1.5 text-[13px] font-semibold ${view.page === l.page ? "bg-accent text-white" : "bg-white/7 hover:bg-white/12"}`}
                    >
                      {l.name}
                    </button>
                  ))}
                </nav>
              )}
              {["songs", "albums", "artists"].includes(view.page) && (
                <label className="text-mist focus-within:border-accent mb-6 flex max-w-sm items-center gap-2 rounded-full border border-white/10 bg-white/6 px-4">
                  <Icon name="search" size={16} />
                  <input
                    type="search"
                    value={search}
                    aria-label="Filter your files"
                    placeholder="Filter your files"
                    onChange={(e) => setSearch(e.target.value)}
                    className="text-frost placeholder:text-mist w-full bg-transparent py-2 outline-none"
                  />
                </label>
              )}
              <div key={JSON.stringify(view)} className="page">
              {view.page === "search" ? (
                <SearchPage text={query} setText={setQuery} focus={focus} go={go} />
              ) : view.page === "transfer" ? (
                <TransferPage />
              ) : (
                <LibraryPage view={view} search={search} go={go} />
              )}
              </div>
              </div>
            </Glass>
            {(side || player.path) && (
              <div className="drawer flex w-[360px] shrink-0 flex-col gap-3">
                <NowPlaying compact={side !== null} />
                {side && <Drawer side={side} />}
              </div>
            )}
              </div>
            </div>
          </div>
          <PlayerBar side={side} setSide={setSide} onMini={() => changeMini(true)} onFull={() => setFull(true)} />
        </div>
      )}
      <div id="layer" />
      {settings && <Settings start={settings} onClose={() => setSettings(null)} />}
      <div role="status" className="pointer-events-none fixed inset-x-0 bottom-32 z-50 flex flex-col items-center gap-2 px-6">
        {toasts.map((t) => (
          <Notice key={t.id} text={t.text} />
        ))}
      </div>
    </div>
  );
}

const root = document.getElementById("root");
if (root) {
  createRoot(root).render(
    <StoreProvider>
      <Shell />
    </StoreProvider>,
  );
}

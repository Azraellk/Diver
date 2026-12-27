import type { ReactNode } from "react";
import type { View } from "../features/library";
import { api } from "../ipc";
import { useStore } from "../store";
import { playlistCover } from "./covers";
import { Glass } from "./Glass";
import { Cover, Icon } from "./ui";

function Item({ label, on, onClick, children }: { label: string; on?: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      aria-current={on ? "page" : undefined}
      onClick={onClick}
      className={`lift grid size-12 shrink-0 place-items-center rounded-2xl ${on ? "bg-accent text-white" : "text-white/75 hover:bg-white/12 hover:text-white"}`}
    >
      {children}
    </button>
  );
}


interface Props {
  view: View;
  /** Whether a page with the library tabs is open. */
  library: boolean;
  go: (v: View) => void;
  onSettings: () => void;
}

/** The narrow bar on the left: pages, then playlists, then files and settings. */
export function Rail({ view, library: inLibrary, go, onSettings }: Props) {
  const { library, run, scan } = useStore();
  const create = async () => {
    const id = await run(api.createPlaylist("New playlist", []));
    if (id !== undefined) go({ page: "playlist", id });
  };
  const shortcut = view.page === "liked" || view.page === "songs";
  return (
    <Glass as="aside" label="Sidebar" vivid={0.85} className="flex w-[72px] shrink-0 flex-col items-center gap-1.5 py-3">
      <svg data-tauri-drag-region="deep" width="30" height="30" viewBox="0 0 24 24" stroke="white" strokeWidth="2.4" strokeLinecap="round" className="mt-1 mb-3 shrink-0" role="img" aria-label="Diver">
        <path d="M3 10v4M7.500 6v12M12 3v18M16.500 8v8M21 10.500v3" />
      </svg>
      <nav aria-label="Main" className="space-y-1.5">
        <Item label="Home" on={view.page === "home"} onClick={() => go({ page: "home" })}>
          <Icon name="home" size={22} />
        </Item>
        <Item label="Search" on={view.page === "search"} onClick={() => go({ page: "search" })}>
          <Icon name="search" size={22} />
        </Item>
        <Item label="Liked songs" on={view.page === "liked"} onClick={() => go({ page: "liked" })}>
          <Icon name="heart" size={21} />
        </Item>
        <Item label="Library" on={inLibrary && !shortcut} onClick={() => go({ page: "playlists" })}>
          <Icon name="library" size={22} />
        </Item>
      </nav>
      <div className="my-2 h-px w-8 shrink-0 bg-white/20" />
      <nav
        aria-label="Playlists"
        className="flex min-h-0 flex-1 flex-col items-center gap-1.5 overflow-y-auto px-2 [scrollbar-width:none]"
      >
        {library.playlists.map((p) => (
          <button
            key={p.id}
            type="button"
            title={p.name}
            aria-label={p.name}
            aria-current={view.page === "playlist" && view.id === p.id ? "page" : undefined}
            onClick={() => go({ page: "playlist", id: p.id })}
            className="aria-[current=page]:outline-accent lift shrink-0 rounded-2xl outline-2 -outline-offset-2 outline-transparent hover:brightness-120"
          >
            <Cover path={playlistCover(p)} name={p.name} size={96} className="size-12 rounded-2xl" />
          </button>
        ))}
        <Item label="New playlist" onClick={() => void create()}>
          <Icon name="plus" size={20} />
        </Item>
      </nav>
      {scan !== null && (
        <p role="status" title="Scanning your music folders" className="text-center text-[11px] leading-tight">
          Scanning
          {scan > 0 && <span className="block tabular-nums">{scan.toLocaleString()}</span>}
        </p>
      )}
      <div className="my-2 h-px w-8 shrink-0 bg-white/20" />
      <Item label="Your files" on={view.page === "songs"} onClick={() => go({ page: "songs" })}>
        <Icon name="folder" size={21} />
      </Item>
      <Item label="Settings" onClick={onSettings}>
        <Icon name="cog" size={23} />
      </Item>
    </Glass>
  );
}

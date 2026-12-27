// Typed wrappers for the Rust side. Nothing else in the interface calls it.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type Repeat = "Off" | "All" | "One";

export interface Track {
  path: string;
  title: string;
  artist: string;
  album_artist: string;
  album: string;
  disc: number;
  number: number;
  seconds: number;
}

export interface OnlineTrack extends Track {
  cover: string;
}

/** An artist, album or playlist in search results. */
export interface Card {
  id: string;
  name: string;
  note: string;
  cover: string;
}

export interface Results {
  songs: OnlineTrack[];
  /** Songs that stream in full. */
  free: OnlineTrack[];
  artists: Card[];
  albums: Card[];
  playlists: Card[];
}

export interface Listing {
  name: string;
  note: string;
  cover: string;
  songs: OnlineTrack[];
}

export interface Entry {
  title: string;
  artist: string;
  album: string;
  seconds: number;
  path: string | null;
}

export interface Playlist {
  id: number;
  /** Changes each time the user chooses a picture. Null without one. */
  picture: number | null;
  name: string;
  entries: Entry[];
}

export interface Library {
  tracks: Track[];
  online: OnlineTrack[];
  liked: string[];
  playlists: Playlist[];
  recent: string[];
  /** Changes each time the user chooses a profile picture. Null without one. */
  portrait: number | null;
}

export interface Player {
  path: string | null;
  playing: boolean;
  shuffle: boolean;
  repeat: Repeat;
  volume: number;
  queue: string[];
  index: number;
  total: number;
  position: number;
  load: number;
  /** An online song is being looked up. */
  loading: boolean;
  /** The service an online song comes from. */
  source: string | null;
  /** The YouTube video of the song, when nothing else has it. */
  video: string | null;
  /** The user hid YouTube's player, which pauses the song. */
  video_hidden: boolean;
}

export interface Prefs {
  folders: string[];
  volume: number;
  shuffle: boolean;
  repeat: Repeat;
  crossfade: number;
  normalize: boolean;
  online_lyrics: boolean;
  youtube: boolean;
  updates: boolean;
  list_view: boolean;
  eq_on: boolean;
  eq: number[];
  discord_app_id: string;
  background: "Glow" | "Dots" | "Off";
  dots_react: boolean;
  glass: "Liquid" | "Frosted" | "Solid";
  reduce_motion: boolean;
  name: string;
  /** Newest first. */
  searches: string[];
}

export interface Tick {
  position: number;
  length: number;
  bass: number;
}

export interface Import {
  lists: { name: string; total: number; found: number; missing: Entry[] }[];
  problems: string[];
}

export interface Lyrics {
  synced: boolean;
  lines: [number, string][];
}

/** What the app has learned about the user's taste. */
export interface Taste {
  /** Best first. */
  artists: { name: string; score: number }[];
  /** Artists that keep being skipped. */
  avoid: string[];
  /** Songs that keep being skipped. */
  tired: string[];
}

/** The last 30 days, with how often each was played. */
export interface Listening {
  seconds: number;
  songs: [string, number][];
  artists: [string, number][];
}

export interface UiError {
  code: string;
  message: string;
}

/** Services that need a key from the user. */
export type Service = "jamendo" | "youtube";

export const api = {
  start: () => invoke<{ prefs: Prefs; player: Player; problem: string | null }>("start"),
  library: () => invoke<Library>("library"),
  /** Without a place to start, songs that aren't available are passed over. */
  play: (paths: string[], start: number | null) => invoke<void>("play", { paths, start }),
  toggle: () => invoke<void>("toggle"),
  skip: (forward: boolean) => invoke<void>("skip", { forward }),
  seek: (seconds: number) => invoke<void>("seek", { seconds }),
  setModes: (shuffle: boolean, repeat: Repeat) => invoke<void>("set_modes", { shuffle, repeat }),
  queueAdd: (paths: string[], next: boolean) => invoke<void>("queue_add", { paths, next }),
  queueClear: () => invoke<void>("queue_clear"),
  queueMove: (from: number, to: number) => invoke<void>("queue_move", { from, to }),
  taste: () => invoke<Taste>("taste"),
  forgetTaste: () => invoke<void>("forget_taste"),
  listening: () => invoke<Listening>("listening"),
  /** For the profile when the id is null. */
  pickPicture: (id: number | null) => invoke<boolean>("pick_picture", { id }),
  clearPicture: (id: number | null) => invoke<void>("clear_picture", { id }),
  picture: (id: number | null) => invoke<ArrayBuffer>("picture", { id }),
  backup: () => invoke<boolean>("backup"),
  restore: () => invoke<Prefs | null>("restore"),
  queueRemove: (index: number) => invoke<void>("queue_remove", { index }),
  queueJump: (index: number) => invoke<void>("queue_jump", { index }),
  setPrefs: (prefs: Prefs) => invoke<Prefs>("set_prefs", { prefs }),
  cover: (path: string, size: number) => invoke<ArrayBuffer>("cover", { path, size }),
  lyrics: (path: string) => invoke<Lyrics>("lyrics", { path }),
  outline: (path: string) => invoke<number[]>("outline", { path }),
  addFolder: () => invoke<Prefs>("add_folder"),
  removeFolder: (folder: string) => invoke<Prefs>("remove_folder", { folder }),
  rescan: () => invoke<void>("rescan"),
  createPlaylist: (name: string, paths: string[]) =>
    invoke<number>("create_playlist", { name, paths }),
  renamePlaylist: (id: number, name: string) => invoke<void>("rename_playlist", { id, name }),
  deletePlaylist: (id: number) => invoke<void>("delete_playlist", { id }),
  playlistAdd: (id: number, paths: string[]) => invoke<void>("playlist_add", { id, paths }),
  playlistRemove: (id: number, index: number) => invoke<void>("playlist_remove", { id, index }),
  exportPlaylist: (id: number) => invoke<boolean>("export_playlist", { id }),
  importPick: () => invoke<Import | null>("import_pick"),
  importSave: (chosen: number[]) => invoke<number>("import_save", { chosen }),
  mini: (on: boolean, video: boolean) => invoke<void>("mini", { on, video }),
  showVideo: (on: boolean) => invoke<void>("show_video", { on }),
  videoReport: (load: number, event: string, position: number, length: number) =>
    invoke<void>("video_report", { load, event, position, length }),
  search: (text: string) => invoke<Results>("search", { text }),
  listing: (kind: string, id: string) => invoke<Listing>("listing", { kind, id }),
  popular: () => invoke<Results>("popular"),
  mix: (genre: string) => invoke<Listing>("mix", { genre }),
  /** Songs that stream in full: for a search, or what's popular. */
  free: (text: string) => invoke<OnlineTrack[]>("free", { text }),
  openSource: () => invoke<void>("open_source"),
  /** The version of a newer release, if there is one. */
  update: () => invoke<string | null>("update"),
  openReleases: () => invoke<void>("open_releases"),
  hasKey: (service: Service) => invoke<boolean>("has_key", { service }),
  setKey: (service: Service, key: string) => invoke<boolean>("set_key", { service, key }),
  like: (path: string, on: boolean) => invoke<void>("like", { path, on }),
};

export interface Events {
  player: Player;
  tick: Tick;
  toast: UiError;
  library: null;
  taste: null;
  scan: number | null;
  "video-seek": number;
}

/** Listens until the returned function is called. */
export function on<K extends keyof Events>(event: K, run: (payload: Events[K]) => void) {
  const stop = listen<Events[K]>(event, (e) => run(e.payload));
  return () => void stop.then((f) => f());
}

export function errorText(e: unknown): string {
  if (typeof e === "object" && e !== null && "message" in e) return String(e.message);
  return typeof e === "string" ? e : "Something went wrong. Try again.";
}

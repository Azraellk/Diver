import { useEffect, useState } from "react";
import { api, type Playlist } from "../ipc";

/** Cover addresses of online songs. */
const remote = new Map<string, string>();
/** Covers read from the user's files; the oldest are released past a limit. */
const local = new Map<string, Promise<string | null>>();

export function rememberCovers(songs: { path: string; cover: string }[]) {
  for (const s of songs) if (s.cover) remote.set(s.path, s.cover);
}

const SERVICES: Record<string, string> = { audius: "Audius", jamendo: "Jamendo", deezer: "", youtube: "" };
const service = (path: string) => SERVICES[path.split(":", 1)[0] ?? ""];
export const isOnline = (path: string) => service(path) !== undefined;
/** The service that a song streams from in full, if that is known already. */
export const serviceOf = (path: string) => service(path) ?? "";

const CHOSEN = "playlist:";
export const PORTRAIT = "portrait:";

/** What to show for a playlist: the user's picture, or its first song's cover. */
export const playlistCover = (p: Playlist): string | undefined =>
  p.picture === null ? (p.entries.find((e) => e.path)?.path ?? undefined) : `${CHOSEN}${p.id}:${p.picture}`;

export function coverUrl(path: string, size: number): Promise<string | null> {
  if (isOnline(path)) {
    const address = remote.get(path);
    if (!address) return Promise.resolve(null);
    // Pictures from anywhere else are fetched by the app.
    if (new URL(address).hostname.endsWith(".dzcdn.net")) return Promise.resolve(address);
  }
  const key = `${size}|${path}`;
  const known = local.get(key);
  if (known) return known;
  const bytes = path.startsWith(PORTRAIT)
    ? api.picture(null)
    : path.startsWith(CHOSEN)
      ? api.picture(Number(path.split(":")[1]))
      : api.cover(path, size);
  const url = bytes
    .then((b) => (b.byteLength ? URL.createObjectURL(new Blob([b], { type: "image/jpeg" })) : null))
    .catch(() => null);
  local.set(key, url);
  if (isOnline(path)) void url.then((u) => u ?? local.delete(key));
  if (local.size > 400) {
    const [oldest] = local.keys();
    if (oldest) {
      void local.get(oldest)?.then((u) => u && URL.revokeObjectURL(u));
      local.delete(oldest);
    }
  }
  return url;
}

export function useCover(path: string | null, size: number): string | null {
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    if (path) void coverUrl(path, size).then((u) => live && setUrl(u));
    else setUrl(null);
    return () => {
      live = false;
    };
  }, [path, size]);
  return url;
}

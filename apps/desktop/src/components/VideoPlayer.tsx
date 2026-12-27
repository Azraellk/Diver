import { useEffect, useRef } from "react";
import { api, on } from "../ipc";
import { useStore } from "../store";

const HOST = "https://www.youtube-nocookie.com";

/** The place on screen that is kept free for the player now. */
const slot = () =>
  [...document.querySelectorAll<HTMLElement>("[data-video-slot]")].find((e) => e.offsetWidth > 0);

/**
 * YouTube's own player, laid over the room kept for it. The app controls it with
 * messages, so none of YouTube's code runs inside Diver. Its rules: at least
 * 200 by 200 pixels, visible while it plays, and nothing drawn on top. Hiding it
 * takes it off the page, so it never runs unseen.
 */
export function VideoPlayer() {
  const { player, prefs } = useStore();
  const box = useRef<HTMLDivElement>(null);
  const frame = useRef<HTMLIFrameElement>(null);
  const ready = useRef(false);
  const wanted = useRef({ playing: player.playing, volume: prefs.volume });
  wanted.current = { playing: player.playing, volume: prefs.volume };
  const { load } = player;
  const video = player.video_hidden ? null : player.video;
  // Where to go on from when the player comes back.
  const from = useRef(0);
  from.current = player.position;

  const send = (message: object) => frame.current?.contentWindow?.postMessage(JSON.stringify(message), HOST);
  const tell = (func: string, ...args: unknown[]) => send({ event: "command", func, args });

  // Moving the frame in the page would restart it, so it follows that room.
  useEffect(() => {
    if (!video) return;
    let last = "";
    const follow = () => {
      const r = slot()?.getBoundingClientRect();
      if (!r || !box.current) return;
      const now = `left:${r.left}px;top:${r.top}px;width:${r.width}px;height:${r.height}px`;
      if (now !== last) box.current.style.cssText = last = now;
    };
    follow();
    const timer = window.setInterval(follow, 50);
    return () => window.clearInterval(timer);
  }, [video]);

  useEffect(() => {
    if (!video) return;
    ready.current = false;
    const start = from.current;
    let position = start;
    let length = 0;
    let state = -1;
    const report = (event: string) =>
      void api.videoReport(load, event, position, length).catch(() => undefined);
    const changed = (now: number) => {
      if (now === state) return;
      state = now;
      if (now === 1) report("playing");
      else if (now === 2) report("paused");
      else if (now === 0) report("ended");
    };
    const hear = (e: MessageEvent) => {
      if (e.origin !== HOST || e.source !== frame.current?.contentWindow) return;
      let m: { event?: string; info?: unknown };
      try {
        m = JSON.parse(String(e.data));
      } catch {
        return;
      }
      if (!ready.current) {
        ready.current = true;
        for (const name of ["onStateChange", "onError"]) tell("addEventListener", name);
        tell("setVolume", Math.round(wanted.current.volume * 100));
        if (start > 0.5) tell("seekTo", start, true);
        tell(wanted.current.playing ? "playVideo" : "pauseVideo");
      }
      if (m.event === "onError") report("error");
      if (m.event === "onStateChange" && typeof m.info === "number") changed(m.info);
      if ((m.event === "infoDelivery" || m.event === "initialDelivery") && m.info) {
        const info = m.info as { currentTime?: number; duration?: number; playerState?: number };
        if (typeof info.duration === "number") length = info.duration;
        if (typeof info.currentTime === "number") {
          position = info.currentTime;
          report("time");
        }
        if (typeof info.playerState === "number") changed(info.playerState);
      }
    };
    window.addEventListener("message", hear);
    // The player answers once it has loaded and been asked to.
    const knock = window.setInterval(() => {
      if (ready.current) window.clearInterval(knock);
      else send({ event: "listening", id: 1, channel: "widget" });
    }, 250);
    const stopSeek = on("video-seek", (seconds) => {
      position = seconds;
      tell("seekTo", seconds, true);
    });
    return () => {
      window.clearInterval(knock);
      window.removeEventListener("message", hear);
      stopSeek();
    };
  }, [video, load]);

  useEffect(() => {
    if (ready.current) tell(player.playing ? "playVideo" : "pauseVideo");
  }, [player.playing]);
  useEffect(() => {
    if (ready.current) tell("setVolume", Math.round(prefs.volume * 100));
  }, [prefs.volume]);

  if (!video) return null;
  // Later changes go through messages; a new address would restart the song.
  const address = `${HOST}/embed/${video}?enablejsapi=1&autoplay=1&controls=0&playsinline=1&rel=0&iv_load_policy=3&origin=${encodeURIComponent(location.origin)}`;
  return (
    <div ref={box} className="fixed z-[45] bg-black">
      <iframe
        key={`${load}|${video}`}
        ref={frame}
        title="YouTube player"
        className="size-full border-0"
        allow="autoplay; encrypted-media; fullscreen; picture-in-picture"
        referrerPolicy="strict-origin-when-cross-origin"
        src={address}
      />
    </div>
  );
}

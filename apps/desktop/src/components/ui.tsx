import { useEffect, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { PORTRAIT, coverUrl, useCover } from "./covers";
import { Glass } from "./Glass";

const ICONS = {
  play: "M8 5v14l11-7z",
  pause: "M7 5h4v14H7zM13 5h4v14h-4z",
  next: "M5 5l10 7-10 7zM16 5h3v14h-3z",
  back: "M19 5L9 12l10 7zM5 5h3v14H5z",
  shuffle: "M4 7h3l10 10h3m-3-3l3 3-3 3M4 17h3l3-3m4-4l3-3h3m-3-3l3 3-3 3",
  repeat: "M5 11V9a2 2 0 012-2h12m-3-3l3 3-3 3M19 13v2a2 2 0 01-2 2H5m3 3l-3-3 3-3",
  songs: "M4 7h16M4 12h16M4 17h10",
  albums: "M4 4h16v16H4zM12 9a3 3 0 100 6 3 3 0 000-6z",
  artists: "M12 4a4 4 0 100 8 4 4 0 000-8zM4 20c0-4 4-6 8-6s8 2 8 6",
  list: "M4 6h11M4 11h11M4 16h6M17 13v7m-3-3l3 3 3-3",
  transfer: "M4 8h14m-4-4l4 4-4 4M20 16H6m4 4l-4-4 4-4",
  settings: "M4 7h9m4 0h3M4 17h3m4 0h9M15 5v4M9 15v4",
  minimize: "M7 12h10",
  maximize: "M8.500 7h7a1.500 1.500 0 011.500 1.500v7a1.500 1.500 0 01-1.500 1.500h-7a1.500 1.500 0 01-1.500-1.500v-7a1.500 1.500 0 011.500-1.500z",
  cog: "M10.37 5.19L10.57 2.51L13.43 2.51L13.63 5.19L15.66 6.03L17.7 4.28L19.72 6.3L17.97 8.34L18.81 10.37L21.49 10.57L21.49 13.43L18.81 13.63L17.97 15.66L19.72 17.7L17.7 19.72L15.66 17.97L13.63 18.81L13.43 21.49L10.57 21.49L10.37 18.81L8.34 17.97L6.3 19.72L4.28 17.7L6.03 15.66L5.19 13.63L2.51 13.43L2.51 10.57L5.19 10.37L6.03 8.34L4.28 6.3L6.3 4.28L8.34 6.03zM12 9a3 3 0 100 6 3 3 0 000-6z",
  search: "M11 4a7 7 0 100 14 7 7 0 000-14zM16 16l5 5",
  plus: "M12 5v14M5 12h14",
  close: "M6 6l12 12M18 6L6 18",
  more: "M6 12h.01M12 12h.01M18 12h.01",
  mini: "M4 5h16v14H4zM12 12h6v5h-6z",
  muted: "M4 9v6h4l5 4V5L8 9zM16.500 9.500l5 5M21.500 9.500l-5 5",
  expand: "M14 5h5v5M10 19H5v-5M19 5l-6 6M5 19l6-6",
  up: "M6 14l6-6 6 6",
  down: "M6 10l6 6 6-6",
  stats: "M5 20v-7M12 20V5M19 20V10",
  volume: "M4 9v6h4l5 4V5L8 9zM16 9c1.5 1.5 1.5 4.500 0 6",
  words: "M4 6h16M7 11h10M4 16h16M9 21h6",
  left: "M15 5l-7 7 7 7",
  right: "M9 5l7 7-7 7",
  clock: "M12 4a8 8 0 100 16 8 8 0 000-16zM12 8v4.500l3 2",
  folder: "M4 6h6l2 2.500h8V19H4zM12.500 16v-4.500l3-.7",
  heart: "M12 20s-7.5-4.7-7.5-10A4.5 4.5 0 0112 7a4.5 4.5 0 017.5 3c0 5.300-7.500 10-7.500 10z",
  library: "M5 4v16M10 4v16M14.500 4.500l4.500 15",
  grid: "M5 5h5v5H5zM14 5h5v5h-5zM5 14h5v5H5zM14 14h5v5h-5z",
  home: "M4 11l8-7 8 7v9h-6v-6h-4v6H4z",
} as const;

export type IconName = keyof typeof ICONS;
const SOLID = new Set<IconName>(["play", "pause", "next", "back"]);

export function Icon({ name, size = 18 }: { name: IconName; size?: number }) {
  const solid = SOLID.has(name);
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill={solid ? "currentColor" : "none"}
      stroke={solid ? "none" : "currentColor"}
      strokeWidth={name === "more" ? 3 : 1.8}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <path d={ICONS[name]} />
    </svg>
  );
}

/**
 * Lets something fade out after React has removed it: a copy of it stays
 * for a moment, does nothing, and goes away.
 */
export function useFadeOut(ref: RefObject<HTMLElement | null>, name: string) {
  useLayoutEffect(() => {
    const element = ref.current;
    return () => {
      if (!element || element.closest(".calm") || document.querySelector("#root > .calm")) return;
      const box = element.getBoundingClientRect();
      if (!box.width) return;
      const copy = element.cloneNode(true) as HTMLElement;
      copy.inert = true;
      copy.setAttribute("aria-hidden", "true");
      copy.removeAttribute("role");
      copy.className += ` leaving ${name}`;
      copy.style.cssText += `;position:fixed;margin:0;left:${box.left}px;top:${box.top}px;width:${box.width}px;height:${box.height}px`;
      document.body.append(copy);
      window.setTimeout(() => copy.remove(), 180);
    };
  }, [ref, name]);
}

/** Moving bars that mark the song playing now. */
export function Bars({ playing, over }: { playing: boolean; over?: boolean }) {
  return (
    <span
      aria-hidden="true"
      className={`bars ${playing ? "" : "paused"} ${over ? "absolute inset-0 rounded-lg bg-black/50" : ""}`}
    >
      <i />
      <i />
      <i />
    </span>
  );
}

/** A button that opens a short list of actions next to it. */
export function Menu({ label, items }: { label: string; items: { name: string; run: () => void; disabled?: boolean }[] }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    box.current?.querySelector<HTMLElement>("[role=menuitem]")?.focus();
    const press = (e: PointerEvent) => !box.current?.contains(e.target as Node) && setOpen(false);
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
      const by = { ArrowDown: 1, ArrowUp: -1 }[e.key];
      if (!by) return;
      e.preventDefault();
      const all = [...(box.current?.querySelectorAll<HTMLElement>("[role=menuitem]:enabled") ?? [])];
      all[(all.indexOf(document.activeElement as HTMLElement) + by + all.length) % all.length]?.focus();
    };
    window.addEventListener("pointerdown", press);
    window.addEventListener("keydown", key);
    return () => {
      window.removeEventListener("pointerdown", press);
      window.removeEventListener("keydown", key);
    };
  }, [open]);
  return (
    <div ref={box} className="relative">
      <IconButton icon="more" label={label} on={open} onClick={() => setOpen(!open)} />
      {open && (
        <div role="menu" className="pop absolute top-full right-0 z-30 mt-1 w-44 rounded-2xl border border-white/12 bg-[#1b1b21] p-1.5 shadow-2xl">
          {items.map((i) => (
            <button
              key={i.name}
              type="button"
              role="menuitem"
              disabled={i.disabled}
              onClick={() => {
                setOpen(false);
                i.run();
              }}
              className="w-full rounded-xl px-3 py-2 text-left hover:bg-white/10"
            >
              {i.name}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/** The user's picture, or else their first letter, or else a small waveform. */
export function Avatar({ name, portrait, className }: { name: string; portrait: number | null; className: string }) {
  const [letter] = name.trim();
  const url = useCover(portrait === null ? null : `${PORTRAIT}${portrait}`, 320);
  return (
    <span
      aria-hidden="true"
      className={`bg-accent grid shrink-0 place-items-center rounded-full bg-cover bg-center font-semibold text-white ${className}`}
      style={url ? { backgroundImage: `url(${JSON.stringify(url)})` } : undefined}
    >
      {url ? null : letter?.toUpperCase() ?? (
        <svg viewBox="0 0 24 24" className="size-3/5" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round">
          <path d="M5 10v4M9.700 6v12M14.300 8.500v7M19 10.500v3" />
        </svg>
      )}
    </span>
  );
}

/** The window has no title bar of its own, so these take its place. */
export function WindowButtons({ small }: { small?: boolean }) {
  const item = "grid h-7 w-9 place-items-center rounded-full text-white/75 hover:text-white";
  return (
    <div role="group" aria-label="Window" className="flex shrink-0 rounded-full border border-white/12 bg-white/6 p-0.5">
      <button type="button" aria-label="Minimize" title="Minimize" onClick={() => void getCurrentWindow().minimize()} className={`${item} hover:bg-white/12`}>
        <Icon name="minimize" size={16} />
      </button>
      {!small && (
        <button type="button" aria-label="Maximize" title="Maximize" onClick={() => void getCurrentWindow().toggleMaximize()} className={`${item} hover:bg-white/12`}>
          <Icon name="maximize" size={16} />
        </button>
      )}
      <button type="button" aria-label="Close Diver" title="Close" onClick={() => void getCurrentWindow().close()} className={`${item} hover:bg-accent`}>
        <Icon name="close" size={16} />
      </button>
    </div>
  );
}

interface IconButtonProps {
  icon: IconName;
  label: string;
  onClick: () => void;
  on?: boolean;
  size?: number;
  disabled?: boolean;
}

export function IconButton({ icon, label, onClick, on, size, disabled }: IconButtonProps) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      aria-pressed={on}
      disabled={disabled}
      onClick={(e) => {
        e.stopPropagation();
        onClick();
      }}
      className={`lift grid size-9 shrink-0 place-items-center rounded-full hover:bg-white/10 ${on ? "text-accent" : "text-mist hover:text-frost"}`}
    >
      <Icon name={icon} size={size} />
    </button>
  );
}

export function Button({
  children,
  onClick,
  main,
  disabled,
}: {
  children: ReactNode;
  onClick: () => void;
  main?: boolean;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      disabled={disabled}
      className={`lift rounded-full px-4 py-2 text-sm font-semibold ${main ? "bg-accent hover:bg-accent-hover text-white" : "bg-white/8 hover:bg-white/15"}`}
    >
      {children}
    </button>
  );
}

export function Cover({
  path,
  src,
  name,
  size,
  className = "",
}: {
  path?: string | null;
  /** An address to use instead of a song's cover. */
  src?: string;
  name: string;
  size: number;
  className?: string;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    setUrl(null);
    if ((!path && !src) || !ref.current) return;
    let live = true;
    // Load only covers that are on screen.
    const seen = new IntersectionObserver((e) => {
      if (!e.some((x) => x.isIntersecting)) return;
      seen.disconnect();
      if (src) setUrl(src);
      else if (path) void coverUrl(path, size).then((u) => live && setUrl(u));
    });
    seen.observe(ref.current);
    return () => {
      live = false;
      seen.disconnect();
    };
  }, [path, src, size]);
  let hue = 0;
  for (const c of name) hue = (hue * 31 + c.charCodeAt(0)) % 70;
  return (
    <div
      ref={ref}
      className={`relative shrink-0 overflow-hidden bg-cover bg-center ${className}`}
      style={{
        backgroundImage: url
          ? `url(${JSON.stringify(url)})`
          : `linear-gradient(135deg, hsl(${305 + hue} 42% 25%), hsl(${320 + hue} 50% 9%))`,
      }}
    >
      {!url && (
        <span className="font-display absolute inset-0 grid place-items-center text-lg text-white/45">
          {name.trim().charAt(0).toUpperCase() || "♪"}
        </span>
      )}
    </div>
  );
}

export function Modal({
  title,
  onClose,
  children,
  wide,
}: {
  title: string;
  onClose: () => void;
  children: ReactNode;
  wide?: boolean;
}) {
  const box = useRef<HTMLDivElement>(null);
  const close = useRef(onClose);
  close.current = onClose;
  // Runs once per dialog. Focusing again on a later render would take the
  // keyboard away from a field someone is typing in.
  useEffect(() => {
    if (!box.current?.contains(document.activeElement)) box.current?.focus();
    const key = (e: KeyboardEvent) => e.key === "Escape" && close.current();
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, []);
  useFadeOut(box, "shrink");
  // Drawn outside the glass panels, which would trap and clip it.
  const layer = document.getElementById("layer");
  if (!layer) return null;
  return createPortal(
    <div
      className="fixed inset-y-0 right-[var(--video,0px)] left-0 z-40 grid place-items-center p-6"
      onMouseDown={(e) => e.target === e.currentTarget && onClose()}
    >
      <div
        ref={box}
        role="dialog"
        aria-modal="true"
        aria-label={title}
        tabIndex={-1}
        className={`pop w-full outline-none ${wide ? "max-w-3xl" : "max-w-md"}`}
      >
        <Glass thick className="flex max-h-[calc(100vh-48px)] flex-col overflow-hidden">
        <header className="flex items-center justify-between px-6 pt-5 pb-3">
          <h2 className="font-display text-xl">{title}</h2>
          <IconButton icon="close" label="Close" onClick={onClose} />
        </header>
        {children}
        </Glass>
      </div>
    </div>,
    layer,
  );
}

/** Picks one of a few options. */
export function Choice<T extends string>({
  label,
  hint,
  value,
  options,
  onChange,
}: {
  label: string;
  hint?: string;
  value: T;
  options: readonly (readonly [T, string])[];
  onChange: (value: T) => void;
}) {
  return (
    <div role="radiogroup" aria-label={label} className="card rounded-2xl px-4 py-3">
      <span className="block font-semibold">{label}</span>
      {hint && <span className="text-mist text-[13px]">{hint}</span>}
      <div className="flex gap-1.5 pt-2">
        {options.map(([id, name]) => (
          <button
            key={id}
            type="button"
            role="radio"
            aria-checked={id === value}
            onClick={() => onChange(id)}
            className={`flex-1 rounded-xl px-2 py-2 text-[13px] font-semibold ${id === value ? "bg-accent text-white" : "bg-white/7 hover:bg-white/12"}`}
          >
            {name}
          </button>
        ))}
      </div>
    </div>
  );
}

export function Heart({ on, title, onClick }: { on: boolean; title: string; onClick: () => void }) {
  const label = on ? `Unlike ${title}` : `Like ${title}`;
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      aria-pressed={on}
      onClick={onClick}
      className={`grid size-9 shrink-0 place-items-center rounded-full hover:bg-white/10 ${on ? "text-accent" : "text-mist hover:text-frost"}`}
    >
      <svg
        width="18"
        height="18"
        viewBox="0 0 24 24"
        className={on ? "beat" : ""}
        fill={on ? "currentColor" : "none"}
        stroke="currentColor"
        strokeWidth="1.8"
        strokeLinejoin="round"
        aria-hidden="true"
      >
        <path d={ICONS.heart} />
      </svg>
    </button>
  );
}

export function Toggle({
  label,
  hint,
  on,
  onChange,
  disabled,
}: {
  label: string;
  hint?: string;
  on: boolean;
  onChange: (on: boolean) => void;
  disabled?: boolean;
}) {
  return (
    <label className={`card flex items-center gap-4 rounded-2xl px-4 py-3 ${disabled ? "opacity-45" : ""}`}>
      <span className="flex-1">
        <span className="block font-semibold">{label}</span>
        {hint && <span className="text-mist text-[13px]">{hint}</span>}
      </span>
      <input
        type="checkbox"
        role="switch"
        className="peer sr-only"
        checked={on}
        disabled={disabled}
        onChange={(e) => onChange(e.target.checked)}
      />
      <span
        aria-hidden="true"
        className={`peer-focus-visible:outline-accent relative h-6 w-11 rounded-full transition peer-focus-visible:outline-2 peer-focus-visible:outline-offset-2 ${on ? "bg-accent" : "bg-white/15"}`}
      >
        <span
          className={`absolute top-1 size-4 rounded-full bg-white transition-all ${on ? "left-6" : "left-1"}`}
        />
      </span>
    </label>
  );
}

export function time(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds || 0));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const rest = String(s % 60).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${rest}` : `${m}:${rest}`;
}

export const count = (n: number, word: string) =>
  `${n.toLocaleString()} ${word}${n === 1 ? "" : "s"}`;

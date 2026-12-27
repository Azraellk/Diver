import { useEffect, useRef, useState } from "react";
import { currentTick, useStore } from "../store";
import { useCover } from "./covers";
import { ACCENT_PALETTE, paletteOf, startLiquid, type Look } from "./liquid";

/** The moving layer behind everything, and the liquid glass panels on it. */
export function Background() {
  const { prefs, player, still } = useStore();
  const canvas = useRef<HTMLCanvasElement>(null);
  const [works, setWorks] = useState(true);
  const art = useCover(player.path, 160);
  const palette = useRef(ACCENT_PALETTE);
  const latest = useRef({ ...prefs, reduce_motion: still });
  latest.current = { ...prefs, reduce_motion: still };

  useEffect(() => {
    let live = true;
    palette.current = ACCENT_PALETTE;
    // A cover that can't be read just keeps the usual colours.
    if (art) paletteOf(art).then((p) => live && (palette.current = p), () => undefined);
    return () => {
      live = false;
    };
  }, [art]);

  useEffect(() => {
    if (!canvas.current) return;
    let level = 0;
    const look = (): Look => {
      const p = latest.current;
      const bass = p.dots_react && !p.reduce_motion ? currentTick().bass : 0;
      level += (bass - level) * (bass > level ? 0.3 : 0.08);
      return {
        background: p.background,
        moving: !p.reduce_motion && p.glass !== "Solid",
        bass: level,
        palette: palette.current,
      };
    };
    const stop = startLiquid(canvas.current, look);
    if (!stop) setWorks(false);
    return () => stop?.();
  }, []);

  if (works) return <canvas ref={canvas} className="backdrop dimmed size-full" aria-hidden="true" />;
  if (prefs.background === "Off") return null;
  return (
    <div className="backdrop" aria-hidden="true">
      <div className={`${prefs.background === "Glow" ? "glow" : "dots"} breathe absolute inset-0`} />
    </div>
  );
}

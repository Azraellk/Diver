import { Fragment, useEffect, useId, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { useStore } from "../store";
import { addPanel, useLiquidReady } from "./liquid";

const RIM = 26; // How far from the edge the glass bends light, in pixels.
const RADIUS = 24;
const HALF = 2; // The lens is drawn at half size; it is smooth enough.

/**
 * Draws the lens: red and green say how far to move each pixel sideways and
 * down. Grey means "stay", so only the rounded rim bends what is behind it.
 */
function lensMap(width: number, height: number): string {
  const w = Math.max(1, Math.round(width / HALF));
  const h = Math.max(1, Math.round(height / HALF));
  const canvas = document.createElement("canvas");
  canvas.width = w;
  canvas.height = h;
  const c = canvas.getContext("2d");
  if (!c) return "";
  const image = c.createImageData(w, h);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const px = (x + 0.5) * HALF - width / 2;
      const py = (y + 0.5) * HALF - height / 2;
      const cx = Math.max(0, Math.abs(px) - (width / 2 - RADIUS));
      const cy = Math.max(0, Math.abs(py) - (height / 2 - RADIUS));
      const corner = cx > 0 && cy > 0;
      const toX = width / 2 - Math.abs(px);
      const toY = height / 2 - Math.abs(py);
      const inside = corner ? RADIUS - Math.hypot(cx, cy) : Math.min(toX, toY);
      let r = 128;
      let g = 128;
      if (inside < RIM) {
        // A circular bevel: hardly any bend inside, strongest at the edge.
        const t = 1 - Math.max(0, inside) / RIM;
        const bend = 1 - Math.sqrt(1 - t * t);
        const length = Math.hypot(cx, cy) || 1;
        const nx = corner ? cx / length : toX <= toY ? 1 : 0;
        const ny = corner ? cy / length : toX <= toY ? 0 : 1;
        r = 128 - Math.sign(px) * nx * bend * 127;
        g = 128 - Math.sign(py) * ny * bend * 127;
      }
      image.data.set([r, g, 128, 255], (y * w + x) * 4);
    }
  }
  c.putImageData(image, 0, 0);
  return canvas.toDataURL();
}

interface Props {
  as?: "div" | "aside" | "main" | "footer";
  className?: string;
  /** For panels above others, such as dialogs. */
  thick?: boolean;
  label?: string;
  /** How much of the moving colour shows through, from 0 to 1. */
  vivid?: number;
  children: ReactNode;
}

export function Glass({ as: Tag = "div", className = "", thick, label, vivid = 0.4, children }: Props) {
  const { prefs } = useStore();
  const id = `lens${useId().replace(/[^a-zA-Z0-9]/g, "")}`;
  const ref = useRef<HTMLDivElement>(null);
  const [lens, setLens] = useState<{ map: string; w: number; h: number } | null>(null);
  const gpu = useLiquidReady() && prefs.glass === "Liquid" && !thick;
  // Panels above others bend what is under them with a filter instead.
  const liquid = prefs.glass === "Liquid" && !gpu;

  useEffect(() => {
    if (gpu && ref.current) return addPanel(ref.current, vivid);
  }, [gpu, vivid]);

  useEffect(() => {
    const box = ref.current;
    if (!box || !liquid) {
      setLens(null);
      return;
    }
    let timer = 0;
    const measure = () => {
      const w = box.offsetWidth;
      const h = box.offsetHeight;
      if (w && h) setLens((l) => (l?.w === w && l.h === h ? l : { map: lensMap(w, h), w, h }));
    };
    measure();
    const watch = new ResizeObserver(() => {
      window.clearTimeout(timer);
      timer = window.setTimeout(measure, 120);
    });
    watch.observe(box);
    return () => {
      window.clearTimeout(timer);
      watch.disconnect();
    };
  }, [liquid]);

  return (
    <Tag
      ref={ref as never}
      aria-label={label}
      data-glass={gpu ? "Gpu" : prefs.glass}
      className={`glass ${thick ? "thick" : ""} ${className}`}
      style={lens ? ({ "--lens": `url(#${id})` } as CSSProperties) : undefined}
    >
      {lens && (
        <svg width="0" height="0" className="absolute" aria-hidden="true">
          <filter
            id={id}
            x="0"
            y="0"
            width={lens.w}
            height={lens.h}
            filterUnits="userSpaceOnUse"
            primitiveUnits="userSpaceOnUse"
            colorInterpolationFilters="sRGB"
          >
            <feImage
              href={lens.map}
              x="0"
              y="0"
              width={lens.w}
              height={lens.h}
              preserveAspectRatio="none"
              result="map"
            />
            {/* Each colour bends by a different amount, then they are joined. */}
            {(["48", "62", "78"] as const).map((scale, i) => (
              <Fragment key={scale}>
                <feDisplacementMap in="SourceGraphic" in2="map" scale={scale} xChannelSelector="R" yChannelSelector="G" />
                <feColorMatrix
                  values={[0, 1, 2].map((n) => `${n === i ? [0, 1, 2].map((m) => +(m === i)).join(" ") : "0 0 0"} 0 0`).join(" ") + " 0 0 0 1 0"}
                  result={`c${i}`}
                />
              </Fragment>
            ))}
            <feBlend in="c0" in2="c1" mode="screen" result="c01" />
            <feBlend in="c01" in2="c2" mode="screen" />
          </filter>
        </svg>
      )}
      {children}
    </Tag>
  );
}

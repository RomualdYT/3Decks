import { DeckIcon } from "../components/DeckIcon";

export type Data = Record<string, unknown>;
export const record = (value: unknown): Data =>
  value && typeof value === "object" && !Array.isArray(value) ? (value as Data) : {};
export const string = (value: unknown, fallback = "") =>
  typeof value === "string" && value ? value : fallback;
export const number = (value: unknown) =>
  typeof value === "number" && Number.isFinite(value) && value >= 0 ? value : null;
export const list = (value: unknown): unknown[] => (Array.isArray(value) ? value : []);
export const mediaTime = (value: unknown) => {
  const seconds = Math.floor(number(value) ?? 0);
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;
};
export function Label({
  x,
  y,
  width,
  size = 14,
  color = "#a2a2aa",
  bold = false,
  align = "left",
  children,
}: {
  x: number;
  y: number;
  width: number;
  size?: number;
  color?: string;
  bold?: boolean;
  align?: "left" | "center" | "right";
  children: React.ReactNode;
}) {
  return (
    <foreignObject x={x} y={y} width={width} height={size * 1.5}>
      <div
        className="console-top-label"
        style={{ fontSize: size, color, fontWeight: bold ? 700 : 400, textAlign: align }}
      >
        {children}
      </div>
    </foreignObject>
  );
}
export function Icon({
  name,
  x,
  y,
  size = 18,
  color = "#66CB10",
}: {
  name: string;
  x: number;
  y: number;
  size?: number;
  color?: string;
}) {
  return (
    <g transform={`translate(${x}, ${y})`} color={color}>
      <DeckIcon name={name} size={size} />
    </g>
  );
}
export function Equalizer({
  x,
  y,
  width,
  height,
  playing,
}: {
  x: number;
  y: number;
  width: number;
  height: number;
  playing: boolean;
}) {
  return (
    <g aria-hidden="true" className={playing ? "console-equalizer playing" : "console-equalizer"}>
      {Array.from({ length: 16 }, (_, i) => {
        const h = playing ? height * (0.23 + ((i * 7) % 13) / 18) : 2;
        return (
          <rect
            key={i}
            x={x + (i * width) / 16}
            y={y + height - h}
            width={width / 16 - 2.2}
            height={h}
            rx={2.5}
            fill="var(--media-accent)"
            style={{
              animationDelay: `${i * -0.17}s`,
              transformOrigin: `${x + (i * width) / 16}px ${y + height}px`,
            }}
          />
        );
      })}
    </g>
  );
}
export function Track({
  x,
  y,
  width,
  ratio,
  color = "var(--media-accent)",
}: {
  x: number;
  y: number;
  width: number;
  ratio: number;
  color?: string;
}) {
  const filled = width * Math.max(0, Math.min(1, ratio));
  return (
    <g>
      <rect x={x} y={y} width={width} height={5} rx={2.5} fill="#34343a" />
      {filled > 0 && <rect x={x} y={y} width={filled} height={5} rx={2.5} fill={color} />}
    </g>
  );
}

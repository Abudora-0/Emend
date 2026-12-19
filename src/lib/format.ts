import type { Kind, Lens } from "./api";

export const LENS: Record<Lens, { label: string; color: string; wash: string }> = {
  Money: { label: "Money", color: "var(--money)", wash: "#3A3350" },
  Hearts: { label: "Hearts", color: "var(--hearts)", wash: "#3A2E48" },
  RouteFlag: { label: "Route flag", color: "var(--route)", wash: "#243650" },
  Progress: { label: "Progress", color: "var(--progress)", wash: "#243E48" },
  Stats: { label: "Stats", color: "#B5BCD8", wash: "#2A3050" },
  Items: { label: "Items", color: "var(--items)", wash: "#332F52" },
  Noise: { label: "Noise", color: "var(--faint)", wash: "#232943" },
  Unsorted: { label: "Unsure", color: "var(--unsure)", wash: "#44303F" },
};

/** Case-insensitive match where `*` stands for any run of characters. Mirrors the classifier. */
export function glob(pattern: string, text: string): boolean {
  const re = pattern.toLowerCase().split("*").map((p) => p.replace(/[.+?^${}()|[\]\\]/g, "\\$&")).join(".*");
  return new RegExp(`^${re}$`, "s").test(text.toLowerCase());
}

/** Whether a profile rule covers a variable: any of its space separated patterns. */
export function ruleMatches(pattern: string, key: string, path: string): boolean {
  return pattern.split(/\s+/).some((p) => p && glob(p, p.includes("/") ? path : key));
}

export type LensFilter = Lens | "All";

export const LENS_ORDER: Lens[] = ["Money", "Hearts", "RouteFlag", "Progress", "Stats", "Items", "Unsorted", "Noise"];

export const KIND_LABEL: Record<Kind, string> = {
  Bool: "bool", Int: "int", Float: "float", Str: "str", List: "list", Map: "map", Object: "object", Opaque: "other",
};

export function bytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${Math.round(n / 1024)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

export function when(secs: number): string {
  const d = new Date(secs * 1000);
  const now = new Date();
  const hm = `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(now) - day(d)) / 86400000);
  if (diff === 0) return `today ${hm}`;
  if (diff === 1) return `yesterday ${hm}`;
  const year = d.getFullYear() === now.getFullYear() ? "" : ` ${d.getFullYear()}`;
  return `${d.getDate()} ${MONTHS[d.getMonth()]}${year} ${hm}`;
}

export function ago(secs: number): string {
  if (!secs) return "never";
  const days = Math.floor((Date.now() / 1000 - secs) / 86400);
  if (days <= 0) return "played today";
  if (days === 1) return "played yesterday";
  if (days < 14) return `played ${days} days ago`;
  if (days < 60) return `played ${Math.round(days / 7)} weeks ago`;
  return `played ${Math.round(days / 30)} months ago`;
}

export function grouped(text: string): string {
  return /^-?\d{5,}$/.test(text) ? Number(text).toLocaleString("en-US") : text;
}

/** Signed difference for numeric edits, such as +37,600. */
export function delta(kind: Kind, from: string, to: string): string {
  if (kind === "Bool") return `${from === "true" ? "on" : "off"} to ${to === "true" ? "on" : "off"}`;
  if (kind !== "Int" && kind !== "Float") return "edited";
  const d = Number(to) - Number(from);
  if (!Number.isFinite(d)) return "edited";
  const s = kind === "Int" ? Math.abs(d).toLocaleString("en-US") : String(Math.abs(Math.round(d * 1000) / 1000));
  return `${d >= 0 ? "+" : "-"}${s}`;
}

export function initial(name: string): string {
  return (name.trim()[0] ?? "?").toUpperCase();
}

/** How long ago a moment in milliseconds was, such as "just now" or "3 min ago". */
export function since(ms: number | null): string {
  if (!ms) return "not scanned yet";
  const mins = Math.floor((Date.now() - ms) / 60000);
  if (mins < 1) return "just now";
  if (mins < 60) return `${mins} min ago`;
  const hours = Math.floor(mins / 60);
  return `${hours} ${hours === 1 ? "hour" : "hours"} ago`;
}

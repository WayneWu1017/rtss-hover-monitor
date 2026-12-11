export function clampPct(pct: number | null): number {
  if (pct === null || Number.isNaN(pct)) return 0;
  return Math.min(100, Math.max(0, pct));
}

export function tempClass(temp: number | null, normal: string): string {
  if (temp === null || Number.isNaN(temp)) return normal;
  if (temp >= 75) return "text-red-400";
  if (temp >= 65) return "text-amber-400";
  return normal;
}

export function pctClass(pct: number | null, normal: string): string {
  if (pct === null || Number.isNaN(pct)) return normal;
  if (pct >= 85) return "text-red-400";
  if (pct >= 75) return "text-amber-400";
  return normal;
}

export function ringStrokeColor(
  pct: number | null,
  tempC: number | null,
  accent: "cpu" | "gpu"
): string {
  if ((tempC ?? 0) >= 75 || (pct ?? 0) >= 85) return "#f87171";
  if ((tempC ?? 0) >= 65 || (pct ?? 0) >= 75) return "#fbbf24";
  return accent === "cpu" ? "var(--hm-accent-cpu)" : "var(--hm-accent-gpu)";
}

export function fmtRate(mbps: number | null): string {
  if (mbps === null || Number.isNaN(mbps)) return "--";
  return mbps >= 10 ? `${mbps.toFixed(0)}M` : `${mbps.toFixed(1)}M`;
}

export function fmtUptime(secs: number | null): string {
  if (secs === null || Number.isNaN(secs)) return "--";
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  return h > 0 ? `${h}h ${m}m` : `${m}m`;
}

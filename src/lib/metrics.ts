import type { LayoutItem, Locale, TelemetrySnapshot } from "../types.ts";
import { fmtRate, fmtUptime, pctClass, tempClass } from "./formatters.ts";
import { getMetricLabel, type StaticMetricKey } from "./i18n.ts";

export type MetricGroup = "gpu" | "cpu" | "system" | "disks" | "fans";
export type MetricAccent = "gpu" | "cpu" | "power";

export interface MetricSpec {
  id: string;
  group: MetricGroup;
  defaultSpan: 1 | 2;
  accent: MetricAccent;
}

export interface ResolvedMetricCell {
  id: string;
  span: 1 | 2;
  label: string;
  valueText: string;
  colorClass: string;
  accent: MetricAccent;
}

export interface ChecklistEntry {
  id: string;
  group: MetricGroup;
  label: string;
  liveValue: string;
  accent: MetricAccent;
  offline: boolean;
  defaultSpan: 1 | 2;
}

const GPU_TEXT = "text-emerald-300";
const CPU_TEXT = "text-cyan-300";
const POWER_TEXT = "text-amber-400";

const STATIC_METRICS: MetricSpec[] = [
  { id: "gpu_temp", group: "gpu", defaultSpan: 1, accent: "gpu" },
  { id: "gpu_usage", group: "gpu", defaultSpan: 1, accent: "gpu" },
  { id: "gpu_clock", group: "gpu", defaultSpan: 1, accent: "gpu" },
  { id: "gpu_power", group: "gpu", defaultSpan: 1, accent: "gpu" },
  { id: "vram", group: "gpu", defaultSpan: 1, accent: "gpu" },
  { id: "gpu_mc", group: "gpu", defaultSpan: 1, accent: "gpu" },
  { id: "gpu_fan", group: "gpu", defaultSpan: 2, accent: "gpu" },
  { id: "gpu_enc_dec", group: "gpu", defaultSpan: 2, accent: "gpu" },
  { id: "cpu_temp", group: "cpu", defaultSpan: 1, accent: "cpu" },
  { id: "cpu_usage", group: "cpu", defaultSpan: 1, accent: "cpu" },
  { id: "cpu_clock", group: "cpu", defaultSpan: 1, accent: "cpu" },
  { id: "cpu_power", group: "cpu", defaultSpan: 1, accent: "cpu" },
  { id: "rtss_fps", group: "system", defaultSpan: 1, accent: "power" },
  { id: "total_power", group: "system", defaultSpan: 1, accent: "power" },
  { id: "ram", group: "system", defaultSpan: 1, accent: "cpu" },
  { id: "network", group: "system", defaultSpan: 2, accent: "gpu" },
  { id: "uptime", group: "system", defaultSpan: 1, accent: "gpu" },
];

const STATIC_METRIC_IDS: ReadonlySet<string> = new Set(
  STATIC_METRICS.map((m) => m.id),
);

const STATIC_METRIC_KEYS: StaticMetricKey[] = [
  "gpu_temp",
  "gpu_usage",
  "gpu_clock",
  "gpu_power",
  "vram",
  "gpu_mc",
  "gpu_fan",
  "gpu_enc_dec",
  "cpu_temp",
  "cpu_usage",
  "cpu_clock",
  "cpu_power",
  "rtss_fps",
  "total_power",
  "ram",
  "network",
  "uptime",
];

interface FormattedValue {
  valueText: string;
  colorClass: string;
}

type MetricFormatter = (snap: TelemetrySnapshot, span: 1 | 2) => FormattedValue;

function fmt(v: number | null, decimals = 0, unit = ""): string {
  return v === null || Number.isNaN(v) ? "--" : `${v.toFixed(decimals)}${unit}`;
}

function usedTotal(used: number | null, total: number | null, span: 1 | 2): string {
  if (used === null || Number.isNaN(used)) return "--";
  const usedText = used.toFixed(1);
  if (span === 2 && total !== null && !Number.isNaN(total)) {
    return `${usedText} / ${total.toFixed(0)}G`;
  }
  return `${usedText}G`;
}

function ratioPct(used: number | null, total: number | null): number | null {
  if (used === null || Number.isNaN(used) || total === null || !total) return null;
  return (used / total) * 100;
}

function diskFor(snap: TelemetrySnapshot, letter: string) {
  return snap.disks.find((d) => d.letter === letter) ?? null;
}

function fanIndexFromId(id: string): number | null {
  const index = Number(id.slice("fan:".length));
  return Number.isInteger(index) && index >= 0 ? index : null;
}

function letterFromId(id: string): string {
  return id.slice(id.indexOf(":") + 1);
}

const STATIC_FORMATTERS: Record<StaticMetricKey, MetricFormatter> = {
  gpu_temp: (snap, span) => ({
    valueText: fmt(snap.gpuTempC, 0, span === 1 ? "°C" : " °C"),
    colorClass: tempClass(snap.gpuTempC, GPU_TEXT),
  }),
  gpu_usage: (snap, span) => ({
    valueText: fmt(snap.gpuUsagePct, 0, span === 1 ? "%" : " %"),
    colorClass: pctClass(snap.gpuUsagePct, GPU_TEXT),
  }),
  gpu_clock: (snap, span) => ({
    valueText: fmt(snap.gpuClockMhz, 0, span === 1 ? "M" : " MHz"),
    colorClass: GPU_TEXT,
  }),
  gpu_power: (snap, span) => ({
    valueText: fmt(snap.gpuPowerW, 1, span === 1 ? "W" : " W"),
    colorClass: GPU_TEXT,
  }),
  vram: (snap, span) => ({
    valueText: usedTotal(snap.vramUsedGb, snap.vramTotalGb, span),
    colorClass: pctClass(
      ratioPct(snap.vramUsedGb, snap.vramTotalGb),
      GPU_TEXT,
    ),
  }),
  gpu_mc: (snap, span) => ({
    valueText: fmt(snap.gpuMemoryCtrlPct, 0, span === 1 ? "%" : " % MC"),
    colorClass: pctClass(snap.gpuMemoryCtrlPct, GPU_TEXT),
  }),
  gpu_fan: (snap, span) => {
    const pctText =
      snap.gpuFanPct === null || Number.isNaN(snap.gpuFanPct)
        ? "--"
        : `${snap.gpuFanPct.toFixed(0)}%`;
    const rpmText =
      snap.gpuFanRpm === null || Number.isNaN(snap.gpuFanRpm)
        ? "-- RPM"
        : `${snap.gpuFanRpm.toFixed(0)} RPM`;
    const hasData = pctText !== "--" || rpmText !== "-- RPM";
    if (span === 1) return { valueText: pctText, colorClass: GPU_TEXT };
    return {
      valueText: !hasData ? "-- RPM" : `${pctText} · ${rpmText}`,
      colorClass: GPU_TEXT,
    };
  },
  gpu_enc_dec: (snap, span) => {
    const encText = fmt(snap.gpuEncPct, 0, "%");
    const decText = fmt(snap.gpuDecPct, 0, "%");
    return span === 1
      ? {
          valueText: `${fmt(snap.gpuEncPct, 0)}/${decText}`,
          colorClass: GPU_TEXT,
        }
      : { valueText: `Enc ${encText} / Dec ${decText}`, colorClass: GPU_TEXT };
  },
  cpu_temp: (snap, span) => ({
    valueText: fmt(snap.cpuTempC, 0, span === 1 ? "°C" : " °C"),
    colorClass: tempClass(snap.cpuTempC, CPU_TEXT),
  }),
  cpu_usage: (snap, span) => {
    if (snap.cpuUsagePct === null || Number.isNaN(snap.cpuUsagePct)) {
      return { valueText: "--", colorClass: pctClass(null, CPU_TEXT) };
    }
    const base = `${snap.cpuUsagePct.toFixed(0)}%`;
    const withMax =
      snap.cpuMaxThreadPct !== null && !Number.isNaN(snap.cpuMaxThreadPct)
        ? `${base} (max ${snap.cpuMaxThreadPct.toFixed(0)}%)`
        : base;
    return {
      valueText: span === 1 ? base : withMax,
      colorClass: pctClass(snap.cpuUsagePct, CPU_TEXT),
    };
  },
  cpu_clock: (snap, span) => ({
    valueText: fmt(snap.cpuClockMhz, 0, span === 1 ? "M" : " MHz"),
    colorClass: CPU_TEXT,
  }),
  cpu_power: (snap, span) => ({
    valueText: fmt(snap.cpuPowerW, 1, span === 1 ? "W" : " W"),
    colorClass: CPU_TEXT,
  }),
  rtss_fps: (snap, span) => {
    const raw =
      snap.fpsText === null ? null : snap.fpsText.trim().replace(/\s*fps$/i, "");
    return {
      valueText: span === 1 ? (raw || "--") : `${raw || "--"} fps`,
      colorClass: POWER_TEXT,
    };
  },
  total_power: (snap, span) => ({
    valueText: fmt(snap.totalPowerW, 0, span === 1 ? "W" : " W All"),
    colorClass: POWER_TEXT,
  }),
  ram: (snap, span) => ({
    valueText: usedTotal(snap.ramUsedGb, snap.ramTotalGb, span),
    colorClass: pctClass(ratioPct(snap.ramUsedGb, snap.ramTotalGb), CPU_TEXT),
  }),
  network: (snap, span) => {
    const down = snap.netDownMbS;
    const up = snap.netUpMbS;
    if (span === 1) {
      const downText =
        down === null || Number.isNaN(down)
          ? "--"
          : fmtRate(down).replace(/M$/, "");
      const upText = up === null || Number.isNaN(up) ? "--" : fmtRate(up);
      return { valueText: `↓${downText} ↑${upText}`, colorClass: GPU_TEXT };
    }
    const downText =
      down === null || Number.isNaN(down) ? "--" : `${down.toFixed(1)}M/s`;
    const upText =
      up === null || Number.isNaN(up) ? "--" : `${up.toFixed(1)}M/s`;
    return { valueText: `↓ ${downText} ↑ ${upText}`, colorClass: GPU_TEXT };
  },
  uptime: (snap) => ({
    valueText: fmtUptime(snap.uptimeSecs),
    colorClass: GPU_TEXT,
  }),
};

function formatDiskIo(
  snap: TelemetrySnapshot,
  letter: string,
  span: 1 | 2,
): FormattedValue | null {
  const disk = diskFor(snap, letter);
  if (!disk) return null;
  const pctText = fmt(disk.activePct, 0, "%");
  return span === 1
    ? {
        valueText: `${pctText} Act`,
        colorClass: pctClass(disk.activePct, GPU_TEXT),
      }
    : {
        valueText: `${pctText} · R ${fmtRate(disk.readMbS)} / W ${fmtRate(
          disk.writeMbS,
        )}`,
        colorClass: pctClass(disk.activePct, GPU_TEXT),
      };
}

function formatDiskFree(
  snap: TelemetrySnapshot,
  letter: string,
  span: 1 | 2,
): FormattedValue | null {
  const disk = diskFor(snap, letter);
  if (!disk) return null;
  const free = disk.freeGb;
  const valueText =
    free === null || Number.isNaN(free)
      ? "--"
      : span === 1
        ? `${free.toFixed(0)}G`
        : `${free.toFixed(0)} G Free`;
  return { valueText, colorClass: GPU_TEXT };
}

function formatFan(
  snap: TelemetrySnapshot,
  index: number,
  span: 1 | 2,
): FormattedValue | null {
  const fan = snap.fans[index];
  if (!fan) return null;
  const rpmText = `${fan.rpm.toFixed(0)} RPM`;
  return {
    valueText: span === 1 ? rpmText : `${fan.label} ${rpmText}`,
    colorClass: CPU_TEXT,
  };
}

export function defaultSpanFor(id: string): 1 | 2 {
  if (id.startsWith("disk_free:")) return 1;
  if (id.startsWith("fan:")) return 1;
  const staticSpec = STATIC_METRICS.find((m) => m.id === id);
  if (staticSpec) return staticSpec.defaultSpan;
  if (id.startsWith("disk:")) return 2;
  return 1;
}

function accentFor(id: string): MetricAccent {
  const staticSpec = STATIC_METRICS.find((m) => m.id === id);
  if (staticSpec) return staticSpec.accent;
  if (id.startsWith("fan:")) return "cpu";
  return "gpu";
}

function groupFor(id: string): MetricGroup {
  const staticSpec = STATIC_METRICS.find((m) => m.id === id);
  if (staticSpec) return staticSpec.group;
  if (id.startsWith("fan:")) return "fans";
  return "disks";
}

function formatMetric(id: string, snap: TelemetrySnapshot, span: 1 | 2): FormattedValue | null {
  if (id.startsWith("disk_free:")) return formatDiskFree(snap, letterFromId(id), span);
  if (id.startsWith("disk:")) return formatDiskIo(snap, letterFromId(id), span);
  if (id.startsWith("fan:")) {
    const index = fanIndexFromId(id);
    return index === null ? null : formatFan(snap, index, span);
  }
  if (STATIC_METRIC_IDS.has(id)) {
    return STATIC_FORMATTERS[id as StaticMetricKey](snap, span);
  }
  return null;
}

function fanLabelFor(id: string, snap: TelemetrySnapshot): string | undefined {
  if (!id.startsWith("fan:")) return undefined;
  const index = fanIndexFromId(id);
  return index === null ? undefined : snap.fans[index]?.label;
}

export function resolveRenderableCells(
  items: LayoutItem[],
  snap: TelemetrySnapshot,
  locale: Locale,
): ResolvedMetricCell[] {
  const cells: ResolvedMetricCell[] = [];
  for (const item of items) {
    const formatted = formatMetric(item.id, snap, item.span);
    if (!formatted) continue;
    cells.push({
      id: item.id,
      span: item.span,
      label: getMetricLabel(locale, item.id, "card", fanLabelFor(item.id, snap)),
      valueText: formatted.valueText,
      colorClass: formatted.colorClass,
      accent: accentFor(item.id),
    });
  }
  return cells;
}

export function buildChecklistEntries(
  activeItems: LayoutItem[],
  snap: TelemetrySnapshot,
  locale: Locale,
): ChecklistEntry[] {
  const entries: ChecklistEntry[] = [];
  const seen = new Set<string>();

  STATIC_METRIC_KEYS.forEach((key, i) => {
    const spec = STATIC_METRICS[i];
    const formatted = STATIC_FORMATTERS[key](snap, 1);
    entries.push({
      id: spec.id,
      group: spec.group,
      label: getMetricLabel(locale, spec.id, "settings"),
      liveValue: formatted.valueText,
      accent: spec.accent,
      offline: false,
      defaultSpan: spec.defaultSpan,
    });
    seen.add(spec.id);
  });

  for (const disk of snap.disks) {
    const ioId = `disk:${disk.letter}`;
    const freeId = `disk_free:${disk.letter}`;
    const io = formatDiskIo(snap, disk.letter, 1);
    const free = formatDiskFree(snap, disk.letter, 1);
    entries.push({
      id: ioId,
      group: "disks",
      label: getMetricLabel(locale, ioId, "settings"),
      liveValue: io?.valueText ?? "--",
      accent: "gpu",
      offline: false,
      defaultSpan: 2,
    });
    entries.push({
      id: freeId,
      group: "disks",
      label: getMetricLabel(locale, freeId, "settings"),
      liveValue: free?.valueText ?? "--",
      accent: "gpu",
      offline: false,
      defaultSpan: 1,
    });
    seen.add(ioId);
    seen.add(freeId);
  }

  snap.fans.forEach((fan, index) => {
    const fanId = `fan:${index}`;
    const formatted = formatFan(snap, index, 1);
    entries.push({
      id: fanId,
      group: "fans",
      label: getMetricLabel(locale, fanId, "settings", fan.label),
      liveValue: formatted?.valueText ?? "--",
      accent: "cpu",
      offline: false,
      defaultSpan: 1,
    });
    seen.add(fanId);
  });

  for (const item of activeItems) {
    if (seen.has(item.id)) continue;
    const isDynamic =
      item.id.startsWith("disk:") ||
      item.id.startsWith("disk_free:") ||
      item.id.startsWith("fan:");
    if (!isDynamic) continue;
    entries.push({
      id: item.id,
      group: groupFor(item.id),
      label: getMetricLabel(
        locale,
        item.id,
        "settings",
        fanLabelFor(item.id, snap),
      ),
      liveValue: "--",
      accent: accentFor(item.id),
      offline: true,
      defaultSpan: defaultSpanFor(item.id),
    });
    seen.add(item.id);
  }

  return entries;
}

export function toggleMetricInPage(items: LayoutItem[], id: string): LayoutItem[] {
  const existing = items.find((item) => item.id === id);
  if (existing) return items.filter((item) => item.id !== id);
  return [...items, { id, span: defaultSpanFor(id) }];
}

export function reorderLayoutItems(
  items: LayoutItem[],
  fromIndex: number,
  toIndex: number,
): LayoutItem[] {
  if (
    fromIndex < 0 ||
    fromIndex >= items.length ||
    toIndex < 0 ||
    toIndex >= items.length ||
    fromIndex === toIndex
  ) {
    return items.slice();
  }
  const next = items.slice();
  const [moved] = next.splice(fromIndex, 1);
  next.splice(toIndex, 0, moved);
  return next;
}

export function toggleItemSpan(items: LayoutItem[], id: string): LayoutItem[] {
  return items.map((item) =>
    item.id === id ? { ...item, span: item.span === 1 ? 2 : 1 } : item,
  );
}

/** Clamps measured expanded-panel scrollHeight within the 356x296 Windows canvas (<= 280px). */
export function resolveExpandedHeight(
  scrollHeight: number,
  currentHeight: number,
): number {
  return scrollHeight > 40 ? Math.min(280, scrollHeight) : currentHeight;
}
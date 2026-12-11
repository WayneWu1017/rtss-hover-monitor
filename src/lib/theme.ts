import type { LayoutConfig, ThemeConfig } from "../types.ts";

export const DEFAULT_THEME: ThemeConfig = {
  bgTint: "#101520",
  bgOpacity: 0.56,
  sheenIntensity: 0.2,
  grainIntensity: 0.045,
  borderColor: "#ffffff",
  borderOpacity: 0.25,
  textPrimary: "#f4f4f5",
  textLabel: "#a1a1aa",
  textHaloColor: "#000000",
  textHaloIntensity: 0.72,
  accentGpu: "#6ee7b7",
  accentCpu: "#67e8f9",
  accentPower: "#fbbf24",
  surfaceBtnOpacity: 0.08,
  fontScale: 1,
};

export type ThemePresetKey = "defaultSlate" | "lightFrosted" | "cyberViolet" | "stealthDark";

export interface ThemePreset {
  id: string;
  labelKey: ThemePresetKey;
  theme: ThemeConfig;
}

export const THEME_PRESETS: ReadonlyArray<ThemePreset> = [
  { id: "defaultSlate", labelKey: "defaultSlate", theme: { ...DEFAULT_THEME } },
  {
    id: "lightFrosted",
    labelKey: "lightFrosted",
    theme: {
      ...DEFAULT_THEME,
      bgTint: "#e2e8f0",
      bgOpacity: 0.34,
      textPrimary: "#0f172a",
      textLabel: "#475569",
      textHaloColor: "#ffffff",
      accentGpu: "#059669",
      accentCpu: "#0284c7",
      accentPower: "#d97706",
    },
  },
  {
    id: "cyberViolet",
    labelKey: "cyberViolet",
    theme: {
      ...DEFAULT_THEME,
      bgTint: "#1c0b2b",
      borderColor: "#f472b6",
      accentPower: "#f472b6",
    },
  },
  {
    id: "stealthDark",
    labelKey: "stealthDark",
    theme: {
      ...DEFAULT_THEME,
      bgTint: "#05070a",
      bgOpacity: 0.84,
    },
  },
];

const HEX_RE = /^#[0-9a-fA-F]{6}$/;

function isHexColor(value: unknown): value is string {
  return typeof value === "string" && HEX_RE.test(value.trim());
}

export function hexToRgbTuple(hex: string, fallback: string = DEFAULT_THEME.bgTint): string {
  const normalized = typeof hex === "string" ? hex.trim() : "";
  const source = HEX_RE.test(normalized) ? normalized : fallback.trim();
  if (!HEX_RE.test(source)) return DEFAULT_THEME.bgTint.match(/^#(..)(..)(..)$/)!
    .slice(1)
    .map((part) => String(parseInt(part, 16)))
    .join(", ");
  const parts = source.match(/^#(..)(..)(..)$/)!;
  return parts.slice(1).map((part) => String(parseInt(part, 16))).join(", ");
}

function clampNumber(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function sanitizeHex(value: unknown, fallback: string): string {
  if (isHexColor(value)) return value.trim().toLowerCase();
  return fallback;
}

function sanitizeNumber(value: unknown, fallback: number, min: number, max: number): number {
  const num = typeof value === "number" ? value : Number(value);
  if (!Number.isFinite(num)) return fallback;
  return clampNumber(num, min, max);
}

export function sanitizeTheme(raw?: Partial<ThemeConfig> | null): ThemeConfig {
  const source: Partial<ThemeConfig> = raw ?? {};
  return {
    bgTint: sanitizeHex(source.bgTint, DEFAULT_THEME.bgTint),
    bgOpacity: sanitizeNumber(source.bgOpacity, DEFAULT_THEME.bgOpacity, 0.05, 0.95),
    sheenIntensity: sanitizeNumber(source.sheenIntensity, DEFAULT_THEME.sheenIntensity, 0, 0.5),
    grainIntensity: sanitizeNumber(source.grainIntensity, DEFAULT_THEME.grainIntensity, 0, 0.18),
    borderColor: sanitizeHex(source.borderColor, DEFAULT_THEME.borderColor),
    borderOpacity: sanitizeNumber(source.borderOpacity, DEFAULT_THEME.borderOpacity, 0, 0.8),
    textPrimary: sanitizeHex(source.textPrimary, DEFAULT_THEME.textPrimary),
    textLabel: sanitizeHex(source.textLabel, DEFAULT_THEME.textLabel),
    textHaloColor: sanitizeHex(source.textHaloColor, DEFAULT_THEME.textHaloColor),
    textHaloIntensity: sanitizeNumber(source.textHaloIntensity, DEFAULT_THEME.textHaloIntensity, 0, 1),
    accentGpu: sanitizeHex(source.accentGpu, DEFAULT_THEME.accentGpu),
    accentCpu: sanitizeHex(source.accentCpu, DEFAULT_THEME.accentCpu),
    accentPower: sanitizeHex(source.accentPower, DEFAULT_THEME.accentPower),
    surfaceBtnOpacity: sanitizeNumber(source.surfaceBtnOpacity, DEFAULT_THEME.surfaceBtnOpacity, 0, 0.35),
    fontScale: sanitizeNumber(source.fontScale, DEFAULT_THEME.fontScale, 0.85, 1.35),
  };
}

function round4(value: number): number {
  return Number(value.toFixed(4));
}

export function themeToCssVars(theme: ThemeConfig, options?: { isExpanded?: boolean }): string {
  const t = sanitizeTheme(theme);
  const isExpanded = options?.isExpanded ?? false;
  const bgOpacity = t.bgOpacity;
  const midAlpha = isExpanded
    ? Math.min(0.98, round4(bgOpacity + 0.04))
    : round4(bgOpacity);
  const topAlpha = clampNumber(round4(midAlpha - 0.1), 0.02, 0.98);
  const bottomAlpha = clampNumber(round4(midAlpha + 0.1), 0.04, 0.98);

  return [
    `--hm-bg-rgb: ${hexToRgbTuple(t.bgTint)}`,
    `--hm-bg-top-alpha: ${topAlpha}`,
    `--hm-bg-mid-alpha: ${midAlpha}`,
    `--hm-bg-bottom-alpha: ${bottomAlpha}`,
    `--hm-sheen-alpha: ${round4(t.sheenIntensity)}`,
    `--hm-grain-alpha: ${round4(t.grainIntensity)}`,
    `--hm-border-rgb: ${hexToRgbTuple(t.borderColor)}`,
    `--hm-border-alpha: ${round4(t.borderOpacity)}`,
    `--hm-text-primary: ${t.textPrimary}`,
    `--hm-text-primary-rgb: ${hexToRgbTuple(t.textPrimary)}`,
    `--hm-text-label: ${t.textLabel}`,
    `--hm-halo-rgb: ${hexToRgbTuple(t.textHaloColor)}`,
    `--hm-halo-alpha: ${round4(t.textHaloIntensity)}`,
    `--hm-accent-gpu: ${t.accentGpu}`,
    `--hm-accent-cpu: ${t.accentCpu}`,
    `--hm-accent-power: ${t.accentPower}`,
    `--hm-btn-alpha: ${round4(t.surfaceBtnOpacity)}`,
    `--hm-font-scale: ${round4(t.fontScale)}`,
  ].join("; ");
}

export function matchingPresetId(theme: ThemeConfig): ThemePresetKey | null {
  const keys = Object.keys(DEFAULT_THEME) as Array<keyof ThemeConfig>;
  for (const preset of THEME_PRESETS) {
    const match = keys.every((key) => preset.theme[key] === theme[key]);
    if (match) return preset.labelKey;
  }
  return null;
}

export function resetThemeConfig(config: LayoutConfig): LayoutConfig {
  return {
    version: config.version,
    locale: config.locale,
    page1: config.page1,
    page2: config.page2,
    theme: { ...DEFAULT_THEME },
  };
}

export interface DebouncedSaver<T> {
  schedule(value: T): void;
  flush(): Promise<void>;
  cancel(): void;
  isPending(): boolean;
}

export function createDebouncedSaver<T>(
  saveFn: (value: T) => void | Promise<unknown>,
  delayMs: number,
): DebouncedSaver<T> {
  let timer: ReturnType<typeof setTimeout> | null = null;
  let pendingValue: T | null = null;
  let hasPending = false;

  function cancel() {
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
    pendingValue = null;
    hasPending = false;
  }

  async function flush() {
    if (!hasPending) return;
    const val = pendingValue as T;
    cancel();
    await saveFn(val);
  }

  function schedule(value: T) {
    if (timer !== null) clearTimeout(timer);
    pendingValue = value;
    hasPending = true;
    timer = setTimeout(() => {
      void flush();
    }, delayMs);
  }

  return {
    schedule,
    flush,
    cancel,
    isPending: () => hasPending,
  };
}
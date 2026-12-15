export interface FanReading {
  label: string;
  rpm: number;
}

export interface DiskDriveStat {
  letter: string;
  activePct: number | null;
  readMbS: number | null;
  writeMbS: number | null;
  freeGb: number | null;
  totalGb: number | null;
}

export interface TelemetrySnapshot {
  provider: string;
  providerDetail: string;
  gpuName: string | null;
  cpuName: string | null;
  fpsText: string | null;

  gpuClockMhz: number | null;
  cpuClockMhz: number | null;
  gpuTempC: number | null;
  cpuTempC: number | null;
  gpuPowerW: number | null;
  cpuPowerW: number | null;
  totalPowerW: number | null;

  gpuUsagePct: number | null;
  cpuUsagePct: number | null;
  cpuMaxThreadPct: number | null;
  gpuMemoryCtrlPct: number | null;

  vramUsedGb: number | null;
  vramTotalGb: number | null;
  ramUsedGb: number | null;
  ramTotalGb: number | null;

  gpuFanPct: number | null;
  gpuFanRpm: number | null;
  gpuEncPct: number | null;
  gpuDecPct: number | null;
  fanSource: string | null;
  fans: FanReading[];
  disks: DiskDriveStat[];
  netDownMbS: number | null;
  netUpMbS: number | null;
  uptimeSecs: number | null;
}

export type Locale = "en" | "zh-TW";

export type PageId = "page1" | "page2" | "writes";

export interface LayoutItem {
  id: string;
  span: 1 | 2;
}

export interface ThemeConfig {
  bgTint: string;
  bgOpacity: number;
  sheenIntensity: number;
  grainIntensity: number;
  borderColor: string;
  borderOpacity: number;
  textPrimary: string;
  textLabel: string;
  textHaloColor: string;
  textHaloIntensity: number;
  accentGpu: string;
  accentCpu: string;
  accentPower: string;
  surfaceBtnOpacity: number;
  fontScale: number;
}

export interface LayoutConfig {
  version: 1;
  locale: Locale;
  page1: LayoutItem[];
  page2: LayoutItem[];
  theme: ThemeConfig;
}

export type CollapseStyle = "pill" | "tab";

export type HorizontalAnchor = "left" | "right";
export type VerticalAnchor = "top" | "bottom";

export interface AnchorCorner {
  horizontal: HorizontalAnchor;
  vertical: VerticalAnchor;
}

// AI write monitor; field names mirror the Rust structs' camelCase serde output.
export interface WriteRule {
  id: string;
  label: string;
  enabled: boolean;
  processName: string;
  pathContains: string;
}

export interface WriteMonitorSettings {
  enabled: boolean;
  thresholdGb: number;
  rules: WriteRule[];
}

export interface WriteToolRow {
  ruleId: string;
  label: string;
  own1h: number;
  child1h: number;
  ownToday: number;
  childToday: number;
  ownOver: boolean;
  childOver: boolean;
  ownExceededToday: boolean;
  childExceededToday: boolean;
  running: boolean;
}

export interface WriteMonitorView {
  supported: boolean;
  enabled: boolean;
  thresholdGb: number;
  /** Local "YYYY-MM-DD" of today, or "" when the monitor is off or not yet ticked. */
  today: string;
  rows: WriteToolRow[];
  unreadableCount: number;
  anyOwnOver: boolean;
}

export interface WriteDayRecord {
  date: string;
  ruleId: string;
  label: string;
  ownBytes: number;
  childBytes: number;
  ownExceeded: boolean;
  childExceeded: boolean;
}

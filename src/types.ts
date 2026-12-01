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
}

export type CollapseStyle = "pill" | "tab";

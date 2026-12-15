import type { Locale } from "../types";
import type { ThemePresetKey } from "./theme.ts";

export interface MetricLabelPair {
  card: string;
  settings: string;
}

export type GroupKey = "gpu" | "cpu" | "system" | "disks" | "fans";

export type StaticMetricKey =
  | "gpu_temp"
  | "gpu_usage"
  | "gpu_clock"
  | "gpu_power"
  | "vram"
  | "gpu_mc"
  | "gpu_fan"
  | "gpu_enc_dec"
  | "cpu_temp"
  | "cpu_usage"
  | "cpu_clock"
  | "cpu_power"
  | "rtss_fps"
  | "total_power"
  | "ram"
  | "network"
  | "uptime";

export interface LocaleMessages {
  // Settings UI chrome (Figma 29:81)
  settingsTitle: string;
  resetDefault: string;
  done: string;
  previewHeading: string;
  page1: string;
  page2: string;
  p1Short: string;
  p2Short: string;
  dragHint: string;
  dragFooterNote: string;
  fullSpanBadge: string;
  offlineBadge: string;
  emptyPageHint: string;

  // Overlay card chrome (Figma 29:193)
  monitorHeader: string;
  noMetricsPrompt: string;
  openSettings: string;
  footerSettings: string;
  footerMenu: string;
  switchPageTooltip: string;
  pinTooltip: string;
  pin: string;
  unpin: string;
  edgeTab: string;
  pill: string;
  topRight: string;
  exit: string;

  // Dynamic fan fallback template; "{n}" is replaced with the 1-based fan index.
  fanFallback: string;

  groups: Record<GroupKey, string>;
  metrics: Record<StaticMetricKey, MetricLabelPair>;
  appearance: AppearanceMessages;
  writes: WriteMonitorMessages;
}

export interface WriteMonitorMessages {
  tab: string;
  pageTitle: string;
  pageShort: string;
  own1h: string;
  child1h: string;
  today: string;
  empty: string;
  /** "{n}" is replaced with the unreadable process count. */
  unreadable: string;
  enable: string;
  threshold: string;
  rulesHeading: string;
  ruleName: string;
  ruleProcess: string;
  rulePath: string;
  addRule: string;
  removeRule: string;
  restoreRules: string;
  testNotification: string;
  note: string;
  historyHeading: string;
  date: string;
  ownLabel: string;
  childLabel: string;
}

export interface AppearanceMessages {
  tabMetrics: string;
  tabAppearance: string;
  presetsHeading: string;
  presets: Record<ThemePresetKey, string>;
  backgroundHeading: string;
  bgTint: string;
  bgOpacity: string;
  sheenIntensity: string;
  grainIntensity: string;
  borderColor: string;
  borderOpacity: string;
  surfaceBtnOpacity: string;
  textHeading: string;
  textPrimary: string;
  textLabel: string;
  textHaloColor: string;
  textHaloIntensity: string;
  fontScale: string;
  accentsHeading: string;
  accentGpu: string;
  accentCpu: string;
  accentPower: string;
  previewHeading: string;
  resetStyle: string;
  collapsedPreviewLabel: string;
  expandedPreviewLabel: string;
  backdropDarkGame: string;
  backdropVivid: string;
  backdropBrightDesktop: string;
  backdropEditor: string;
  liveSyncNote: string;
}

export const SUPPORTED_LOCALES: ReadonlyArray<{
  id: Locale;
  shortLabel: string;
  nativeName: string;
}> = [
  { id: "en", shortLabel: "EN", nativeName: "English" },
  { id: "zh-TW", shortLabel: "繁中", nativeName: "繁體中文" },
];

const EN_MESSAGES: LocaleMessages = {
  settingsTitle: "Hover Monitor · Settings",
  resetDefault: "Reset Default",
  done: "Done",
  previewHeading: "Expanded Card Preview",
  page1: "Page 1",
  page2: "Page 2",
  p1Short: "P1",
  p2Short: "P2",
  dragHint: "Drag ⋮⋮ to reorder; click ⬌ to toggle width (Page 2 hides when empty)",
  dragFooterNote: "Dashed cyan border: dragging to swap slot (left ↔ right, up ↕ down)",
  fullSpanBadge: "(Full Row)",
  offlineBadge: "Offline",
  emptyPageHint: "No metrics on this page. Check items on the left to add.",

  monitorHeader: "MONITOR",
  noMetricsPrompt: "No metrics selected on Page 1.",
  openSettings: "Open Settings",
  footerSettings: "Settings",
  footerMenu: "Menu",
  switchPageTooltip: "Switch page (or scroll)",
  pinTooltip: "Pin / Unpin",
  pin: "Pin",
  unpin: "Unpin",
  edgeTab: "Edge Tab",
  pill: "Pill",
  topRight: "Top-Right",
  exit: "Exit",

  fanFallback: "Fan {n}",

  groups: {
    gpu: "GPU",
    cpu: "CPU",
    system: "System & I/O",
    disks: "Disks",
    fans: "Fans",
  },

  metrics: {
    gpu_temp: { card: "GPU Temp", settings: "GPU Temp" },
    gpu_usage: { card: "GPU Use", settings: "GPU Usage" },
    gpu_clock: { card: "GPU Clock", settings: "GPU Clock" },
    gpu_power: { card: "GPU Power", settings: "GPU Power" },
    vram: { card: "VRAM", settings: "VRAM" },
    gpu_mc: { card: "GPU MC", settings: "GPU Memory Ctrl" },
    gpu_fan: { card: "GPU Fan", settings: "GPU Fan" },
    gpu_enc_dec: { card: "GPU Enc/Dec", settings: "GPU Enc / Dec" },
    cpu_temp: { card: "CPU Temp", settings: "CPU Temp" },
    cpu_usage: { card: "CPU Use", settings: "CPU Usage" },
    cpu_clock: { card: "CPU Clock", settings: "CPU Clock" },
    cpu_power: { card: "CPU Power", settings: "CPU Power" },
    rtss_fps: { card: "RTSS FPS", settings: "RTSS FPS" },
    total_power: { card: "Total Power", settings: "Total Power" },
    ram: { card: "RAM", settings: "System RAM" },
    network: { card: "Network", settings: "Network" },
    uptime: { card: "Uptime", settings: "Uptime" },
  },

  appearance: {
    tabMetrics: "Metrics & Layout",
    tabAppearance: "Appearance",
    presetsHeading: "Quick Presets",
    presets: {
      defaultSlate: "Default Slate",
      lightFrosted: "Light Frosted",
      cyberViolet: "Cyber Violet",
      stealthDark: "Stealth Dark",
    },
    backgroundHeading: "Background & Glass",
    bgTint: "Glass Tint",
    bgOpacity: "Background Opacity",
    sheenIntensity: "Sheen Intensity",
    grainIntensity: "Grain Intensity",
    borderColor: "Border Color",
    borderOpacity: "Border Opacity",
    surfaceBtnOpacity: "Button Surface",
    textHeading: "Text & Halo",
    textPrimary: "Primary Text",
    textLabel: "Label Text",
    textHaloColor: "Halo Color (Dark/Light)",
    textHaloIntensity: "Halo Intensity",
    fontScale: "Font Scale",
    accentsHeading: "Component Accents",
    accentGpu: "GPU Color",
    accentCpu: "CPU Color",
    accentPower: "Power / FPS Color",
    previewHeading: "Live Preview",
    resetStyle: "Reset Style",
    collapsedPreviewLabel: "Collapsed: Pill + Edge Tab",
    expandedPreviewLabel: "Expanded Panel",
    backdropDarkGame: "Dark Game",
    backdropVivid: "Vivid",
    backdropBrightDesktop: "Light",
    backdropEditor: "Dark",
    liveSyncNote: "Changes sync live to the overlay; Settings stays dark for legibility.",
  },

  writes: {
    tab: "Write Monitor",
    pageTitle: "AI Writes",
    pageShort: "AI",
    own1h: "Own 1h",
    child1h: "Spawned 1h",
    today: "Today",
    empty: "No AI tools detected",
    unreadable: "{n} processes unreadable",
    enable: "Enable monitoring",
    threshold: "Limit per hour (GB)",
    rulesHeading: "Watched tools",
    ruleName: "Name",
    ruleProcess: "Executable",
    rulePath: "Path contains",
    addRule: "Add",
    removeRule: "Remove",
    restoreRules: "Restore defaults",
    testNotification: "Test notification",
    note: "Counts include inter-process transfers, so they run higher than actual disk writes.",
    historyHeading: "Daily totals (30 days)",
    date: "Date",
    ownLabel: "Own",
    childLabel: "Spawned",
  },
};

const ZH_TW_MESSAGES: LocaleMessages = {
  settingsTitle: "Hover Monitor · 顯示設定",
  resetDefault: "還原預設",
  done: "完成",
  previewHeading: "展開卡片預覽",
  page1: "第 1 頁",
  page2: "第 2 頁",
  p1Short: "P1",
  p2Short: "P2",
  dragHint: "拖曳 ⋮⋮ 可互換上下左右；點 ⬌ 切換半寬／跨整列（第 2 頁為空時自動隱藏分頁）",
  dragFooterNote: "虛線藍框：正在拖動交換位置（支援左 ↔ 右、上 ↕ 下）",
  fullSpanBadge: "(跨整列)",
  offlineBadge: "未偵測",
  emptyPageHint: "此頁尚未勾選指標，請從左側清單勾選加入。",

  monitorHeader: "MONITOR",
  noMetricsPrompt: "第 1 頁尚未勾選任何指標。",
  openSettings: "開啟設定",
  footerSettings: "設定",
  footerMenu: "Menu",
  switchPageTooltip: "切換分頁（或滾輪）",
  pinTooltip: "固定 / 取消固定",
  pin: "固定",
  unpin: "取消固定",
  edgeTab: "邊緣分頁",
  pill: "膠囊",
  topRight: "右上角",
  exit: "離開",

  fanFallback: "風扇 {n}",

  groups: {
    gpu: "GPU 顯示卡",
    cpu: "CPU 處理器",
    system: "系統與 I/O",
    disks: "磁碟",
    fans: "風扇",
  },

  metrics: {
    gpu_temp: { card: "GPU 溫度", settings: "GPU 溫度" },
    gpu_usage: { card: "GPU 使用", settings: "GPU 使用率" },
    gpu_clock: { card: "GPU 時脈", settings: "GPU 時脈" },
    gpu_power: { card: "GPU 功耗", settings: "GPU 功耗" },
    vram: { card: "VRAM", settings: "VRAM 記憶體" },
    gpu_mc: { card: "GPU MC", settings: "GPU 記憶體控制器" },
    gpu_fan: { card: "GPU 風扇", settings: "GPU 風扇" },
    gpu_enc_dec: { card: "GPU 編解", settings: "GPU 編碼 / 解碼" },
    cpu_temp: { card: "CPU 溫度", settings: "CPU 溫度" },
    cpu_usage: { card: "CPU 使用", settings: "CPU 使用率" },
    cpu_clock: { card: "CPU 時脈", settings: "CPU 時脈" },
    cpu_power: { card: "CPU 功耗", settings: "CPU 功耗" },
    rtss_fps: { card: "RTSS FPS", settings: "RTSS FPS" },
    total_power: { card: "整機功耗", settings: "整機功耗" },
    ram: { card: "RAM", settings: "系統 RAM" },
    network: { card: "網路", settings: "網路上下傳" },
    uptime: { card: "運行時間", settings: "運行時間" },
  },

  appearance: {
    tabMetrics: "指標與版面",
    tabAppearance: "外觀樣式",
    presetsHeading: "快速預設風格",
    presets: {
      defaultSlate: "預設深岩藍",
      lightFrosted: "極簡冰霜白",
      cyberViolet: "霓虹紫紅",
      stealthDark: "高對比暗黑",
    },
    backgroundHeading: "背景與玻璃效果",
    bgTint: "玻璃底色",
    bgOpacity: "背景不透明度",
    sheenIntensity: "表面高光反光",
    grainIntensity: "磨砂顆粒感",
    borderColor: "邊框顏色",
    borderOpacity: "邊框亮度",
    surfaceBtnOpacity: "按鈕底色透明",
    textHeading: "文字與外暈（Halo）",
    textPrimary: "主要文字色",
    textLabel: "標籤次要字色",
    textHaloColor: "外暈顏色 (深/淺)",
    textHaloIntensity: "外暈強度",
    fontScale: "字體大小",
    accentsHeading: "元件強調色",
    accentGpu: "GPU 指標色",
    accentCpu: "CPU 指標色",
    accentPower: "功耗 / FPS 色",
    previewHeading: "即時外觀預覽",
    resetStyle: "重設樣式",
    collapsedPreviewLabel: "收合預覽：Pill + Edge Tab",
    expandedPreviewLabel: "展開預覽：Expanded Panel",
    backdropDarkGame: "深色遊戲",
    backdropVivid: "高飽和",
    backdropBrightDesktop: "淺色桌面",
    backdropEditor: "純暗色",
    liveSyncNote: "調整即時同步主懸浮視窗；設定視窗固定深色維持可讀。",
  },

  writes: {
    tab: "寫入監控",
    pageTitle: "AI 寫入",
    pageShort: "AI",
    own1h: "本身 1h",
    child1h: "叫起來 1h",
    today: "今天",
    empty: "目前沒有偵測到 AI 工具",
    unreadable: "{n} 個程序讀不到",
    enable: "啟用監控",
    threshold: "每小時門檻 (GB)",
    rulesHeading: "監控清單",
    ruleName: "顯示名稱",
    ruleProcess: "執行檔名稱",
    rulePath: "路徑包含",
    addRule: "新增",
    removeRule: "刪除",
    restoreRules: "還原預設",
    testNotification: "測試通知",
    note: "數字包含程序間傳輸，會高於實際寫入硬碟的量。",
    historyHeading: "每日紀錄（30 天）",
    date: "日期",
    ownLabel: "本身",
    childLabel: "叫起來的程式",
  },
};

export const LOCALES: Record<string, LocaleMessages> = {
  en: EN_MESSAGES,
  "zh-TW": ZH_TW_MESSAGES,
};

export function getMessages(locale: string): LocaleMessages {
  return LOCALES[locale] ?? LOCALES.en;
}

function driveLetter(id: string): string {
  return id.slice(id.indexOf(":") + 1);
}

export function getMetricLabel(
  locale: string,
  metricId: string,
  variant: "card" | "settings",
  fanLabel?: string,
): string {
  const messages = getMessages(locale);

  if (metricId in messages.metrics) {
    return messages.metrics[metricId as StaticMetricKey][variant];
  }

  if (metricId.startsWith("disk_free:")) {
    const letter = driveLetter(metricId);
    return locale === "zh-TW"
      ? variant === "card"
        ? `${letter} 剩餘`
        : `磁碟 ${letter} 剩餘空間`
      : variant === "card"
        ? `${letter} Free`
        : `Disk ${letter} Free`;
  }

  if (metricId.startsWith("disk:")) {
    const letter = driveLetter(metricId);
    return locale === "zh-TW"
      ? variant === "card"
        ? `磁碟 ${letter}`
        : `磁碟 ${letter} 讀寫`
      : variant === "card"
        ? `Disk ${letter}`
        : `Disk ${letter} I/O`;
  }

  if (metricId.startsWith("fan:")) {
    if (fanLabel?.trim()) return fanLabel.trim();
    const index = Number(metricId.slice("fan:".length));
    const n = Number.isFinite(index) ? index + 1 : index;
    return messages.fanFallback.replace("{n}", String(n));
  }

  return metricId;
}

<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import type { LayoutConfig, LayoutItem, Locale, TelemetrySnapshot, ThemeConfig, WriteMonitorView } from "./types";
  import TempRing from "./lib/TempRing.svelte";
  import WriteMonitorTab from "./lib/WriteMonitorTab.svelte";
  import {
    buildChecklistEntries,
    reorderLayoutItems,
    resolveRenderableCells,
    toggleItemSpan,
    toggleMetricInPage,
    type MetricGroup,
  } from "./lib/metrics";
  import { SUPPORTED_LOCALES, getMessages, getMetricLabel } from "./lib/i18n";
  import {
    DEFAULT_THEME,
    THEME_PRESETS,
    createDebouncedSaver,
    matchingPresetId,
    resetThemeConfig,
    themeToCssVars,
  } from "./lib/theme";

  const win = getCurrentWindow();

  const EMPTY_SNAP: TelemetrySnapshot = {
    provider: "",
    providerDetail: "",
    gpuName: null,
    cpuName: null,
    fpsText: null,
    gpuClockMhz: null,
    cpuClockMhz: null,
    gpuTempC: null,
    cpuTempC: null,
    gpuPowerW: null,
    cpuPowerW: null,
    totalPowerW: null,
    gpuUsagePct: null,
    cpuUsagePct: null,
    cpuMaxThreadPct: null,
    gpuMemoryCtrlPct: null,
    vramUsedGb: null,
    vramTotalGb: null,
    ramUsedGb: null,
    ramTotalGb: null,
    gpuFanPct: null,
    gpuFanRpm: null,
    gpuEncPct: null,
    gpuDecPct: null,
    fanSource: null,
    fans: [],
    disks: [],
    netDownMbS: null,
    netUpMbS: null,
    uptimeSecs: null,
  };

  let snap = $state<TelemetrySnapshot>(EMPTY_SNAP);
  let layoutConfig = $state<LayoutConfig>({
    version: 1,
    locale: "en",
    page1: [],
    page2: [],
    theme: DEFAULT_THEME,
  });
  let activePage = $state<"page1" | "page2">("page1");
  let activeTab = $state<"metrics" | "appearance" | "writes">("metrics");
  let writesSupported = $state(false);
  let previewBackdrop = $state<"darkGame" | "vivid" | "brightDesktop" | "editor">("darkGame");

  let draggingIndex = $state<number | null>(null);
  let overIndex = $state<number | null>(null);
  let dragStart: { index: number; startX: number; startY: number } | null = null;

  const themeSaver = createDebouncedSaver<LayoutConfig>(
    (config) => invoke<LayoutConfig>("save_layout_config", { config }),
    80,
  );
  let unlistenTelemetry: UnlistenFn | null = null;
  let unlistenLayout: UnlistenFn | null = null;

  const messages = $derived(getMessages(layoutConfig.locale));
  const activeItems = $derived(activePage === "page2" ? layoutConfig.page2 : layoutConfig.page1);
  const checklistEntries = $derived(
    buildChecklistEntries(activeItems, snap, layoutConfig.locale),
  );

  const ACCENT_CHECKBOX: Record<string, string> = {
    gpu: "bg-emerald-300/20 border-emerald-300 text-emerald-300",
    cpu: "bg-cyan-300/20 border-cyan-300 text-cyan-300",
    power: "bg-amber-400/20 border-amber-400 text-amber-400",
  };
  const ACCENT_VALUE: Record<string, string> = {
    gpu: "text-emerald-300",
    cpu: "text-cyan-300",
    power: "text-amber-400",
  };
  const GROUP_ORDER: MetricGroup[] = ["gpu", "cpu", "system", "disks", "fans"];
  const GROUP_COLOR: Record<MetricGroup, string> = {
    gpu: "text-emerald-300",
    cpu: "text-cyan-300",
    system: "text-amber-400",
    disks: "text-emerald-300",
    fans: "text-cyan-300",
  };

  const groupedEntries = $derived(
    GROUP_ORDER.map((group) => ({
      group,
      entries: checklistEntries.filter((entry) => entry.group === group),
    })).filter((g) => g.entries.length > 0),
  );

  function persistConfig(next: LayoutConfig) {
    themeSaver.cancel();
    layoutConfig = next;
    void invoke<LayoutConfig>("save_layout_config", { config: next });
  }

  function updateTheme(patch: Partial<ThemeConfig>, immediate = false) {
    layoutConfig = { ...layoutConfig, theme: { ...layoutConfig.theme, ...patch } };
    if (immediate) {
      persistConfig(layoutConfig);
      return;
    }
    themeSaver.schedule(layoutConfig);
  }

  function flushThemeSave() {
    return themeSaver.flush();
  }

  async function closeSettings() {
    await flushThemeSave();
    await win.close();
  }

  function applyPreset(presetTheme: ThemeConfig) {
    updateTheme({ ...presetTheme }, true);
  }

  function resetStyle() {
    persistConfig(resetThemeConfig(layoutConfig));
  }

  function pageConfig(active: LayoutItem[]): LayoutConfig {
    return activePage === "page2"
      ? { ...layoutConfig, page2: active }
      : { ...layoutConfig, page1: active };
  }

  function fanLabelFor(id: string): string | undefined {
    if (!id.startsWith("fan:")) return undefined;
    const index = Number(id.slice("fan:".length));
    return Number.isInteger(index) && index >= 0 ? snap.fans[index]?.label : undefined;
  }

  async function handleMouseDown(e: MouseEvent) {
    if (e.button !== 0) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest("button, [data-no-drag]")) return;
    try {
      await win.startDragging();
    } catch {
      // Window dragging not available; ignore.
    }
  }

  function setLocale(locale: Locale) {
    persistConfig({ ...layoutConfig, locale });
  }

  async function resetDefault() {
    themeSaver.cancel();
    layoutConfig = await invoke<LayoutConfig>("reset_layout_config");
  }

  function toggleMetric(entryId: string) {
    persistConfig(pageConfig(toggleMetricInPage(activeItems, entryId)));
  }

  function toggleSpan(id: string) {
    persistConfig(pageConfig(toggleItemSpan(activeItems, id)));
  }

  function handlePointerDown(e: PointerEvent, idx: number) {
    if (e.button !== 0) return;
    if ((e.target as HTMLElement | null)?.closest("button, [data-no-drag]")) return;
    dragStart = { index: idx, startX: e.clientX, startY: e.clientY };
  }

  function handlePointerMove(e: PointerEvent) {
    if (!dragStart) return;
    const dx = e.clientX - dragStart.startX;
    const dy = e.clientY - dragStart.startY;
    if (draggingIndex === null) {
      if (Math.sqrt(dx * dx + dy * dy) <= 4) return;
      draggingIndex = dragStart.index;
      overIndex = null;
    }
    const el = document
      .elementFromPoint(e.clientX, e.clientY)
      ?.closest("[data-slot-index]");
    overIndex = el ? Number((el as HTMLElement).dataset.slotIndex) : null;
  }

  function handlePointerUp() {
    if (draggingIndex !== null && overIndex !== null && overIndex !== draggingIndex) {
      persistConfig(pageConfig(reorderLayoutItems(activeItems, draggingIndex, overIndex)));
    }
    dragStart = null;
    draggingIndex = null;
    overIndex = null;
  }

  onMount(async () => {
    snap = await invoke<TelemetrySnapshot>("get_telemetry");
    layoutConfig = await invoke<LayoutConfig>("get_layout_config");

    unlistenTelemetry = await listen<TelemetrySnapshot>("telemetry", (event) => {
      snap = event.payload;
    });

    unlistenLayout = await listen<LayoutConfig>("layout-config-changed", (event) => {
      layoutConfig = themeSaver.isPending()
        ? { ...event.payload, theme: layoutConfig.theme }
        : event.payload;
    });

    // Ask rather than wait for an event: a switched-off monitor sends none,
    // and this tab is the only way to switch it back on.
    try {
      writesSupported = (await invoke<WriteMonitorView>("get_write_monitor_view")).supported;
    } catch {
      writesSupported = false;
    }
  });

  const BACKDROPS: Record<typeof previewBackdrop, string> = {
    darkGame:
      "radial-gradient(120% 90% at 28% 18%, #24365c 0%, #0d1526 52%, #05070c 100%)",
    vivid:
      "linear-gradient(135deg, #ff5f6d 0%, #7c3aed 46%, #00c6ff 100%)",
    brightDesktop:
      "linear-gradient(160deg, #eef2f8 0%, #ccd8e9 52%, #a9bcd6 100%)",
    editor: "linear-gradient(180deg, #20212b 0%, #131319 100%)",
  };

  function pctText(value: number): string {
    return `${Math.round(value * 100)}%`;
  }

  const previewRingSize = $derived(
    Math.round(24 * Math.max(0.95, Math.min(1.2, layoutConfig.theme?.fontScale ?? 1))),
  );
  const previewPanelWidth = $derived(
    Math.min(340, Math.round(296 * Math.max(1, 1 + ((layoutConfig.theme?.fontScale ?? 1) - 1) * 0.55))),
  );

  const previewPower = $derived(
    snap.totalPowerW !== null
      ? `${snap.totalPowerW.toFixed(0)}W`
      : snap.gpuPowerW !== null
        ? `${snap.gpuPowerW.toFixed(0)}W`
        : "--W",
  );
  const previewRam = $derived(
    snap.ramUsedGb !== null ? `${snap.ramUsedGb.toFixed(1)}G` : "--G",
  );
  const previewGpuTemp = $derived(
    snap.gpuTempC !== null ? `${Math.round(snap.gpuTempC)}°C` : "--°C",
  );
  const previewCpuTemp = $derived(
    snap.cpuTempC !== null ? `${Math.round(snap.cpuTempC)}°C` : "--°C",
  );
  const previewFps = $derived(snap.fpsText ?? "--");
  const previewTotalPower = $derived(
    snap.totalPowerW !== null ? `${snap.totalPowerW.toFixed(0)}W` : "--",
  );
  const previewVram = $derived(
    snap.vramUsedGb !== null && snap.vramTotalGb
      ? `${snap.vramUsedGb.toFixed(1)}/${snap.vramTotalGb.toFixed(0)}G`
      : "--",
  );
  const previewRows = $derived(
    [
      { label: messages.metrics.gpu_temp.card, value: previewGpuTemp, accent: "hm-accent-gpu" },
      { label: messages.metrics.cpu_temp.card, value: previewCpuTemp, accent: "hm-accent-cpu" },
      { label: messages.metrics.rtss_fps.card, value: previewFps, accent: "hm-accent-power" },
      { label: messages.metrics.total_power.card, value: previewTotalPower, accent: "hm-accent-power" },
      { label: messages.metrics.vram.card, value: previewVram, accent: "hm-accent-gpu" },
      { label: messages.metrics.gpu_usage.card, value: snap.gpuUsagePct !== null ? `${Math.round(snap.gpuUsagePct)}%` : "--", accent: "hm-accent-gpu" },
    ] as const,
  );

  onDestroy(() => {
    void flushThemeSave();
    unlistenTelemetry?.();
    unlistenLayout?.();
  });
</script>

<svelte:window
  onpointermove={handlePointerMove}
  onpointerup={handlePointerUp}
  onpointercancel={handlePointerUp}
/>

<div class="settings-shell flex flex-col gap-[12px] px-[16px] py-[14px]">
  <!-- Title bar (window drag region) -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="flex items-center gap-[8px] w-full shrink-0 cursor-move" onmousedown={handleMouseDown}>
    <span class="text-[15px] font-bold text-zinc-100 flex-1 truncate">{messages.settingsTitle}</span>

    <!-- Compact tab switcher (Metrics & Layout / Appearance) -->
    <div
      class="bg-white/5 border border-white/14 rounded-[8px] p-[3px] flex gap-[3px] shrink-0"
      data-no-drag
    >
      <button
        type="button"
        class="rounded-[6px] px-[10px] py-[4px] text-[11.5px] transition-colors cursor-pointer {activeTab === 'metrics'
          ? 'bg-cyan-300/18 text-cyan-300 font-bold'
          : 'text-zinc-400 font-medium hover:text-zinc-200'}"
        onclick={() => (activeTab = "metrics")}
      >
        {messages.appearance.tabMetrics}
      </button>
      <button
        type="button"
        class="rounded-[6px] px-[10px] py-[4px] text-[11.5px] transition-colors cursor-pointer {activeTab === 'appearance'
          ? 'bg-cyan-300/18 text-cyan-300 font-bold'
          : 'text-zinc-400 font-medium hover:text-zinc-200'}"
        onclick={() => (activeTab = "appearance")}
      >
        {messages.appearance.tabAppearance}
      </button>
      {#if writesSupported}
        <button
          type="button"
          class="rounded-[6px] px-[10px] py-[4px] text-[11.5px] transition-colors cursor-pointer {activeTab === 'writes'
            ? 'bg-cyan-300/18 text-cyan-300 font-bold'
            : 'text-zinc-400 font-medium hover:text-zinc-200'}"
          onclick={() => (activeTab = "writes")}
        >
          {messages.writes.tab}
        </button>
      {/if}
    </div>

    <!-- Language toggle -->
    <div
      class="bg-white/5 border border-white/14 rounded-[8px] px-1 py-[3px] flex gap-1"
      data-no-drag
    >
      {#each SUPPORTED_LOCALES as loc (loc.id)}
        <button
          type="button"
          class="rounded-[6px] px-[9px] py-[4px] text-[11.5px] transition-colors cursor-pointer {layoutConfig.locale === loc.id
            ? 'bg-cyan-300/18 text-cyan-300 font-bold'
            : 'text-zinc-400'}"
          onclick={() => setLocale(loc.id)}
        >
          {loc.shortLabel}
        </button>
      {/each}
    </div>

    <button
      type="button"
      class="shrink-0 whitespace-nowrap bg-white/8 border border-white/16 rounded-[7px] px-[11px] py-[5px] text-[11.5px] font-medium text-zinc-100 cursor-pointer"
      class:hidden={activeTab === "writes"}
      onclick={resetDefault}
    >
      {messages.resetDefault}
    </button>
    <button
      type="button"
      class="shrink-0 whitespace-nowrap bg-emerald-300/10 border border-emerald-300 rounded-[7px] px-[11px] py-[5px] text-[11.5px] font-medium text-emerald-300 cursor-pointer"
      onclick={closeSettings}
    >
      {messages.done}
    </button>
  </div>

  <div class="h-px bg-white/14 shrink-0 w-full"></div>

  {#if activeTab === "writes"}
    <!-- Write monitor tab: scrolls inside itself -->
    <WriteMonitorTab messages={messages.writes} />
  {:else if activeTab === "appearance"}
    <!-- Appearance 2-column body -->
    <div class="flex gap-[14px] flex-1 min-h-0 w-full">
      <!-- Left column: style controls -->
      <div class="w-[296px] shrink-0 h-full settings-scroll bg-white/[0.03] border border-white/[0.09] rounded-[12px] p-[12px] flex flex-col gap-[7px]">
        <div class="text-[12px] font-bold px-[2px] pt-[2px] text-cyan-300">{messages.appearance.presetsHeading}</div>
        <div class="grid grid-cols-2 gap-[6px] shrink-0">
          {#each THEME_PRESETS as preset (preset.id)}
            {@const presetActive = matchingPresetId(layoutConfig.theme) === preset.labelKey}
            <button
              type="button"
              class="min-h-[34px] px-[9px] py-[6px] rounded-[8px] border text-[11.5px] font-semibold transition-colors cursor-pointer flex items-center gap-[6px] {presetActive
                ? 'bg-cyan-300/14 border-cyan-300/70 text-cyan-300'
                : 'bg-white/[0.03] border-white/[0.09] text-zinc-300 hover:bg-white/[0.07]'}"
              onclick={() => applyPreset(preset.theme)}
            >
              <span
                class="w-[10px] h-[10px] rounded-full shrink-0 border border-white/25"
                style="background: {preset.theme.bgTint}; box-shadow: inset 0 0 0 2px {preset.theme.accentGpu};"
              ></span>
              <span class="truncate">{messages.appearance.presets[preset.labelKey]}</span>
            </button>
          {/each}
        </div>

        <div class="text-[12px] font-bold px-[2px] pt-[5px] text-cyan-300">{messages.appearance.backgroundHeading}</div>

        <!-- svelte-ignore a11y_label_has_associated_control -->
        <label class="flex items-center gap-[8px] rounded-[7px] bg-white/[0.03] border border-white/[0.07] px-[9px] py-[5px]">
          <span class="text-[12px] text-zinc-300 flex-1 truncate">{messages.appearance.bgTint}</span>
          <input type="color" class="settings-color" value={layoutConfig.theme.bgTint} oninput={(e) => updateTheme({ bgTint: e.currentTarget.value })} />
          <span class="text-[11px] font-mono text-zinc-400 shrink-0">{layoutConfig.theme.bgTint}</span>
        </label>
        <label class="flex items-center gap-[8px] px-[6px] py-[3px]">
          <span class="text-[12px] text-zinc-300 w-[104px] shrink-0 truncate" title={messages.appearance.bgOpacity}>{messages.appearance.bgOpacity}</span>
          <input type="range" class="settings-range flex-1 min-w-0" min="0.05" max="0.95" step="0.01" value={layoutConfig.theme.bgOpacity} oninput={(e) => updateTheme({ bgOpacity: Number(e.currentTarget.value) })} />
          <span class="text-[11px] font-mono text-zinc-400 w-[38px] text-right shrink-0">{pctText(layoutConfig.theme.bgOpacity)}</span>
        </label>
        <label class="flex items-center gap-[8px] px-[6px] py-[3px]">
          <span class="text-[12px] text-zinc-300 w-[104px] shrink-0 truncate" title={messages.appearance.sheenIntensity}>{messages.appearance.sheenIntensity}</span>
          <input type="range" class="settings-range flex-1 min-w-0" min="0" max="0.50" step="0.01" value={layoutConfig.theme.sheenIntensity} oninput={(e) => updateTheme({ sheenIntensity: Number(e.currentTarget.value) })} />
          <span class="text-[11px] font-mono text-zinc-400 w-[38px] text-right shrink-0">{pctText(layoutConfig.theme.sheenIntensity)}</span>
        </label>
        <label class="flex items-center gap-[8px] px-[6px] py-[3px]">
          <span class="text-[12px] text-zinc-300 w-[104px] shrink-0 truncate" title={messages.appearance.grainIntensity}>{messages.appearance.grainIntensity}</span>
          <input type="range" class="settings-range flex-1 min-w-0" min="0" max="0.18" step="0.005" value={layoutConfig.theme.grainIntensity} oninput={(e) => updateTheme({ grainIntensity: Number(e.currentTarget.value) })} />
          <span class="text-[11px] font-mono text-zinc-400 w-[38px] text-right shrink-0">{(layoutConfig.theme.grainIntensity * 100).toFixed(1)}%</span>
        </label>
        <label class="flex items-center gap-[8px] rounded-[7px] bg-white/[0.03] border border-white/[0.07] px-[9px] py-[5px]">
          <span class="text-[12px] text-zinc-300 flex-1 truncate">{messages.appearance.borderColor}</span>
          <input type="color" class="settings-color" value={layoutConfig.theme.borderColor} oninput={(e) => updateTheme({ borderColor: e.currentTarget.value })} />
          <span class="text-[11px] font-mono text-zinc-400 shrink-0">{layoutConfig.theme.borderColor}</span>
        </label>
        <label class="flex items-center gap-[8px] px-[6px] py-[3px]">
          <span class="text-[12px] text-zinc-300 w-[104px] shrink-0 truncate" title={messages.appearance.borderOpacity}>{messages.appearance.borderOpacity}</span>
          <input type="range" class="settings-range flex-1 min-w-0" min="0" max="0.80" step="0.01" value={layoutConfig.theme.borderOpacity} oninput={(e) => updateTheme({ borderOpacity: Number(e.currentTarget.value) })} />
          <span class="text-[11px] font-mono text-zinc-400 w-[38px] text-right shrink-0">{pctText(layoutConfig.theme.borderOpacity)}</span>
        </label>
        <label class="flex items-center gap-[8px] px-[6px] py-[3px]">
          <span class="text-[12px] text-zinc-300 w-[104px] shrink-0 truncate" title={messages.appearance.surfaceBtnOpacity}>{messages.appearance.surfaceBtnOpacity}</span>
          <input type="range" class="settings-range flex-1 min-w-0" min="0" max="0.35" step="0.01" value={layoutConfig.theme.surfaceBtnOpacity} oninput={(e) => updateTheme({ surfaceBtnOpacity: Number(e.currentTarget.value) })} />
          <span class="text-[11px] font-mono text-zinc-400 w-[38px] text-right shrink-0">{pctText(layoutConfig.theme.surfaceBtnOpacity)}</span>
        </label>

        <div class="text-[12px] font-bold px-[2px] pt-[5px] text-cyan-300">{messages.appearance.textHeading}</div>

        <label class="flex items-center gap-[8px] rounded-[7px] bg-white/[0.03] border border-white/[0.07] px-[9px] py-[5px]">
          <span class="text-[12px] text-zinc-300 flex-1 truncate">{messages.appearance.textPrimary}</span>
          <input type="color" class="settings-color" value={layoutConfig.theme.textPrimary} oninput={(e) => updateTheme({ textPrimary: e.currentTarget.value })} />
          <span class="text-[11px] font-mono text-zinc-400 shrink-0">{layoutConfig.theme.textPrimary}</span>
        </label>
        <label class="flex items-center gap-[8px] rounded-[7px] bg-white/[0.03] border border-white/[0.07] px-[9px] py-[5px]">
          <span class="text-[12px] text-zinc-300 flex-1 truncate">{messages.appearance.textLabel}</span>
          <input type="color" class="settings-color" value={layoutConfig.theme.textLabel} oninput={(e) => updateTheme({ textLabel: e.currentTarget.value })} />
          <span class="text-[11px] font-mono text-zinc-400 shrink-0">{layoutConfig.theme.textLabel}</span>
        </label>
        <label class="flex items-center gap-[8px] rounded-[7px] bg-white/[0.03] border border-white/[0.07] px-[9px] py-[5px]">
          <span class="text-[12px] text-zinc-300 flex-1 truncate">{messages.appearance.textHaloColor}</span>
          <input type="color" class="settings-color" value={layoutConfig.theme.textHaloColor} oninput={(e) => updateTheme({ textHaloColor: e.currentTarget.value })} />
          <span class="text-[11px] font-mono text-zinc-400 shrink-0">{layoutConfig.theme.textHaloColor}</span>
        </label>
        <label class="flex items-center gap-[8px] px-[6px] py-[3px]">
          <span class="text-[12px] text-zinc-300 w-[104px] shrink-0 truncate" title={messages.appearance.textHaloIntensity}>{messages.appearance.textHaloIntensity}</span>
          <input type="range" class="settings-range flex-1 min-w-0" min="0" max="1" step="0.02" value={layoutConfig.theme.textHaloIntensity} oninput={(e) => updateTheme({ textHaloIntensity: Number(e.currentTarget.value) })} />
          <span class="text-[11px] font-mono text-zinc-400 w-[38px] text-right shrink-0">{pctText(layoutConfig.theme.textHaloIntensity)}</span>
        </label>
        <label class="flex items-center gap-[8px] px-[6px] py-[3px]">
          <span class="text-[12px] text-zinc-300 w-[104px] shrink-0 truncate" title={messages.appearance.fontScale}>{messages.appearance.fontScale}</span>
          <input type="range" class="settings-range flex-1 min-w-0" min="0.85" max="1.35" step="0.05" value={layoutConfig.theme.fontScale ?? 1} oninput={(e) => updateTheme({ fontScale: Number(e.currentTarget.value) })} />
          <span class="text-[11px] font-mono text-zinc-400 w-[38px] text-right shrink-0">{pctText(layoutConfig.theme.fontScale ?? 1)}</span>
        </label>

        <div class="text-[12px] font-bold px-[2px] pt-[5px] text-cyan-300">{messages.appearance.accentsHeading}</div>

        <label class="flex items-center gap-[8px] rounded-[7px] bg-white/[0.03] border border-white/[0.07] px-[9px] py-[5px]">
          <span class="text-[12px] text-zinc-300 flex-1 truncate">{messages.appearance.accentGpu}</span>
          <input type="color" class="settings-color" value={layoutConfig.theme.accentGpu} oninput={(e) => updateTheme({ accentGpu: e.currentTarget.value })} />
          <span class="text-[11px] font-mono text-zinc-400 shrink-0">{layoutConfig.theme.accentGpu}</span>
        </label>
        <label class="flex items-center gap-[8px] rounded-[7px] bg-white/[0.03] border border-white/[0.07] px-[9px] py-[5px]">
          <span class="text-[12px] text-zinc-300 flex-1 truncate">{messages.appearance.accentCpu}</span>
          <input type="color" class="settings-color" value={layoutConfig.theme.accentCpu} oninput={(e) => updateTheme({ accentCpu: e.currentTarget.value })} />
          <span class="text-[11px] font-mono text-zinc-400 shrink-0">{layoutConfig.theme.accentCpu}</span>
        </label>
        <label class="flex items-center gap-[8px] rounded-[7px] bg-white/[0.03] border border-white/[0.07] px-[9px] py-[5px]">
          <span class="text-[12px] text-zinc-300 flex-1 truncate">{messages.appearance.accentPower}</span>
          <input type="color" class="settings-color" value={layoutConfig.theme.accentPower} oninput={(e) => updateTheme({ accentPower: e.currentTarget.value })} />
          <span class="text-[11px] font-mono text-zinc-400 shrink-0">{layoutConfig.theme.accentPower}</span>
        </label>
      </div>

      <!-- Right column: live appearance preview -->
      <div class="flex-1 min-w-0 h-full bg-white/[0.03] border border-white/[0.09] rounded-[12px] px-[14px] py-[12px] flex flex-col gap-[8px]">
        <div class="flex items-center justify-between w-full shrink-0 gap-[8px]">
          <span class="text-[13px] font-bold text-zinc-100 truncate">{messages.appearance.previewHeading}</span>
          <button
            type="button"
            class="shrink-0 rounded-[7px] border border-white/16 bg-white/8 px-[11px] py-[4px] text-[11.5px] font-medium text-zinc-100 cursor-pointer hover:bg-white/12 transition-colors"
            onclick={resetStyle}
          >
            {messages.appearance.resetStyle}
          </button>
        </div>

        <!-- Backdrop switcher -->
        <div
          class="bg-white/5 border border-white/14 rounded-[8px] p-[3px] flex gap-[3px] shrink-0 w-full"
          data-no-drag
        >
          <button
            type="button"
            class="flex-1 rounded-[6px] px-[6px] py-[4px] text-[11px] transition-colors cursor-pointer truncate {previewBackdrop === 'darkGame'
              ? 'bg-cyan-300/18 text-cyan-300 font-bold'
              : 'text-zinc-400 font-medium hover:text-zinc-200'}"
            onclick={() => (previewBackdrop = "darkGame")}
          >
            {messages.appearance.backdropDarkGame}
          </button>
          <button
            type="button"
            class="flex-1 rounded-[6px] px-[6px] py-[4px] text-[11px] transition-colors cursor-pointer truncate {previewBackdrop === 'vivid'
              ? 'bg-cyan-300/18 text-cyan-300 font-bold'
              : 'text-zinc-400 font-medium hover:text-zinc-200'}"
            onclick={() => (previewBackdrop = "vivid")}
          >
            {messages.appearance.backdropVivid}
          </button>
          <button
            type="button"
            class="flex-1 rounded-[6px] px-[6px] py-[4px] text-[11px] transition-colors cursor-pointer truncate {previewBackdrop === 'brightDesktop'
              ? 'bg-cyan-300/18 text-cyan-300 font-bold'
              : 'text-zinc-400 font-medium hover:text-zinc-200'}"
            onclick={() => (previewBackdrop = "brightDesktop")}
          >
            {messages.appearance.backdropBrightDesktop}
          </button>
          <button
            type="button"
            class="flex-1 rounded-[6px] px-[6px] py-[4px] text-[11px] transition-colors cursor-pointer truncate {previewBackdrop === 'editor'
              ? 'bg-cyan-300/18 text-cyan-300 font-bold'
              : 'text-zinc-400 font-medium hover:text-zinc-200'}"
            onclick={() => (previewBackdrop = "editor")}
          >
            {messages.appearance.backdropEditor}
          </button>
        </div>

        <!-- Simulated backdrop stage -->
        <div
          class="flex-1 min-h-0 settings-scroll rounded-[12px] border border-white/18 p-[12px] flex flex-col justify-start"
          style="background: {BACKDROPS[previewBackdrop]};"
        >
          <div class="my-auto flex flex-col items-end gap-[6px] w-full">
          <div class="text-[10.5px] font-medium text-white/90 bg-black/45 px-[7px] py-[1px] rounded shrink-0">{messages.appearance.collapsedPreviewLabel}</div>

          <div class="flex items-center gap-[10px] shrink-0">
            <!-- Collapsed Pill -->
            <div
              class="glass-surface glass-text rounded-full flex items-center gap-[7px] px-[10px] py-[5px] whitespace-nowrap"
              style={themeToCssVars(layoutConfig.theme)}
            >
              <div class="glass-grain"></div>
              <div class="glass-sheen"></div>
              <span
                class="relative w-[7px] h-[7px] rounded-full shrink-0"
                style="background-color: var(--hm-accent-gpu); color: var(--hm-accent-gpu); box-shadow: 0 0 8px currentColor;"
              ></span>
              <span class="relative hm-text-primary font-bold tabular-nums" style="font-size: calc(11px * var(--hm-font-scale));">{previewPower}</span>
              <div class="relative"><TempRing pct={snap.cpuUsagePct} tempC={snap.cpuTempC} accent="cpu" size={previewRingSize} /></div>
              <div class="relative"><TempRing pct={snap.gpuUsagePct} tempC={snap.gpuTempC} accent="gpu" size={previewRingSize} /></div>
              <span class="relative hm-text-primary font-medium tabular-nums" style="font-size: calc(11px * var(--hm-font-scale));">{previewRam}</span>
            </div>

            <!-- Edge Tab -->
            <div
              class="glass-surface rounded-[8px] w-[16px] h-[40px] flex items-center justify-center shrink-0"
              style={themeToCssVars(layoutConfig.theme)}
            >
              <div class="glass-grain"></div>
              <div class="glass-sheen"></div>
              <span
                class="relative w-[6px] h-[24px] rounded-full"
                style="background-color: var(--hm-accent-gpu); box-shadow: 0 0 8px var(--hm-accent-gpu);"
              ></span>
            </div>
          </div>

          <div class="text-[10.5px] font-medium text-white/90 bg-black/45 px-[7px] py-[1px] rounded shrink-0 mt-[2px]">{messages.appearance.expandedPreviewLabel}</div>

          <!-- Expanded Panel -->
          <div
            class="glass-surface is-expanded max-w-full rounded-[16px] px-[13px] py-[11px] hm-text-primary glass-text"
            style="width: {previewPanelWidth}px; {themeToCssVars(layoutConfig.theme, { isExpanded: true })}"
          >
            <div class="glass-grain"></div>
            <div class="glass-sheen"></div>
            <div class="relative flex flex-col gap-[7px]">
              <!-- Header -->
              <div class="flex items-center justify-between leading-tight" style="font-size: calc(11.5px * var(--hm-font-scale));">
                <span class="hm-text-label font-bold tracking-wider" style="font-size: calc(10px * var(--hm-font-scale));">{messages.monitorHeader}</span>
                <span class="hm-accent-power text-xs">●</span>
              </div>

              <div class="glass-divider"></div>

              <!-- Sample/live metric rows -->
              <div class="metric-grid-2col">
                {#each previewRows as row (row.label)}
                  <div class="flex items-baseline justify-between gap-[6px] min-w-0">
                    <span class="hm-text-label truncate" style="font-size: calc(11px * var(--hm-font-scale));">{row.label}</span>
                    <span class="font-mono font-bold tabular-nums shrink-0 {row.accent}" style="font-size: calc(11px * var(--hm-font-scale));">{row.value}</span>
                  </div>
                {/each}
              </div>

              <div class="glass-divider"></div>

              <!-- Footer -->
              <div class="flex items-center justify-between gap-[6px]" style="font-size: calc(10px * var(--hm-font-scale));">
                <span class="hm-text-label truncate">{snap.providerDetail || "--"}</span>
                <span class="hm-surface-btn hm-accent-gpu border rounded-full px-[7px] py-[2px] whitespace-nowrap">{messages.footerSettings}</span>
              </div>
            </div>
          </div>
          </div>
        </div>

        <!-- Footer note pill -->
        <div class="shrink-0 w-full bg-cyan-300/12 border border-cyan-300 rounded-[8px] px-[10px] py-[7px] text-[11.5px] font-medium text-emerald-300">
          {messages.appearance.liveSyncNote}
        </div>
      </div>
    </div>
  {:else}
  <!-- Metrics & Layout 2-column body -->
  <div class="flex gap-[16px] flex-1 min-h-0 w-full">
    <!-- Left column: grouped checklist -->
    <div class="w-[296px] shrink-0 h-full settings-scroll bg-white/[0.03] border border-white/[0.09] rounded-[12px] p-[12px] flex flex-col gap-[6px]">
      {#each groupedEntries as group (group.group)}
        <div class="text-[12px] font-bold px-[2px] pt-[5px] first:pt-0 {GROUP_COLOR[group.group]}">
          {messages.groups[group.group]}
        </div>
        {#each group.entries as entry (entry.id)}
          {@const checked = activeItems.some((item) => item.id === entry.id)}
          <button
            type="button"
            class="min-h-[32px] px-[9px] py-[6px] rounded-[7px] flex items-center gap-[8px] w-full text-left cursor-pointer border transition-colors {checked
              ? 'bg-white/[0.05] border-white/[0.09] hover:bg-white/[0.08]'
              : 'bg-white/[0.02] border-white/[0.05] hover:bg-white/[0.05]'}"
            onclick={() => toggleMetric(entry.id)}
          >
            <span
              class="shrink-0 rounded-[4px] border-[1.2px] text-[10.5px] font-bold leading-none flex items-center justify-center {checked
                ? (ACCENT_CHECKBOX[entry.accent] ?? 'bg-emerald-300/20 border-emerald-300 text-emerald-300')
                : 'bg-white/[0.03] border-white/25 text-transparent'}"
              style="width: 15px; height: 15px;"
            >✓</span>
            <span class="text-[12px] font-medium flex-1 truncate {checked ? 'text-zinc-100' : 'text-zinc-400'}">
              {entry.label}
            </span>
            {#if entry.offline}
              <span class="text-[10.5px] text-zinc-500 shrink-0">({messages.offlineBadge})</span>
            {/if}
            <span
              class="font-mono font-medium tabular-nums text-[11.5px] shrink-0 {checked
                ? (ACCENT_VALUE[entry.accent] ?? 'text-emerald-300')
                : 'text-zinc-400'}"
            >{entry.liveValue}</span>
          </button>
        {/each}
      {/each}
    </div>

    <!-- Right column: preview -->
    <div class="flex-1 min-w-0 h-full bg-white/[0.03] border border-white/[0.09] rounded-[12px] px-[14px] py-[12px] flex flex-col gap-[10px]">
      <div class="flex items-center justify-between w-full shrink-0 gap-[8px]">
        <span class="text-[13px] font-bold text-zinc-100 truncate">{messages.previewHeading}</span>
        <div
          class="bg-white/5 border border-white/14 rounded-[8px] p-[3px] flex gap-[3px] shrink-0"
          data-no-drag
        >
          <button
            type="button"
            class="rounded-[6px] px-[9px] py-[4px] text-[11.5px] transition-colors cursor-pointer {activePage === 'page1'
              ? 'bg-emerald-300/16 text-emerald-300 font-bold'
              : 'text-zinc-400 font-medium hover:text-zinc-200'}"
            onclick={() => (activePage = "page1")}
          >
            {activePage === "page1" ? "●" : "○"} {messages.page1} ({layoutConfig.page1.length})
          </button>
          <button
            type="button"
            class="rounded-[6px] px-[9px] py-[4px] text-[11.5px] transition-colors cursor-pointer {activePage === 'page2'
              ? 'bg-emerald-300/16 text-emerald-300 font-bold'
              : 'text-zinc-400 font-medium hover:text-zinc-200'}"
            onclick={() => (activePage = "page2")}
          >
            {activePage === "page2" ? "●" : "○"} {messages.page2} ({layoutConfig.page2.length})
          </button>
        </div>
      </div>

      <div class="text-[11.5px] text-zinc-400 shrink-0 w-full leading-snug">{messages.dragHint}</div>

      <!-- Preview container -->
      <div class="flex-1 min-h-0 settings-scroll bg-[#0D121C]/96 border border-white/20 rounded-[14px] p-[12px]">
        {#if activeItems.length === 0}
          <div class="text-[12px] text-zinc-500">{messages.emptyPageHint}</div>
        {:else}
          <div class="settings-preview-grid">
            {#each activeItems as item, idx (item.id)}
              {@const resolved = resolveRenderableCells([item], snap, layoutConfig.locale)[0]}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div
                data-slot-index={idx}
                class="h-[38px] rounded-[8px] border border-white/14 bg-white/[0.06] pl-[8px] pr-[6px] flex items-center gap-[6px] cursor-grab active:cursor-grabbing select-none"
                class:col-span-2={item.span === 2}
                class:slot-dragging={draggingIndex === idx}
                class:slot-drop-target={draggingIndex !== null && overIndex === idx && draggingIndex !== idx}
                onpointerdown={(e) => handlePointerDown(e, idx)}
              >
                <span class="text-[11px] font-bold text-zinc-400 shrink-0 select-none">⋮⋮</span>
                <span class="text-[12px] font-medium text-zinc-300 flex-1 truncate">
                  {getMetricLabel(layoutConfig.locale, item.id, "card", fanLabelFor(item.id))}
                </span>
                <span class="font-mono font-bold tabular-nums text-[12px] shrink-0 {resolved?.colorClass ?? 'text-zinc-400'}">
                  {resolved?.valueText ?? "--"}
                </span>
                <button
                  type="button"
                  data-no-drag
                  class="shrink-0 rounded-[5px] border px-[5px] py-[1px] text-[11px] cursor-pointer transition-colors {item.span === 2
                    ? 'border-cyan-300/60 bg-cyan-300/15 text-cyan-300'
                    : 'border-white/14 bg-white/5 text-zinc-400 hover:text-zinc-200'}"
                  onpointerdown={(e) => e.stopPropagation()}
                  onclick={() => toggleSpan(item.id)}
                >⬌</button>
              </div>
            {/each}
          </div>
        {/if}
      </div>

      <!-- Footer hint pill (Figma 29:191) -->
      <div class="shrink-0 w-full bg-cyan-300/12 border border-cyan-300 rounded-[8px] px-[10px] py-[7px] text-[11.5px] font-medium text-emerald-300">
        {messages.dragFooterNote}
      </div>
    </div>
  </div>
  {/if}
</div>
<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import type { LayoutConfig, LayoutItem, Locale, TelemetrySnapshot } from "./types";
  import {
    buildChecklistEntries,
    reorderLayoutItems,
    resolveRenderableCells,
    toggleItemSpan,
    toggleMetricInPage,
    type MetricGroup,
  } from "./lib/metrics";
  import { SUPPORTED_LOCALES, getMessages, getMetricLabel } from "./lib/i18n";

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
  });
  let activePage = $state<"page1" | "page2">("page1");

  let draggingIndex = $state<number | null>(null);
  let overIndex = $state<number | null>(null);
  let dragStart: { index: number; startX: number; startY: number } | null = null;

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
    layoutConfig = next;
    void invoke<LayoutConfig>("save_layout_config", { config: next });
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
      layoutConfig = event.payload;
    });
  });

  onDestroy(() => {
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
    <span class="text-[13px] font-bold text-zinc-100 flex-1 truncate">{messages.settingsTitle}</span>

    <!-- Language toggle -->
    <div
      class="bg-white/5 border border-white/14 rounded-[8px] px-1 py-[3px] flex gap-1"
      data-no-drag
    >
      {#each SUPPORTED_LOCALES as loc (loc.id)}
        <button
          type="button"
          class="rounded-[6px] px-[8px] py-[3px] text-[10.5px] transition-colors {layoutConfig.locale === loc.id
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
      class="bg-white/8 border border-white/16 rounded-[7px] px-[10px] py-[5px] text-[10.5px] font-medium text-zinc-100"
      onclick={resetDefault}
    >
      {messages.resetDefault}
    </button>
    <button
      type="button"
      class="bg-emerald-300/10 border border-emerald-300 rounded-[7px] px-[10px] py-[5px] text-[10.5px] font-medium text-emerald-300"
      onclick={() => win.close()}
    >
      {messages.done}
    </button>
  </div>

  <div class="h-px bg-white/14 shrink-0 w-full"></div>

  <!-- 2-column body -->
  <div class="flex gap-[16px] flex-1 min-h-0 w-full">
    <!-- Left column: grouped checklist -->
    <div class="w-[250px] shrink-0 h-full settings-scroll bg-white/[0.03] border border-white/[0.09] rounded-[12px] p-[10px] flex flex-col gap-[6px]">
      {#each groupedEntries as group (group.group)}
        <div class="text-[10.5px] font-bold px-[2px] pt-[4px] first:pt-0 {GROUP_COLOR[group.group]}">
          {messages.groups[group.group]}
        </div>
        {#each group.entries as entry (entry.id)}
          {@const checked = activeItems.some((item) => item.id === entry.id)}
          <button
            type="button"
            class="min-h-[28px] px-[8px] py-[5px] rounded-[7px] flex items-center gap-[8px] w-full text-left cursor-pointer border transition-colors {checked
              ? 'bg-white/[0.05] border-white/[0.09] hover:bg-white/[0.08]'
              : 'bg-white/[0.02] border-white/[0.05] hover:bg-white/[0.05]'}"
            onclick={() => toggleMetric(entry.id)}
          >
            <span
              class="shrink-0 rounded-[4px] border-[1.2px] text-[9.5px] font-bold leading-none flex items-center justify-center {checked
                ? (ACCENT_CHECKBOX[entry.accent] ?? 'bg-emerald-300/20 border-emerald-300 text-emerald-300')
                : 'bg-white/[0.03] border-white/25 text-transparent'}"
              style="width: 14px; height: 14px;"
            >✓</span>
            <span class="text-[11px] font-medium flex-1 truncate {checked ? 'text-zinc-100' : 'text-zinc-400'}">
              {entry.label}
            </span>
            {#if entry.offline}
              <span class="text-[9.5px] text-zinc-500 shrink-0">({messages.offlineBadge})</span>
            {/if}
            <span
              class="font-mono font-medium tabular-nums text-[10.5px] shrink-0 {checked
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
        <span class="text-[11.5px] font-bold text-zinc-100 truncate">{messages.previewHeading}</span>
        <div
          class="bg-white/5 border border-white/14 rounded-[8px] p-[3px] flex gap-[3px] shrink-0"
          data-no-drag
        >
          <button
            type="button"
            class="rounded-[6px] px-[8px] py-[3px] text-[10px] transition-colors cursor-pointer {activePage === 'page1'
              ? 'bg-emerald-300/16 text-emerald-300 font-bold'
              : 'text-zinc-400 font-medium hover:text-zinc-200'}"
            onclick={() => (activePage = "page1")}
          >
            {activePage === "page1" ? "●" : "○"} {messages.page1} ({layoutConfig.page1.length})
          </button>
          <button
            type="button"
            class="rounded-[6px] px-[8px] py-[3px] text-[10px] transition-colors cursor-pointer {activePage === 'page2'
              ? 'bg-emerald-300/16 text-emerald-300 font-bold'
              : 'text-zinc-400 font-medium hover:text-zinc-200'}"
            onclick={() => (activePage = "page2")}
          >
            {activePage === "page2" ? "●" : "○"} {messages.page2} ({layoutConfig.page2.length})
          </button>
        </div>
      </div>

      <div class="text-[10px] text-zinc-400 shrink-0 w-full leading-snug">{messages.dragHint}</div>

      <!-- Preview container -->
      <div class="flex-1 min-h-0 settings-scroll bg-[#0D121C]/96 border border-white/20 rounded-[14px] p-[12px]">
        {#if activeItems.length === 0}
          <div class="text-[10.5px] text-zinc-500">{messages.emptyPageHint}</div>
        {:else}
          <div class="settings-preview-grid">
            {#each activeItems as item, idx (item.id)}
              {@const resolved = resolveRenderableCells([item], snap, layoutConfig.locale)[0]}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div
                data-slot-index={idx}
                class="h-[34px] rounded-[8px] border border-white/14 bg-white/[0.06] pl-[8px] pr-[6px] flex items-center gap-[6px] cursor-grab active:cursor-grabbing select-none"
                class:col-span-2={item.span === 2}
                class:slot-dragging={draggingIndex === idx}
                class:slot-drop-target={draggingIndex !== null && overIndex === idx && draggingIndex !== idx}
                onpointerdown={(e) => handlePointerDown(e, idx)}
              >
                <span class="text-[10px] font-bold text-zinc-400 shrink-0 select-none">⋮⋮</span>
                <span class="text-[10.5px] font-medium text-zinc-400 flex-1 truncate">
                  {getMetricLabel(layoutConfig.locale, item.id, "card", fanLabelFor(item.id))}
                </span>
                <span class="font-mono font-bold tabular-nums text-[11px] shrink-0 {resolved?.colorClass ?? 'text-zinc-400'}">
                  {resolved?.valueText ?? "--"}
                </span>
                <button
                  type="button"
                  data-no-drag
                  class="shrink-0 rounded-[5px] border px-[4px] py-[1px] text-[10px] cursor-pointer transition-colors {item.span === 2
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
      <div class="shrink-0 w-full bg-cyan-300/12 border border-cyan-300 rounded-[8px] px-[10px] py-[7px] text-[10px] font-medium text-emerald-300">
        {messages.dragFooterNote}
      </div>
    </div>
  </div>
</div>
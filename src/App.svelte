<script lang="ts">
  import { onMount, onDestroy } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import type { CollapseStyle, TelemetrySnapshot } from "./types";

  const PILL_SIZE = { width: 205, height: 40 };
  const TAB_SIZE = { width: 24, height: 42 };
  const EXPANDED_SIZE = { width: 296, height: 202 };
  const MENU_EXTRA_HEIGHT = 28;

  let snap = $state<TelemetrySnapshot>({
    provider: "nvml",
    providerDetail: "Starting...",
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
  });

  let isExpanded = $state(false);
  let isPinned = $state(false);
  let showMenu = $state(false);
  let collapseStyle = $state<CollapseStyle>("pill");
  let userMoved = $state(false);

  let collapseTimer: ReturnType<typeof setTimeout> | null = null;
  let unlistenTelemetry: UnlistenFn | null = null;
  let unlistenTray: UnlistenFn | null = null;

  const win = getCurrentWindow();

  async function syncWindowSize() {
    const target = isExpanded
      ? {
          width: EXPANDED_SIZE.width,
          height: EXPANDED_SIZE.height + (showMenu ? MENU_EXTRA_HEIGHT : 0),
        }
      : collapseStyle === "pill"
        ? PILL_SIZE
        : TAB_SIZE;

    await invoke("resize_anchored", {
      width: target.width,
      height: target.height,
      snapTopRight: !userMoved,
    });
  }

  function setExpanded(next: boolean) {
    if (isExpanded === next && !showMenu) return;
    isExpanded = next;
    if (!next) showMenu = false;
    void syncWindowSize();
  }

  function handleMouseEnter() {
    if (collapseTimer) {
      clearTimeout(collapseTimer);
      collapseTimer = null;
    }
    setExpanded(true);
  }

  function handleMouseLeave() {
    if (isPinned || showMenu) return;
    if (collapseTimer) clearTimeout(collapseTimer);
    collapseTimer = setTimeout(() => {
      if (!isPinned && !showMenu) {
        setExpanded(false);
      }
    }, 260);
  }

  function togglePin() {
    isPinned = !isPinned;
    setExpanded(isPinned || isExpanded);
  }

  function setStyle(style: CollapseStyle) {
    collapseStyle = style;
    showMenu = false;
    if (!isExpanded) {
      void syncWindowSize();
    } else if (!isPinned) {
      setExpanded(false);
    }
  }

  async function snapTopRight() {
    userMoved = false;
    showMenu = false;
    await syncWindowSize();
    await invoke("snap_to_top_right");
  }

  function handleContextMenu(e: MouseEvent) {
    e.preventDefault();
    showMenu = !showMenu;
    if (!isExpanded) isExpanded = true;
    void syncWindowSize();
  }

  async function handleMouseDown(e: MouseEvent) {
    if (e.button !== 0) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest("button")) return;
    userMoved = true;
    await win.startDragging();
  }

  function fmt(v: number | null, decimals = 0, unit = ""): string {
    return v === null || Number.isNaN(v) ? "--" : `${v.toFixed(decimals)}${unit}`;
  }

  function fmtMem(used: number | null, total: number | null): string {
    if (used === null) return "--";
    return total !== null ? `${used.toFixed(1)} / ${total.toFixed(0)}G` : `${used.toFixed(1)}G`;
  }

  function tempClass(temp: number | null, normal: string): string {
    if (temp === null) return normal;
    if (temp >= 75) return "text-red-400";
    if (temp >= 65) return "text-amber-400";
    return normal;
  }

  function pctClass(pct: number | null, normal: string): string {
    if (pct === null) return normal;
    if (pct >= 85) return "text-red-400";
    if (pct >= 75) return "text-amber-400";
    return normal;
  }

  let vramPct = $derived(
    snap.vramUsedGb !== null && snap.vramTotalGb
      ? (snap.vramUsedGb / snap.vramTotalGb) * 100
      : null
  );
  let ramPct = $derived(
    snap.ramUsedGb !== null && snap.ramTotalGb
      ? (snap.ramUsedGb / snap.ramTotalGb) * 100
      : null
  );
  let maxTemp = $derived(Math.max(snap.gpuTempC ?? 0, snap.cpuTempC ?? 0));
  let dotColor = $derived(
    maxTemp >= 75 || (vramPct ?? 0) >= 85
      ? "bg-red-400"
      : maxTemp >= 65 || (vramPct ?? 0) >= 75
        ? "bg-amber-400"
        : "bg-emerald-300"
  );

  let pillPower = $derived(
    snap.totalPowerW !== null
      ? `${snap.totalPowerW.toFixed(0)}W`
      : snap.gpuPowerW !== null
        ? `GPU ${snap.gpuPowerW.toFixed(0)}W`
        : "--W"
  );
  let pillSummary = $derived(
    `${pillPower} · ${fmt(snap.gpuTempC, 0, "°C")} · ${fmt(snap.vramUsedGb, 1, "G")}`
  );
  let cpuUsageDisplay = $derived(
    snap.cpuUsagePct === null
      ? "--"
      : snap.cpuMaxThreadPct !== null
        ? `${snap.cpuUsagePct.toFixed(0)}% (max ${snap.cpuMaxThreadPct.toFixed(0)}%)`
        : `${snap.cpuUsagePct.toFixed(0)}%`
  );

  onMount(async () => {
    snap = await invoke<TelemetrySnapshot>("get_telemetry");
    await syncWindowSize();

    unlistenTelemetry = await listen<TelemetrySnapshot>("telemetry", (event) => {
      snap = event.payload;
    });

    unlistenTray = await listen<string>("tray-action", (event) => {
      switch (event.payload) {
        case "toggle_pin":
          togglePin();
          break;
        case "style_pill":
          setStyle("pill");
          break;
        case "style_tab":
          setStyle("tab");
          break;
        case "snap":
          userMoved = false;
          void syncWindowSize();
          break;
      }
    });
  });

  onDestroy(() => {
    if (collapseTimer) clearTimeout(collapseTimer);
    unlistenTelemetry?.();
    unlistenTray?.();
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="p-1 w-full h-full flex items-start justify-end"
  onmouseenter={handleMouseEnter}
  onmouseleave={handleMouseLeave}
  oncontextmenu={handleContextMenu}
  onmousedown={handleMouseDown}
>
  <div
    class="rounded-xl bg-zinc-900/92 border border-white/15 shadow-lg text-zinc-100 backdrop-blur-md transition-all duration-150"
    class:px-2.5={!isExpanded && collapseStyle === "pill"}
    class:py-1.5={!isExpanded && collapseStyle === "pill"}
    class:px-1={!isExpanded && collapseStyle === "tab"}
    class:py-1={!isExpanded && collapseStyle === "tab"}
    class:px-3={isExpanded}
    class:py-2={isExpanded}
    class:w-full={isExpanded}
  >
    {#if !isExpanded}
      {#if collapseStyle === "pill"}
        <div class="flex items-center gap-2 text-[11.5px] font-semibold tracking-tight whitespace-nowrap">
          <span class={`w-2 h-2 rounded-full shrink-0 ${dotColor}`}></span>
          <span>{pillSummary}</span>
        </div>
      {:else}
        <div class="flex items-center justify-center">
          <span class={`w-1.5 h-6 rounded-full ${dotColor}`}></span>
        </div>
      {/if}
    {:else}
      <div class="text-[11.5px] leading-tight">
        <!-- Header -->
        <div class="grid grid-cols-[58px_88px_1fr_18px] items-center gap-1 pb-1 border-b border-white/10">
          <span class="text-[10px] font-bold tracking-wider text-zinc-400">MONITOR</span>
          <span class="text-right font-bold text-emerald-300 truncate">
            {snap.gpuName ?? "GPU"}
          </span>
          <span class="text-right font-bold text-cyan-300 truncate">
            {snap.cpuName ?? "CPU"}
          </span>
          <button
            type="button"
            class="text-center text-xs cursor-pointer hover:text-amber-300 {isPinned ? 'text-amber-400' : 'text-zinc-400'}"
            title="Pin / Unpin"
            onclick={togglePin}
          >
            {isPinned ? "●" : "○"}
          </button>
        </div>

        <!-- Metrics -->
        <div class="mt-1.5 space-y-1 font-semibold">
          <div class="grid grid-cols-[58px_88px_1fr] items-center gap-1">
            <span class="text-zinc-400 font-normal">Clock</span>
            <span class="text-right text-emerald-300">{fmt(snap.gpuClockMhz, 0, " MHz")}</span>
            <span class="text-right text-cyan-300">{fmt(snap.cpuClockMhz, 0, " MHz")}</span>
          </div>

          <div class="grid grid-cols-[58px_88px_1fr] items-center gap-1">
            <span class="text-zinc-400 font-normal">Temp</span>
            <span class={`text-right ${tempClass(snap.gpuTempC, "text-emerald-300")}`}>
              {fmt(snap.gpuTempC, 0, " °C")}
            </span>
            <span class={`text-right ${tempClass(snap.cpuTempC, "text-cyan-300")}`}>
              {fmt(snap.cpuTempC, 0, " °C")}
            </span>
          </div>

          <div class="grid grid-cols-[58px_88px_1fr] items-center gap-1">
            <span class="text-zinc-400 font-normal">Power</span>
            <span class="text-right text-emerald-300">{fmt(snap.gpuPowerW, 1, " W")}</span>
            <span class="text-right text-cyan-300">{fmt(snap.cpuPowerW, 1, " W")}</span>
          </div>

          <div class="grid grid-cols-[58px_88px_1fr] items-center gap-1">
            <span class="text-zinc-400 font-normal">Usage</span>
            <span class={`text-right ${pctClass(snap.gpuUsagePct, "text-emerald-300")}`}>
              {fmt(snap.gpuUsagePct, 0, " %")}
            </span>
            <span class={`text-right ${pctClass(snap.cpuUsagePct, "text-cyan-300")}`}>
              {cpuUsageDisplay}
            </span>
          </div>

          <div class="grid grid-cols-[58px_88px_1fr] items-center gap-1">
            <span class="text-zinc-400 font-normal">Memory</span>
            <span class={`text-right ${pctClass(vramPct, "text-emerald-300")}`}>
              {fmtMem(snap.vramUsedGb, snap.vramTotalGb)}
            </span>
            <span class={`text-right ${pctClass(ramPct, "text-cyan-300")}`}>
              {fmtMem(snap.ramUsedGb, snap.ramTotalGb)}
            </span>
          </div>

          <div class="grid grid-cols-[58px_88px_1fr] items-center gap-1">
            <span class="text-zinc-400 font-normal">MC / Sum</span>
            <span class={`text-right ${pctClass(snap.gpuMemoryCtrlPct, "text-emerald-300")}`}>
              {fmt(snap.gpuMemoryCtrlPct, 0, " % MC")}
            </span>
            <span class="text-right text-amber-400">{fmt(snap.totalPowerW, 0, " W All")}</span>
          </div>
        </div>

        <!-- Footer -->
        <div class="mt-1.5 flex items-center justify-between text-[10px] text-zinc-400">
          <span>{snap.fpsText ? `RTSS · ${snap.fpsText}` : snap.providerDetail}</span>
          <span class="opacity-70">Right-click for menu</span>
        </div>

        {#if showMenu}
          <div class="mt-1.5 pt-1 border-t border-white/10 flex items-center justify-between text-[10.5px] text-zinc-300">
            <button
              type="button"
              class="px-1.5 py-0.5 rounded hover:bg-white/10 cursor-pointer"
              onclick={togglePin}
            >
              {isPinned ? "Unpin" : "Pin"}
            </button>
            <button
              type="button"
              class="px-1.5 py-0.5 rounded hover:bg-white/10 cursor-pointer"
              onclick={() => setStyle(collapseStyle === "pill" ? "tab" : "pill")}
            >
              {collapseStyle === "pill" ? "Edge Tab" : "Pill"}
            </button>
            <button
              type="button"
              class="px-1.5 py-0.5 rounded hover:bg-white/10 cursor-pointer"
              onclick={snapTopRight}
            >
              Top-Right
            </button>
            <button
              type="button"
              class="px-1.5 py-0.5 rounded hover:bg-red-500/20 text-red-300 cursor-pointer"
              onclick={() => invoke("quit_app")}
            >
              Exit
            </button>
          </div>
        {/if}
      </div>
    {/if}
  </div>
</div>

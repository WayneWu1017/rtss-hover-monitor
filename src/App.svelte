<script lang="ts">
  import { onMount, onDestroy, tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import type { CollapseStyle, TelemetrySnapshot } from "./types";

  const PILL_HEIGHT = 32;
  const TAB_SIZE = { width: 16, height: 42 };
  const EXPANDED_WIDTH = 296;
  const BASE_EXPANDED_HEIGHT = 198;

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
  let fixedCanvas = $state(true);

  let pillWidth = $state(176);
  let expandedHeight = $state(BASE_EXPANDED_HEIGHT);

  let pillMeasureEl: HTMLDivElement | null = $state(null);
  let panelEl: HTMLDivElement | null = $state(null);

  let collapseTimer: ReturnType<typeof setTimeout> | null = null;
  let unlistenTelemetry: UnlistenFn | null = null;
  let unlistenTray: UnlistenFn | null = null;
  let unlistenCursor: UnlistenFn | null = null;

  const win = getCurrentWindow();

  let shellWidth = $derived(
    isExpanded
      ? EXPANDED_WIDTH
      : collapseStyle === "pill"
        ? pillWidth
        : TAB_SIZE.width
  );

  let shellHeight = $derived(
    isExpanded
      ? expandedHeight
      : collapseStyle === "pill"
        ? PILL_HEIGHT
        : TAB_SIZE.height
  );

  let shellRadius = $derived(
    isExpanded ? 16 : collapseStyle === "pill" ? 16 : 8
  );

  $effect(() => {
    if (fixedCanvas) {
      void invoke("update_hitbox", {
        width: shellWidth,
        height: shellHeight,
      });
    } else {
      void invoke("resize_anchored", {
        width: shellWidth + 16,
        height: shellHeight + 16,
        snapTopRight: !userMoved,
      });
    }
  });

  function measurePill() {
    if (pillMeasureEl) {
      const measured = Math.ceil(pillMeasureEl.getBoundingClientRect().width) + 22;
      pillWidth = Math.max(146, Math.min(260, measured));
    }
  }

  function measurePanel() {
    if (panelEl) {
      const h = Math.ceil(panelEl.scrollHeight);
      if (h > 100) {
        expandedHeight = h;
      }
    }
  }

  $effect(() => {
    // Re-measure whenever pill text or menu visibility changes
    void pillSummary;
    void showMenu;
    void tick().then(() => {
      measurePill();
      measurePanel();
    });
  });

  function setExpanded(next: boolean) {
    if (isExpanded === next && !showMenu) return;
    isExpanded = next;
    if (!next) showMenu = false;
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
    }, 220);
  }

  function handleDomMouseEnter() {
    if (!fixedCanvas) handleMouseEnter();
  }

  function handleDomMouseLeave() {
    if (!fixedCanvas) handleMouseLeave();
  }

  function togglePin() {
    isPinned = !isPinned;
    setExpanded(isPinned || isExpanded);
  }

  function setStyle(style: CollapseStyle) {
    collapseStyle = style;
    showMenu = false;
    if (isExpanded && !isPinned) {
      setExpanded(false);
    }
  }

  async function snapTopRight() {
    userMoved = false;
    showMenu = false;
    await invoke("snap_to_top_right");
  }

  function handleContextMenu(e: MouseEvent) {
    e.preventDefault();
    showMenu = !showMenu;
    if (!isExpanded) isExpanded = true;
  }

  async function handleMouseDown(e: MouseEvent) {
    if (e.button !== 0) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest("button")) return;
    userMoved = true;
    if (fixedCanvas) {
      await invoke("set_dragging", { dragging: true });
    }
    try {
      await win.startDragging();
    } finally {
      if (fixedCanvas) {
        await invoke("set_dragging", { dragging: false });
      }
    }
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
    if (temp >= 65) return "text-amber-300";
    return normal;
  }

  function pctClass(pct: number | null, normal: string): string {
    if (pct === null) return normal;
    if (pct >= 85) return "text-red-400";
    if (pct >= 75) return "text-amber-300";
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
      ? "bg-red-400 text-red-400"
      : maxTemp >= 65 || (vramPct ?? 0) >= 75
        ? "bg-amber-300 text-amber-300"
        : "bg-emerald-300 text-emerald-300"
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
    fixedCanvas = await invoke<boolean>("is_fixed_canvas");
    snap = await invoke<TelemetrySnapshot>("get_telemetry");
    await tick();
    measurePill();
    measurePanel();

    unlistenTelemetry = await listen<TelemetrySnapshot>("telemetry", (event) => {
      snap = event.payload;
    });

    unlistenCursor = await listen<boolean>("cursor-hover", (event) => {
      if (event.payload) {
        handleMouseEnter();
      } else {
        handleMouseLeave();
      }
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
          void invoke("snap_to_top_right");
          break;
      }
    });
  });

  onDestroy(() => {
    if (collapseTimer) clearTimeout(collapseTimer);
    unlistenTelemetry?.();
    unlistenTray?.();
    unlistenCursor?.();
  });
</script>

<!-- Hidden single-line probe for exact snug pill width -->
<div
  bind:this={pillMeasureEl}
  aria-hidden="true"
  class="fixed -top-96 left-0 pointer-events-none inline-flex items-center gap-2 text-[11.5px] font-semibold tracking-tight whitespace-nowrap"
>
  <span class="w-2 h-2"></span>
  <span>{pillSummary}</span>
</div>

<!-- Fixed transparent overlay canvas; glass-shell stays pinned top-right -->
<div class="fixed inset-0 pointer-events-none">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="glass-shell fixed top-2 right-2 pointer-events-auto text-zinc-100"
    class:is-expanded={isExpanded}
    style={`width: ${shellWidth}px; height: ${shellHeight}px; border-radius: ${shellRadius}px;`}
    onmouseenter={handleDomMouseEnter}
    onmouseleave={handleDomMouseLeave}
    oncontextmenu={handleContextMenu}
    onmousedown={handleMouseDown}
  >
    <div class="glass-grain"></div>
    <div class="glass-sheen"></div>

    <!-- Collapsed Pill / Edge Tab Layer -->
    <div class="layer-collapsed glass-text">
      {#if collapseStyle === "pill"}
        <div class="flex items-center gap-2 text-[11.5px] font-semibold tracking-tight whitespace-nowrap px-2.5">
          <span
            class={`w-2 h-2 rounded-full shrink-0 ${dotColor}`}
            style="box-shadow: 0 0 8px currentColor;"
          ></span>
          <span>{pillSummary}</span>
        </div>
      {:else}
        <div class="flex items-center justify-center">
          <span
            class={`w-1.5 h-6 rounded-full ${dotColor}`}
            style="box-shadow: 0 0 8px currentColor;"
          ></span>
        </div>
      {/if}
    </div>

    <!-- Expanded Panel Layer (fixed 296px width so content never reflows while shrinking) -->
    <div bind:this={panelEl} class="layer-panel px-3 py-2.5 text-[11.5px] leading-tight glass-text">
      <!-- Header -->
      <div class="grid grid-cols-[58px_88px_1fr_18px] items-center gap-1 pb-1.5">
        <span class="text-[10px] font-bold tracking-wider text-zinc-300/80">MONITOR</span>
        <span class="text-right font-bold text-emerald-300 truncate">
          {snap.gpuName ?? "GPU"}
        </span>
        <span class="text-right font-bold text-cyan-300 truncate">
          {snap.cpuName ?? "CPU"}
        </span>
        <button
          type="button"
          class="text-center text-xs cursor-pointer transition-colors hover:text-amber-300 {isPinned ? 'text-amber-300' : 'text-zinc-300/75'}"
          title="Pin / Unpin"
          onclick={togglePin}
        >
          {isPinned ? "●" : "○"}
        </button>
      </div>

      <div class="glass-divider"></div>

      <!-- Metrics -->
      <div class="mt-2 space-y-1 font-semibold">
        <div class="grid grid-cols-[58px_88px_1fr] items-center gap-1">
          <span class="text-zinc-300/75 font-normal">Clock</span>
          <span class="text-right text-emerald-300">{fmt(snap.gpuClockMhz, 0, " MHz")}</span>
          <span class="text-right text-cyan-300">{fmt(snap.cpuClockMhz, 0, " MHz")}</span>
        </div>

        <div class="grid grid-cols-[58px_88px_1fr] items-center gap-1">
          <span class="text-zinc-300/75 font-normal">Temp</span>
          <span class={`text-right ${tempClass(snap.gpuTempC, "text-emerald-300")}`}>
            {fmt(snap.gpuTempC, 0, " °C")}
          </span>
          <span class={`text-right ${tempClass(snap.cpuTempC, "text-cyan-300")}`}>
            {fmt(snap.cpuTempC, 0, " °C")}
          </span>
        </div>

        <div class="grid grid-cols-[58px_88px_1fr] items-center gap-1">
          <span class="text-zinc-300/75 font-normal">Power</span>
          <span class="text-right text-emerald-300">{fmt(snap.gpuPowerW, 1, " W")}</span>
          <span class="text-right text-cyan-300">{fmt(snap.cpuPowerW, 1, " W")}</span>
        </div>

        <div class="grid grid-cols-[58px_88px_1fr] items-center gap-1">
          <span class="text-zinc-300/75 font-normal">Usage</span>
          <span class={`text-right ${pctClass(snap.gpuUsagePct, "text-emerald-300")}`}>
            {fmt(snap.gpuUsagePct, 0, " %")}
          </span>
          <span class={`text-right ${pctClass(snap.cpuUsagePct, "text-cyan-300")}`}>
            {cpuUsageDisplay}
          </span>
        </div>

        <div class="grid grid-cols-[58px_88px_1fr] items-center gap-1">
          <span class="text-zinc-300/75 font-normal">Memory</span>
          <span class={`text-right ${pctClass(vramPct, "text-emerald-300")}`}>
            {fmtMem(snap.vramUsedGb, snap.vramTotalGb)}
          </span>
          <span class={`text-right ${pctClass(ramPct, "text-cyan-300")}`}>
            {fmtMem(snap.ramUsedGb, snap.ramTotalGb)}
          </span>
        </div>

        <div class="grid grid-cols-[58px_88px_1fr] items-center gap-1">
          <span class="text-zinc-300/75 font-normal">MC / Sum</span>
          <span class={`text-right ${pctClass(snap.gpuMemoryCtrlPct, "text-emerald-300")}`}>
            {fmt(snap.gpuMemoryCtrlPct, 0, " % MC")}
          </span>
          <span class="text-right text-amber-300">{fmt(snap.totalPowerW, 0, " W All")}</span>
        </div>
      </div>

      <!-- Footer -->
      <div class="mt-2 flex items-center justify-between text-[10px] text-zinc-300/75">
        <span>{snap.fpsText ? `RTSS · ${snap.fpsText}` : snap.providerDetail}</span>
        <span class="opacity-75">Right-click for menu</span>
      </div>

      {#if showMenu}
        <div class="glass-divider mt-2"></div>
        <div class="mt-1.5 flex items-center justify-between text-[10.5px] text-zinc-200">
          <button
            type="button"
            class="px-2 py-0.5 rounded-md bg-white/6 hover:bg-white/15 border border-white/10 transition-colors cursor-pointer"
            onclick={togglePin}
          >
            {isPinned ? "Unpin" : "Pin"}
          </button>
          <button
            type="button"
            class="px-2 py-0.5 rounded-md bg-white/6 hover:bg-white/15 border border-white/10 transition-colors cursor-pointer"
            onclick={() => setStyle(collapseStyle === "pill" ? "tab" : "pill")}
          >
            {collapseStyle === "pill" ? "Edge Tab" : "Pill"}
          </button>
          <button
            type="button"
            class="px-2 py-0.5 rounded-md bg-white/6 hover:bg-white/15 border border-white/10 transition-colors cursor-pointer"
            onclick={snapTopRight}
          >
            Top-Right
          </button>
          <button
            type="button"
            class="px-2 py-0.5 rounded-md bg-red-500/15 hover:bg-red-500/30 border border-red-400/20 text-red-200 transition-colors cursor-pointer"
            onclick={() => invoke("quit_app")}
          >
            Exit
          </button>
        </div>
      {/if}
    </div>
  </div>
</div>

<script lang="ts">
  import { onMount, onDestroy, tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import type { AnchorCorner, CollapseStyle, TelemetrySnapshot } from "./types";
  import TempRing from "./lib/TempRing.svelte";
  import { fmtRate, fmtUptime, pctClass, tempClass } from "./lib/formatters";

  const PILL_HEIGHT = 34;
  const TAB_SIZE = { width: 16, height: 42 };
  const EXPANDED_WIDTH = 296;
  const BASE_EXPANDED_HEIGHT = 204;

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
  });

  let isExpanded = $state(false);
  let isPinned = $state(false);
  let showMenu = $state(false);
  let expandedPage = $state<"core" | "io">("core");
  let collapseStyle = $state<CollapseStyle>("pill");
  let userMoved = $state(false);
  let fixedCanvas = $state(false);
  let anchor = $state<AnchorCorner>({ horizontal: "right", vertical: "top" });

  let pillMeasureEl = $state<HTMLElement | null>(null);
  let panelMeasureEl = $state<HTMLElement | null>(null);
  let pillWidth = $state(190);
  let panelHeight = $state(BASE_EXPANDED_HEIGHT);

  let collapseTimer: ReturnType<typeof setTimeout> | null = null;
  let unlistenTelemetry: UnlistenFn | null = null;
  let unlistenTray: UnlistenFn | null = null;
  let unlistenHover: UnlistenFn | null = null;
  let unlistenAnchor: UnlistenFn | null = null;

  const win = getCurrentWindow();

  const collapsedWidth = $derived(
    collapseStyle === "pill" ? Math.max(pillWidth, 40) : TAB_SIZE.width
  );
  const collapsedHeight = $derived(
    collapseStyle === "pill" ? PILL_HEIGHT : TAB_SIZE.height
  );

  let shellWidth = $derived(isExpanded ? EXPANDED_WIDTH : collapsedWidth);
  let shellHeight = $derived(isExpanded ? panelHeight : collapsedHeight);
  let shellRadius = $derived(isExpanded ? 16 : collapseStyle === "pill" ? 17 : 8);

  function measurePill() {
    if (!pillMeasureEl) return;
    const measured = Math.ceil(pillMeasureEl.getBoundingClientRect().width) + 20;
    pillWidth = Math.max(150, Math.min(260, measured));
  }

  function measurePanel() {
    if (!panelMeasureEl) return;
    const h = Math.ceil(panelMeasureEl.scrollHeight);
    if (h > 100) {
      panelHeight = h;
    }
  }

  async function syncShellSize() {
    await invoke("update_hitbox", {
      width: shellWidth,
      height: shellHeight,
      isExpanded,
      collapsedWidth,
      collapsedHeight,
      expandedWidth: EXPANDED_WIDTH,
      expandedHeight: panelHeight,
    });
    if (!fixedCanvas) {
      await invoke("resize_anchored", {
        width: shellWidth,
        height: shellHeight,
        snapTopRight: !userMoved,
      });
    }
  }

  async function reconcileAnchor() {
    if (isExpanded) return;
    const next = await invoke<AnchorCorner>("reconcile_anchor");
    anchor = next;
  }

  function setExpanded(next: boolean) {
    if (isExpanded === next && !showMenu) return;
    isExpanded = next;
    if (!next) {
      showMenu = false;
      expandedPage = "core";
    }
  }

  function handleWheel(e: WheelEvent) {
    if (!isExpanded) return;
    e.preventDefault();
    expandedPage = expandedPage === "core" ? "io" : "core";
  }

  function handleMouseEnter() {
    if (collapseTimer) {
      clearTimeout(collapseTimer);
      collapseTimer = null;
    }
    setExpanded(true);
  }

  function handleDomMouseEnter() {
    if (fixedCanvas) return;
    handleMouseEnter();
  }

  function handleDomMouseLeave() {
    if (fixedCanvas) return;
    handleMouseLeave();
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

  async function setStyle(style: CollapseStyle) {
    collapseStyle = style;
    showMenu = false;
    if (isExpanded && !isPinned) {
      setExpanded(false);
    }
    await tick();
    if (!isExpanded) void reconcileAnchor();
  }

  async function snapTopRight() {
    userMoved = false;
    showMenu = false;
    anchor = { horizontal: "right", vertical: "top" };
    await syncShellSize();
    await invoke("snap_to_top_right");
  }

  function toggleMenu() {
    showMenu = !showMenu;
    if (!isExpanded) isExpanded = true;
  }

  function handleContextMenu(e: MouseEvent) {
    e.preventDefault();
    showMenu = !showMenu;
    if (!isExpanded) isExpanded = true;
  }

  async function handleMouseDown(e: MouseEvent) {
    if (e.button !== 0) return;
    const target = e.target as HTMLElement | null;
    if (target?.closest("button, [data-no-drag]")) return;
    userMoved = true;
    if (fixedCanvas) {
      await invoke("set_dragging", { dragging: true });
    }
    try {
      await win.startDragging();
    } finally {
      if (fixedCanvas) {
        await invoke("set_dragging", { dragging: false });
        if (!isExpanded) void reconcileAnchor();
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
        ? `${snap.gpuPowerW.toFixed(0)}W`
        : "--W"
  );
  let pillRam = $derived(
    snap.ramUsedGb !== null ? `${snap.ramUsedGb.toFixed(1)}G` : "--G"
  );
  let cpuUsageDisplay = $derived(
    snap.cpuUsagePct === null
      ? "--"
      : snap.cpuMaxThreadPct !== null
        ? `${snap.cpuUsagePct.toFixed(0)}% (max ${snap.cpuMaxThreadPct.toFixed(0)}%)`
        : `${snap.cpuUsagePct.toFixed(0)}%`
  );

  $effect(() => {
    // Track everything that can change rendered geometry, then re-measure.
    void pillPower;
    void pillRam;
    void expandedPage;
    void showMenu;
    void snap.fans.length;
    void snap.disks.length;
    void tick().then(() => {
      measurePill();
      measurePanel();
    });
  });

  $effect(() => {
    const _width = shellWidth;
    const _height = shellHeight;
    void _width;
    void _height;
    void isExpanded;
    void collapsedWidth;
    void collapsedHeight;
    void panelHeight;
    void syncShellSize();
  });

  onMount(async () => {
    fixedCanvas = await invoke<boolean>("is_fixed_canvas");
    snap = await invoke<TelemetrySnapshot>("get_telemetry");
    await tick();
    measurePill();
    measurePanel();
    await syncShellSize();

    unlistenHover = await listen<boolean>("cursor-hover", (event) => {
      if (event.payload) {
        handleMouseEnter();
      } else {
        handleMouseLeave();
      }
    });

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
          anchor = { horizontal: "right", vertical: "top" };
          void syncShellSize();
          break;
      }
    });

    unlistenAnchor = await listen<AnchorCorner>("anchor-changed", (event) => {
      anchor = event.payload;
    });
  });

  onDestroy(() => {
    if (collapseTimer) clearTimeout(collapseTimer);
    unlistenTelemetry?.();
    unlistenTray?.();
    unlistenHover?.();
    unlistenAnchor?.();
  });
</script>

<!-- Hidden single-line probe for exact snug pill width -->
<div
  bind:this={pillMeasureEl}
  aria-hidden="true"
  class="fixed -top-96 left-0 pointer-events-none inline-flex items-center gap-1.5 whitespace-nowrap"
>
  <span class="w-[7px] h-[7px] shrink-0"></span>
  <span class="text-[11px] font-bold tabular-nums">{pillPower}</span>
  <span class="w-6 h-6 shrink-0"></span>
  <span class="w-6 h-6 shrink-0"></span>
  <span class="text-[11px] font-medium tabular-nums">{pillRam}</span>
</div>

<!-- Fixed transparent overlay canvas; glass-shell stays pinned top-right -->
<div class="fixed inset-0 pointer-events-none">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="glass-shell fixed pointer-events-auto text-zinc-100"
    class:is-expanded={isExpanded}
    data-h={anchor.horizontal}
    data-v={anchor.vertical}
    style="width: {shellWidth}px; height: {shellHeight}px; border-radius: {shellRadius}px;"
    onmouseenter={handleDomMouseEnter}
    onmouseleave={handleDomMouseLeave}
    oncontextmenu={handleContextMenu}
    onmousedown={handleMouseDown}
    onwheel={handleWheel}
    ontransitionend={(e) => {
      if (!isExpanded && e.target === e.currentTarget && e.propertyName === "width") {
        void reconcileAnchor();
      }
    }}
  >
    <div class="glass-grain"></div>
    <div class="glass-sheen"></div>

    <div class="layer-collapsed glass-text">
      {#if collapseStyle === "pill"}
        <div class="flex items-center gap-1.5 px-2.5 whitespace-nowrap">
          <span
            class={`w-[7px] h-[7px] rounded-full shrink-0 ${dotColor}`}
            style="box-shadow: 0 0 8px currentColor;"
          ></span>
          <span class="text-[11px] font-bold tabular-nums">{pillPower}</span>
          <TempRing pct={snap.cpuUsagePct} tempC={snap.cpuTempC} accent="cpu" size={24} />
          <TempRing pct={snap.gpuUsagePct} tempC={snap.gpuTempC} accent="gpu" size={24} />
          <span class="text-[11px] font-medium tabular-nums">{pillRam}</span>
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

    <div class="layer-panel px-3 py-2.5" bind:this={panelMeasureEl}>
      {#if expandedPage === "core"}
        <div class="text-[11.5px] leading-tight glass-text">
          <!-- Header -->
          <div class="grid grid-cols-[58px_88px_1fr_18px] items-center gap-1">
            <span class="text-[10px] font-bold tracking-wider text-zinc-300/80">MONITOR</span>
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

          <div class="glass-divider mt-1"></div>

          <!-- Metrics -->
          <div class="mt-1.5 space-y-1 font-semibold">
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
              <span class="text-right text-amber-400">{fmt(snap.totalPowerW, 0, " W All")}</span>
            </div>
          </div>
        </div>
      {:else}
        <div class="text-[11.5px] leading-tight">
          <!-- Header -->
          <div class="grid grid-cols-[58px_88px_1fr_18px] items-center gap-1">
            <span class="text-[10px] font-bold tracking-wider text-zinc-300/80 col-span-2">
              SYSTEM · I/O &amp; FAN
            </span>
            <span class="text-right text-[10px] font-semibold text-zinc-300/75 truncate">
              {snap.fanSource ? `${snap.fanSource} + Win32` : "NVML + Win32"}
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

          <div class="glass-divider mt-1"></div>

          <!-- Metrics -->
          <div class="mt-1.5 space-y-1 font-semibold">
            <div class="grid grid-cols-[58px_88px_1fr] items-center gap-1">
              <span class="text-zinc-300/75 font-normal">GPU Fan</span>
              <span class="text-right text-emerald-300">{fmt(snap.gpuFanPct, 0, " %")}</span>
              <span class="text-right text-emerald-300">
                {snap.gpuFanRpm !== null ? `${snap.gpuFanRpm.toFixed(0)} RPM` : "-- RPM"}
              </span>
            </div>

            {#if snap.fans.length > 0}
              <div class="grid grid-cols-[58px_88px_1fr] items-center gap-1">
                <span class="text-zinc-300/75 font-normal">CPU / Sys</span>
                <span class="text-right text-cyan-300 truncate">
                  {snap.fans[0]?.label} {snap.fans[0] ? `${snap.fans[0].rpm.toFixed(0)} RPM` : ""}
                </span>
                <span class="text-right text-zinc-200 truncate">
                  {snap.fans[1] ? `${snap.fans[1].label} ${snap.fans[1].rpm.toFixed(0)} RPM` : ""}
                </span>
              </div>
            {/if}

            {#each snap.disks.slice(0, 2) as d}
              <div class="grid grid-cols-[58px_88px_1fr] items-center gap-1">
                <span class="text-zinc-300/75 font-normal">Disk {d.letter}</span>
                <span class={`text-right ${pctClass(d.activePct, "text-emerald-300")}`}>
                  {fmt(d.activePct, 0, "% Act")}
                </span>
                <span class="text-right text-zinc-200 tabular-nums">
                  R {fmtRate(d.readMbS)} / W {fmtRate(d.writeMbS)}
                </span>
              </div>
            {/each}

            <div class="grid grid-cols-[58px_88px_1fr] items-center gap-1">
              <span class="text-zinc-300/75 font-normal">Network</span>
              <span class="text-right text-cyan-300 tabular-nums">↓ {fmtRate(snap.netDownMbS)}/s</span>
              <span class="text-right text-emerald-300 tabular-nums">↑ {fmtRate(snap.netUpMbS)}/s</span>
            </div>

            <div class="grid grid-cols-[58px_88px_1fr] items-center gap-1">
              <span class="text-zinc-300/75 font-normal">GPU Enc</span>
              <span class={`text-right ${pctClass(snap.gpuEncPct, "text-emerald-300")}`}>
                Enc {fmt(snap.gpuEncPct, 0, "%")}
              </span>
              <span class={`text-right ${pctClass(snap.gpuDecPct, "text-cyan-300")}`}>
                Dec {fmt(snap.gpuDecPct, 0, "%")}
              </span>
            </div>

            {#if snap.fans.length === 0}
              <div class="grid grid-cols-[58px_88px_1fr] items-center gap-1">
                <span class="text-zinc-300/75 font-normal">Storage</span>
                <span class="text-right text-zinc-200">
                  {snap.disks[0]?.letter ?? "C:"} {fmt(snap.disks[0]?.freeGb ?? null, 0, "G Free")}
                </span>
                <span class="text-right text-zinc-200">Up {fmtUptime(snap.uptimeSecs)}</span>
              </div>
            {/if}
          </div>

        </div>
      {/if}

      <!-- Shared footer -->
      <div class="mt-1.5 flex items-center justify-between gap-1 text-[10px] text-zinc-300/75 glass-text">
        <span class="truncate">
          {expandedPage === "core" ? snap.providerDetail : "Scroll / Click"}
        </span>
        <button
          type="button"
          data-no-drag
          class="shrink-0 px-1.5 py-0.5 rounded-full border border-white/10 bg-white/6 cursor-pointer hover:bg-white/15 whitespace-nowrap"
          title="Switch page (or scroll)"
          onclick={() => (expandedPage = expandedPage === "core" ? "io" : "core")}
        >
          {#if expandedPage === "core"}
            <span class="text-emerald-300">● Core</span>
            <span class="mx-1 opacity-50">|</span>
            <span class="opacity-60">○ I/O</span>
          {:else}
            <span class="opacity-60">○ Core</span>
            <span class="mx-1 opacity-50">|</span>
            <span class="text-cyan-300">● I/O</span>
          {/if}
        </button>
        <button
          type="button"
          data-no-drag
          class="shrink-0 opacity-70 cursor-pointer hover:text-zinc-200 hover:opacity-100"
          onclick={toggleMenu}
        >
          Menu
        </button>
      </div>

      {#if showMenu}
        <div class="glass-divider mt-1.5"></div>
        <div class="mt-1.5 flex items-center justify-between text-[10.5px] text-zinc-300 glass-text">
          <button
            type="button"
            class="px-1.5 py-0.5 rounded bg-white/6 border border-white/10 hover:bg-white/15 cursor-pointer"
            onclick={togglePin}
          >
            {isPinned ? "Unpin" : "Pin"}
          </button>
          <button
            type="button"
            class="px-1.5 py-0.5 rounded bg-white/6 border border-white/10 hover:bg-white/15 cursor-pointer"
            onclick={() => setStyle(collapseStyle === "pill" ? "tab" : "pill")}
          >
            {collapseStyle === "pill" ? "Edge Tab" : "Pill"}
          </button>
          <button
            type="button"
            class="px-1.5 py-0.5 rounded bg-white/6 border border-white/10 hover:bg-white/15 cursor-pointer"
            onclick={snapTopRight}
          >
            Top-Right
          </button>
          <button
            type="button"
            class="px-1.5 py-0.5 rounded bg-white/6 border border-white/10 hover:bg-red-500/20 text-red-300 cursor-pointer"
            onclick={() => invoke("quit_app")}
          >
            Exit
          </button>
        </div>
      {/if}
    </div>
  </div>
</div>

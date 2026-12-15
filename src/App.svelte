<script lang="ts">
  import { onMount, onDestroy, tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import type { AnchorCorner, CollapseStyle, LayoutConfig, PageId, TelemetrySnapshot, WriteMonitorView } from "./types";
  import TempRing from "./lib/TempRing.svelte";
  import WritesPage from "./lib/WritesPage.svelte";
  import { resolveExpandedHeight, resolveRenderableCells } from "./lib/metrics";
  import { getMessages } from "./lib/i18n";
  import { nextPage } from "./lib/writeMonitor";
  import { DEFAULT_THEME, themeToCssVars } from "./lib/theme";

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
  let layoutConfig = $state<LayoutConfig>({ version: 1, locale: "en", page1: [], page2: [], theme: DEFAULT_THEME });
  let activePage = $state<PageId>("page1");
  let writeView = $state<WriteMonitorView>({ supported: false, enabled: false, thresholdGb: 5, today: "", rows: [], unreadableCount: 0, anyOwnOver: false });
  let collapseStyle = $state<CollapseStyle>("pill");
  let userMoved = $state(false);
  let fixedCanvas = $state(false);
  let anchor = $state<AnchorCorner>({ horizontal: "right", vertical: "top" });

  let pillMeasureEl = $state<HTMLElement | null>(null);
  let panelMeasureEl = $state<HTMLElement | null>(null);
  let gridScrollEl = $state<HTMLElement | null>(null);
  let pillWidth = $state(190);
  let panelHeight = $state(BASE_EXPANDED_HEIGHT);
  // Tallest page seen since the panel opened. Keeps the footer where the cursor
  // is when a shorter page is shown; otherwise the panel shrinks under the
  // cursor and collapses.
  let gridMinHeight = $state(0);

  let collapseTimer: ReturnType<typeof setTimeout> | null = null;
  let unlistenTelemetry: UnlistenFn | null = null;
  let unlistenTray: UnlistenFn | null = null;
  let unlistenHover: UnlistenFn | null = null;
  let unlistenAnchor: UnlistenFn | null = null;
  let unlistenLayout: UnlistenFn | null = null;
  let unlistenWriteMonitor: UnlistenFn | null = null;

  const win = getCurrentWindow();

  const messages = $derived(getMessages(layoutConfig.locale));
  const page1Cells = $derived(resolveRenderableCells(layoutConfig.page1, snap, layoutConfig.locale));
  const page2Cells = $derived(resolveRenderableCells(layoutConfig.page2, snap, layoutConfig.locale));
  const hasPage2 = $derived(page2Cells.length > 0);
  const hasWrites = $derived(writeView.supported && writeView.enabled);
  const activeCells = $derived(activePage === "page2" && hasPage2 ? page2Cells : page1Cells);

  const fontScale = $derived(layoutConfig.theme?.fontScale ?? 1);
  const expandedWidth = $derived(
    Math.min(340, Math.round(EXPANDED_WIDTH * Math.max(1, 1 + (fontScale - 1) * 0.55)))
  );
  const pillHeight = $derived(
    Math.max(PILL_HEIGHT, Math.round(PILL_HEIGHT * Math.max(1, 1 + (fontScale - 1) * 0.45)))
  );
  const ringSize = $derived(Math.round(24 * Math.max(0.95, Math.min(1.2, fontScale))));

  const collapsedWidth = $derived(
    collapseStyle === "pill" ? Math.max(pillWidth, 40) : TAB_SIZE.width
  );
  const collapsedHeight = $derived(
    collapseStyle === "pill" ? pillHeight : TAB_SIZE.height
  );

  let shellWidth = $derived(isExpanded ? expandedWidth : collapsedWidth);
  let shellHeight = $derived(isExpanded ? panelHeight : collapsedHeight);
  let shellRadius = $derived(isExpanded ? 16 : collapseStyle === "pill" ? Math.round(pillHeight / 2) : 8);
  let shellCssVars = $derived(
    `${themeToCssVars(layoutConfig.theme, { isExpanded })}; --hm-panel-width: ${expandedWidth}px`
  );

  function measurePill() {
    if (!pillMeasureEl) return;
    const measured = Math.ceil(pillMeasureEl.getBoundingClientRect().width) + 20;
    pillWidth = Math.max(150, Math.min(310, measured));
  }

  function holdGridHeight() {
    if (isExpanded && gridScrollEl) {
      gridMinHeight = Math.max(gridMinHeight, Math.ceil(gridScrollEl.offsetHeight));
    }
  }

  function goToPage(page: PageId) {
    holdGridHeight();
    activePage = page;
  }

  function measurePanel() {
    if (!panelMeasureEl) return;
    holdGridHeight();
    const h = Math.ceil(panelMeasureEl.scrollHeight);
    panelHeight = resolveExpandedHeight(h, panelHeight);
  }

  async function syncShellSize() {
    await invoke("update_hitbox", {
      width: shellWidth,
      height: shellHeight,
      isExpanded,
      collapsedWidth,
      collapsedHeight,
      expandedWidth,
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
      activePage = "page1";
      gridMinHeight = 0;
    }
  }

  function handleWheel(e: WheelEvent) {
    if (!isExpanded) return;
    if (
      gridScrollEl &&
      gridScrollEl.scrollHeight > gridScrollEl.clientHeight + 1 &&
      e.target instanceof Node &&
      gridScrollEl.contains(e.target)
    ) {
      return;
    }
    if (hasPage2 || hasWrites) {
      e.preventDefault();
      goToPage(nextPage(activePage, hasPage2, hasWrites));
    }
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

  let maxTemp = $derived(Math.max(snap.gpuTempC ?? 0, snap.cpuTempC ?? 0));
  let dotColor = $derived(
    maxTemp >= 75 || (fmtMemPct(snap.vramUsedGb, snap.vramTotalGb) ?? 0) >= 85
      ? "bg-red-400 text-red-400"
      : maxTemp >= 65 || (fmtMemPct(snap.vramUsedGb, snap.vramTotalGb) ?? 0) >= 75
        ? "bg-amber-300 text-amber-300"
        : ""
  );

  let dotStyle = $derived(
    dotColor === ""
      ? "box-shadow: 0 0 8px currentColor; background-color: var(--hm-accent-gpu); color: var(--hm-accent-gpu);"
      : "box-shadow: 0 0 8px currentColor;"
  );

  function fmtMemPct(used: number | null, total: number | null): number | null {
    return used !== null && total ? (used / total) * 100 : null;
  }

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

  $effect(() => {
    if (!hasPage2 && activePage === "page2") activePage = "page1";
    if (!hasWrites && activePage === "writes") activePage = "page1";
  });

  $effect(() => {
    // Track everything that can change rendered geometry, then re-measure.
    void activeCells;
    void showMenu;
    void activePage;
    void writeView;
    void layoutConfig.locale;
    void layoutConfig.theme.fontScale;
    void pillPower;
    void pillRam;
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
    void expandedWidth;
    void panelHeight;
    void syncShellSize();
  });

  onMount(async () => {
    fixedCanvas = await invoke<boolean>("is_fixed_canvas");
    snap = await invoke<TelemetrySnapshot>("get_telemetry");
    layoutConfig = await invoke<LayoutConfig>("get_layout_config");
    try {
      writeView = await invoke<WriteMonitorView>("get_write_monitor_view");
    } catch {
      // Monitor unavailable; keep the default empty view.
    }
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

    unlistenLayout = await listen<LayoutConfig>("layout-config-changed", (event) => {
      layoutConfig = event.payload;
    });

    unlistenWriteMonitor = await listen<WriteMonitorView>("write-monitor", (event) => {
      writeView = event.payload;
    });
  });

  onDestroy(() => {
    if (collapseTimer) clearTimeout(collapseTimer);
    unlistenTelemetry?.();
    unlistenTray?.();
    unlistenHover?.();
    unlistenAnchor?.();
    unlistenLayout?.();
    unlistenWriteMonitor?.();
  });
</script>

<!-- Hidden single-line probe for exact snug pill width -->
<div
  bind:this={pillMeasureEl}
  aria-hidden="true"
  class="fixed -top-96 left-0 pointer-events-none inline-flex items-center gap-1.5 whitespace-nowrap"
  style="--hm-font-scale: {fontScale};"
>
  <span class="w-[7px] h-[7px] shrink-0"></span>
  <span class="font-bold tabular-nums" style="font-size: calc(11px * var(--hm-font-scale));">{pillPower}</span>
  <span class="shrink-0" style="width: {ringSize}px; height: {ringSize}px;"></span>
  <span class="shrink-0" style="width: {ringSize}px; height: {ringSize}px;"></span>
  <span class="font-medium tabular-nums" style="font-size: calc(11px * var(--hm-font-scale));">{pillRam}</span>
</div>

<!-- Fixed transparent overlay canvas; glass-shell stays pinned top-right -->
<div class="fixed inset-0 pointer-events-none">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class={`glass-shell fixed pointer-events-auto hm-text-primary ${writeView.anyOwnOver ? "write-alert" : ""}`}
    class:is-expanded={isExpanded}
    data-h={anchor.horizontal}
    data-v={anchor.vertical}
    style="width: {shellWidth}px; height: {shellHeight}px; border-radius: {shellRadius}px; {shellCssVars}"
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
            style={dotStyle}
          ></span>
          <span class="font-bold tabular-nums" style="font-size: calc(11px * var(--hm-font-scale));">{pillPower}</span>
          <TempRing pct={snap.cpuUsagePct} tempC={snap.cpuTempC} accent="cpu" size={ringSize} />
          <TempRing pct={snap.gpuUsagePct} tempC={snap.gpuTempC} accent="gpu" size={ringSize} />
          <span class="font-medium tabular-nums" style="font-size: calc(11px * var(--hm-font-scale));">{pillRam}</span>
        </div>
      {:else}
        <div class="flex items-center justify-center">
          <span
            class={`w-1.5 h-6 rounded-full ${dotColor}`}
            style={dotStyle}
          ></span>
        </div>
      {/if}
    </div>

    <div class="layer-panel px-3 py-2.5 glass-text" bind:this={panelMeasureEl}>
      <!-- Header -->
      <div class="flex items-center justify-between gap-1 leading-tight glass-text" style="font-size: calc(11.5px * var(--hm-font-scale));">
        <span class="font-bold tracking-wider hm-text-label" style="font-size: calc(10px * var(--hm-font-scale));">
          {messages.monitorHeader}
        </span>
        <button
          type="button"
          class="text-center text-xs cursor-pointer hover:text-amber-300 {isPinned ? 'hm-accent-power' : 'hm-text-label'}"
          title={messages.pinTooltip}
          onclick={togglePin}
        >
          {isPinned ? "●" : "○"}
        </button>
      </div>

      <div class="glass-divider mt-1"></div>

      <!-- Metric grid -->
      <div
        bind:this={gridScrollEl}
        data-no-drag
        class="mt-1.5 metric-grid-2col panel-scroll"
        class:is-menu-open={showMenu}
        style="min-height: {gridMinHeight}px;"
      >
        {#if activePage === "writes" && hasWrites}
          <WritesPage view={writeView} messages={messages.writes} />
        {:else if activeCells.length === 0 && activePage === "page1"}
          <div class="col-span-2 flex flex-col items-center gap-1.5 py-3 text-center">
            <span class="hm-text-label" style="font-size: calc(11px * var(--hm-font-scale));">{messages.noMetricsPrompt}</span>
            <button
              type="button"
              class="px-2 py-0.5 rounded hm-surface-btn border cursor-pointer hm-accent-gpu"
              style="font-size: calc(10.5px * var(--hm-font-scale));"
              onclick={() => invoke("open_settings")}
            >
              {messages.openSettings}
            </button>
          </div>
        {:else}
          {#each activeCells as cell (cell.id)}
            <div class="flex items-baseline justify-between gap-1.5 min-w-0" class:col-span-2={cell.span === 2}>
              <span class="hm-text-label truncate" style="font-size: calc(11px * var(--hm-font-scale));">{cell.label}</span>
              <span class={`font-mono font-bold tabular-nums shrink-0 ${cell.colorClass}`} style="font-size: calc(11px * var(--hm-font-scale));">
                {cell.valueText}
              </span>
            </div>
          {/each}
        {/if}
      </div>

      <!-- Footer -->
      <div class="glass-divider mt-1.5"></div>
      <div class="mt-1.5 flex items-center justify-between gap-1 hm-text-label glass-text" style="font-size: calc(10px * var(--hm-font-scale));">
        <span class="truncate">{snap.providerDetail}</span>
        {#if hasPage2 || hasWrites}
          <span
            class="shrink-0 rounded-full hm-surface-btn border px-1.5 py-0.5 whitespace-nowrap"
            title={messages.switchPageTooltip}
          >
            <button
              type="button"
              data-no-drag
              class="cursor-pointer {activePage === 'page1' ? 'hm-accent-gpu' : 'opacity-60'}"
              onclick={() => goToPage("page1")}
            >{activePage === "page1" ? "●" : "○"} {messages.p1Short}</button>
            {#if hasPage2}
              <span class="mx-1 opacity-50">|</span>
              <button
                type="button"
                data-no-drag
                class="cursor-pointer {activePage === 'page2' ? 'hm-accent-gpu' : 'opacity-60'}"
                onclick={() => goToPage("page2")}
              >{activePage === "page2" ? "●" : "○"} {messages.p2Short}</button>
            {/if}
            {#if hasWrites}
              <span class="mx-1 opacity-50">|</span>
              <button
                type="button"
                data-no-drag
                class="cursor-pointer {activePage === 'writes' ? 'hm-accent-gpu' : 'opacity-60'}"
                style={writeView.anyOwnOver ? "color: #f87171;" : ""}
                onclick={() => goToPage("writes")}
              >{activePage === "writes" ? "●" : "○"} {writeView.anyOwnOver ? "⚠ " : ""}{messages.writes.pageShort}</button>
            {/if}
          </span>
        {/if}
        <button
          type="button"
          data-no-drag
          class="shrink-0 hm-accent-gpu cursor-pointer"
          onclick={() => invoke("open_settings")}
        >
          {messages.footerSettings}
        </button>
        <button
          type="button"
          data-no-drag
          class="shrink-0 opacity-70 cursor-pointer hover:text-zinc-200 hover:opacity-100"
          onclick={toggleMenu}
        >
          {messages.footerMenu}
        </button>
      </div>

      {#if showMenu}
        <div class="glass-divider mt-1.5"></div>
        <div class="mt-1.5 flex items-center justify-between hm-text-primary glass-text" style="font-size: calc(10.5px * var(--hm-font-scale));">
          <button
            type="button"
            class="px-1.5 py-0.5 rounded hm-surface-btn border cursor-pointer"
            onclick={togglePin}
          >
            {isPinned ? messages.unpin : messages.pin}
          </button>
          <button
            type="button"
            class="px-1.5 py-0.5 rounded hm-surface-btn border cursor-pointer"
            onclick={() => setStyle(collapseStyle === "pill" ? "tab" : "pill")}
          >
            {collapseStyle === "pill" ? messages.edgeTab : messages.pill}
          </button>
          <button
            type="button"
            class="px-1.5 py-0.5 rounded hm-surface-btn border cursor-pointer"
            onclick={snapTopRight}
          >
            {messages.topRight}
          </button>
          <button
            type="button"
            class="px-1.5 py-0.5 rounded hm-surface-btn border cursor-pointer"
            onclick={() => invoke("open_settings")}
          >
            {messages.footerSettings}
          </button>
          <button
            type="button"
            class="px-1.5 py-0.5 rounded hm-surface-btn border hover:bg-red-500/20 text-red-300 cursor-pointer"
            onclick={() => invoke("quit_app")}
          >
            {messages.exit}
          </button>
        </div>
      {/if}
    </div>
  </div>
</div>

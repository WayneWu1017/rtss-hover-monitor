<script lang="ts">
  import type { WriteMonitorView } from "../types";
  import type { WriteMonitorMessages } from "./i18n";
  import { formatGb } from "./writeMonitor";

  let {
    view,
    messages,
  }: {
    view: WriteMonitorView;
    messages: WriteMonitorMessages;
  } = $props();

  const OVER_COLOR = "#f87171";
  const SIZE = "font-size: calc(11px * var(--hm-font-scale));";
  const SMALL = "font-size: calc(10px * var(--hm-font-scale));";
  const NUMBER = "font-mono font-bold tabular-nums whitespace-nowrap text-right";

  function cellStyle(over: boolean): string {
    return over ? `${SIZE} color: ${OVER_COLOR};` : SIZE;
  }

  function cellText(bytes: number, over: boolean): string {
    return `${over ? "⚠ " : ""}${formatGb(bytes)}`;
  }
</script>

<!-- col-span-2: the parent is the two-column metric grid -->
<div class="col-span-2 min-w-0">
  {#if view.rows.length === 0}
    <div class="py-3 text-center hm-text-label" style={SIZE}>{messages.empty}</div>
  {:else}
    <!-- One grid for header and rows so the columns line up -->
    <div class="grid grid-cols-[minmax(0,1fr)_auto_auto_auto] gap-x-2 gap-y-1 leading-tight">
      <span class="hm-text-label truncate" style={SMALL}>{messages.pageTitle}</span>
      <span class="hm-text-label whitespace-nowrap text-right" style={SMALL}>{messages.own1h}</span>
      <span class="hm-text-label whitespace-nowrap text-right" style={SMALL}>{messages.child1h}</span>
      <span class="hm-text-label whitespace-nowrap text-right" style={SMALL}>{messages.today}</span>

      {#each view.rows as row (row.ruleId)}
        <span class="hm-text-primary truncate" title={row.label} style={SIZE}>{row.label}</span>
        <span class={NUMBER} style={cellStyle(row.ownOver)}>{cellText(row.own1h, row.ownOver)}</span>
        <span class={NUMBER} style={cellStyle(row.childOver)}>{cellText(row.child1h, row.childOver)}</span>
        <span class={NUMBER} style={SIZE}>{formatGb(row.ownToday + row.childToday)}</span>
      {/each}
    </div>
  {/if}

  {#if view.unreadableCount > 0}
    <div class="mt-1 hm-text-label opacity-70" style={SMALL}>
      {messages.unreadable.replace("{n}", String(view.unreadableCount))}
    </div>
  {/if}
</div>

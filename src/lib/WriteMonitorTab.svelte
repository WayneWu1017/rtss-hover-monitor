<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import type {
    WriteDayRecord,
    WriteMonitorSettings,
    WriteMonitorView,
    WriteRule,
  } from "../types";
  import type { WriteMonitorMessages } from "./i18n";
  import {
    buildHistoryTable,
    draftsAfterSave,
    editDraft,
    formatGb,
    rulesToSave,
    type RuleDrafts,
  } from "./writeMonitor";

  let { messages }: { messages: WriteMonitorMessages } = $props();

  let settings = $state<WriteMonitorSettings | null>(null);
  let view = $state<WriteMonitorView | null>(null);
  let history = $state<WriteDayRecord[]>([]);
  /** Text/number drafts keyed by rule id; "" is the id of the new rule. */
  let drafts = $state<RuleDrafts>({});
  let thresholdDraft = $state("");
  let error = $state("");

  // Only changes when the date does, although `view` is replaced every second.
  const today = $derived(view?.today);

  const table = $derived.by(() => {
    if (view === null || settings === null) return { columns: [], rows: [] };
    return buildHistoryTable(history, view, settings.rules);
  });

  function draftOf(rule: WriteRule): WriteRule {
    return drafts[rule.id] ?? rule;
  }

  function updateDraft(id: string, patch: Partial<WriteRule>) {
    drafts = editDraft(drafts, settings?.rules ?? [], id, patch);
  }

  async function loadHistory() {
    history = await invoke<WriteDayRecord[]>("get_write_monitor_history");
  }

  /** Shows what the backend stored; unsent drafts are left alone. */
  function applySaved(saved: WriteMonitorSettings) {
    settings = saved;
    thresholdDraft = String(saved.thresholdGb);
  }

  /** Sends edited text fields, and the new rule once it can match something. */
  function saveDrafts() {
    if (settings === null) return;
    const rules = rulesToSave(drafts, settings.rules);
    if (rules !== null) void save({ ...settings, rules });
  }

  /** The new rule is sent when focus leaves its row, not between its fields. */
  function leaveNewRow(e: FocusEvent) {
    const row = e.currentTarget as HTMLElement;
    if (!row.contains(e.relatedTarget as Node | null)) saveDrafts();
  }

  async function save(next: WriteMonitorSettings) {
    error = "";
    try {
      applySaved(await invoke<WriteMonitorSettings>("save_write_monitor_settings", { settings: next }));
      drafts = draftsAfterSave(drafts, next.rules);
      await loadHistory();
    } catch (e) {
      error = String(e);
    }
  }

  function toggleEnabled() {
    if (!settings) return;
    void save({ ...settings, enabled: !settings.enabled });
  }

  function toggleRuleEnabled(rule: WriteRule) {
    if (!settings) return;
    void save({ ...settings, rules: settings.rules.map((r) => (r.id === rule.id ? { ...r, enabled: !r.enabled } : r)) });
  }

  function removeRule(id: string) {
    if (settings === null) return;
    const { [id]: _removed, ...rest } = drafts;
    drafts = rest;
    void save({ ...settings, rules: settings.rules.filter((r) => r.id !== id) });
  }

  function commitThreshold(e: Event) {
    if (!settings) return;
    const raw = (e.currentTarget as HTMLInputElement).value;
    const value = Number(raw);
    // An empty or non-numeric threshold is not sent; restore the old value.
    if (raw.trim() === "" || !Number.isFinite(value)) {
      thresholdDraft = String(settings.thresholdGb);
      return;
    }
    const thresholdGb = Math.min(1000, Math.max(1, Math.round(value)));
    if (thresholdGb !== settings.thresholdGb) {
      void save({ ...settings, thresholdGb });
    } else {
      thresholdDraft = String(thresholdGb);
    }
  }

  function addRule() {
    drafts = { ...drafts, "": { id: "", label: "", enabled: true, processName: "", pathContains: "" } };
  }

  async function restoreRules() {
    error = "";
    try {
      applySaved(await invoke<WriteMonitorSettings>("reset_write_monitor_rules"));
      drafts = {};
      await loadHistory();
    } catch (e) {
      error = String(e);
    }
  }

  async function testNotification() {
    error = "";
    try {
      await invoke<void>("test_write_notification");
    } catch (e) {
      error = String(e);
    }
  }

  function cellTitle(cell: { own: number; child: number }): string {
    return `${messages.ownLabel}: ${formatGb(cell.own)}\n${messages.childLabel}: ${formatGb(cell.child)}`;
  }

  $effect(() => {
    if (today !== undefined) void loadHistory();
  });

  onMount(() => {
    // The tab can be closed before these calls resolve, so every listener is
    // released as soon as it arrives if the component is already gone.
    let gone = false;
    const unlisten: UnlistenFn[] = [];
    const keep = (fn: UnlistenFn) => (gone ? fn() : unlisten.push(fn));
    void (async () => {
      try {
        applySaved(await invoke<WriteMonitorSettings>("get_write_monitor_settings"));
        view = await invoke<WriteMonitorView>("get_write_monitor_view");
        keep(await listen<WriteMonitorView>("write-monitor", (event) => (view = event.payload)));
        keep(await listen<WriteMonitorSettings>("write-monitor-settings-changed", (event) => applySaved(event.payload)));
      } catch (e) {
        error = String(e);
      }
    })();
    return () => {
      gone = true;
      unlisten.forEach((fn) => fn());
    };
  });
</script>

{#if settings === null || view === null}
  <div class="flex-1 min-h-0 settings-scroll w-full bg-white/[0.03] border border-white/[0.09] rounded-[12px] p-[12px] text-[12px] text-zinc-400">
    {messages.empty}
  </div>
{:else}
  <div class="flex-1 min-h-0 settings-scroll w-full flex flex-col gap-[10px]">
    <!-- Master switch, threshold, restore, test -->
    <div class="shrink-0 bg-white/[0.03] border border-white/[0.09] rounded-[12px] px-[12px] py-[10px] flex items-center gap-[10px] flex-wrap">
      <label class="flex items-center gap-[6px] text-[12px] text-zinc-300 cursor-pointer select-none">
        <input type="checkbox" class="settings-check" checked={settings.enabled} onchange={toggleEnabled} />
        {messages.enable}
      </label>
      <label class="flex items-center gap-[6px] text-[12px] text-zinc-300 min-w-0">
        <span class="truncate">{messages.threshold}</span>
        <input
          type="number"
          class="settings-input w-[64px] shrink-0"
          min="1"
          max="1000"
          step="1"
          value={thresholdDraft}
          onchange={commitThreshold}
        />
      </label>
      <div class="flex items-center gap-[6px] ml-auto shrink-0">
        <button
          type="button"
          class="rounded-[7px] border border-white/16 bg-white/8 px-[10px] py-[4px] text-[11.5px] font-medium text-zinc-100 cursor-pointer hover:bg-white/12 transition-colors"
          onclick={restoreRules}
        >
          {messages.restoreRules}
        </button>
        <button
          type="button"
          class="rounded-[7px] border border-white/16 bg-white/8 px-[10px] py-[4px] text-[11.5px] font-medium text-zinc-100 cursor-pointer hover:bg-white/12 transition-colors"
          onclick={testNotification}
        >
          {messages.testNotification}
        </button>
      </div>
    </div>

    {#if error}
      <div class="shrink-0 rounded-[8px] border border-red-400/60 bg-red-400/10 px-[10px] py-[6px] text-[11.5px] text-red-300 break-words">
        {error}
      </div>
    {/if}

    <div class="shrink-0 text-[11px] text-zinc-500 leading-snug">{messages.note}</div>

    <!-- Rule list -->
    <div class="shrink-0 bg-white/[0.03] border border-white/[0.09] rounded-[12px] p-[12px] flex flex-col gap-[6px]">
      <div class="text-[12px] font-bold px-[2px] text-cyan-300">{messages.rulesHeading}</div>
      <div class="grid grid-cols-[16px_minmax(0,1fr)_minmax(0,1fr)_minmax(0,1.2fr)_auto] gap-[6px] items-center px-[2px]">
        <span></span>
        <span class="text-[10.5px] text-zinc-500 truncate" title={messages.ruleName}>{messages.ruleName}</span>
        <span class="text-[10.5px] text-zinc-500 truncate" title={messages.ruleProcess}>{messages.ruleProcess}</span>
        <span class="text-[10.5px] text-zinc-500 truncate" title={messages.rulePath}>{messages.rulePath}</span>
        <span class="w-[44px]"></span>
      </div>
      {#each settings.rules as rule (rule.id)}
        {@const draft = draftOf(rule)}
        <div class="grid grid-cols-[16px_minmax(0,1fr)_minmax(0,1fr)_minmax(0,1.2fr)_auto] gap-[6px] items-center">
          <input type="checkbox" class="settings-check justify-self-center" checked={draft.enabled} onchange={() => toggleRuleEnabled(rule)} />
          <input type="text" class="settings-input min-w-0" value={draft.label} placeholder={draft.processName || draft.pathContains} onchange={(e) => { updateDraft(rule.id, { label: e.currentTarget.value }); saveDrafts(); }} />
          <input type="text" class="settings-input min-w-0" value={draft.processName} onchange={(e) => { updateDraft(rule.id, { processName: e.currentTarget.value }); saveDrafts(); }} />
          <input type="text" class="settings-input min-w-0" value={draft.pathContains} onchange={(e) => { updateDraft(rule.id, { pathContains: e.currentTarget.value }); saveDrafts(); }} />
          <button
            type="button"
            class="w-[44px] rounded-[6px] border border-red-400/40 bg-red-400/10 px-[6px] py-[3px] text-[11px] font-medium text-red-300 cursor-pointer hover:bg-red-400/20 transition-colors truncate"
            title={messages.removeRule}
            onclick={() => removeRule(rule.id)}
          >
            {messages.removeRule}
          </button>
        </div>
      {/each}
      {#if drafts[""] !== undefined}
        {@const draft = drafts[""]}
        <div onfocusout={leaveNewRow} class="grid grid-cols-[16px_minmax(0,1fr)_minmax(0,1fr)_minmax(0,1.2fr)_auto] gap-[6px] items-center">
          <input type="checkbox" class="settings-check justify-self-center" checked={draft.enabled} onchange={(e) => updateDraft("", { enabled: e.currentTarget.checked })} />
          <input type="text" class="settings-input min-w-0" value={draft.label} placeholder={draft.processName || draft.pathContains} onchange={(e) => updateDraft("", { label: e.currentTarget.value })} />
          <input type="text" class="settings-input min-w-0" value={draft.processName} onchange={(e) => updateDraft("", { processName: e.currentTarget.value })} />
          <input type="text" class="settings-input min-w-0" value={draft.pathContains} onchange={(e) => updateDraft("", { pathContains: e.currentTarget.value })} />
          <button
            type="button"
            class="w-[44px] rounded-[6px] border border-red-400/40 bg-red-400/10 px-[6px] py-[3px] text-[11px] font-medium text-red-300 cursor-pointer hover:bg-red-400/20 transition-colors truncate"
            title={messages.removeRule}
            onclick={() => removeRule("")}
          >
            {messages.removeRule}
          </button>
        </div>
      {/if}
      <div class="pt-[2px]">
        <button
          type="button"
          class="rounded-[7px] border border-emerald-300/60 bg-emerald-300/10 px-[10px] py-[4px] text-[11.5px] font-medium text-emerald-300 cursor-pointer hover:bg-emerald-300/16 transition-colors"
          onclick={addRule}
        >
          {messages.addRule}
        </button>
      </div>
    </div>

    <!-- Daily totals -->
    <div class="shrink-0 bg-white/[0.03] border border-white/[0.09] rounded-[12px] p-[12px] flex flex-col gap-[6px]">
      <div class="text-[12px] font-bold px-[2px] text-cyan-300">{messages.historyHeading}</div>
      {#if table.columns.length === 0 || table.rows.length === 0}
        <div class="text-[12px] text-zinc-500 px-[2px]">{messages.empty}</div>
      {:else}
        <div class="w-full overflow-x-auto settings-scroll">
          <div class="grid gap-x-[6px] gap-y-[3px] items-center" style="grid-template-columns: 52px repeat({table.columns.length}, minmax(72px, 1fr));">
            <span class="text-[10.5px] text-zinc-500 truncate">{messages.date}</span>
            {#each table.columns as col (col.ruleId)}
              <span class="text-[10.5px] text-zinc-500 truncate" title={col.label}>{col.label}</span>
            {/each}
            {#each table.rows as row (row.date)}
              <span class="text-[11px] font-mono text-zinc-400 tabular-nums">{`${row.date.slice(5, 7)}/${row.date.slice(8, 10)}`}</span>
              {#each row.cells as cell, i (table.columns[i].ruleId)}
                {#if cell === null}
                  <span class="text-[11px] font-mono text-zinc-600 tabular-nums whitespace-nowrap">—</span>
                {:else}
                  <span
                    class="text-[11px] font-mono font-bold tabular-nums whitespace-nowrap truncate {cell.exceeded ? 'text-[#f87171]' : 'text-zinc-200'}"
                    title={cellTitle(cell)}
                  >{cell.exceeded ? "⚠ " : ""}{formatGb(cell.total)}</span>
                {/if}
              {/each}
            {/each}
          </div>
        </div>
      {/if}
    </div>
  </div>
{/if}
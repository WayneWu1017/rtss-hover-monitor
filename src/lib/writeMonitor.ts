import type {
  PageId,
  WriteDayRecord,
  WriteMonitorView,
  WriteRule,
} from "../types.ts";

const GIB = 1024 ** 3;

/** Bytes as "N.N G" below 100 G, whole "N G" at or above. */
export function formatGb(bytes: number): string {
  const gb = bytes / GIB;
  return gb < 100 ? `${gb.toFixed(1)} G` : `${Math.round(gb)} G`;
}

const PAGE_ORDER: PageId[] = ["page1", "page2", "writes"];

/** Next existing page in order; page1 always exists. */
export function nextPage(current: PageId, hasPage2: boolean, hasWrites: boolean): PageId {
  const present = new Set<PageId>(["page1"]);
  if (hasPage2) present.add("page2");
  if (hasWrites) present.add("writes");
  const existing = PAGE_ORDER.filter((p) => present.has(p));
  const index = existing.indexOf(current);
  return existing[(index + 1) % existing.length] ?? "page1";
}

export interface HistoryCell {
  total: number;
  own: number;
  child: number;
  exceeded: boolean;
}

export interface HistoryTable {
  columns: { ruleId: string; label: string }[];
  rows: { date: string; cells: (HistoryCell | null)[] }[];
}

/**
 * Daily history newest first. Columns follow the rule list order and only
 * include rules that are enabled or appear in history/view. Today's row comes
 * from the live view (zeros for tools without a row) and is omitted when
 * `view.today` is empty; past rows without a record for a tool get null.
 */
export function buildHistoryTable(
  history: WriteDayRecord[],
  view: WriteMonitorView,
  rules: WriteRule[],
): HistoryTable {
  const enabledIds = new Set(rules.filter((r) => r.enabled).map((r) => r.id));
  const knownIds = new Set<string>([
    ...enabledIds,
    ...history.map((h) => h.ruleId),
    ...view.rows.map((r) => r.ruleId),
  ]);
  const columns = rules
    .filter((r) => knownIds.has(r.id))
    .map((r) => ({ ruleId: r.id, label: r.label }));
  const columnIds = columns.map((c) => c.ruleId);

  const past = new Map<string, Map<string, HistoryCell>>();
  for (const h of history) {
    const columnIndex = columnIds.indexOf(h.ruleId);
    if (columnIndex < 0) continue;
    const byDate = past.get(h.date) ?? new Map<string, HistoryCell>();
    byDate.set(h.ruleId, {
      total: h.ownBytes + h.childBytes,
      own: h.ownBytes,
      child: h.childBytes,
      exceeded: h.ownExceeded || h.childExceeded,
    });
    past.set(h.date, byDate);
  }

  const rows: HistoryTable["rows"] = [];
  if (view.today !== "") {
    const todayCells = columnIds.map((ruleId) => {
      const row = view.rows.find((r) => r.ruleId === ruleId);
      return {
        total: (row?.ownToday ?? 0) + (row?.childToday ?? 0),
        own: row?.ownToday ?? 0,
        child: row?.childToday ?? 0,
        exceeded: (row?.ownExceededToday ?? false) || (row?.childExceededToday ?? false),
      };
    });
    rows.push({ date: view.today, cells: todayCells });
  }

  const dates = [...past.keys()].sort().reverse();
  for (const date of dates) {
    const byRule = past.get(date)!;
    rows.push({
      date,
      cells: columnIds.map((ruleId) => byRule.get(ruleId) ?? null),
    });
  }

  return { columns, rows };
}
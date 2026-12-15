import { describe, it } from "node:test";
import assert from "node:assert/strict";
import type {
  WriteDayRecord,
  WriteMonitorSettings,
  WriteMonitorView,
  WriteToolRow,
} from "../types.ts";
import { buildHistoryTable, formatGb, nextPage, draftsAfterSave, editDraft, rulesToSave } from "./writeMonitor.ts";

const G = 1024 ** 3;

describe("writeMonitor", () => {
  it("formats gigabytes", () => {
    assert.equal(formatGb(0), "0.0 G");
    assert.equal(formatGb(14.2 * G), "14.2 G");
    assert.equal(formatGb(120.4 * G), "120 G");
  });

  it("cycles pages and skips missing ones", () => {
    assert.equal(nextPage("page1", true, true), "page2");
    assert.equal(nextPage("page2", true, true), "writes");
    assert.equal(nextPage("writes", true, true), "page1");
    assert.equal(nextPage("page1", false, true), "writes");
    assert.equal(nextPage("page1", false, false), "page1");
  });

  it("builds history newest first with today from the live view", () => {
    const settings: WriteMonitorSettings = {
      enabled: true,
      thresholdGb: 5,
      rules: [
        { id: "agy", label: "agy", enabled: true, processName: "agy.exe", pathContains: "" },
        { id: "claude", label: "Claude", enabled: true, processName: "claude.exe", pathContains: "" },
      ],
    };
    const history: WriteDayRecord[] = [
      { date: "2026-12-14", ruleId: "agy", label: "agy", ownBytes: 90 * G,
        childBytes: 6 * G, ownExceeded: true, childExceeded: false },
    ];
    const view: WriteMonitorView = { supported: true, enabled: true, thresholdGb: 5, today: "2026-12-15",
      unreadableCount: 0, anyOwnOver: false, rows: [] };
    const t = buildHistoryTable(history, view, settings.rules);
    assert.deepEqual(t.rows.map((r) => r.date), ["2026-12-15", "2026-12-14"]);
    assert.equal(t.rows[0].cells[0]?.total, 0);
    assert.deepEqual(t.rows[1].cells[0], { total: 96 * G, own: 90 * G, child: 6 * G, exceeded: true });
    assert.equal(t.rows[1].cells[1], null);
  });

  it("omits the today row when view.today is empty", () => {
    const rules: WriteMonitorSettings["rules"] = [
      { id: "agy", label: "agy", enabled: true, processName: "agy.exe", pathContains: "" },
    ];
    const history: WriteDayRecord[] = [
      { date: "2026-12-14", ruleId: "agy", label: "agy", ownBytes: 3 * G,
        childBytes: 0, ownExceeded: false, childExceeded: false },
    ];
    const view: WriteMonitorView = { supported: true, enabled: false, thresholdGb: 5, today: "",
      unreadableCount: 0, anyOwnOver: false, rows: [] };
    const t = buildHistoryTable(history, view, rules);
    assert.deepEqual(t.rows.map((r) => r.date), ["2026-12-14"]);
    assert.deepEqual(t.rows[0].cells[0], { total: 3 * G, own: 3 * G, child: 0, exceeded: false });
  });

  it("takes today from view rows and keeps disabled rules out of history", () => {
    const row: WriteToolRow = { ruleId: "agy", label: "agy", own1h: G, child1h: 2 * G,
      ownToday: 4 * G, childToday: 5 * G, ownOver: true, childOver: true,
      ownExceededToday: true, childExceededToday: false, running: true };
    const view: WriteMonitorView = { supported: true, enabled: true, thresholdGb: 5, today: "2026-12-16",
      unreadableCount: 0, anyOwnOver: true, rows: [row] };
    const settings: WriteMonitorSettings = {
      enabled: true,
      thresholdGb: 5,
      rules: [
        { id: "agy", label: "agy", enabled: true, processName: "agy.exe", pathContains: "" },
        { id: "claude", label: "Claude", enabled: false, processName: "claude.exe", pathContains: "" },
        { id: "cursor", label: "Cursor", enabled: false, processName: "Cursor.exe", pathContains: "" },
      ],
    };
    const history: WriteDayRecord[] = [
      { date: "2026-12-15", ruleId: "claude", label: "Claude", ownBytes: G,
        childBytes: 0, ownExceeded: false, childExceeded: false },
      { date: "2026-12-15", ruleId: "cursor", label: "Cursor", ownBytes: G,
        childBytes: 0, ownExceeded: false, childExceeded: false },
    ];
    const t = buildHistoryTable(history, view, settings.rules);
    // agy: enabled; cursor: in history but disabled; claude: enabled but with no data.
    assert.deepEqual(t.columns.map((c) => c.ruleId), ["agy", "claude", "cursor"]);
    assert.deepEqual(t.rows.map((r) => r.date), ["2026-12-16", "2026-12-15"]);
    assert.deepEqual(t.rows[0].cells[0], { total: 9 * G, own: 4 * G, child: 5 * G, exceeded: true });
    assert.deepEqual(t.rows[1].cells[0], null);
  });
});
describe("rule drafts", () => {
  const saved = [{ id: "agy", label: "agy", enabled: true, processName: "agy.exe", pathContains: "" }];

  it("keeps earlier fields of a new rule while later ones are typed", () => {
    let d = editDraft({}, saved, "", { label: "Mine" });
    d = editDraft(d, saved, "", { processName: "mine" });
    assert.deepEqual(d[""], { id: "", label: "Mine", enabled: true, processName: "mine", pathContains: "" });
  });

  it("sends a new rule only once it can match something", () => {
    const nameOnly = editDraft({}, saved, "", { label: "Mine" });
    assert.equal(rulesToSave(nameOnly, saved), null);
    const ready = editDraft(nameOnly, saved, "", { pathContains: "\\mine\\" });
    assert.equal(rulesToSave(ready, saved)?.length, 2);
  });

  it("does not save when nothing changed, or when a rule was emptied", () => {
    assert.equal(rulesToSave({}, saved), null);
    assert.equal(rulesToSave(editDraft({}, saved, "agy", { processName: " " }), saved), null);
  });

  it("forgets only the drafts that were sent", () => {
    const d = editDraft(editDraft({}, saved, "", { label: "Mine" }), saved, "agy", { label: "A" });
    assert.deepEqual(Object.keys(draftsAfterSave(d, saved)), [""]);
  });
});

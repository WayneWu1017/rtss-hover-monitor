import { describe, it } from "node:test";
import assert from "node:assert/strict";
import type { LayoutItem, TelemetrySnapshot } from "../types.ts";
import { ringStrokeColor } from "./formatters.ts";
import {
  buildChecklistEntries,
  reorderLayoutItems,
  resolveExpandedHeight,
  resolveRenderableCells,
  toggleItemSpan,
  toggleMetricInPage,
} from "./metrics.ts";

function makeSnapshot(overrides: Partial<TelemetrySnapshot> = {}): TelemetrySnapshot {
  return {
    provider: "pawnio",
    providerDetail: "PawnIO + NVML",
    gpuName: "RTX 5060 Ti",
    cpuName: "R7 9700X",
    fpsText: "142",
    gpuClockMhz: 2640,
    cpuClockMhz: 5120,
    gpuTempC: 64,
    cpuTempC: 58,
    gpuPowerW: 112.4,
    cpuPowerW: 32.6,
    totalPowerW: 145,
    gpuUsagePct: 85,
    cpuUsagePct: 32,
    cpuMaxThreadPct: 68,
    gpuMemoryCtrlPct: 42,
    vramUsedGb: 6.2,
    vramTotalGb: 16,
    ramUsedGb: 18.4,
    ramTotalGb: 32,
    gpuFanPct: 65,
    gpuFanRpm: 1420,
    gpuEncPct: 42,
    gpuDecPct: 12,
    fanSource: "HWiNFO",
    fans: [{ label: "CPU Fan", rpm: 1120 }],
    disks: [
      {
        letter: "C:",
        activePct: 3,
        readMbS: 12,
        writeMbS: 4,
        freeGb: 128,
        totalGb: 512,
      },
    ],
    netDownMbS: 12.4,
    netUpMbS: 1.8,
    uptimeSecs: 5400,
    ...overrides,
  };
}

describe("metrics", () => {
  it("test_resolve_renderable_cells_formats_span_1_and_span_2", () => {
    const snap = makeSnapshot();
    const span1 = resolveRenderableCells(
      [
        { id: "gpu_fan", span: 1 },
        { id: "gpu_enc_dec", span: 1 },
        { id: "network", span: 1 },
        { id: "disk:C:", span: 1 },
        { id: "rtss_fps", span: 1 },
      ],
      snap,
      "en",
    );
    assert.equal(span1[0].valueText, "65%");
    assert.equal(span1[1].valueText, "42/12%");
    assert.equal(span1[2].valueText, "↓12 ↑1.8M");
    assert.equal(span1[3].valueText, "3% Act");
    assert.equal(span1[4].valueText, "142");

    const span2 = resolveRenderableCells(
      [
        { id: "gpu_fan", span: 2 },
        { id: "gpu_enc_dec", span: 2 },
        { id: "network", span: 2 },
        { id: "disk:C:", span: 2 },
        { id: "rtss_fps", span: 2 },
      ],
      snap,
      "en",
    );
    assert.equal(span2[0].valueText, "65% · 1420 RPM");
    assert.equal(span2[1].valueText, "Enc 42% / Dec 12%");
    assert.equal(span2[2].valueText, "↓ 12.4M/s ↑ 1.8M/s");
    assert.equal(span2[3].valueText, "3% · R 12M / W 4.0M");
    assert.equal(span2[4].valueText, "142 fps");

    const nullFpsSnap = makeSnapshot({ fpsText: null });
    const nullFps = resolveRenderableCells(
      [
        { id: "rtss_fps", span: 1 },
        { id: "rtss_fps", span: 2 },
      ],
      nullFpsSnap,
      "en",
    );
    assert.equal(nullFps[0].valueText, "--");
    assert.equal(nullFps[1].valueText, "-- fps");
  });

  it("test_absent_dynamic_metrics_omitted_from_card_but_kept_offline_in_checklist", () => {
    const snap = makeSnapshot({
      fans: [],
    });
    const items: LayoutItem[] = [
      { id: "disk:D:", span: 2 },
      { id: "fan:0", span: 1 },
      { id: "gpu_temp", span: 1 },
    ];
    const cells = resolveRenderableCells(items, snap, "en");
    assert.deepEqual(
      cells.map((c) => c.id),
      ["gpu_temp"],
    );

    const checklist = buildChecklistEntries(items, snap, "en");
    const dEntry = checklist.find((e) => e.id === "disk:D:");
    const fEntry = checklist.find((e) => e.id === "fan:0");
    const cEntry = checklist.find((e) => e.id === "disk:C:");
    assert.ok(dEntry?.offline, "disk:D: should be marked offline");
    assert.ok(fEntry?.offline, "fan:0 should be marked offline");
    assert.equal(cEntry?.offline, false, "disk:C: should be online");
  });

  it("test_unknown_metric_id_ignored_safely", () => {
    const cells = resolveRenderableCells(
      [{ id: "nonexistent", span: 1 }],
      makeSnapshot(),
      "en",
    );
    assert.deepEqual(cells, []);
  });

  it("test_reorder_layout_items_and_toggle_span", () => {
    const initial: LayoutItem[] = [
      { id: "gpu_temp", span: 1 },
      { id: "cpu_temp", span: 1 },
      { id: "network", span: 2 },
      { id: "ram", span: 1 },
    ];

    const movedUp = reorderLayoutItems(initial, 3, 0);
    assert.deepEqual(
      movedUp.map((i) => i.id),
      ["ram", "gpu_temp", "cpu_temp", "network"],
    );

    const movedDown = reorderLayoutItems(initial, 0, 2);
    assert.deepEqual(
      movedDown.map((i) => i.id),
      ["cpu_temp", "network", "gpu_temp", "ram"],
    );

    const toggledSpan = toggleItemSpan(initial, "gpu_temp");
    assert.equal(toggledSpan[0].span, 2);
    assert.equal(toggleItemSpan(toggledSpan, "gpu_temp")[0].span, 1);

    const removed = toggleMetricInPage(initial, "cpu_temp");
    assert.deepEqual(
      removed.map((i) => i.id),
      ["gpu_temp", "network", "ram"],
    );

    const added = toggleMetricInPage(removed, "disk:C:");
    assert.deepEqual(added[added.length - 1], { id: "disk:C:", span: 2 });
  });

  it("test_resolve_expanded_height_shrinks_for_compact_layouts", () => {
    assert.equal(resolveExpandedHeight(91, 204), 91);
    assert.equal(resolveExpandedHeight(320, 204), 280);
    assert.equal(resolveExpandedHeight(0, 204), 204);
  });

  it("test_custom_accent_classes_and_warning_overrides", () => {
    const coolSnap = makeSnapshot({
      gpuTempC: 50,
      cpuTempC: 50,
      gpuUsagePct: 40,
      cpuUsagePct: 40,
      vramUsedGb: 4,
      vramTotalGb: 16,
    });
    const normal = resolveRenderableCells(
      [
        { id: "gpu_temp", span: 1 },
        { id: "cpu_temp", span: 1 },
        { id: "total_power", span: 1 },
      ],
      coolSnap,
      "en",
    );
    assert.equal(normal[0].colorClass, "hm-accent-gpu");
    assert.equal(normal[1].colorClass, "hm-accent-cpu");
    assert.equal(normal[2].colorClass, "hm-accent-power");

    const hotSnap = makeSnapshot({
      gpuTempC: 76,
      cpuTempC: 67,
    });
    const warned = resolveRenderableCells(
      [
        { id: "gpu_temp", span: 1 },
        { id: "cpu_temp", span: 1 },
      ],
      hotSnap,
      "en",
    );
    assert.equal(warned[0].colorClass, "text-red-400");
    assert.equal(warned[1].colorClass, "text-amber-400");
  });

  it("test_ring_stroke_color_uses_css_var_and_preserves_warnings", () => {
    assert.equal(ringStrokeColor(40, 50, "cpu"), "var(--hm-accent-cpu)");
    assert.equal(ringStrokeColor(40, 50, "gpu"), "var(--hm-accent-gpu)");
    assert.equal(ringStrokeColor(80, 50, "gpu"), "#fbbf24");
    assert.equal(ringStrokeColor(40, 78, "cpu"), "#f87171");
  });
});

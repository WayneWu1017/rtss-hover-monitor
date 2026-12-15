import { describe, it } from "node:test";
import assert from "node:assert/strict";
import {
  SUPPORTED_LOCALES,
  getMessages,
  getMetricLabel,
} from "./i18n.ts";

const STATIC_METRIC_IDS = [
  "gpu_temp",
  "gpu_usage",
  "gpu_clock",
  "gpu_power",
  "vram",
  "gpu_mc",
  "gpu_fan",
  "gpu_enc_dec",
  "cpu_temp",
  "cpu_usage",
  "cpu_clock",
  "cpu_power",
  "rtss_fps",
  "total_power",
  "ram",
  "network",
  "uptime",
] as const;

describe("i18n", () => {
  it("test_supported_locales_complete_keys", () => {
    const ids = SUPPORTED_LOCALES.map((l) => l.id);
    assert.deepEqual(ids, ["en", "zh-TW"]);

    const en = getMessages("en");
    const zh = getMessages("zh-TW");

    assert.deepEqual(Object.keys(en).sort(), Object.keys(zh).sort());
    for (const [k, v] of Object.entries(en)) {
      if (typeof v === "string") {
        assert.ok(v.trim().length > 0, `en.${k} must be non-empty`);
      }
    }
    for (const [k, v] of Object.entries(zh)) {
      if (typeof v === "string") {
        assert.ok(v.trim().length > 0, `zh-TW.${k} must be non-empty`);
      }
    }

    assert.deepEqual(Object.keys(en.groups).sort(), Object.keys(zh.groups).sort());
    assert.deepEqual(Object.keys(en.metrics).sort(), Object.keys(zh.metrics).sort());
    assert.deepEqual(Object.keys(en.appearance).sort(), Object.keys(zh.appearance).sort());
    assert.deepEqual(
      Object.keys(en.appearance.presets).sort(),
      Object.keys(zh.appearance.presets).sort(),
    );
    for (const [k, v] of Object.entries(en.appearance)) {
      if (typeof v === "string") {
        assert.ok(v.trim().length > 0, `en.appearance.${k} must be non-empty`);
      }
    }
    for (const [k, v] of Object.entries(zh.appearance)) {
      if (typeof v === "string") {
        assert.ok(v.trim().length > 0, `zh-TW.appearance.${k} must be non-empty`);
      }
    }
    for (const [k, v] of Object.entries(en.appearance.presets)) {
      assert.ok(v.trim().length > 0, `en.appearance.presets.${k} must be non-empty`);
    }
    for (const [k, v] of Object.entries(zh.appearance.presets)) {
      assert.ok(v.trim().length > 0, `zh-TW.appearance.presets.${k} must be non-empty`);
    }

    for (const metricId of STATIC_METRIC_IDS) {
      assert.ok(en.metrics[metricId]?.card?.trim(), `en card missing ${metricId}`);
      assert.ok(en.metrics[metricId]?.settings?.trim(), `en settings missing ${metricId}`);
      assert.ok(zh.metrics[metricId]?.card?.trim(), `zh-TW card missing ${metricId}`);
      assert.ok(zh.metrics[metricId]?.settings?.trim(), `zh-TW settings missing ${metricId}`);
    }
  });

  it("test_writes_keys_match_between_locales_and_are_non_empty", () => {
    const en = getMessages("en").writes;
    const zh = getMessages("zh-TW").writes;
    assert.deepEqual(Object.keys(en).sort(), Object.keys(zh).sort());
    for (const [k, v] of Object.entries(en)) {
      assert.ok(v.trim().length > 0, `en.writes.${k} must be non-empty`);
    }
    for (const [k, v] of Object.entries(zh)) {
      assert.ok(v.trim().length > 0, `zh-TW.writes.${k} must be non-empty`);
    }
  });

  it("test_get_messages_falls_back_to_en", () => {
    assert.deepEqual(getMessages("fr"), getMessages("en"));
  });

  it("test_dynamic_metric_labels_en_and_zh_tw", () => {
    const zhDisk = getMetricLabel("zh-TW", "disk:E:", "settings");
    assert.ok(zhDisk.includes("E:"), `expected E: in "${zhDisk}"`);

    const enDiskFree = getMetricLabel("en", "disk_free:C:", "card");
    assert.equal(enDiskFree, "C: Free");

    const enFanFallback = getMetricLabel("en", "fan:0", "settings");
    assert.ok(enFanFallback.includes("1"), `expected 1-based fan index in "${enFanFallback}"`);
    assert.equal(getMetricLabel("en", "fan:0", "settings", "CPU Fan"), "CPU Fan");
  });
});

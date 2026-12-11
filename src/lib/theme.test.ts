import { describe, it } from "node:test";
import assert from "node:assert/strict";
import type { LayoutConfig } from "../types.ts";
import {
  DEFAULT_THEME,
  THEME_PRESETS,
  hexToRgbTuple,
  matchingPresetId,
  resetThemeConfig,
  sanitizeTheme,
  themeToCssVars,
} from "./theme.ts";

describe("theme", () => {
  it("test_hex_to_rgb_tuple_and_fallback", () => {
    assert.equal(hexToRgbTuple("#101520"), "16, 21, 32");
    assert.equal(hexToRgbTuple("#FFFFFF"), "255, 255, 255");
    assert.equal(hexToRgbTuple("  #0a1b2c  "), "10, 27, 44");
    assert.equal(hexToRgbTuple("bad"), "16, 21, 32");
    assert.equal(hexToRgbTuple("#123", "#ffffff"), "255, 255, 255");
  });

  it("test_sanitize_theme_clamps_and_merges_partials", () => {
    const clean = sanitizeTheme({
      bgOpacity: 5,
      sheenIntensity: -1,
      grainIntensity: Number.NaN,
      textHaloColor: "nope",
      accentGpu: " #6EE7B7 ",
    });
    assert.equal(clean.bgOpacity, 0.95);
    assert.equal(clean.sheenIntensity, 0);
    assert.equal(clean.grainIntensity, DEFAULT_THEME.grainIntensity);
    assert.equal(clean.textHaloColor, "#000000");
    assert.equal(clean.accentGpu, "#6ee7b7");
    assert.equal(clean.bgTint, DEFAULT_THEME.bgTint);
  });

  it("test_theme_to_css_vars_collapsed_vs_expanded", () => {
    const collapsed = themeToCssVars(DEFAULT_THEME, { isExpanded: false });
    assert.ok(collapsed.includes("--hm-bg-rgb: 16, 21, 32"));
    assert.ok(collapsed.includes("--hm-bg-mid-alpha: 0.56"));
    assert.ok(collapsed.includes("--hm-halo-rgb: 0, 0, 0"));
    assert.ok(collapsed.includes("--hm-accent-gpu: #6ee7b7"));
    assert.ok(collapsed.includes("--hm-accent-cpu: #67e8f9"));
    assert.ok(collapsed.includes("--hm-accent-power: #fbbf24"));

    const expanded = themeToCssVars(DEFAULT_THEME, { isExpanded: true });
    assert.ok(expanded.includes("--hm-bg-mid-alpha: 0.6"));
  });

  it("test_matching_preset_id", () => {
    assert.equal(THEME_PRESETS.length, 4);
    assert.equal(matchingPresetId(DEFAULT_THEME), "defaultSlate");
    assert.equal(
      matchingPresetId({ ...DEFAULT_THEME, bgOpacity: 0.7 }),
      null,
    );
  });

  it("test_reset_theme_config_preserves_layout_and_locale", () => {
    const cyber = THEME_PRESETS.find((p) => p.labelKey === "cyberViolet")!;
    const custom: LayoutConfig = {
      version: 1,
      locale: "zh-TW",
      page1: [{ id: "gpu_temp", span: 2 }],
      page2: [{ id: "network", span: 1 }],
      theme: { ...cyber.theme },
    };

    const reset = resetThemeConfig(custom);
    assert.equal(reset.locale, "zh-TW");
    assert.deepEqual(reset.page1, [{ id: "gpu_temp", span: 2 }]);
    assert.deepEqual(reset.page2, [{ id: "network", span: 1 }]);
    assert.deepEqual(reset.theme, DEFAULT_THEME);
    assert.deepEqual(custom.theme, cyber.theme);
  });
});

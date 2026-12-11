import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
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
      fontScale: 2.5,
    });
    assert.equal(clean.bgOpacity, 0.95);
    assert.equal(clean.sheenIntensity, 0);
    assert.equal(clean.grainIntensity, DEFAULT_THEME.grainIntensity);
    assert.equal(clean.textHaloColor, "#000000");
    assert.equal(clean.accentGpu, "#6ee7b7");
    assert.equal(clean.bgTint, DEFAULT_THEME.bgTint);
    assert.equal(clean.fontScale, 1.35);
    assert.equal(sanitizeTheme({ fontScale: 0.4 }).fontScale, 0.85);
  });

  it("test_theme_to_css_vars_collapsed_vs_expanded", () => {
    const collapsed = themeToCssVars(DEFAULT_THEME, { isExpanded: false });
    assert.ok(collapsed.includes("--hm-bg-rgb: 16, 21, 32"));
    assert.ok(collapsed.includes("--hm-bg-mid-alpha: 0.56"));
    assert.ok(collapsed.includes("--hm-halo-rgb: 0, 0, 0"));
    assert.ok(collapsed.includes("--hm-accent-gpu: #6ee7b7"));
    assert.ok(collapsed.includes("--hm-accent-cpu: #67e8f9"));
    assert.ok(collapsed.includes("--hm-accent-power: #fbbf24"));
    assert.ok(collapsed.includes("--hm-font-scale: 1"));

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

  it("test_light_frosted_preset_uses_dark_accessible_label_and_accents", () => {
    const light = THEME_PRESETS.find((p) => p.labelKey === "lightFrosted")!;
    assert.equal(light.theme.textPrimary, "#0f172a");
    assert.equal(light.theme.textLabel, "#475569");
    assert.equal(light.theme.accentGpu, "#059669");
    assert.equal(light.theme.accentCpu, "#0284c7");
    assert.equal(light.theme.accentPower, "#d97706");
  });

  it("test_create_debounced_saver_flushes_pending_save_before_close", async () => {
    const { createDebouncedSaver } = await import("./theme.ts");
    let saved: number[] = [];
    const saver = createDebouncedSaver<number>((v) => {
      saved.push(v);
    }, 60);

    saver.schedule(1);
    saver.schedule(2);
    assert.deepEqual(saved, []);
    await saver.flush();
    assert.deepEqual(saved, [2]);

    await new Promise((r) => setTimeout(r, 80));
    assert.deepEqual(saved, [2]);
  });

  it("test_overlay_and_preview_apply_glass_text_and_safe_scroll_alignment", () => {
    const appSvelte = readFileSync(new URL("../App.svelte", import.meta.url), "utf8");
    const settingsSvelte = readFileSync(new URL("../SettingsApp.svelte", import.meta.url), "utf8");

    assert.match(
      appSvelte,
      /class="[^"]*layer-panel[^"]*glass-text|class="[^"]*metric-grid-2col[^"]*glass-text/,
      "App.svelte metric grid or layer-panel must apply glass-text halo",
    );

    assert.match(
      settingsSvelte,
      /<!-- Collapsed Pill -->[\s\S]*?<div[^>]*glass-surface[^>]*glass-text/,
      "SettingsApp.svelte Collapsed Pill container must apply glass-text across TempRing too",
    );

    assert.doesNotMatch(
      settingsSvelte,
      /settings-scroll[^"]*justify-center|justify-center[^"]*settings-scroll/,
      "Scrollable preview stage must not use justify-center which clips top overflow",
    );

    assert.match(
      settingsSvelte,
      /closeSettings|flushThemeSave/,
      "SettingsApp.svelte must flush pending theme save before closing",
    );
  });
});

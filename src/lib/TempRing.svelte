<script lang="ts">
  import { clampPct, ringStrokeColor, tempClass } from "./formatters";

  let {
    pct,
    tempC,
    accent,
    size = 28,
  }: {
    pct: number | null;
    tempC: number | null;
    accent: "cpu" | "gpu";
    size?: number;
  } = $props();

  const R = 11;
  const CIRC = 2 * Math.PI * R;

  const clampedPct = $derived(clampPct(pct));
  const dashOffset = $derived(CIRC * (1 - clampedPct / 100));
  const stroke = $derived(ringStrokeColor(pct, tempC, accent));
  const track = $derived(
    `color-mix(in srgb, var(--hm-accent-${accent}) 22%, transparent)`
  );
  const tempColor = $derived(
    tempClass(tempC, accent === "cpu" ? "hm-accent-cpu" : "hm-accent-gpu")
  );
</script>

<div class="relative shrink-0" style="width: {size}px; height: {size}px;">
  <svg viewBox="0 0 28 28" width={size} height={size} class="block">
    <circle
      cx="14"
      cy="14"
      r={R}
      fill="none"
      stroke={track}
      stroke-width="2.8"
    />
    <circle
      cx="14"
      cy="14"
      r={R}
      fill="none"
      stroke={stroke}
      stroke-width="2.8"
      stroke-linecap="round"
      stroke-dasharray={CIRC}
      stroke-dashoffset={dashOffset}
      transform="rotate(-90 14 14)"
      style="transition: stroke-dashoffset 200ms ease-out, stroke 200ms ease-out;"
    />
  </svg>
  <span
    class="absolute inset-0 flex items-center justify-center font-bold tabular-nums leading-none {tempColor}"
    style="font-size: calc(9px * min(1.18, max(0.85, var(--hm-font-scale, 1))));"
  >
    {tempC === null || Number.isNaN(tempC) ? "--" : Math.round(tempC)}°
  </span>
</div>

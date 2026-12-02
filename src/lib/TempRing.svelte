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
    accent === "cpu" ? "rgba(103, 232, 249, 0.2)" : "rgba(110, 231, 183, 0.2)"
  );
  const tempColor = $derived(
    tempClass(tempC, accent === "cpu" ? "text-cyan-300" : "text-emerald-300")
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
    class="absolute inset-0 flex items-center justify-center text-[9px] font-bold tabular-nums leading-none {tempColor}"
  >
    {tempC === null || Number.isNaN(tempC) ? "--" : Math.round(tempC)}°
  </span>
</div>

<script lang="ts">
  type Point = { x: string; y: number | null };
  type Series = { label: string; color: string; points: Point[] };

  let { series, height = 280 }: { series: Series[]; height?: number } = $props();

  const width = 920;
  const pad = { left: 54, right: 18, top: 20, bottom: 34 };

  function geometry() {
    const pointCount = Math.max(...series.map((item) => item.points.length), 1);
    const values = series.flatMap((item) => item.points.map((point) => point.y)).filter((value): value is number => value !== null);
    const min = Math.floor(Math.min(...values, 0));
    const max = Math.ceil(Math.max(...values, 1));
    const span = Math.max(max - min, 1);
    const innerWidth = width - pad.left - pad.right;
    const innerHeight = height - pad.top - pad.bottom;
    const x = (index: number) => pad.left + (index / Math.max(pointCount - 1, 1)) * innerWidth;
    const y = (value: number) => pad.top + (1 - (value - min) / span) * innerHeight;
    return { pointCount, min, max, x, y, innerHeight };
  }

  function pathFor(points: Point[]) {
    const g = geometry();
    let path = '';
    let drawing = false;
    points.forEach((point, index) => {
      if (point.y === null) {
        drawing = false;
        return;
      }
      path += `${drawing ? 'L' : 'M'} ${g.x(index).toFixed(2)} ${g.y(point.y).toFixed(2)} `;
      drawing = true;
    });
    return path;
  }

  let g = $derived(geometry());
</script>

<div class="chart-wrap">
  <svg viewBox={`0 0 ${width} ${height}`} role="img" aria-label="Mortgage rates over time">
    {#each [0, 0.25, 0.5, 0.75, 1] as ratio}
      {@const value = g.max - (g.max - g.min) * ratio}
      {@const lineY = pad.top + ratio * g.innerHeight}
      <line x1={pad.left} x2={width - pad.right} y1={lineY} y2={lineY} class="grid" />
      <text x={pad.left - 10} y={lineY + 4} text-anchor="end" class="axis-label">{value.toFixed(1)}%</text>
    {/each}
    {#each series as item}
      <path d={pathFor(item.points)} fill="none" stroke={item.color} stroke-width="2.5" vector-effect="non-scaling-stroke" />
    {/each}
    {#if series[0]?.points.length}
      <text x={pad.left} y={height - 8} class="axis-label">{series[0].points[0].x}</text>
      <text x={width - pad.right} y={height - 8} text-anchor="end" class="axis-label">{series[0].points.at(-1)?.x}</text>
    {/if}
  </svg>
  <div class="legend">
    {#each series as item}
      <span><i style={`background:${item.color}`}></i>{item.label}</span>
    {/each}
  </div>
</div>

<style>
  .chart-wrap { width: 100%; }
  svg { display: block; width: 100%; height: auto; overflow: visible; }
  .grid { stroke: var(--border); stroke-width: 1; opacity: 0.75; }
  .axis-label { fill: var(--muted); font-size: 12px; }
  .legend { display: flex; gap: 1.25rem; justify-content: center; color: var(--muted); font-size: 0.8rem; margin-top: 0.5rem; }
  .legend span { display: inline-flex; align-items: center; gap: 0.4rem; }
  .legend i { width: 0.75rem; height: 0.2rem; border-radius: 99px; }
</style>

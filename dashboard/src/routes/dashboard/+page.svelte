<script lang="ts">
  import '../../app.css';
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import LineChart from '$lib/LineChart.svelte';
  import { FlightClient } from '$lib/flight-client';
  import { setQueryResult, type ViewConfig } from '$lib/stores.svelte';

  type Dataset = {
    id: string;
    label: string;
    records: number;
    bytes: number;
    files: number;
    coverageStart: string;
    coverageEnd: string;
    unit: string;
  };

  type Overview = {
    generatedAt: string;
    catalog: {
      snapshotId: number;
      totalRecords: number;
      datasets: Dataset[];
      qualityNotes: { severity: string; dataset: string; message: string }[];
    };
    fred: {
      source: string;
      series: Record<string, string>;
      frequency: string;
      observations: { month: string; mortgage30: number | null; mortgage15: number | null }[];
    };
  };

  type Analysis = {
    id: string;
    title: string;
    description: string;
    cost: string;
    sql: string;
    view: ViewConfig;
  };

  const analyses: Analysis[] = [
    {
      id: 'fannie-delinquency',
      title: 'Fannie latest delinquency mix',
      description: 'Current, 30-day, 60-day, and 90+ status for the December 2025 reporting snapshot.',
      cost: 'Large scan · measured ~85 seconds',
      sql: `SELECT
  CASE
    WHEN current_loan_delinquency_status = '00' THEN 'Current'
    WHEN current_loan_delinquency_status = '01' THEN '30 days'
    WHEN current_loan_delinquency_status = '02' THEN '60 days'
    WHEN current_loan_delinquency_status = 'XX' THEN 'Unavailable'
    ELSE '90+ days'
  END AS status_bucket,
  count(*) AS loan_months,
  round(sum(current_actual_upb) / 1000000000, 2) AS current_upb_billions
FROM ducklake.main.loans
WHERE monthly_reporting_period = '122025'
GROUP BY 1
ORDER BY 1`,
      view: { plugin: 'Y Bar', groupBy: ['status_bucket'], columns: ['loan_months', 'current_upb_billions'] },
    },
    {
      id: 'fannie-credit',
      title: 'Fannie origination credit profile',
      description: 'Credit-score distribution and average balance using age-zero loan observations to avoid monthly duplication.',
      cost: 'Large scan · measured ~30 seconds',
      sql: `SELECT
  CASE
    WHEN borrower_credit_score_at_origination IS NULL THEN 'Missing'
    WHEN borrower_credit_score_at_origination < 620 THEN '<620'
    WHEN borrower_credit_score_at_origination < 680 THEN '620–679'
    WHEN borrower_credit_score_at_origination < 740 THEN '680–739'
    WHEN borrower_credit_score_at_origination < 780 THEN '740–779'
    ELSE '780+'
  END AS score_band,
  count(*) AS age_zero_observations,
  round(avg(original_upb), 0) AS avg_original_upb,
  round(avg(original_ltv), 1) AS avg_original_ltv
FROM ducklake.main.loans
WHERE loan_age = 0
GROUP BY 1
ORDER BY 1`,
      view: { plugin: 'Y Bar', groupBy: ['score_band'], columns: ['age_zero_observations'] },
    },
    {
      id: 'ginnie-trend',
      title: 'Ginnie delinquency and prepayment trend',
      description: 'Monthly disclosure-record rates across the full April 2023–March 2026 history.',
      cost: 'Medium scan · measured ~4 seconds',
      sql: `SELECT
  substr(as_of_date, 1, 4) || '-' || substr(as_of_date, 5, 2) AS report_month,
  round(100.0 * sum(CASE WHEN months_delinquent > 0 THEN 1 ELSE 0 END) / count(*), 3) AS delinquent_pct,
  round(100.0 * sum(CASE WHEN months_prepaid > 0 THEN 1 ELSE 0 END) / count(*), 3) AS prepaid_pct,
  count(*) AS disclosure_records
FROM ducklake.main.ginnie_loans
GROUP BY as_of_date
ORDER BY as_of_date`,
      view: { plugin: 'Y Line', groupBy: ['report_month'], columns: ['delinquent_pct', 'prepaid_pct'] },
    },
    {
      id: 'fannie-events',
      title: 'Fannie terminal-event code mix',
      description: 'Counts zero-balance outcomes by the published Fannie event code; use the glossary before combining codes for modeling.',
      cost: 'Large scan · measured ~17 seconds',
      sql: `SELECT
  zero_balance_code AS event_code,
  count(*) AS event_records,
  round(sum(upb_at_removal) / 1000000000, 2) AS removed_upb_billions
FROM ducklake.main.loans
WHERE zero_balance_code IS NOT NULL
  AND zero_balance_code NOT IN ('', '00')
GROUP BY zero_balance_code
ORDER BY event_records DESC
LIMIT 25`,
      view: { plugin: 'Y Bar', groupBy: ['event_code'], columns: ['event_records'] },
    },
  ];

  let overview = $state<Overview | null>(null);
  let loadError = $state('');
  let rateWindow = $state<'5y' | '10y' | 'all'>('10y');
  let client = $state<FlightClient | null>(null);
  let runningId = $state('');
  let queryError = $state('');

  onMount(async () => {
    try {
      const response = await fetch('/data/mortgage-overview.json');
      if (!response.ok) throw new Error(`Dashboard snapshot returned HTTP ${response.status}`);
      overview = await response.json();
      client = new FlightClient('');
      await client.init();
    } catch (error: any) {
      loadError = error.message || String(error);
    }
  });

  function formatCompact(value: number) {
    return new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 2 }).format(value);
  }

  function formatBytes(value: number) {
    return `${(value / 1_000_000_000).toFixed(1)} GB`;
  }

  function rateObservations() {
    const rows = overview?.fred.observations || [];
    if (rateWindow === 'all' || rows.length === 0) return rows;
    const months = rateWindow === '5y' ? 60 : 120;
    return rows.slice(-months);
  }

  function chartSeries() {
    const rows = rateObservations();
    return [
      { label: '30-year fixed', color: '#38bdf8', points: rows.map((row) => ({ x: row.month, y: row.mortgage30 })) },
      { label: '15-year fixed', color: '#f59e0b', points: rows.map((row) => ({ x: row.month, y: row.mortgage15 })) },
    ];
  }

  async function runAnalysis(analysis: Analysis) {
    if (!client || runningId) return;
    runningId = analysis.id;
    queryError = '';
    try {
      const result = await client.query(analysis.sql);
      setQueryResult(result.table, analysis.sql, result.elapsedMs, analysis.view);
      await goto('/view');
    } catch (error: any) {
      queryError = error.message || String(error);
    } finally {
      runningId = '';
    }
  }
</script>

<svelte:head>
  <title>Mortgage Performance Overview</title>
</svelte:head>

<div class="dashboard-page">
  <header class="topbar">
    <div>
      <a href="/" class="home-link">← Home</a>
      <p class="eyebrow">Internal analytics · Michael</p>
      <h1>Mortgage Performance Overview</h1>
      <p class="subtitle">Agency coverage, credit performance, prepayment signals, and primary mortgage rates.</p>
    </div>
    {#if overview}
      <div class="snapshot">Catalog snapshot {overview.catalog.snapshotId.toLocaleString()}<br />Updated {new Date(overview.generatedAt).toLocaleDateString()}</div>
    {/if}
  </header>

  {#if loadError}
    <div class="error">{loadError}</div>
  {:else if !overview}
    <div class="loading">Loading dashboard snapshot…</div>
  {:else}
    <section class="kpis" aria-label="Dataset overview">
      <article class="kpi total">
        <span>Total observations</span>
        <strong>{formatCompact(overview.catalog.totalRecords)}</strong>
        <small>Across both agency tables</small>
      </article>
      {#each overview.catalog.datasets as dataset}
        <article class="kpi">
          <span>{dataset.label}</span>
          <strong>{formatCompact(dataset.records)}</strong>
          <small>{dataset.coverageStart} → {dataset.coverageEnd}</small>
        </article>
      {/each}
    </section>

    <section class="panel coverage-panel">
      <div class="section-heading">
        <div><p class="eyebrow">Catalog</p><h2>Coverage and storage</h2></div>
        <span>No raw scan</span>
      </div>
      <div class="coverage-grid">
        {#each overview.catalog.datasets as dataset}
          <article>
            <div class="agency-title"><strong>{dataset.label}</strong><span>{dataset.unit}</span></div>
            <dl>
              <div><dt>Records</dt><dd>{dataset.records.toLocaleString()}</dd></div>
              <div><dt>Parquet files</dt><dd>{dataset.files.toLocaleString()}</dd></div>
              <div><dt>Catalog bytes</dt><dd>{formatBytes(dataset.bytes)}</dd></div>
              <div><dt>Coverage</dt><dd>{dataset.coverageStart} – {dataset.coverageEnd}</dd></div>
            </dl>
          </article>
        {/each}
      </div>
      {#each overview.catalog.qualityNotes as note}
        <div class="quality-note"><strong>{note.dataset} quality check</strong><span>{note.message}</span></div>
      {/each}
    </section>

    <section class="panel rates-panel">
      <div class="section-heading rate-heading">
        <div>
          <p class="eyebrow">Refinance incentive</p>
          <h2>Primary mortgage rates</h2>
          <p>Monthly averages of Freddie Mac PMMS observations published through FRED.</p>
        </div>
        <div class="segmented" aria-label="Rate history window">
          <button class:active={rateWindow === '5y'} onclick={() => rateWindow = '5y'}>5Y</button>
          <button class:active={rateWindow === '10y'} onclick={() => rateWindow = '10y'}>10Y</button>
          <button class:active={rateWindow === 'all'} onclick={() => rateWindow = 'all'}>All</button>
        </div>
      </div>
      <LineChart series={chartSeries()} />
      <p class="method-note">Initial model feature: borrower note rate minus the term-matched market rate. Positive values represent refinance incentive. The 2022 PMMS methodology change should be modeled explicitly.</p>
    </section>

    <section class="analysis-section">
      <div class="section-heading">
        <div><p class="eyebrow">Curated analysis</p><h2>Run a focused portfolio view</h2></div>
        <span>One query at a time</span>
      </div>
      {#if queryError}<div class="error">{queryError}</div>{/if}
      <div class="analysis-grid">
        {#each analyses as analysis}
          <article class="analysis-card">
            <div>
              <h3>{analysis.title}</h3>
              <p>{analysis.description}</p>
            </div>
            <div class="analysis-footer">
              <span>{analysis.cost}</span>
              <button onclick={() => runAnalysis(analysis)} disabled={!!runningId}>
                {runningId === analysis.id ? 'Running…' : 'Run & visualize'}
              </button>
            </div>
          </article>
        {/each}
      </div>
    </section>
  {/if}
</div>

<style>
  .dashboard-page { max-width: 1180px; margin: 0 auto; padding: 2.5rem 2rem 5rem; }
  .topbar { display: flex; justify-content: space-between; gap: 2rem; align-items: flex-end; margin-bottom: 2rem; }
  .home-link { color: var(--muted); text-decoration: none; font-size: 0.85rem; display: inline-block; margin-bottom: 1.5rem; }
  .eyebrow { color: #38bdf8; text-transform: uppercase; letter-spacing: 0.14em; font-size: 0.68rem; font-weight: 700; margin-bottom: 0.45rem; }
  h1 { font-size: clamp(2rem, 4vw, 3.4rem); letter-spacing: -0.04em; line-height: 1; }
  .subtitle { color: var(--muted); max-width: 700px; margin-top: 0.85rem; line-height: 1.5; }
  .snapshot { color: var(--muted); font-size: 0.75rem; text-align: right; line-height: 1.6; white-space: nowrap; }
  .kpis { display: grid; grid-template-columns: repeat(3, 1fr); gap: 1rem; margin-bottom: 1rem; }
  .kpi { background: linear-gradient(145deg, rgba(22,33,62,.95), rgba(16,24,45,.95)); border: 1px solid var(--border); border-radius: 14px; padding: 1.25rem; }
  .kpi.total { border-color: rgba(56,189,248,.45); }
  .kpi span, .kpi small { display: block; color: var(--muted); font-size: 0.75rem; }
  .kpi strong { display: block; font-size: 2rem; letter-spacing: -0.04em; margin: 0.3rem 0; }
  .panel { background: rgba(22,33,62,.72); border: 1px solid var(--border); border-radius: 16px; padding: 1.5rem; margin-top: 1rem; }
  .section-heading { display: flex; align-items: flex-start; justify-content: space-between; gap: 1rem; margin-bottom: 1.25rem; }
  .section-heading h2 { color: var(--text); font-size: 1.2rem; margin: 0; }
  .section-heading > span { color: var(--muted); font-size: 0.72rem; }
  .coverage-grid { display: grid; grid-template-columns: repeat(2, 1fr); gap: 1rem; }
  .coverage-grid article { background: rgba(0,0,0,.14); border-radius: 10px; padding: 1rem; }
  .agency-title { display: flex; justify-content: space-between; gap: 1rem; margin-bottom: 1rem; }
  .agency-title span { color: var(--muted); font-size: 0.72rem; }
  dl { display: grid; grid-template-columns: repeat(2, 1fr); gap: 0.8rem 1rem; }
  dt { color: var(--muted); font-size: 0.68rem; text-transform: uppercase; letter-spacing: .08em; }
  dd { margin: .2rem 0 0; font-size: .9rem; }
  .quality-note { display: flex; gap: 1rem; margin-top: 1rem; padding: .8rem 1rem; border-left: 3px solid #f59e0b; background: rgba(245,158,11,.08); font-size: .78rem; }
  .quality-note span { color: var(--muted); }
  .rate-heading p:not(.eyebrow) { color: var(--muted); font-size: .8rem; margin-top: .35rem; }
  .segmented { display: flex; background: rgba(0,0,0,.22); padding: .2rem; border-radius: 8px; }
  .segmented button { background: none; color: var(--muted); border: 0; padding: .35rem .65rem; border-radius: 6px; cursor: pointer; }
  .segmented button.active { background: #26385f; color: var(--text); }
  .method-note { color: var(--muted); font-size: .75rem; line-height: 1.5; margin-top: 1rem; }
  .analysis-section { margin-top: 2.5rem; }
  .analysis-grid { display: grid; grid-template-columns: repeat(2, 1fr); gap: 1rem; }
  .analysis-card { min-height: 190px; display: flex; flex-direction: column; justify-content: space-between; gap: 1rem; background: var(--surface); border: 1px solid var(--border); border-radius: 14px; padding: 1.25rem; }
  .analysis-card h3 { font-size: 1rem; margin-bottom: .55rem; }
  .analysis-card p { color: var(--muted); font-size: .82rem; line-height: 1.55; }
  .analysis-footer { display: flex; justify-content: space-between; align-items: center; gap: 1rem; }
  .analysis-footer span { color: var(--muted); font-size: .67rem; }
  .analysis-footer button { border: 0; background: #e94560; color: white; border-radius: 7px; padding: .55rem .8rem; font-weight: 650; cursor: pointer; }
  .analysis-footer button:disabled { opacity: .45; cursor: wait; }
  .error { background: rgba(233,69,96,.1); color: var(--error); padding: 1rem; border-radius: 8px; border: 1px solid var(--error); margin-bottom: 1rem; }
  .loading { color: var(--muted); text-align: center; padding: 4rem; }
  @media (max-width: 760px) {
    .dashboard-page { padding: 1.5rem 1rem 3rem; }
    .topbar { align-items: flex-start; flex-direction: column; }
    .snapshot { text-align: left; }
    .kpis, .coverage-grid, .analysis-grid { grid-template-columns: 1fr; }
    .section-heading { flex-direction: column; }
    .quality-note, .analysis-footer { align-items: flex-start; flex-direction: column; }
  }
</style>

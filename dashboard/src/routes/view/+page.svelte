<script lang="ts">
  import { onMount } from 'svelte';
  import { browser } from '$app/environment';
  import { goto } from '$app/navigation';
  import { getQueryResult } from '$lib/stores.svelte';
  import { tableToIPC, tableFromArrays } from 'apache-arrow';
  import type { Table } from 'apache-arrow';

  // v3.8 Perspective — import WASM URLs via Vite's ?url
  import perspective, { init_server } from '@finos/perspective';
  import perspective_viewer, { init_client } from '@finos/perspective-viewer';
  import '@finos/perspective-viewer-datagrid';
  import '@finos/perspective-viewer-d3fc';
  import '@finos/perspective-viewer/dist/css/themes.css';

  import SERVER_WASM from '@finos/perspective/dist/wasm/perspective-server.wasm?url';
  import CLIENT_WASM from '@finos/perspective-viewer/dist/wasm/perspective-viewer.wasm?url';

  let loading = $state(true);
  let error = $state('');
  let info = $state({ sql: '', elapsedMs: 0, rowCount: 0 });
  let backHref = $state('/query');
  let backLabel = $state('Back to query editor');
  let initialized = false;

  onMount(async () => {
    if (!browser) return;

    const result = getQueryResult();
    if (!result) { goto('/'); return; }

    info = { sql: result.sql, elapsedMs: result.elapsedMs, rowCount: result.table.numRows };
    if (result.view) {
      backHref = '/dashboard';
      backLabel = 'Back to dashboard';
    }

    try {
      // Init Perspective WASM (once)
      if (!initialized) {
        await Promise.all([
          init_server(fetch(SERVER_WASM)),
          init_client(fetch(CLIENT_WASM)),
        ]);
        initialized = true;
      }

      // Convert Arrow to IPC buffer
      // DataFusion 54 outputs Utf8View columns — Perspective doesn't support those.
      // Convert to plain Arrow types first.
      const cleanTable = convertUtf8View(result.table);
      const ipcData = tableToIPC(cleanTable);
      const buffer = ipcData.buffer.slice(ipcData.byteOffset, ipcData.byteOffset + ipcData.byteLength);

      // Create Perspective worker + table
      const worker = await perspective.worker();
      const table = await worker.table(buffer);

      // Load into viewer
      const viewer = document.querySelector('#perspective-viewer') as any;
      if (!viewer) throw new Error('Viewer element not found');

      const columns = result.table.schema.fields.map((f: any) => f.name);
      await viewer.load(table);
      // Right-align numeric columns
      const numCols = new Set(['loans', 'avg_upb', 'total', 'cnt', 'count', 'number_of_borrowers',
        'original_upb', 'original_interest_rate', 'original_loan_term',
        'borrower_credit_score_at_origination', 'co_borrower_credit_score_at_origination']);
      const cfg: Record<string, any> = {};
      for (const col of columns) {
        if (numCols.has(col) || col.toLowerCase().includes('count') || col.toLowerCase().includes('upb')
          || col.toLowerCase().includes('score') || col.toLowerCase().includes('rate')
          || col.toLowerCase().includes('term') || col.toLowerCase().includes('loan')
          || col.toLowerCase().includes('borrower') || col.toLowerCase().includes('number')) {
          cfg[col] = { number_align: 'right', align: 'right' };
        }
      }

      await viewer.restore({
        plugin: result.view?.plugin || 'Datagrid',
        theme: 'Pro Dark',
        settings: true,
        columns: result.view?.columns || columns,
        group_by: result.view?.groupBy || [],
        columns_config: cfg,
      });
    } catch (e: any) {
      error = e.message || String(e);
    } finally {
      loading = false;
    }
  });

  /** Convert Utf8View columns to Utf8 — Perspective v3.8 doesn't support Utf8View */
  function convertUtf8View(table: Table): Table {
    const fields = table.schema.fields;
    const needsFix = fields.some((f) => f.type.toString() === 'Utf8View');
    if (!needsFix) return table;

    const columns: Record<string, any[]> = {};
    for (const field of fields) {
      const col = table.getChild(field.name);
      if (!col) continue;
      if (field.type.toString() === 'Utf8View') {
        const arr: string[] = [];
        for (let i = 0; i < table.numRows; i++) {
          arr.push(String(col.get(i) ?? ''));
        }
        columns[field.name] = arr;
      } else {
        columns[field.name] = col;
      }
    }
    return tableFromArrays(columns);
  }
</script>

<svelte:head>
  <title>Query Results — Agency Mortgage Data</title>
</svelte:head>

<div class="viewer-page">
  <header>
    <a href={backHref} class="back-link">← {backLabel}</a>
    <div class="meta">
      <span class="row-count">{info.rowCount.toLocaleString()} rows</span>
      <span class="elapsed">{info.elapsedMs}ms</span>
    </div>
  </header>

  {#if loading}
    <div class="loading">Loading Perspective...</div>
  {/if}
  {#if error}
    <div class="error">{error}</div>
  {/if}

  <div class="viewer-wrapper" class:hidden={loading}>
    <perspective-viewer
      id="perspective-viewer"
      style="height: calc(100vh - 60px); width: 100%;"
    ></perspective-viewer>
  </div>
</div>

<style>
  .viewer-page { display: flex; flex-direction: column; height: 100vh; background: var(--bg); }
  header { display: flex; justify-content: space-between; align-items: center; padding: 0.6rem 1.2rem; background: var(--surface); border-bottom: 1px solid var(--border); flex-shrink: 0; }
  .back-link { color: #94a3b8; text-decoration: none; font-size: 0.9rem; }
  .back-link:hover { text-decoration: underline; }
  .meta { display: flex; gap: 1rem; font-size: 0.8rem; color: var(--muted); }
  .row-count { color: var(--text); font-weight: 600; }
  .loading, .error { position: absolute; top: 50%; left: 50%; transform: translate(-50%, -50%); color: var(--muted); z-index: 10; font-size: 1rem; }
  .error { color: var(--error); }
  .viewer-wrapper { flex: 1; overflow: hidden; }
  .viewer-wrapper.hidden { visibility: hidden; }
  :global(perspective-viewer) {
    --pivot-background: var(--bg);
    --plugin--background: var(--bg);
  }
</style>

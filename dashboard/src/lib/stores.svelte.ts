import type { Table } from 'apache-arrow';

export type ViewConfig = {
  plugin?: string;
  groupBy?: string[];
  columns?: string[];
};

// In-memory store for passing Arrow query results between pages
let lastResult = $state<{
  table: Table;
  sql: string;
  elapsedMs: number;
  view?: ViewConfig;
} | null>(null);

export function setQueryResult(table: Table, sql: string, elapsedMs: number, view?: ViewConfig) {
  lastResult = { table, sql, elapsedMs, view };
}

export function getQueryResult() {
  return lastResult;
}

export function clearQueryResult() {
  lastResult = null;
}

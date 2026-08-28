#!/usr/bin/env python3
"""Build the small, static data snapshot used by the internal dashboard.

The catalog is opened read-only. Raw Parquet files are never scanned and no
agency download endpoints are called. FRED series are fetched as small CSVs
and aggregated from weekly observations to calendar-month averages.
"""

from __future__ import annotations

import argparse
import csv
import io
import json
import os
import sqlite3
import tempfile
import urllib.request
from collections import defaultdict
from datetime import datetime, timezone
from pathlib import Path


FRED_SERIES = {
    "mortgage30": "MORTGAGE30US",
    "mortgage15": "MORTGAGE15US",
}


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument("--catalog", default="flight-server/data/catalog.db")
    parser.add_argument(
        "--output",
        default="dashboard/static/data/mortgage-overview.json",
    )
    return parser.parse_args()


def table_column_stat(conn: sqlite3.Connection, table: str, column: str) -> tuple[str | None, str | None]:
    row = conn.execute(
        """
        SELECT stats.min_value, stats.max_value
        FROM ducklake_table_column_stats AS stats
        JOIN ducklake_table AS tbl USING (table_id)
        JOIN ducklake_column AS col
          ON col.table_id = stats.table_id AND col.column_id = stats.column_id
        WHERE tbl.table_name = ? AND col.column_name = ? AND col.end_snapshot IS NULL
        """,
        (table, column),
    ).fetchone()
    return row if row else (None, None)


def fannie_month(value: str | None) -> str | None:
    if not value or len(value) != 6:
        return None
    return f"{value[2:6]}-{value[0:2]}"


def ginnie_month(value: str | None) -> str | None:
    if not value or len(value) < 6:
        return None
    return f"{value[0:4]}-{value[4:6]}"


def catalog_snapshot(catalog: Path) -> dict:
    uri = f"file:{catalog.resolve()}?mode=ro"
    conn = sqlite3.connect(uri, uri=True)
    rows = conn.execute(
        """
        SELECT tbl.table_name,
               stats.record_count,
               stats.file_size_bytes,
               count(files.data_file_id)
        FROM ducklake_table AS tbl
        JOIN ducklake_table_stats AS stats USING (table_id)
        LEFT JOIN ducklake_data_file AS files
          ON files.table_id = tbl.table_id AND files.end_snapshot IS NULL
        WHERE tbl.end_snapshot IS NULL
        GROUP BY tbl.table_id, tbl.table_name, stats.record_count, stats.file_size_bytes
        ORDER BY tbl.table_id
        """
    ).fetchall()

    by_name = {
        name: {"records": records, "bytes": size_bytes, "files": files}
        for name, records, size_bytes, files in rows
    }
    fannie_min, fannie_max = table_column_stat(conn, "loans", "monthly_reporting_period")
    ginnie_min, ginnie_max = table_column_stat(conn, "ginnie_loans", "as_of_date")
    ginnie_orig_min, ginnie_orig_max = table_column_stat(conn, "ginnie_loans", "origination_date")
    snapshot_id = conn.execute("SELECT max(snapshot_id) FROM ducklake_snapshot").fetchone()[0]
    conn.close()

    datasets = [
        {
            "id": "fannie",
            "label": "Fannie Mae",
            **by_name["loans"],
            "coverageStart": fannie_month(fannie_min),
            "coverageEnd": fannie_month(fannie_max),
            "unit": "loan-month records",
        },
        {
            "id": "ginnie",
            "label": "Ginnie Mae",
            **by_name["ginnie_loans"],
            "coverageStart": ginnie_month(ginnie_min),
            "coverageEnd": ginnie_month(ginnie_max),
            "unit": "disclosure records",
        },
    ]

    quality_notes = []
    current_year = datetime.now(timezone.utc).year
    if ginnie_orig_max and int(ginnie_orig_max[:4]) > current_year + 1:
        quality_notes.append(
            {
                "severity": "warning",
                "dataset": "Ginnie Mae",
                "message": (
                    "Origination-date metadata contains future values "
                    f"({ginnie_orig_min} through {ginnie_orig_max}); filter or validate before modeling."
                ),
            }
        )

    return {
        "snapshotId": snapshot_id,
        "totalRecords": sum(item["records"] for item in datasets),
        "datasets": datasets,
        "qualityNotes": quality_notes,
    }


def fetch_fred_monthly(series_id: str) -> dict[str, float]:
    url = f"https://fred.stlouisfed.org/graph/fredgraph.csv?id={series_id}"
    request = urllib.request.Request(url, headers={"User-Agent": "agency-data-tools/1.0"})
    with urllib.request.urlopen(request, timeout=30) as response:
        body = response.read().decode("utf-8")

    values: dict[str, list[float]] = defaultdict(list)
    for row in csv.DictReader(io.StringIO(body)):
        value = row.get(series_id)
        if not value or value == ".":
            continue
        month = row["observation_date"][:7]
        if month >= "1999-01":
            values[month].append(float(value))
    return {month: round(sum(items) / len(items), 3) for month, items in values.items()}


def fred_snapshot() -> dict:
    series = {name: fetch_fred_monthly(series_id) for name, series_id in FRED_SERIES.items()}
    months = sorted(set().union(*(values.keys() for values in series.values())))
    return {
        "source": "Federal Reserve Bank of St. Louis (FRED); underlying PMMS data from Freddie Mac",
        "series": FRED_SERIES,
        "frequency": "Monthly average of weekly observations",
        "observations": [
            {
                "month": month,
                **{name: values.get(month) for name, values in series.items()},
            }
            for month in months
        ],
    }


def write_atomic(output: Path, payload: dict) -> None:
    output.parent.mkdir(parents=True, exist_ok=True)
    fd, temporary = tempfile.mkstemp(prefix=f".{output.name}.", dir=output.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            json.dump(payload, handle, indent=2)
            handle.write("\n")
        os.replace(temporary, output)
    except Exception:
        os.unlink(temporary)
        raise


def main() -> None:
    args = parse_args()
    payload = {
        "version": 1,
        "generatedAt": datetime.now(timezone.utc).isoformat(),
        "catalog": catalog_snapshot(Path(args.catalog)),
        "fred": fred_snapshot(),
    }
    write_atomic(Path(args.output), payload)
    print(f"Wrote {args.output}")


if __name__ == "__main__":
    main()

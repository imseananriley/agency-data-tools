<script lang="ts">
  import '../../app.css';
</script>

<svelte:head>
  <title>API Docs — Fannie Mae Flight SQL</title>
</svelte:head>

<div class="docs">
  <header>
    <a href="/" class="home-link">← Home</a>
    <h1>Flight SQL API Docs</h1>
  </header>

  <section>
    <h2>Endpoint</h2>
    <table>
      <tbody>
        <tr><th>Protocol</th><td>Apache Arrow Flight SQL (gRPC)</td></tr>
        <tr><th>Transport</th><td>gRPC-web (HTTP/1.1) via Node proxy on same origin</td></tr>
        <tr><th>Backend</th><td>Flight SQL :50051 (DataFusion 54 + DuckLake 0.5)</td></tr>
        <tr><th>Web auth</th><td>Authenticated, HTTP-only session cookie</td></tr>
        <tr><th>Native Flight auth</th><td><code>Authorization: Bearer &lt;FLIGHT_API_KEY&gt;</code></td></tr>
      </tbody>
    </table>
  </section>

  <section>
    <h2>Connection</h2>

    <h3>Browser (gRPC-web)</h3>
    <pre><code>import &#123; connect &#125; from '@sparrowflight/js';

const client = await connect(&#123;
  endpoint: '/',  // same origin — works locally and through Cloudflare Tunnel
&#125;);

const &#123; table &#125; = await client.query(
  "SELECT count(*) FROM ducklake.main.loans"
);</code></pre>

    <h3>gRPC / grpcurl</h3>
    <pre><code>grpcurl -plaintext \
  -H 'Authorization: Bearer YOUR_FLIGHT_API_KEY' \
  -d '&#123;"query":"SELECT count(*) FROM ducklake.main.loans"&#125;' \
  localhost:50051 \
  arrow.flight.protocol.FlightService/GetFlightInfo</code></pre>

    <h3>Python (ADBC)</h3>
    <pre><code>from flightsql import FlightSQLClient

client = FlightSQLClient(
    host='localhost',
    port=50051,
    insecure=True,
)
# Supply Authorization: Bearer YOUR_FLIGHT_API_KEY using the
# authentication/header option supported by your Flight SQL client.
info = client.execute("SELECT count(*) FROM ducklake.main.loans")
table = client.do_get(info.endpoints[0].ticket)
print(table.read_all())</code></pre>
  </section>

  <section>
    <h2>Schema</h2>
    <p>
      Fannie table: <code>ducklake.main.loans</code> — 113 columns, ~3.325B loan-month records.<br />
      Ginnie table: <code>ducklake.main.ginnie_loans</code> — 60 columns, ~420.5M disclosure records.
    </p>

    <h3>Key Columns</h3>
    <table>
      <thead>
        <tr><th>Column</th><th>Type</th><th>Description</th></tr>
      </thead>
      <tbody>
        <tr><td><code>loan_id</code></td><td>Utf8</td><td>Unique loan identifier</td></tr>
        <tr><td><code>property_state</code></td><td>Utf8</td><td>2-letter state abbreviation</td></tr>
        <tr><td><code>property_type</code></td><td>Utf8</td><td>CO, PU, SF, MH, CP</td></tr>
        <tr><td><code>original_upb</code></td><td>Float64</td><td>Original unpaid principal balance</td></tr>
        <tr><td><code>original_interest_rate</code></td><td>Float64</td><td>Original interest rate (%)</td></tr>
        <tr><td><code>original_loan_term</code></td><td>Float64</td><td>Original loan term (months)</td></tr>
        <tr><td><code>borrower_credit_score_at_origination</code></td><td>Int32</td><td>Primary borrower credit score</td></tr>
        <tr><td><code>co_borrower_credit_score_at_origination</code></td><td>Int32</td><td>Co-borrower credit score (nullable)</td></tr>
        <tr><td><code>first_time_home_buyer_indicator</code></td><td>Utf8</td><td>Y, N, 7, 9</td></tr>
        <tr><td><code>loan_purpose</code></td><td>Utf8</td><td>P, R, C</td></tr>
        <tr><td><code>origination_date</code></td><td>Utf8</td><td>Loan origination date (MMYYYY in the Fannie table)</td></tr>
        <tr><td><code>maturity_date</code></td><td>Utf8</td><td>Loan maturity date (MMYYYY in the Fannie table)</td></tr>
        <tr><td><code>number_of_borrowers</code></td><td>Float64</td><td>Number of borrowers</td></tr>
      </tbody>
    </table>

    <p class="note">
      Full 113-column schema: <a href="http://capitalmarkets.fanniemae.com/sites/capmrkt/files/2023-06/crt-file-layout-and-glossary.pdf">CRT File Layout and Glossary (PDF)</a>
    </p>
  </section>

  <section>
    <h2>Query Guard-Rails</h2>
    <table>
      <tbody>
        <tr><th>Rule</th><th>Details</th></tr>
        <tr><td><code>SELECT</code> only</td><td>INSERT, UPDATE, DELETE are blocked by the browser client</td></tr>
        <tr><td><code>GROUP BY</code> or <code>LIMIT</code> required</td><td>Prevent unbounded <code>SELECT *</code></td></tr>
        <tr><td>Aggregate exception</td><td>Queries with <code>COUNT</code>, <code>SUM</code>, <code>AVG</code>, <code>MIN</code>, <code>MAX</code> allowed without GROUP BY/LIMIT</td></tr>
        <tr><td><code>LIMIT</code> cap</td><td>Maximum 10,000 rows per query</td></tr>
      </tbody>
    </table>
    <p class="note">These SQL limits are browser safeguards. Native API keys should only be issued to trusted analysts because the Flight endpoint accepts broader SQL.</p>
  </section>

  <section>
    <h2>Dataset</h2>
    <table>
      <thead>
        <tr><th>Year</th><th style="text-align:right">Rows</th><th>Notes</th></tr>
      </thead>
      <tbody>
        <tr><td>Fannie 2000–2025</td><td style="text-align:right">3.325B</td><td>104 acquisition quarters</td></tr>
        <tr><td>Ginnie 2023–2026</td><td style="text-align:right">420.5M</td><td>12 disclosure quarters</td></tr>
        <tr class="total"><td><strong>Total</strong></td><td style="text-align:right"><strong>~3.75B</strong></td><td>Both agency tables</td></tr>
      </tbody>
    </table>
  </section>

  <footer>
    <a href="/query">Query Editor →</a>
    <span>·</span>
    <a href="https://arrow.apache.org/docs/format/FlightSql.html">Arrow Flight SQL Spec</a>
    <span>·</span>
    <a href="https://datafusion.apache.org">Apache DataFusion</a>
  </footer>
</div>

<style>
  .docs { max-width: 800px; margin: 0 auto; padding: 2rem; }
  header { margin-bottom: 2rem; }
  header h1 { font-size: 1.5rem; margin-top: 0.5rem; }
  .home-link { color: var(--muted); text-decoration: none; font-size: 0.9rem; }
  .home-link:hover { color: var(--text); }
  section { margin-bottom: 2.5rem; }
  h2 { font-size: 1.15rem; margin-bottom: 1rem; padding-bottom: 0.5rem; border-bottom: 1px solid var(--border); }
  h3 { font-size: 1rem; margin: 1.5rem 0 0.75rem; color: var(--muted); }
  p { color: var(--muted); font-size: 0.9rem; line-height: 1.6; margin-bottom: 0.75rem; }
  code { background: var(--surface); padding: 0.15em 0.4em; border-radius: 4px; font-size: 0.85em; color: var(--text); }
  pre { background: var(--surface); border: 1px solid var(--border); border-radius: 8px; padding: 1rem; overflow-x: auto; font-size: 0.85rem; line-height: 1.5; margin-bottom: 1rem; }
  pre code { background: none; padding: 0; }
  table { width: 100%; border-collapse: collapse; font-size: 0.9rem; margin-bottom: 1rem; }
  th, td { text-align: left; padding: 0.5rem 0.75rem; border-bottom: 1px solid var(--border); }
  th { color: var(--muted); font-weight: 600; font-size: 0.8rem; text-transform: uppercase; letter-spacing: 0.05em; }
  td { color: var(--text); }
  .total td { border-bottom: none; padding-top: 0.75rem; }
  .note { font-size: 0.8rem; margin-top: 0.5rem; }
  .note a { color: var(--primary); }
  footer { text-align: center; padding-top: 2rem; border-top: 1px solid var(--border); color: var(--muted); font-size: 0.8rem; }
  footer a { color: var(--muted); text-decoration: none; }
  footer a:hover { color: var(--text); }
</style>

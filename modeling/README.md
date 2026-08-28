# Rust mortgage modeling

This crate is the modeling boundary for the agency-data project. It trains two
cause-specific, one-month hazard models from one shared feature matrix:

- **Prepayment:** the next observation is coded as prepaid or matured.
- **Credit:** the next observation is a defined credit event.

Both models are trained entirely in Rust with Ferrolearn logistic regression,
Ferrolearn standardization, Ferrolearn metrics, and month-level expanding-window
`TimeSeriesSplit`. The dashboard remains a presentation client; Python is not
part of model fitting or scoring.

## Dependency policy

The requested Corvidae fork currently has no release tags. Its checked-in
manifests report version 0.5.0 while the README still advertises 0.3. The model
crate therefore pins commit `ad5058eb94c60f39ed76e276230a07c421b74742`
instead of tracking `main`. Review and deliberately update that revision when
adopting a newer Ferrolearn snapshot.

## Training data contract

Create a compact, sampled extract. Do not feed all 3.7 billion catalog rows to
the in-memory trainer. The CLI stops at 2,000,000 rows by default; change
`--max-rows` deliberately only after checking available memory.

| Column | Meaning |
|---|---|
| `agency` | `fannie` or `ginnie` |
| `report_month` | Observation month as `YYYY-MM` |
| `note_rate` | Borrower note rate, percent |
| `market_rate` | Term-matched Freddie Mac PMMS rate from FRED, percent |
| `original_ltv` | Original loan-to-value ratio |
| `dti` | Debt-to-income ratio |
| `credit_score` | Borrower credit score |
| `loan_age` | Months since origination |
| `current_upb` | Current unpaid principal balance |
| `delinquency_months` | Current delinquency status normalized to months |
| `prepaid_next_month` | Binary one-month-ahead prepayment label |
| `credit_event_next_month` | Binary one-month-ahead credit-event label |

The trainer derives `rate_incentive = note_rate - market_rate`, includes an
agency indicator, applies `ln(1 + current_upb)`, and rejects missing/non-finite
features. Imputation rules must therefore be explicit in the upstream extract.

Fannie dates arrive as `MMYYYY`; normalize them before export. Fannie zero
balance code `01` is the prepayment/maturity event. The initial credit-event set
is `02`, `03`, `09`, `15`, `16`, `97`, and `98`; keep `06` (repurchase) and `96`
(non-credit removal) separate until business treatment is confirmed. Labels
must come from the *next* monthly observation so no outcome field leaks into
the current feature row.

For Ginnie Mae, map the disclosure fields into this same contract only after
validating its liquidation/removal semantics. This allows one combined training
table while retaining `agency_is_ginnie` as a model feature.

## Run

```bash
cd modeling
cargo test
cargo run --release -- \
  --input /path/to/compact-training-extract.csv \
  --output artifacts/agency-hazards.json
```

Ferrolearn 0.5 currently links against system OpenBLAS. On Debian/Ubuntu, install
`libopenblas-dev`, `clang`, and `libclang-dev` for native builds. On macOS, the
equivalent Homebrew dependencies are `openblas`, `libomp`, and `llvm`.

The reproducible container path installs those libraries without changing the
host and verifies Ferrolearn at its stated Rust 1.88 minimum:

```bash
docker build --target test -f modeling/Dockerfile .
docker build -t agency-mortgage-model -f modeling/Dockerfile .

docker run --rm \
  -v /path/to/training:/input:ro \
  -v /path/to/artifacts:/output \
  agency-mortgage-model \
  --input /input/compact-training-extract.csv \
  --output /output/agency-hazards.json
```

The JSON artifact contains only feature names, scaler statistics, coefficients,
event rates, hyperparameters, and time-series validation metrics. It contains no
loan-level records or credentials and can be loaded by a Rust scoring endpoint.

## Modeling sequence

1. Validate outcome mappings independently for Fannie and Ginnie.
2. Produce a deterministic, bounded sample with one-month-ahead labels.
3. Train the paired baseline models and inspect temporal ROC AUC/log loss.
4. Add calibration and vintage/agency diagnostics before exposing scores.
5. Compare nonlinear Ferrolearn tree models only after the leakage-safe baseline
   and artifact contract are stable.

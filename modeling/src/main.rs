use std::{
    collections::BTreeMap,
    fs::File,
    io::BufWriter,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use clap::{Parser, ValueEnum};
use ferrolearn_core::{Fit, Transform, introspection::HasCoefficients};
use ferrolearn_linear::{LogisticRegression, logistic_regression::ClassWeight};
use ferrolearn_metrics::{log_loss, roc_auc_score};
use ferrolearn_model_sel::TimeSeriesSplit;
use ferrolearn_preprocess::StandardScaler;
use ndarray::{Array1, Array2, Axis};
use serde::{Deserialize, Serialize};

const FERROLEARN_REV: &str = "ad5058eb94c60f39ed76e276230a07c421b74742";
const FEATURE_NAMES: [&str; 10] = [
    "agency_is_ginnie",
    "rate_incentive",
    "note_rate",
    "market_rate",
    "original_ltv",
    "dti",
    "credit_score",
    "loan_age",
    "ln_current_upb",
    "delinquency_months",
];

#[derive(Debug, Parser)]
#[command(about = "Train integrated agency prepayment and credit models in Rust with Ferrolearn")]
struct Args {
    /// Compact, time-ordered training extract matching the documented CSV contract.
    #[arg(long)]
    input: PathBuf,

    /// JSON model artifact. This contains coefficients and scaling statistics,
    /// never raw loan records.
    #[arg(long)]
    output: PathBuf,

    #[arg(long, value_enum, default_value_t = Target::Both)]
    target: Target,

    /// Number of expanding-window, month-level validation folds.
    #[arg(long, default_value_t = 5)]
    folds: usize,

    /// Reject accidentally tiny extracts unless explicitly overridden.
    #[arg(long, default_value_t = 1_000)]
    min_rows: usize,

    /// Stop reading before an accidentally huge extract exhausts memory.
    #[arg(long, default_value_t = 2_000_000)]
    max_rows: usize,

    /// Inverse L2 regularization strength for Ferrolearn logistic regression.
    #[arg(long, default_value_t = 1.0)]
    c: f64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
enum Target {
    Both,
    Prepayment,
    Credit,
}

#[derive(Clone, Debug, Deserialize)]
struct TrainingRow {
    agency: String,
    report_month: String,
    note_rate: f64,
    market_rate: f64,
    original_ltv: f64,
    dti: f64,
    credit_score: f64,
    loan_age: f64,
    current_upb: f64,
    delinquency_months: f64,
    prepaid_next_month: usize,
    credit_event_next_month: usize,
}

impl TrainingRow {
    fn validate(&self, row_number: usize) -> Result<()> {
        ensure!(
            matches!(
                self.agency.to_ascii_lowercase().as_str(),
                "fannie" | "ginnie"
            ),
            "row {row_number}: agency must be fannie or ginnie"
        );
        ensure!(
            valid_month(&self.report_month),
            "row {row_number}: report_month must be YYYY-MM"
        );
        ensure!(
            self.prepaid_next_month <= 1 && self.credit_event_next_month <= 1,
            "row {row_number}: target columns must be binary"
        );
        ensure!(
            self.current_upb >= 0.0,
            "row {row_number}: current_upb cannot be negative"
        );
        ensure!(
            self.features().iter().all(|value| value.is_finite()),
            "row {row_number}: features must be finite; impute or filter missing values upstream"
        );
        Ok(())
    }

    fn features(&self) -> [f64; FEATURE_NAMES.len()] {
        [
            if self.agency.eq_ignore_ascii_case("ginnie") {
                1.0
            } else {
                0.0
            },
            self.note_rate - self.market_rate,
            self.note_rate,
            self.market_rate,
            self.original_ltv,
            self.dti,
            self.credit_score,
            self.loan_age,
            self.current_upb.ln_1p(),
            self.delinquency_months,
        ]
    }
}

#[derive(Debug, Serialize)]
struct ModelBundle {
    schema_version: u32,
    engine: &'static str,
    ferrolearn_git_rev: &'static str,
    feature_names: Vec<&'static str>,
    training_rows: usize,
    month_start: String,
    month_end: String,
    prepayment: Option<TargetArtifact>,
    credit: Option<TargetArtifact>,
}

#[derive(Debug, Serialize)]
struct TargetArtifact {
    target: &'static str,
    event_rate: f64,
    scaler_mean: Vec<f64>,
    scaler_scale: Vec<f64>,
    coefficients: Vec<f64>,
    intercept: f64,
    validation: ValidationSummary,
    hyperparameters: Hyperparameters,
}

impl TargetArtifact {
    #[allow(dead_code)]
    fn predict_probability(&self, features: &[f64]) -> Result<f64> {
        ensure!(
            features.len() == self.coefficients.len(),
            "feature count does not match artifact"
        );
        let score = features
            .iter()
            .zip(&self.scaler_mean)
            .zip(&self.scaler_scale)
            .zip(&self.coefficients)
            .fold(
                self.intercept,
                |acc, (((value, mean), scale), coefficient)| {
                    acc + ((value - mean) / scale) * coefficient
                },
            );
        Ok(if score >= 0.0 {
            1.0 / (1.0 + (-score).exp())
        } else {
            let exp = score.exp();
            exp / (1.0 + exp)
        })
    }
}

#[derive(Debug, Serialize)]
struct ValidationSummary {
    requested_folds: usize,
    evaluated_folds: usize,
    mean_roc_auc: f64,
    mean_log_loss: f64,
    folds: Vec<FoldMetric>,
}

#[derive(Debug, Serialize)]
struct FoldMetric {
    train_month_start: String,
    train_month_end: String,
    test_month_start: String,
    test_month_end: String,
    train_rows: usize,
    test_rows: usize,
    roc_auc: f64,
    log_loss: f64,
}

#[derive(Debug, Serialize)]
struct Hyperparameters {
    model: &'static str,
    c: f64,
    class_weight: &'static str,
    max_iter: usize,
    tolerance: f64,
}

fn main() -> Result<()> {
    let args = Args::parse();
    ensure!(args.folds >= 2, "--folds must be at least 2");
    ensure!(
        args.c.is_finite() && args.c > 0.0,
        "--c must be finite and positive"
    );
    ensure!(
        args.max_rows >= args.min_rows,
        "--max-rows must be greater than or equal to --min-rows"
    );

    let rows = read_rows(&args.input, args.max_rows)?;
    ensure!(
        rows.len() >= args.min_rows,
        "training extract has {} rows; expected at least {}",
        rows.len(),
        args.min_rows
    );

    let months = unique_months(&rows);
    ensure!(
        months.len() > args.folds,
        "training extract needs more than {} distinct months for time-series validation",
        args.folds
    );

    let prepayment = matches!(args.target, Target::Both | Target::Prepayment)
        .then(|| train_target(&rows, &months, "prepaid_next_month", args.folds, args.c))
        .transpose()?;
    let credit = matches!(args.target, Target::Both | Target::Credit)
        .then(|| {
            train_target(
                &rows,
                &months,
                "credit_event_next_month",
                args.folds,
                args.c,
            )
        })
        .transpose()?;

    let bundle = ModelBundle {
        schema_version: 1,
        engine: "ferrolearn-logistic-regression",
        ferrolearn_git_rev: FERROLEARN_REV,
        feature_names: FEATURE_NAMES.to_vec(),
        training_rows: rows.len(),
        month_start: months.first().context("no training months")?.clone(),
        month_end: months.last().context("no training months")?.clone(),
        prepayment,
        credit,
    };
    write_artifact(&args.output, &bundle)?;

    println!(
        "Wrote {} model artifact for {} rows ({} through {})",
        args.output.display(),
        bundle.training_rows,
        bundle.month_start,
        bundle.month_end
    );
    Ok(())
}

fn read_rows(path: &Path, max_rows: usize) -> Result<Vec<TrainingRow>> {
    let mut reader = csv::Reader::from_path(path)
        .with_context(|| format!("failed to open training extract {}", path.display()))?;
    let mut rows = Vec::new();
    for (index, record) in reader.deserialize::<TrainingRow>().enumerate() {
        ensure!(
            rows.len() < max_rows,
            "training extract exceeds the --max-rows safety limit of {max_rows}"
        );
        let row = record.with_context(|| format!("failed to parse CSV row {}", index + 2))?;
        row.validate(index + 2)?;
        rows.push(row);
    }
    ensure!(!rows.is_empty(), "training extract is empty");
    rows.sort_by(|a, b| a.report_month.cmp(&b.report_month));
    Ok(rows)
}

fn train_target(
    rows: &[TrainingRow],
    months: &[String],
    target: &'static str,
    folds: usize,
    c: f64,
) -> Result<TargetArtifact> {
    let labels = labels_for(rows, target)?;
    ensure_binary_classes(&labels, target, "full training extract")?;

    let month_positions: BTreeMap<&str, usize> = months
        .iter()
        .enumerate()
        .map(|(index, month)| (month.as_str(), index))
        .collect();
    let row_month_positions: Vec<usize> = rows
        .iter()
        .map(|row| month_positions[row.report_month.as_str()])
        .collect();
    let feature_matrix = feature_matrix(rows)?;
    let month_folds = TimeSeriesSplit::new(folds).split(months.len())?;
    let mut fold_metrics = Vec::new();

    for (train_months, test_months) in month_folds {
        let train_rows = rows_for_months(&row_month_positions, &train_months);
        let test_rows = rows_for_months(&row_month_positions, &test_months);
        let train_labels = labels.select(Axis(0), &train_rows);
        let test_labels = labels.select(Axis(0), &test_rows);

        // AUC and binary logistic fitting are undefined for single-class folds.
        // Rare credit events can cause this in small extracts; keep the fold
        // visible by omission and fail if no fold is evaluable.
        if !has_two_classes(&train_labels) || !has_two_classes(&test_labels) {
            continue;
        }

        let x_train = feature_matrix.select(Axis(0), &train_rows);
        let x_test = feature_matrix.select(Axis(0), &test_rows);
        let scaler = StandardScaler::<f64>::new().fit(&x_train, &())?;
        let x_train = scaler.transform(&x_train)?;
        let x_test = scaler.transform(&x_test)?;
        let fitted = estimator(c).fit(&x_train, &train_labels)?;
        let probabilities = fitted.predict_proba(&x_test)?;
        ensure!(
            probabilities.ncols() == 2,
            "{target}: expected binary probabilities"
        );
        let positive_probability = probabilities.column(1).to_owned();

        fold_metrics.push(FoldMetric {
            train_month_start: months[*train_months.first().context("empty train fold")?].clone(),
            train_month_end: months[*train_months.last().context("empty train fold")?].clone(),
            test_month_start: months[*test_months.first().context("empty test fold")?].clone(),
            test_month_end: months[*test_months.last().context("empty test fold")?].clone(),
            train_rows: train_rows.len(),
            test_rows: test_rows.len(),
            roc_auc: roc_auc_score(&test_labels, &positive_probability)?,
            log_loss: log_loss(&test_labels, &probabilities)?,
        });
    }

    ensure!(
        !fold_metrics.is_empty(),
        "{target}: no time-series fold contained both positive and negative examples; use a larger extract"
    );
    let mean_roc_auc =
        fold_metrics.iter().map(|fold| fold.roc_auc).sum::<f64>() / fold_metrics.len() as f64;
    let mean_log_loss =
        fold_metrics.iter().map(|fold| fold.log_loss).sum::<f64>() / fold_metrics.len() as f64;

    let scaler = StandardScaler::<f64>::new().fit(&feature_matrix, &())?;
    let scaled = scaler.transform(&feature_matrix)?;
    let fitted = estimator(c).fit(&scaled, &labels)?;

    Ok(TargetArtifact {
        target,
        event_rate: labels.iter().sum::<usize>() as f64 / labels.len() as f64,
        scaler_mean: scaler.mean().to_vec(),
        scaler_scale: scaler.scale().to_vec(),
        coefficients: fitted.coefficients().to_vec(),
        intercept: fitted.intercept(),
        validation: ValidationSummary {
            requested_folds: folds,
            evaluated_folds: fold_metrics.len(),
            mean_roc_auc,
            mean_log_loss,
            folds: fold_metrics,
        },
        hyperparameters: Hyperparameters {
            model: "Ferrolearn LogisticRegression<f64>",
            c,
            class_weight: "balanced",
            max_iter: 2_000,
            tolerance: 1e-6,
        },
    })
}

fn estimator(c: f64) -> LogisticRegression<f64> {
    LogisticRegression::new()
        .with_c(c)
        .with_max_iter(2_000)
        .with_tol(1e-6)
        .with_class_weight(ClassWeight::Balanced)
}

fn feature_matrix(rows: &[TrainingRow]) -> Result<Array2<f64>> {
    let values: Vec<f64> = rows.iter().flat_map(TrainingRow::features).collect();
    Array2::from_shape_vec((rows.len(), FEATURE_NAMES.len()), values)
        .context("failed to construct feature matrix")
}

fn labels_for(rows: &[TrainingRow], target: &str) -> Result<Array1<usize>> {
    let values = match target {
        "prepaid_next_month" => rows.iter().map(|row| row.prepaid_next_month).collect(),
        "credit_event_next_month" => rows.iter().map(|row| row.credit_event_next_month).collect(),
        _ => bail!("unsupported target {target}"),
    };
    Ok(Array1::from_vec(values))
}

fn rows_for_months(row_months: &[usize], months: &[usize]) -> Vec<usize> {
    let start = *months
        .first()
        .expect("Ferrolearn emitted an empty month fold");
    let end = *months
        .last()
        .expect("Ferrolearn emitted an empty month fold");
    row_months
        .iter()
        .enumerate()
        .filter_map(|(row, month)| (start <= *month && *month <= end).then_some(row))
        .collect()
}

fn unique_months(rows: &[TrainingRow]) -> Vec<String> {
    let mut months: Vec<String> = rows.iter().map(|row| row.report_month.clone()).collect();
    months.sort();
    months.dedup();
    months
}

fn ensure_binary_classes(labels: &Array1<usize>, target: &str, context: &str) -> Result<()> {
    ensure!(
        labels.iter().all(|label| *label <= 1),
        "{target}: labels must be 0 or 1"
    );
    ensure!(
        has_two_classes(labels),
        "{target}: {context} must contain both classes"
    );
    Ok(())
}

fn has_two_classes(labels: &Array1<usize>) -> bool {
    labels.iter().any(|label| *label == 0) && labels.iter().any(|label| *label == 1)
}

fn valid_month(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 7
        || bytes[4] != b'-'
        || !bytes
            .iter()
            .enumerate()
            .all(|(i, b)| i == 4 || b.is_ascii_digit())
    {
        return false;
    }
    matches!(value[5..].parse::<u8>(), Ok(1..=12))
}

fn write_artifact(path: &Path, bundle: &ModelBundle) -> Result<()> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create {}", parent.display()))?;
    }
    let temporary = path.with_extension("json.tmp");
    let file = File::create(&temporary)
        .with_context(|| format!("failed to create {}", temporary.display()))?;
    let mut writer = BufWriter::new(file);
    serde_json::to_writer_pretty(&mut writer, bundle)?;
    let file = writer
        .into_inner()
        .context("failed to flush model artifact")?;
    file.sync_all()?;
    std::fs::rename(&temporary, path).with_context(|| {
        format!(
            "failed to move {} to {}",
            temporary.display(),
            path.display()
        )
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(month: usize, index: usize) -> TrainingRow {
        let rate = 3.0 + month as f64 * 0.08;
        let market = 3.4 + month as f64 * 0.04;
        TrainingRow {
            agency: if index % 3 == 0 { "ginnie" } else { "fannie" }.into(),
            report_month: format!("2025-{month:02}"),
            note_rate: rate + (index % 5) as f64 * 0.2,
            market_rate: market,
            original_ltv: 65.0 + (index % 25) as f64,
            dti: 25.0 + (index % 20) as f64,
            credit_score: 620.0 + (index % 150) as f64,
            loan_age: (month * 3 + index % 6) as f64,
            current_upb: 90_000.0 + (index * 7_500) as f64,
            delinquency_months: (index % 4 == 0) as usize as f64,
            prepaid_next_month: usize::from((index + month) % 7 == 0),
            credit_event_next_month: usize::from((index * 3 + month) % 11 == 0),
        }
    }

    #[test]
    fn trains_dual_hazard_artifact_with_month_level_splits() {
        let mut rows: Vec<TrainingRow> = (1..=12)
            .flat_map(|month| (0..24).map(move |index| row(month, index)))
            .collect();
        rows.sort_by(|a, b| a.report_month.cmp(&b.report_month));
        let months = unique_months(&rows);

        let prepay = train_target(&rows, &months, "prepaid_next_month", 3, 1.0).unwrap();
        let credit = train_target(&rows, &months, "credit_event_next_month", 3, 1.0).unwrap();

        assert_eq!(prepay.coefficients.len(), FEATURE_NAMES.len());
        assert_eq!(credit.coefficients.len(), FEATURE_NAMES.len());
        assert!(prepay.validation.evaluated_folds > 0);
        assert!(credit.validation.evaluated_folds > 0);
        let probability = prepay.predict_probability(&rows[0].features()).unwrap();
        assert!((0.0..=1.0).contains(&probability));
    }

    #[test]
    fn validates_month_format() {
        assert!(valid_month("2026-08"));
        assert!(!valid_month("082026"));
        assert!(!valid_month("2026-13"));
    }
}

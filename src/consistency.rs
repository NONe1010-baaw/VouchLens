//! Verdict stability analysis across repeated runs on identical evidence.

use crate::models::{CheckpointVerdict, TestRun};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckpointConsistency {
    pub index: usize,
    pub name: String,
    pub distribution: BTreeMap<String, usize>,
    /// Share of runs that produced the most frequent verdict (1.0 = fully stable).
    pub agreement: f64,
    pub entropy_bits: f64,
    pub unstable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsistencyReport {
    pub repeats: usize,
    pub run_ids: Vec<String>,
    pub overall_distribution: BTreeMap<String, usize>,
    pub overall_agreement: f64,
    pub overall_entropy_bits: f64,
    pub mean_checkpoint_agreement: f64,
    pub min_checkpoint_agreement: f64,
    pub max_checkpoint_entropy_bits: f64,
    pub unstable_checkpoints: Vec<usize>,
    pub per_checkpoint: Vec<CheckpointConsistency>,
}

fn distribution(labels: &[&str]) -> BTreeMap<String, usize> {
    let mut map = BTreeMap::new();
    for label in labels {
        *map.entry((*label).to_string()).or_insert(0) += 1;
    }
    map
}

fn stats_from_distribution(dist: &BTreeMap<String, usize>, total: usize) -> (f64, f64) {
    if total == 0 { return (0.0, 0.0); }
    let max_count = dist.values().copied().max().unwrap_or(0);
    let agreement = max_count as f64 / total as f64;
    let entropy: f64 = dist.values().map(|&count| {
        let p = count as f64 / total as f64;
        if p > 0.0 { -p * p.log2() } else { 0.0 }
    }).sum();
    (agreement, entropy)
}

pub fn analyze(runs: &[TestRun]) -> ConsistencyReport {
    let repeats = runs.len();
    let mut overall_labels: Vec<&str> = runs.iter().map(|r| r.overall.as_str()).collect();
    let overall_distribution = distribution(&overall_labels);
    let (overall_agreement, overall_entropy_bits) = stats_from_distribution(&overall_distribution, repeats);
    overall_labels.clear();

    let max_checkpoints = runs.iter().map(|r| r.checkpoints.len()).max().unwrap_or(0);
    let mut per_checkpoint = Vec::new();
    for idx in 0..max_checkpoints {
        let mut labels: Vec<&str> = Vec::new();
        let mut name = String::new();
        for r in runs {
            match r.checkpoints.get(idx) as Option<&CheckpointVerdict> {
                Some(cp) => {
                    if name.is_empty() { name = cp.name.clone(); }
                    labels.push(cp.verdict.as_str());
                }
                None => labels.push("missing"),
            }
        }
        let dist = distribution(&labels);
        let (agreement, entropy) = stats_from_distribution(&dist, repeats);
        let unstable = agreement < 1.0 || dist.contains_key("missing");
        per_checkpoint.push(CheckpointConsistency {
            index: idx,
            name,
            distribution: dist,
            agreement,
            entropy_bits: entropy,
            unstable,
        });
    }
    let mean_checkpoint_agreement = if per_checkpoint.is_empty() {
        0.0
    } else {
        per_checkpoint.iter().map(|c| c.agreement).sum::<f64>() / per_checkpoint.len() as f64
    };
    let min_checkpoint_agreement = per_checkpoint.iter().map(|c| c.agreement)
        .fold(f64::INFINITY, f64::min);
    let min_checkpoint_agreement = if min_checkpoint_agreement.is_finite() { min_checkpoint_agreement } else { 0.0 };
    let max_checkpoint_entropy_bits = per_checkpoint.iter().map(|c| c.entropy_bits)
        .fold(0.0f64, f64::max);
    let unstable_checkpoints = per_checkpoint.iter().filter(|c| c.unstable).map(|c| c.index).collect();
    ConsistencyReport {
        repeats,
        run_ids: runs.iter().map(|r| r.id.clone()).collect(),
        overall_distribution,
        overall_agreement,
        overall_entropy_bits,
        mean_checkpoint_agreement,
        min_checkpoint_agreement,
        max_checkpoint_entropy_bits,
        unstable_checkpoints,
        per_checkpoint,
    }
}

#[cfg(test)]
mod tests {
    use crate::models::Verdict;
    use super::*;

    fn run(id: &str, overall: Verdict, cps: Vec<Verdict>) -> TestRun {
        TestRun {
            id: id.into(), overall,
            checkpoints: cps.into_iter().map(|v| CheckpointVerdict { name: "same".into(), verdict: v, ..Default::default() }).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn stable_repeats_have_full_agreement_zero_entropy() {
        let runs = vec![
            run("1", Verdict::Pass, vec![Verdict::Pass, Verdict::Fail]),
            run("2", Verdict::Pass, vec![Verdict::Pass, Verdict::Fail]),
        ];
        let r = analyze(&runs);
        assert_eq!(r.repeats, 2);
        assert_eq!(r.overall_agreement, 1.0);
        assert_eq!(r.overall_entropy_bits, 0.0);
        assert_eq!(r.mean_checkpoint_agreement, 1.0);
        assert!(r.unstable_checkpoints.is_empty());
    }

    #[test]
    fn unstable_repeats_report_agreement_and_entropy() {
        let runs = vec![
            run("1", Verdict::Pass, vec![Verdict::Pass]),
            run("2", Verdict::Pass, vec![Verdict::Pass]),
            run("3", Verdict::Uncertain, vec![Verdict::Uncertain]),
        ];
        let r = analyze(&runs);
        assert!((r.overall_agreement - 2.0 / 3.0).abs() < 1e-9);
        assert!(r.overall_entropy_bits > 0.0);
        assert_eq!(r.unstable_checkpoints, vec![0]);
        assert_eq!(r.per_checkpoint[0].distribution["pass"], 2);
        assert_eq!(r.per_checkpoint[0].distribution["uncertain"], 1);
    }

    #[test]
    fn missing_checkpoints_are_counted_as_unstable() {
        let runs = vec![
            run("1", Verdict::Pass, vec![Verdict::Pass, Verdict::Pass]),
            run("2", Verdict::Pass, vec![Verdict::Pass]),
        ];
        let r = analyze(&runs);
        assert_eq!(r.per_checkpoint.len(), 2);
        assert_eq!(r.per_checkpoint[1].distribution["missing"], 1);
        assert_eq!(r.unstable_checkpoints, vec![1]);
    }
}
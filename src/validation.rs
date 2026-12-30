//! Multi-model cross-validation policies and verdict aggregation.
//!
//! Policies are synchronous and run models sequentially by default so a single
//! local llama-server stays within the machine's memory budget.

use crate::models::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ValidationMode {
    Off,
    RequireAll,
    EscalateOnDisagreement,
}
impl Default for ValidationMode {
    fn default() -> Self { Self::Off }
}
impl ValidationMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::RequireAll => "require_all",
            Self::EscalateOnDisagreement => "escalate_on_disagreement",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "false" => Some(Self::Off),
            "require_all" | "all" | "both" | "unanimous" => Some(Self::RequireAll),
            "escalate_on_disagreement" | "escalate" | "tiebreak" => Some(Self::EscalateOnDisagreement),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ValidationPolicy {
    pub mode: ValidationMode,
    /// Models that vote first. Empty = use the request's primary model.
    pub models: Vec<String>,
    /// Model used to break disagreements in `escalate_on_disagreement` mode.
    #[serde(rename = "escalationModel")]
    pub escalation_model: Option<String>,
}
impl Default for ValidationPolicy {
    fn default() -> Self {
        Self { mode: ValidationMode::Off, models: Vec::new(), escalation_model: None }
    }
}
impl ValidationPolicy {
    pub fn is_active(&self) -> bool { self.mode != ValidationMode::Off && self.vote_models("").len() >= 1 }

    pub fn vote_models(&self, fallback: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let source: Vec<String> = if self.models.is_empty() {
            if fallback.is_empty() { Vec::new() } else { vec![fallback.to_string()] }
        } else { self.models.clone() };
        for m in source {
            let m = m.trim().to_string();
            if !m.is_empty() && !out.contains(&m) { out.push(m); }
        }
        out
    }

    /// Parse a JSON object (from CLI/MCP) into a policy, validating option names.
    pub fn from_json(v: &serde_json::Value) -> Result<Option<Self>, String> {
        if v.is_null() { return Ok(None); }
        let mode_s = v.get("mode").and_then(|x| x.as_str()).unwrap_or("off");
        let Some(mode) = ValidationMode::parse(mode_s) else {
            return Err(format!("未知交叉验证模式：{}（可选 off / require_all / escalate_on_disagreement）", mode_s));
        };
        if mode == ValidationMode::Off { return Ok(None); }
        let models: Vec<String> = v.get("models").and_then(|x| x.as_array())
            .map(|a| a.iter().filter_map(|m| m.as_str().map(|s| s.trim().to_string())).filter(|s| !s.is_empty()).collect())
            .unwrap_or_default();
        let escalation_model = v.get("escalationModel").and_then(|x| x.as_str())
            .or_else(|| v.get("escalation_model").and_then(|x| x.as_str()))
            .map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        if mode == ValidationMode::EscalateOnDisagreement && escalation_model.is_none() {
            return Err("escalate_on_disagreement 需要 escalationModel".into());
        }
        Ok(Some(Self { mode, models, escalation_model }))
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "mode": self.mode.as_str(),
            "models": self.models,
            "escalationModel": self.escalation_model,
        })
    }
}

/// Aggregate a single checkpoint for require_all: all pass -> pass,
/// any fail -> fail, otherwise uncertain (disagreement is never hidden).
pub fn require_all_verdict(verdicts: &[Verdict]) -> Verdict {
    if verdicts.is_empty() { return Verdict::Uncertain; }
    if verdicts.iter().all(|v| *v == Verdict::Pass) { return Verdict::Pass; }
    if verdicts.iter().any(|v| *v == Verdict::Fail) { return Verdict::Fail; }
    Verdict::Uncertain
}

pub fn all_agree(verdicts: &[Verdict]) -> bool {
    match verdicts.first() {
        None => false,
        Some(first) => verdicts.iter().all(|v| v == first),
    }
}

pub fn count_verdicts(run: &TestRun) -> (usize, usize, usize) {
    let mut p = 0; let mut f = 0; let mut u = 0;
    for c in &run.checkpoints {
        match c.verdict {
            Verdict::Pass => p += 1,
            Verdict::Fail => f += 1,
            Verdict::Uncertain => u += 1,
        }
    }
    (p, f, u)
}

pub fn summarize_runs(policy: &ValidationPolicy, runs: &[TestRun], agreement: bool, escalated: bool) -> CrossValidationSummary {
    CrossValidationSummary {
        mode: policy.mode.as_str().to_string(),
        models: runs.iter().map(|r| r.model_id.clone()).collect(),
        agreement,
        escalated,
        escalation_model: if escalated { policy.escalation_model.clone() } else { None },
        runs: runs.iter().map(|r| {
            let (passed, failed, uncertain) = count_verdicts(r);
            ValidationRunSummary {
                model_id: r.model_id.clone(),
                model_name: r.model_name.clone(),
                run_id: r.id.clone(),
                verdict: r.overall,
                passed, failed, uncertain, total: r.checkpoints.len(),
                report_path: r.report_path.clone(),
            }
        }).collect(),
    }
}

/// Merge checkpoint verdicts from multiple runs for `require_all`.
/// If runs have different checkpoint counts, missing checkpoints become uncertain.
pub fn merge_require_all(runs: &[TestRun]) -> (Verdict, Vec<CheckpointVerdict>) {
    let max_len = runs.iter().map(|r| r.checkpoints.len()).max().unwrap_or(0);
    let mut merged: Vec<CheckpointVerdict> = Vec::new();
    for idx in 0..max_len {
        let present: Vec<(&TestRun, &CheckpointVerdict)> = runs.iter()
            .filter_map(|r| r.checkpoints.get(idx).map(|c| (r, c)))
            .collect();
        let name = present.first().map(|(_, c)| c.name.clone()).unwrap_or_else(|| format!("检查点 {}", idx + 1));
        let verdicts: Vec<Verdict> = if present.len() < runs.len() {
            present.iter().map(|(_, c)| c.verdict).chain(std::iter::repeat(Verdict::Uncertain)).take(runs.len()).collect()
        } else {
            present.iter().map(|(_, c)| c.verdict).collect()
        };
        let verdict = require_all_verdict(&verdicts);
        let mut reason_parts = Vec::new();
        let mut evidence: Vec<String> = Vec::new();
        let mut conf: Option<f64> = None;
        let mut all_calibrated = !present.is_empty();
        let mut max_attempts = 1i64;
        for (r, c) in &present {
            reason_parts.push(format!("[{}] {}", r.model_name, c.reason));
            for e in &c.evidence {
                if !evidence.contains(e) { evidence.push(e.clone()); }
            }
            if let Some(x) = c.confidence {
                conf = Some(match conf { Some(prev) => prev.min(x), None => x });
            }
            all_calibrated &= c.confidence_calibrated;
            max_attempts = max_attempts.max(c.attempts);
        }
        if present.len() < runs.len() {
            reason_parts.push("[missing] 某个模型未返回该检查点，按存疑处理".into());
        }
        merged.push(CheckpointVerdict {
            id: gen_id(),
            name,
            verdict,
            reason: if reason_parts.is_empty() { "（无模型结果）".into() } else { reason_parts.join("；") },
            evidence,
            confidence: conf,
            attempts: max_attempts,
            raw: None,
            raw_confidence: None,
            confidence_calibrated: all_calibrated && conf.is_some(),
        });
    }
    let overall = overall(&merged.iter().map(|c| c.verdict).collect::<Vec<_>>());
    (overall, merged)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cp(v: Verdict) -> CheckpointVerdict {
        CheckpointVerdict { name: "x".into(), verdict: v, confidence: Some(0.8), ..Default::default() }
    }
    fn run(id: &str, overall: Verdict, cps: Vec<Verdict>) -> TestRun {
        TestRun {
            id: id.into(), model_id: id.into(), model_name: id.into(), overall,
            checkpoints: cps.into_iter().map(cp).collect(), ..Default::default()
        }
    }

    #[test]
    fn require_all_rules() {
        assert_eq!(require_all_verdict(&[Verdict::Pass, Verdict::Pass]), Verdict::Pass);
        assert_eq!(require_all_verdict(&[Verdict::Pass, Verdict::Fail]), Verdict::Fail);
        assert_eq!(require_all_verdict(&[Verdict::Pass, Verdict::Uncertain]), Verdict::Uncertain);
        assert_eq!(require_all_verdict(&[Verdict::Uncertain, Verdict::Uncertain]), Verdict::Uncertain);
        assert_eq!(require_all_verdict(&[]), Verdict::Uncertain);
    }

    #[test]
    fn merge_require_all_keeps_disagreement_honest() {
        let a = run("a", Verdict::Pass, vec![Verdict::Pass, Verdict::Pass]);
        let b = run("b", Verdict::Fail, vec![Verdict::Pass, Verdict::Fail]);
        let (overall, cps) = merge_require_all(&[a, b]);
        assert_eq!(cps.len(), 2);
        assert_eq!(cps[0].verdict, Verdict::Pass);
        assert_eq!(cps[1].verdict, Verdict::Fail);
        assert_eq!(overall, Verdict::Fail);
    }

    #[test]
    fn parses_policy_json() {
        let v = serde_json::json!({"mode":"escalate_on_disagreement","models":["qwen3-vl-4b","lfm3-omni-2b"],"escalationModel":"qwen3.5-4b"});
        let p = ValidationPolicy::from_json(&v).unwrap().unwrap();
        assert_eq!(p.mode, ValidationMode::EscalateOnDisagreement);
        assert_eq!(p.vote_models("x"), vec!["qwen3-vl-4b", "lfm3-omni-2b"]);
        assert!(ValidationPolicy::from_json(&serde_json::json!({"mode":"escalate"})).is_err());
        assert!(ValidationPolicy::from_json(&serde_json::json!({"mode":"off"})).unwrap().is_none());
    }
}
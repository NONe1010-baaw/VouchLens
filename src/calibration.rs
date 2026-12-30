//! Confidence calibration: isotonic regression over labelled (confidence, correct) samples.
//!
//! The map is intentionally a separate JSON file so uncalibrated runs stay untouched
//! and calibration can only be applied after a labelled evaluation exists.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CalibrationPoint {
    pub raw: f64,
    pub calibrated: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationMap {
    pub version: u32,
    pub method: String,
    pub samples: usize,
    pub points: Vec<CalibrationPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalibrationBin {
    pub lower: f64,
    pub upper: f64,
    pub count: usize,
    pub mean_confidence: f64,
    pub empirical_accuracy: f64,
}

impl CalibrationMap {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("无法读取校准文件 {}：{}", path.display(), e))?;
        let map: Self = serde_json::from_str(&text)
            .map_err(|e| format!("校准文件不是合法 JSON：{}", e))?;
        if map.points.is_empty() {
            return Err("校准文件 points 为空".into());
        }
        Ok(map)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }

    /// Piecewise-linear interpolation over the fitted isotonic points.
    pub fn apply(&self, raw: f64) -> f64 {
        let c = if raw.is_finite() { raw.clamp(0.0, 1.0) } else { 0.5 };
        let first = self.points.first().unwrap();
        let last = self.points.last().unwrap();
        if c <= first.raw { return first.calibrated.clamp(0.0, 1.0); }
        if c >= last.raw { return last.calibrated.clamp(0.0, 1.0); }
        for pair in self.points.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if c >= a.raw && c <= b.raw {
                if (b.raw - a.raw).abs() < f64::EPSILON {
                    return b.calibrated.clamp(0.0, 1.0);
                }
                let t = (c - a.raw) / (b.raw - a.raw);
                return (a.calibrated + t * (b.calibrated - a.calibrated)).clamp(0.0, 1.0);
            }
        }
        last.calibrated.clamp(0.0, 1.0)
    }
}

/// Fit an isotonic (monotonic non-decreasing) calibration curve via PAVA.
/// `samples` are (raw_confidence, correct_as_binary).
pub fn fit(samples: &[(f64, bool)]) -> Result<CalibrationMap, String> {
    let mut clean: Vec<(f64, f64)> = samples.iter()
        .filter(|(c, _)| c.is_finite())
        .map(|(c, ok)| (c.clamp(0.0, 1.0), if *ok { 1.0 } else { 0.0 }))
        .collect();
    if clean.is_empty() {
        return Err("无法拟合校准：没有带 confidence 的标注样本".into());
    }
    clean.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

    // Merge identical raw confidences first.
    let mut groups: Vec<(f64, f64, f64)> = Vec::new(); // raw, sum_y, weight
    for (raw, y) in clean {
        if let Some(last) = groups.last_mut() {
            if (last.0 - raw).abs() < 1e-12 {
                last.1 += y;
                last.2 += 1.0;
                continue;
            }
        }
        groups.push((raw, y, 1.0));
    }

    // Pool-adjacent-violators algorithm.
    let mut blocks: Vec<(f64, f64, f64)> = Vec::new(); // weighted mean raw, sum_y, weight
    for (raw, sum_y, w) in groups {
        blocks.push((raw * w, sum_y, w));
        while blocks.len() >= 2 {
            let n = blocks.len();
            let prev_mean = blocks[n - 2].1 / blocks[n - 2].2;
            let curr_mean = blocks[n - 1].1 / blocks[n - 1].2;
            if prev_mean <= curr_mean + 1e-12 { break; }
            let b = blocks.pop().unwrap();
            let a = blocks.pop().unwrap();
            blocks.push((a.0 + b.0, a.1 + b.1, a.2 + b.2));
        }
    }
    let mut points: Vec<CalibrationPoint> = blocks.into_iter().map(|(sum_raw, sum_y, w)| {
        CalibrationPoint { raw: (sum_raw / w).clamp(0.0, 1.0), calibrated: (sum_y / w).clamp(0.0, 1.0) }
    }).collect();
    if let Some(first) = points.first() {
        if first.raw > 0.0 {
            let v = first.calibrated;
            points.insert(0, CalibrationPoint { raw: 0.0, calibrated: v });
        }
    }
    if let Some(last) = points.last() {
        if last.raw < 1.0 {
            let v = last.calibrated;
            points.push(CalibrationPoint { raw: 1.0, calibrated: v });
        }
    }
    Ok(CalibrationMap {
        version: 1,
        method: "isotonic_pava_linear".into(),
        samples: samples.len(),
        points,
    })
}

pub fn reliability_bins(samples: &[(f64, bool)], bins: usize) -> Vec<CalibrationBin> {
    let n_bins = bins.max(1);
    let mut acc: Vec<(usize, f64, usize)> = vec![(0, 0.0, 0); n_bins]; // count, sum_conf, positives
    for (conf, ok) in samples {
        let c = if conf.is_finite() { conf.clamp(0.0, 1.0) } else { 0.0 };
        let idx = ((c * n_bins as f64).floor() as usize).min(n_bins - 1);
        acc[idx].0 += 1;
        acc[idx].1 += c;
        if *ok { acc[idx].2 += 1; }
    }
    acc.into_iter().enumerate().map(|(i, (count, sum_conf, positives))| {
        let lo = i as f64 / n_bins as f64;
        let hi = (i + 1) as f64 / n_bins as f64;
        CalibrationBin {
            lower: lo, upper: hi, count,
            mean_confidence: if count > 0 { sum_conf / count as f64 } else { 0.0 },
            empirical_accuracy: if count > 0 { positives as f64 / count as f64 } else { 0.0 },
        }
    }).collect()
}

/// Expected Calibration Error (count-weighted mean gap between confidence and empirical correctness).
pub fn expected_calibration_error(samples: &[(f64, bool)], bins: usize) -> f64 {
    if samples.is_empty() { return 0.0; }
    let bins = reliability_bins(samples, bins);
    bins.iter().map(|b| {
        (b.count as f64 / samples.len() as f64) * (b.mean_confidence - b.empirical_accuracy).abs()
    }).sum()
}

/// Parse evaluator JSONL (or a JSON array) into labelled calibration samples.
/// Supported record shapes:
/// - per-case: `expected`, `predicted`, `confidence`
/// - checkpoint-level: `expectedCheckpoints` + `predictedCheckpoints` (objects with verdict/confidence)
pub fn samples_from_jsonl(text: &str) -> Result<Vec<(f64, bool)>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() { return Err("校准输入为空".into()); }
    let values: Vec<serde_json::Value> = if trimmed.starts_with('[') {
        serde_json::from_str::<Vec<serde_json::Value>>(trimmed)
            .map_err(|e| format!("校准输入 JSON 解析失败：{}", e))?
    } else {
        let mut out = Vec::new();
        for (i, line) in trimmed.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() { continue; }
            let v: serde_json::Value = serde_json::from_str(line)
                .map_err(|e| format!("校准输入第 {} 行不是合法 JSON：{}", i + 1, e))?;
            out.push(v);
        }
        out
    };
    let mut samples: Vec<(f64, bool)> = Vec::new();
    for v in values {
        let mut used_checkpoint = false;
        if let (Some(exp), Some(pred)) = (
            v.get("expectedCheckpoints").and_then(|x| x.as_array()),
            v.get("predictedCheckpoints").and_then(|x| x.as_array()),
        ) {
            for (e, p) in exp.iter().zip(pred.iter()) {
                let (Some(expected), Some(predicted)) = (e.as_str(), p.get("verdict").and_then(|x| x.as_str())) else { continue; };
                let Some(conf) = p.get("confidence").and_then(|x| x.as_f64()) else { continue; };
                samples.push((conf, predicted == expected));
                used_checkpoint = true;
            }
        }
        if used_checkpoint { continue; }
        let (Some(expected), Some(predicted), Some(conf)) = (
            v.get("expected").and_then(|x| x.as_str()),
            v.get("predicted").and_then(|x| x.as_str()),
            v.get("confidence").and_then(|x| x.as_f64()),
        ) else { continue; };
        samples.push((conf, predicted == expected));
    }
    if samples.is_empty() { return Err("校准输入里没有可用的 (expected, predicted, confidence) 样本".into()); }
    Ok(samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isotonic_curve_is_monotonic_and_bounded() {
        let samples = vec![(0.9, false), (0.8, true), (0.7, true), (0.3, false), (0.2, false), (0.6, true)];
        let map = fit(&samples).unwrap();
        let mut prev = -1.0;
        for p in &map.points {
            assert!(p.raw >= 0.0 && p.raw <= 1.0);
            assert!(p.calibrated >= 0.0 && p.calibrated <= 1.0);
            assert!(p.calibrated + 1e-12 >= prev);
            prev = p.calibrated;
        }
        assert!(map.apply(0.0) >= 0.0 && map.apply(0.0) <= 1.0);
        assert!(map.apply(1.0) >= 0.0 && map.apply(1.0) <= 1.0);
        let mut prev = -1.0;
        for k in 0..=100 {
            let v = map.apply(k as f64 / 100.0);
            assert!(v + 1e-9 >= prev, "calibrated curve must be non-decreasing");
            prev = v;
        }
        assert!(map.apply(0.9) >= map.apply(0.2));
    }

    #[test]
    fn reliability_reports_bins_and_ece() {
        let samples = vec![(0.9, true), (0.9, true), (0.5, false), (0.5, true)];
        let bins = reliability_bins(&samples, 5);
        assert_eq!(bins.len(), 5);
        assert_eq!(bins[4].count, 2);
        assert_eq!(bins[2].count, 2);
        let ece = expected_calibration_error(&samples, 5);
        assert!(ece >= 0.0 && ece <= 1.0);
    }

    #[test]
    fn parses_checkpoint_level_samples() {
        let text = r#"{"expected":"pass","predicted":"pass","confidence":0.8,"expectedCheckpoints":["pass","fail"],"predictedCheckpoints":[{"verdict":"pass","confidence":0.8},{"verdict":"uncertain","confidence":null}]}
{"expected":"fail","predicted":"fail","confidence":0.7}"#;
        let samples = samples_from_jsonl(text).unwrap();
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[0], (0.8, true));
        assert_eq!(samples[1], (0.7, true));
    }
}
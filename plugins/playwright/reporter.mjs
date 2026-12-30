// VouchLens Playwright reporter (zero runtime dependencies).
// On a failed test, finds the failure screenshot attachment, runs the local `vouchlens`
// CLI, and appends the verdict to a JSONL report. Nothing is uploaded.
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

function appendJsonl(file, obj) {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.appendFileSync(file, JSON.stringify(obj) + '\n', 'utf8');
}

function collectScreenshots(result) {
  const out = [];
  for (const a of result.attachments || []) {
    const looksScreenshot = (a.name || '').toLowerCase().includes('screenshot') ||
      (a.name || '').toLowerCase().includes('vouchlens') ||
      (a.contentType || '').startsWith('image/');
    if (looksScreenshot && a.path && fs.existsSync(a.path)) out.push(a.path);
  }
  return [...new Set(out)];
}

function testAnnotations(test) {
  return Array.isArray(test?.annotations) ? test.annotations : [];
}

export function resolveExpectation(test, options = {}) {
  const anns = testAnnotations(test);
  const exp = anns.find((a) => a.type === 'vouchlens' || a.type === 'vouchlens:expectation');
  if (exp && exp.description) return exp.description;
  return options.defaultExpectation || '';
}

export function resolveCheckpoints(test, options = {}) {
  const anns = testAnnotations(test);
  const cps = anns.filter((a) => a.type === 'vouchlens:checkpoint').map((a) => a.description).filter(Boolean);
  if (cps.length) return cps;
  return Array.isArray(options.checkpoints) ? options.checkpoints : [];
}

function parseJudgeResult(exitCode, stdout, stderr) {
  const base = { exitCode, verdict: null, runId: null, confidence: null, checkpoints: [], error: '', raw: {} };
  if ([0, 1, 2].includes(exitCode) && stdout.trim()) {
    try {
      const data = JSON.parse(stdout);
      const cps = (data.checkpoints || []).map((cp) => ({
        verdict: cp.verdict,
        confidence: cp.confidence,
        rawConfidence: cp.rawConfidence ?? cp.confidence,
        reason: cp.reason || '',
      }));
      return {
        ...base,
        verdict: data.overall || null,
        runId: data.id || null,
        confidence: cps.length ? cps[0].confidence : null,
        checkpoints: cps,
        raw: data,
      };
    } catch (e) {
      return { ...base, error: `bad JSON: ${e.message}` };
    }
  }
  return { ...base, error: (stderr || stdout || 'no output').trim().slice(-500) };
}

export function judgeWithCli({ bin, model, title, expectation, evidence, checkpoints = [], timeoutMs = 900000, spawn = spawnSync }) {
  const args = ['run', '--model', model, '--title', title, '--expect', expectation];
  for (const cp of checkpoints) {
    if (String(cp).trim()) args.push('--checkpoint', String(cp).trim());
  }
  for (const file of evidence) {
    const ext = path.extname(file).toLowerCase();
    let flag;
    if (['.png', '.jpg', '.jpeg', '.webp', '.bmp', '.gif'].includes(ext)) flag = '--image';
    else if (['.wav', '.mp3', '.m4a', '.aac', '.flac', '.ogg', '.opus'].includes(ext)) flag = '--audio';
    else if (['.mp4', '.mov', '.mkv', '.webm', '.avi', '.m4v'].includes(ext)) flag = '--video';
    else return { exitCode: null, verdict: null, runId: null, confidence: null, checkpoints: [], error: `unsupported evidence extension: ${file}`, raw: {} };
    args.push(flag, file);
  }
  args.push('--json');
  const proc = spawn(bin, args, { encoding: 'utf8', timeout: timeoutMs, maxBuffer: 16 * 1024 * 1024 });
  if (proc.error) return { exitCode: null, verdict: null, runId: null, confidence: null, checkpoints: [], error: String(proc.error.message || proc.error), raw: {} };
  return parseJudgeResult(proc.status, proc.stdout || '', proc.stderr || '');
}

export default class VouchLensReporter {
  constructor(options = {}) {
    this.options = {
      bin: process.env.VOUCHLENS_BIN || 'vouchlens',
      model: 'qwen3-vl-4b',
      report: '.vouchlens/playwright-report.jsonl',
      defaultExpectation: '',
      checkpoints: [],
      timeoutMs: 900000,
      ...options,
    };
  }

  onTestEnd(test, result) {
    if (result.status === 'passed' || result.status === 'skipped') return;
    const expectation = resolveExpectation(test, this.options);
    if (!expectation) return;
    const screenshots = collectScreenshots(result);
    if (!screenshots.length) return;
    const checkpoints = resolveCheckpoints(test, this.options);
    const judged = judgeWithCli({
      bin: this.options.bin,
      model: this.options.model,
      title: `playwright:${test.titlePath ? test.titlePath().join(' › ') : test.title || 'test'}`,
      expectation,
      evidence: [screenshots[0]],
      checkpoints,
      timeoutMs: this.options.timeoutMs,
    });
    const record = {
      timestamp: new Date().toISOString(),
      test: test.titlePath ? test.titlePath().join(' › ') : (test.title || 'test'),
      status: result.status,
      screenshot: screenshots[0],
      expectation,
      ...judged,
    };
    appendJsonl(this.options.report, record);
    return record;
  }
}

import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import VouchLensReporter, { judgeWithCli, resolveExpectation, resolveCheckpoints } from '../reporter.mjs';

function fakeProject() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'vouchlens-pw-'));
  const bin = path.join(dir, 'fake-vouchlens');
  const argsFile = path.join(dir, 'args.json');
  fs.writeFileSync(bin, `#!/bin/sh\nprintf '%s\\n' "$@" > "${'${ARGS_FILE}'}"\nprintf '{"overall":"fail","id":"r1","checkpoints":[{"verdict":"fail","confidence":0.7,"reason":"missing"}]}\\n'\nexit 1\n`, { mode: 0o755 });
  const shot = path.join(dir, 'failure.png');
  fs.writeFileSync(shot, 'not-a-real-png');
  return { dir, bin, argsFile, shot };
}

test('resolves annotations for expectation and checkpoints', () => {
  const t = { annotations: [
    { type: 'vouchlens', description: '按钮可见' },
    { type: 'vouchlens:checkpoint', description: 'cp1' },
    { type: 'vouchlens:checkpoint', description: 'cp2' },
  ] };
  assert.equal(resolveExpectation(t, {}), '按钮可见');
  assert.deepEqual(resolveCheckpoints(t, {}), ['cp1', 'cp2']);
  assert.equal(resolveExpectation({ annotations: [] }, { defaultExpectation: 'fallback' }), 'fallback');
});

test('judgeWithCli passes flags and parses uncertain exit code 2', () => {
  const project = fakeProject();
  const bin2 = path.join(project.dir, 'fake-uncertain');
  fs.writeFileSync(bin2, '#!/bin/sh\nprintf \'{"overall":"uncertain","id":"r2","checkpoints":[{"verdict":"uncertain","confidence":0.3,"reason":"?"}]}\'\nexit 2\n', { mode: 0o755 });
  const res = judgeWithCli({ bin: bin2, model: 'qwen3-vl-4b', title: 't', expectation: 'e', evidence: [project.shot], checkpoints: ['c1'] });
  assert.equal(res.verdict, 'uncertain');
  assert.equal(res.exitCode, 2);
  assert.equal(res.confidence, 0.3);
});

test('reporter writes JSONL only for failed tests with screenshots', () => {
  const project = fakeProject();
  const report = path.join(project.dir, 'report.jsonl');
  process.env.ARGS_FILE = project.argsFile;
  const reporter = new VouchLensReporter({ bin: project.bin, report, model: 'qwen3-vl-4b' });
  const passRec = reporter.onTestEnd(
    { title: 'pass', titlePath: () => ['pass'], annotations: [{ type: 'vouchlens', description: 'x' }] },
    { status: 'passed', attachments: [{ name: 'screenshot', path: project.shot }] },
  );
  assert.equal(passRec, undefined);

  const rec = reporter.onTestEnd(
    { title: 'fail', titlePath: () => ['suite', 'fail'], annotations: [{ type: 'vouchlens', description: '登录按钮可见' }, { type: 'vouchlens:checkpoint', description: '按钮可见' }] },
    { status: 'failed', attachments: [{ name: 'vouchlens-screenshot', path: project.shot, contentType: 'image/png' }] },
  );
  assert.equal(rec.verdict, 'fail');
  assert.equal(rec.exitCode, 1);
  const lines = fs.readFileSync(report, 'utf8').trim().split('\n');
  assert.equal(lines.length, 1);
  const parsed = JSON.parse(lines[0]);
  assert.equal(parsed.test, 'suite › fail');
  assert.equal(parsed.expectation, '登录按钮可见');
  const forwarded = fs.readFileSync(project.argsFile, 'utf8').split('\n').filter(Boolean);
  assert.ok(forwarded.includes('--checkpoint'));
  assert.ok(forwarded.includes('--image'));
});

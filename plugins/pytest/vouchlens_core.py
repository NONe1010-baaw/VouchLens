"""Dependency-free core for the VouchLens pytest reporter (unit-testable without pytest)."""
from __future__ import annotations

import json
import pathlib
import re
import subprocess
from dataclasses import dataclass, field


@dataclass
class JudgeResult:
    verdict: str | None
    exit_code: int | None
    confidence: float | None = None
    run_id: str | None = None
    checkpoints: list[dict] = field(default_factory=list)
    error: str = ""
    raw_stdout: str = ""
    raw_stderr: str = ""

    def to_dict(self) -> dict:
        return {
            "verdict": self.verdict,
            "exitCode": self.exit_code,
            "confidence": self.confidence,
            "runId": self.run_id,
            "checkpoints": self.checkpoints,
            "error": self.error,
        }


def safe_artifact_name(nodeid: str) -> str:
    return re.sub(r"[^A-Za-z0-9_.-]+", "_", nodeid)[:120] or "test"


def build_run_args(*, binary: str, model: str, title: str, expectation: str,
                   evidence: list[str], checkpoints: list[str] | None = None) -> list[str]:
    args = [binary, "run", "--model", model, "--title", title, "--expect", expectation]
    for cp in checkpoints or []:
        if cp.strip():
            args += ["--checkpoint", cp.strip()]
    for path in evidence:
        ext = pathlib.Path(path).suffix.lower()
        if ext in {".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif"}:
            flag = "--image"
        elif ext in {".wav", ".mp3", ".m4a", ".aac", ".flac", ".ogg", ".opus"}:
            flag = "--audio"
        elif ext in {".mp4", ".mov", ".mkv", ".webm", ".avi", ".m4v"}:
            flag = "--video"
        else:
            raise ValueError(f"unsupported evidence extension: {path}")
        args += [flag, str(path)]
    args += ["--json"]
    return args


def parse_result(exit_code: int, stdout: str, stderr: str) -> JudgeResult:
    # 0 pass, 1 fail, 2 uncertain all emit valid JSON; 3/64 are execution/usage errors.
    if exit_code in (0, 1, 2) and stdout.strip():
        try:
            data = json.loads(stdout)
            cps = [
                {"verdict": cp.get("verdict"), "confidence": cp.get("confidence"),
                 "rawConfidence": cp.get("rawConfidence", cp.get("confidence")),
                 "reason": cp.get("reason", "")}
                for cp in data.get("checkpoints", [])
            ]
            conf = cps[0].get("confidence") if cps else None
            return JudgeResult(
                verdict=data.get("overall"), exit_code=exit_code, confidence=conf,
                run_id=data.get("id"), checkpoints=cps, raw_stdout=stdout, raw_stderr=stderr,
            )
        except json.JSONDecodeError as e:
            return JudgeResult(verdict=None, exit_code=exit_code, error=f"bad JSON: {e}",
                               raw_stdout=stdout, raw_stderr=stderr)
    return JudgeResult(verdict=None, exit_code=exit_code,
                       error=(stderr or stdout or "no output").strip()[-500:],
                       raw_stdout=stdout, raw_stderr=stderr)


def judge(*, binary: str, model: str, title: str, expectation: str,
          evidence: list[str], checkpoints: list[str] | None = None,
          timeout: int = 900) -> JudgeResult:
    try:
        args = build_run_args(binary=binary, model=model, title=title, expectation=expectation,
                              evidence=evidence, checkpoints=checkpoints)
        proc = subprocess.run(args, capture_output=True, text=True, timeout=timeout)
        return parse_result(proc.returncode, proc.stdout, proc.stderr)
    except subprocess.TimeoutExpired:
        return JudgeResult(verdict=None, exit_code=None, error="timeout")
    except Exception as e:  # noqa: BLE001 - reporter must never crash the test run
        return JudgeResult(verdict=None, exit_code=None, error=str(e))


def append_report(path: str | pathlib.Path, record: dict) -> None:
    p = pathlib.Path(path)
    p.parent.mkdir(parents=True, exist_ok=True)
    with p.open("a", encoding="utf-8") as f:
        f.write(json.dumps(record, ensure_ascii=False) + "\n")

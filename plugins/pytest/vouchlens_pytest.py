"""pytest reporter: on a failed test, auto-screenshot (Playwright `page`) and ask VouchLens to judge.

Install (editable) from this directory:
    pip install -e plugins/pytest
Then run:
    pytest --vouchlens-bin /path/to/vouchlens --vouchlens-model qwen3-vl-4b

Mark a test with the expected UI state to judge on failure:
    @pytest.mark.vouchlens(expectation="页面显示登录按钮", checkpoints=["按钮可见"])
    def test_login(page): ...

If the test has a Playwright `page` fixture, failure triggers `page.screenshot()` into
`--vouchlens-artifacts` and a local VouchLens run. Results are appended as JSONL to
`--vouchlens-report` (default `.vouchlens/pytest-report.jsonl`). No network or upload.
"""
from __future__ import annotations

import datetime as dt
import pathlib

import pytest

from vouchlens_core import JudgeResult, append_report, judge, safe_artifact_name


def pytest_addoption(parser):
    group = parser.getgroup("vouchlens")
    group.addoption("--vouchlens-bin", action="store", default="", help="vouchlens CLI path; empty disables the reporter")
    group.addoption("--vouchlens-model", action="store", default="qwen3-vl-4b", help="local model id")
    group.addoption("--vouchlens-artifacts", action="store", default=".vouchlens/screenshots", help="failure screenshot directory")
    group.addoption("--vouchlens-report", action="store", default=".vouchlens/pytest-report.jsonl", help="JSONL report path")
    group.addoption("--vouchlens-default-expectation", action="store", default="", help="fallback expectation when the marker has none")
    group.addoption("--vouchlens-timeout", action="store", type=int, default=900, help="seconds per judgement")


def pytest_configure(config):
    config.addinivalue_line(
        "markers",
        "vouchlens(expectation=..., checkpoints=[...]): expected UI state used to auto-judge a failure screenshot",
    )
    config._vouchlens_stats = {"judged": 0, "pass": 0, "fail": 0, "uncertain": 0, "error": 0, "skipped": 0}


def _marker_options(item) -> tuple[str, list[str]]:
    marker = item.get_closest_marker("vouchlens")
    if marker is None:
        return "", []
    expectation = str(marker.kwargs.get("expectation", ""))
    checkpoints = marker.kwargs.get("checkpoints") or []
    if not expectation and marker.args:
        expectation = str(marker.args[0])
    if not checkpoints and len(marker.args) > 1:
        checkpoints = list(marker.args[1] or [])
    return expectation, [str(c) for c in checkpoints if str(c).strip()]


def _screenshot_on_failure(item, artifacts_dir: pathlib.Path) -> str | None:
    funcargs = getattr(item, "funcargs", {}) or {}
    page = funcargs.get("page")
    if page is None or not hasattr(page, "screenshot"):
        return None
    artifacts_dir.mkdir(parents=True, exist_ok=True)
    path = artifacts_dir / f"{safe_artifact_name(item.nodeid)}.png"
    try:
        page.screenshot(path=str(path), full_page=True)
    except Exception:
        return None
    return str(path) if path.exists() else None


@pytest.hookimpl(hookwrapper=True)
def pytest_runtest_makereport(item, call):
    outcome = yield
    report = outcome.get_result()
    if report.when != "call" or not report.failed:
        return
    config = item.config
    binary = config.getoption("vouchlens_bin")
    if not binary:
        return
    expectation, checkpoints = _marker_options(item)
    if not expectation:
        expectation = config.getoption("vouchlens_default_expectation")
    stats = config._vouchlens_stats
    if not expectation:
        stats["skipped"] += 1
        report.sections.append(("vouchlens", "skipped: no @pytest.mark.vouchlens(expectation=...) configured"))
        return
    screenshot = _screenshot_on_failure(item, pathlib.Path(config.getoption("vouchlens_artifacts")))
    if not screenshot:
        stats["skipped"] += 1
        report.sections.append(("vouchlens", "skipped: no Playwright `page` fixture available for screenshot"))
        return
    result: JudgeResult = judge(
        binary=binary,
        model=config.getoption("vouchlens_model"),
        title=f"pytest:{item.nodeid}",
        expectation=expectation,
        evidence=[screenshot],
        checkpoints=checkpoints,
        timeout=config.getoption("vouchlens_timeout"),
    )
    record = {
        "timestamp": dt.datetime.now(dt.timezone.utc).isoformat(timespec="seconds"),
        "test": item.nodeid,
        "screenshot": screenshot,
        "expectation": expectation,
        **result.to_dict(),
    }
    append_report(config.getoption("vouchlens_report"), record)
    verdict = result.verdict if result.verdict in ("pass", "fail", "uncertain") else "error"
    stats["judged"] += 1
    stats[verdict] += 1
    item.user_properties.append(("vouchlens_verdict", result.verdict or "error"))
    report.sections.append(("vouchlens", f"verdict={result.verdict or 'error'} runId={result.run_id or '-'} screenshot={screenshot}"))


def pytest_terminal_summary(terminalreporter, exitstatus, config):
    stats = getattr(config, "_vouchlens_stats", None)
    if not stats or not stats["judged"] and not stats["skipped"]:
        return
    terminalreporter.write_sep("-", "vouchlens")
    terminalreporter.write_line(
        f"judged={stats['judged']} pass={stats['pass']} fail={stats['fail']} "
        f"uncertain={stats['uncertain']} error={stats['error']} skipped={stats['skipped']}"
    )

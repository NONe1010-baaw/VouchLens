import json
import pathlib
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import vouchlens_core as core  # noqa: E402


class CoreTests(unittest.TestCase):
    def test_build_args_flags_and_checkpoints(self):
        args = core.build_run_args(binary="vouchlens", model="qwen3-vl-4b", title="t",
                                   expectation="按钮可见", evidence=["a.png", "b.wav", "c.mp4"],
                                   checkpoints=["cp1", "cp2"])
        self.assertEqual(args[:3], ["vouchlens", "run", "--model"])
        self.assertIn("--checkpoint", args)
        self.assertEqual(args.count("--checkpoint"), 2)
        self.assertIn("--image", args)
        self.assertIn("--audio", args)
        self.assertIn("--video", args)

    def test_parse_result_exit_codes(self):
        out = json.dumps({"overall": "uncertain", "id": "r1", "checkpoints": [{"verdict": "uncertain", "confidence": 0.4, "reason": "x"}]})
        r = core.parse_result(2, out, "")
        self.assertEqual(r.verdict, "uncertain")
        self.assertEqual(r.exit_code, 2)
        self.assertEqual(r.confidence, 0.4)
        err = core.parse_result(3, "", "boom")
        self.assertIsNone(err.verdict)
        self.assertIn("boom", err.error)

    def test_judge_invokes_cli_and_writes_jsonl(self):
        with tempfile.TemporaryDirectory() as td:
            bin_path = pathlib.Path(td) / "fake-vouchlens"
            bin_path.write_text('#!/bin/sh\nprintf \'{"overall":"fail","id":"r9","checkpoints":[{"verdict":"fail","confidence":0.8,"reason":"missing"}]}\'\nexit 1\n', encoding="utf-8")
            bin_path.chmod(0o755)
            res = core.judge(binary=str(bin_path), model="qwen3-vl-4b", title="t", expectation="e", evidence=["x.png"])
            self.assertEqual(res.verdict, "fail")
            report = pathlib.Path(td) / "report.jsonl"
            core.append_report(report, {"test": "t", **res.to_dict()})
            line = json.loads(report.read_text(encoding="utf-8").splitlines()[0])
            self.assertEqual(line["verdict"], "fail")

    def test_unsupported_evidence_rejected(self):
        with self.assertRaises(ValueError):
            core.build_run_args(binary="x", model="m", title="t", expectation="e", evidence=["x.txt"])


if __name__ == "__main__":
    unittest.main()

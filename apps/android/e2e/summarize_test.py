"""python3 -I summarize_test.py: how a round is judged when a shard was cut."""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SUMMARIZE = Path(__file__).resolve().parent / "summarize.py"


def shard(root: Path, name: str, flows: dict[str, str], finished: bool = True) -> Path:
    out = root / name
    out.mkdir()
    (out / "results.tsv").write_text("flow\tresult\tseconds\n" + "".join(f"{f}\t{r}\t9\n" for f, r in flows.items()))
    if finished:
        (out / "suite-seconds.txt").write_text("90\n")
    return out


def judge(*dirs: Path) -> tuple[int, str]:
    run = subprocess.run([sys.executable, "-IB", str(SUMMARIZE), "--shards", *map(str, dirs)], capture_output=True, text=True, check=False)
    return run.returncode, run.stdout


class Judge(unittest.TestCase):
    def setUp(self) -> None:
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def test_every_shard_over_and_green(self) -> None:
        code, text = judge(shard(self.root, "shard-1", {"chat-open": "PASS"}), shard(self.root, "shard-2", {"send": "PASS"}))
        self.assertEqual(code, 0)
        self.assertNotIn("DID NOT RUN", text)

    def test_a_shard_that_was_cut_is_red_though_all_it_ran_passed(self) -> None:
        code, text = judge(shard(self.root, "shard-1", {"chat-open": "PASS"}), shard(self.root, "shard-2", {"send": "PASS"}, finished=False))
        self.assertEqual(code, 1)
        self.assertIn("| shard-2 / the flows after these | DID NOT RUN |", text)
        self.assertIn("| shard-2 / send | PASS |", text)

    def test_a_failed_flow_is_red(self) -> None:
        self.assertEqual(judge(shard(self.root, "shard-1", {"chat-open": "FAIL"}))[0], 1)


if __name__ == "__main__":
    unittest.main()

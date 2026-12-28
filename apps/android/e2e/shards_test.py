"""Checks of shards.py: python3 apps/android/e2e/shards_test.py"""

import tempfile
import unittest
from pathlib import Path

import shards


class KeptApart(unittest.TestCase):
    def split(self, text: str) -> None:
        kept = shards.SHARDS_FILE
        self.addCleanup(setattr, shards, "SHARDS_FILE", kept)
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        shards.SHARDS_FILE = Path(folder.name) / "shards.txt"
        shards.SHARDS_FILE.write_text(text)
        every = shards.all_flows
        self.addCleanup(setattr, shards, "all_flows", every)
        shards.all_flows = lambda: [line.split()[0] for line in text.splitlines()]

    def test_naming_both_stops_with_one_sentence(self):
        with self.assertRaises(SystemExit) as stop:
            shards.plan(["launch-worktree", "shell", "files-git"])
        self.assertIn("files-git and launch-worktree cannot run in one job", stop.exception.code)
        self.assertNotIn("\n", stop.exception.code)

    def test_one_of_them_runs_as_named(self):
        self.assertEqual(shards.plan(["shell", "files-git"])["include"][0]["flows"], "shell files-git")

    def test_the_full_round_has_them_on_two_shards(self):
        self.assertGreater(len(shards.plan([])["include"]), 1)

    def test_a_split_with_both_on_one_shard_stops(self):
        self.split("chat-open 1 60\nfiles-git 2 100\nlaunch-worktree 2 90\n")
        with self.assertRaises(SystemExit) as stop:
            shards.plan([])
        self.assertIn("shard 2 in shards.txt", stop.exception.code)

    def test_a_new_split_keeps_them_apart(self):
        # Without the rule the two shortest flows would share the lighter shard.
        self.split("shell 1 5000\nfiles-git 1 100\nlaunch-worktree 2 90\n")
        for line in shards.balance([], 2).splitlines():
            flow, _, rest = line.partition(" ")
            if flow == "files-git":
                one = rest.split()[0]
            elif flow == "launch-worktree":
                other = rest.split()[0]
        self.assertNotEqual(one, other)


if __name__ == "__main__":
    unittest.main()

"""실제 DB나 브라우저 없이 시험 분배와 실패 처리 경로를 검사한다."""

from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import browser_groups as ci


class BrowserGroupsTest(unittest.TestCase):
    def setUp(self):
        self.names = [f"browser_live_{i:02}" for i in range(77)]
        self.groups = ci.partition(self.names)
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.directory = Path(temp.name)
        for i, group in enumerate(self.groups, 1):
            self.write(i, group)

    def write(self, number, names):
        (self.directory / f"group-{number}.json").write_text(json.dumps(names))

    def test_exact_cover_and_new_tests(self):
        self.assertEqual([20, 19, 19, 19], list(map(len, self.groups)))
        with redirect_stdout(StringIO()):
            ci.verify(self.names, self.directory)
        names = self.names + ["other::browser_live_new"]
        self.assertCountEqual(sum(ci.partition(names), []), names)

    def test_incomplete_or_duplicate_discovery(self):
        for names in ([], self.names[:-1], self.names + self.names[:1]):
            with self.assertRaises(ValueError):
                ci.partition(names)
        with patch("subprocess.check_output", return_value="browser_live: test\n\n77 tests, 0 benchmarks\n"):
            with self.assertRaises(ValueError):
                ci.discover("docs_sync")

    def test_missing_extra_or_empty_group(self):
        self.write(5, [])
        with self.assertRaises(ValueError):
            ci.verify(self.names, self.directory)
        (self.directory / "group-5.json").unlink()
        (self.directory / "group-2.json").unlink()
        with self.assertRaises(ValueError):
            ci.verify(self.names, self.directory)
        self.write(2, [])
        with self.assertRaises(ValueError):
            ci.verify(self.names, self.directory)

    def test_duplicate_missing_or_misplaced_result(self):
        first = self.groups[0]
        for names in (first[:-1], first[:-1] + first[:1], first[:-1] + self.groups[1][:1]):
            self.write(1, names)
            with self.assertRaises(ValueError):
                ci.verify(self.names, self.directory)

    def test_execution_requires_database_and_valid_group(self):
        with patch.dict("os.environ", {}, clear=True), self.assertRaises(ValueError):
            ci.run_group("docs_sync", 1)
        with patch.dict("os.environ", DATABASE_URL="test"):
            for number in (0, 5):
                with self.assertRaises(ValueError):
                    ci.run_group("docs_sync", number)

    def test_execution_error_cancellation_skip_and_partial_success(self):
        group = self.groups[0]
        output = "".join(f"test {name} ... ok\n" for name in group)
        with (
            patch.dict("os.environ", DATABASE_URL="test"),
            patch.object(ci, "discover", return_value=self.names),
            patch("subprocess.run") as run,
            redirect_stdout(StringIO()), redirect_stderr(StringIO()),
        ):
            run.return_value = subprocess.CompletedProcess([], 0, output)
            self.assertEqual(ci.run_group("docs_sync", 1), group)
            self.assertEqual(run.call_args.args[0], [
                "docs_sync", "--ignored", "--exact", "--test-threads=1",
                "--nocapture", "--color", "never", *group,
            ])
            for status, log in (
                (1, output), (-15, output), (0, ""), (0, output.replace("ok", "ignored", 1)),
                (0, output + output), (0, output.replace(group[0], group[1])),
            ):
                run.return_value = subprocess.CompletedProcess([], status, log)
                with self.assertRaises(RuntimeError):
                    ci.run_group("docs_sync", 1)


if __name__ == "__main__":
    unittest.main()

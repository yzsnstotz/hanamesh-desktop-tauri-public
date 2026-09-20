import csv
import importlib.util
import io
import pathlib
import unittest


SCRIPT = pathlib.Path(__file__).parents[1] / "scripts" / "o4" / "correct_metrics.py"
FIELDS = [
    "ts_utc", "scenario", "round", "group", "pid_count", "rss_kb_sum",
    "cpu_pct_sum", "swap_used_mb", "mem_free_mb", "note",
]


class MetricsCorrectionTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        spec = importlib.util.spec_from_file_location("o4_correct_metrics", SCRIPT)
        cls.module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(cls.module)

    def test_removes_named_group_and_subtracts_it_from_total(self):
        source = io.StringIO()
        writer = csv.DictWriter(source, fieldnames=FIELDS)
        writer.writeheader()
        writer.writerows([
            dict(zip(FIELDS, ["t", "idle", "1", "app-vibe", "1", "16000", "0.4", "2", "3", "raw"])),
            dict(zip(FIELDS, ["t", "idle", "1", "main", "1", "80000", "0.2", "2", "3", "raw"])),
            dict(zip(FIELDS, ["t", "idle", "1", "TOTAL", "2", "96000", "0.6", "2", "3", "raw"])),
        ])
        source.seek(0)
        output = io.StringIO()

        self.module.correct(source, output, "app-vibe")

        output.seek(0)
        rows = list(csv.DictReader(output))
        self.assertEqual([row["group"] for row in rows], ["main", "TOTAL"])
        self.assertEqual(rows[-1]["pid_count"], "1")
        self.assertEqual(rows[-1]["rss_kb_sum"], "80000")
        self.assertEqual(rows[-1]["cpu_pct_sum"], "0.2")
        self.assertIn("sampler-self app-vibe removed", rows[-1]["note"])

    def test_rejects_sample_without_exactly_one_removed_group(self):
        source = io.StringIO(",".join(FIELDS) + "\n")
        with self.assertRaisesRegex(ValueError, "exactly one"):
            self.module.correct(source, io.StringIO(), "app-vibe")


if __name__ == "__main__":
    unittest.main()

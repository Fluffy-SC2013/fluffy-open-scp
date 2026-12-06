"""Regression coverage for stratified sampling and complete workbench scope."""
import re
import unittest
from pathlib import Path

from probes.runtime.behavior_closure_survey import ANCHORS, select_hosts


class SurveyTests(unittest.TestCase):
    def test_workbench_behavior_nodes_have_anchors(self):
        source = Path("src-tauri/src/asset_build_m1/behavior_nodes.rs").read_text("utf8")
        allowed = re.search(r'!matches!\(\s*kind,\s*("utilities-core"[^)]+)\)', source)
        self.assertIsNotNone(allowed)
        self.assertEqual(set(ANCHORS), set(re.findall(r'"([\w-]+)"', allowed[1])))

    def test_sample_wealth_variants_before_extra_backgrounds(self):
        hosts = {2: {1, 4}, 1: {1, 4}, 3: {2, 4}, 4: {1, 5, 6}}
        selected = select_hosts(hosts, {1, 2}, 3)
        self.assertEqual([unit for unit, _ in selected], [1, 3, 4])

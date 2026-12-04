import unittest

from probes.runtime.behavior_action_trace import trace


class ActionTraceTests(unittest.TestCase):
    def test_failure_branch_cycle_missing_target_and_scope(self):
        def rule(scope, success, fail):
            ops = [[] for _ in range(4)]
            ops[scope].append(dict(scope=scope, resource=11, input=1, output=0))
            return dict(resOpsByScope=ops, successRuleId=success, failRuleId=fail)
        rules = {1: rule(1, 1, 2), 2: rule(0, 3, 0)}
        _, paths, missing = trace([1], rules.get, {(0, 11, 1, 0)})
        self.assertEqual(len(paths), 1)
        self.assertEqual(paths[0]["steps"], [["0x00000001", "fail", "0x00000002"]])
        self.assertEqual(missing, ["0x00000003"])

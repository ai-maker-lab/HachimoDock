import unittest

from benchmark_macos import members, summarize


class Owner:
    owners = {20: 20, 21: 20, 22: 32}
    groups = {20: 5, 21: 5, 22: 6}

    def owner(self, pid):
        return self.owners[pid]

    def coalition(self, pid):
        return self.groups[pid]

    def usage(self, pid):
        return pid


class Attribution(unittest.TestCase):
    def test_detached_webkit_and_only_our_children(self):
        rows = {20: (1, "app"), 21: (1, "com.apple.WebKit.GPU"),
                22: (1, "com.apple.WebKit.Networking"), 23: (20, "node"),
                24: (23, "child"), 25: (22, "unrelated")}
        self.assertEqual(members(rows, 20, Owner()), {20, 21, 23, 24})

    def test_rejects_shared_responsibility_or_diverging_coalition(self):
        rows = {20: (1, "app"), 21: (1, "com.apple.WebKit.GPU")}
        with self.assertRaises(RuntimeError):
            members(rows, 21, Owner())
        owner = Owner()
        owner.groups = {20: 5, 21: 6}
        with self.assertRaises(RuntimeError):
            members(rows, 20, owner)

    def test_exit_and_pid_reuse_do_not_inherit_counters(self):
        before = {(1, 10): ("app", 1, 1048576, 0, 2), (2, 11): ("webkit", 2, 1048576, 0, 3)}
        after = {(1, 10): ("app", 1.1, 1048576, 0, 4), (2, 12): ("webkit", 99, 1048576, 0, 30)}
        result = summarize([(0, before), (2, after)])
        self.assertEqual(result["processChanges"], 2)
        self.assertEqual(result["interruptWakeupsPerSec"], 1.0)
        self.assertEqual(result["cpuOneCorePct"], 5)
        self.assertEqual(result["rssMiB"], 2)


if __name__ == "__main__":
    unittest.main()

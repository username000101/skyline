import unittest

from tools.generate_command_order import orders


class OrderTests(unittest.TestCase):
    def test_integrated_probe_keeps_dedicated_root_order(self):
        vanilla = dict(children={"help": {}, "stop": {}, "publish": {}})
        integrated = dict(order=["publish", "help"], children={"publish": {}, "help": {}})
        self.assertEqual(orders(vanilla, integrated), [("", ["help", "stop", "publish"])])

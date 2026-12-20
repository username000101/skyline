import unittest

from tools.rebase_packet_tables import compose


class NumberingTests(unittest.TestCase):
    def test_login_rename_is_only_clientbound(self):
        old = {"login": {"clientbound": {"minecraft:hello": {"protocol_id": 0}},
                         "serverbound": {"minecraft:key": {"protocol_id": 0}}}}
        new = {"login": {"clientbound": {"minecraft:key": {"protocol_id": 0}},
                         "serverbound": {"extra": {"protocol_id": 0}, "minecraft:key": {"protocol_id": 1}}}}
        self.assertEqual(compose([0, None], old, new, "login", "clientbound"), [0, None])
        self.assertEqual(compose([4], old, new, "login", "serverbound"), [None, 4])

    def test_removed_packets_and_gaps_stay_unmapped(self):
        old = {"play": {"clientbound": {"a": {"protocol_id": 0}, "b": {"protocol_id": 1}}}}
        new = {"play": {"clientbound": {"b": {"protocol_id": 0}, "c": {"protocol_id": 1}}}}
        self.assertEqual(compose([1, 0, None], old, new, "play", "clientbound"), [0, None, None])

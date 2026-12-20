import unittest

from tools import skyline_port


class ImpactTests(unittest.TestCase):
    def test_move_only_and_added_inner_class_need_review_even_without_rust_mapping(self):
        diff = dict(classes=dict(added=["x/MeleeAttackGoal$State"], removed=[], changed={},
                                 moved={"a/AABB": "b/AABB"}), blocks={})
        result = skyline_port.impact(diff, {"classes": {}})
        self.assertEqual(set(result), {"navigation", "contacts"})
        self.assertEqual(result["contacts"]["direct"], ["a/AABB", "b/AABB"])

    def test_removed_indirect_dependency_keeps_its_parity_harness(self):
        path = "crates/horizon-client/src/mobs/nav/routes.rs"
        diff = dict(classes=dict(added=[], removed=["x/Other$Node"], changed={}, moved={}), blocks={})
        result = skyline_port.impact(diff, {"classes": {"x/Other": dict(rust={path: []}, harnesses=["ai"])}})
        self.assertEqual(result["navigation"]["files"], [path])
        self.assertEqual(result["navigation"]["harnesses"], ["ai"])

    def test_state_renumbering_alone_affects_shape_consumers(self):
        diff = dict(classes=dict(added=[], removed=[], changed={}, moved={}), blocks={"state_count": [1, 1]})
        self.assertEqual(skyline_port.impact(diff, {"classes": {}}), {})
        diff["blocks"]["state_ids_shifted"] = 1
        self.assertEqual(set(skyline_port.impact(diff, {"classes": {}})),
                         {"terrain", "bodies", "navigation", "worldgen"})

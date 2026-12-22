import unittest

from tools.generate_command_suggestions import providers


class SuggestionProviders(unittest.TestCase):
    def test_preserves_literal_order_and_provider_names(self):
        rows = providers([
            'tick sprint time\t{"type":"minecraft:literal","values":["60s","1d","3d"]}',
            'playsound sound\t{"type":"minecraft:available_sounds"}',
        ])
        self.assertEqual(rows, {
            "tick sprint time": ("minecraft:literal", ["60s", "1d", "3d"]),
            "playsound sound": ("minecraft:available_sounds", None),
        })

    def test_rejects_lossy_payloads(self):
        for obj in ['{"type":"minecraft:literal"}', '{"type":"new","extra":true}',
                    '{"type":"minecraft:literal","values":"20"}']:
            with self.subTest(obj=obj), self.assertRaises(ValueError):
                providers(["arg\t" + obj])

    def test_rejects_ambiguous_paths(self):
        with self.assertRaises(ValueError):
            providers(['arg\t{"type":"a"}', 'arg\t{"type":"b"}'])

"""Regression checks for the Thunderspy power layouts in Common/entity/attribmod.h."""
from pathlib import Path
import struct
import sys
import unittest
from unittest.mock import patch

TOOLS = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(TOOLS / "bin-crawler"), str(TOOLS / "pigg-wrangler")]

from bin_crawler.parser import _powers  # noqa: E402
from bin_crawler.parser._dataclasses import EffectTemplate  # noqa: E402
from bin_crawler.parser._enums import (  # noqa: E402
    resolve_attrib_rebirth, thunderspy_attrib_table, thunderspy_special_attrib_table,
)
from bin_crawler.parser._reader import BinReader  # noqa: E402


def reader(blob):
    return BinReader(blob, _string_table=(0, memoryview(b"")))


def records(*items):
    return struct.pack("<I", len(items)) + b"".join(
        struct.pack("<I", len(item)) + item for item in items
    )


def group(chance, flags, templates=(), children=()):
    # Tag[], Chance, PPM, Delay, RadiusInner/Outer, Requires[], Flags, EvalFlags.
    header = struct.pack("<I5fIII", 0, chance, 0, 0, -1, -1, 0, flags, 0)
    return header + records(*templates) + records(*children)


class ThunderspyEffectTests(unittest.TestCase):
    def test_attrib_layouts(self):
        for base in (464, 468):
            special = thunderspy_special_attrib_table(base)
            self.assertEqual(special[base + 37], "Token_Add")
            self.assertEqual(special[base + 38], "Token_Set")
            self.assertEqual(special[base + 44], "Execute_Power")
            self.assertEqual(special[base + 45], "Scale_Character")
            ordinary = thunderspy_attrib_table(base)
            self.assertEqual(ordinary[80], "NullBool")
            self.assertEqual(ordinary[88], "Haste")
            self.assertEqual([ordinary[i] for i in (12, 13, 14)],
                             ["Unique1_Dmg", "Unique2_Dmg", "Unique3_Dmg"])
        self.assertEqual(thunderspy_attrib_table(468)[116], "ReflectDamage")
        self.assertEqual(thunderspy_special_attrib_table(464)[464], "Translucency")
        self.assertEqual(resolve_attrib_rebirth(464 + 36), "Power_Redirect")

    def test_scale_character_params(self):
        # Body parts are IDs in wire order, followed by a signed priority.
        blob = struct.pack("<7I", 12, 20, 3, 11, 10, 9, 1)
        params, decoded = _powers._read_params_union(reader(blob), thunderspy=True)
        self.assertTrue(decoded)
        self.assertEqual(params, {"type": "ScaleCharacter", "body_parts": [11, 10, 9], "priority": 1})

    def test_nested_group_keeps_parent_chance_and_child_scope(self):
        # A template-less parent with a child that has both a template and a child.
        leaf = group(0.25, 2, templates=[b"mod2"])
        nested = group(1, 1, templates=[b"mod1"], children=[leaf])
        root = group(0.5, 4, children=[nested])
        with patch.object(_powers, "_parse_effect_template_thunderspy",
                          return_value=EffectTemplate(target="Self")) as decode:
            groups, _ = _powers._parse_effects_parse6(reader(records(root)), thunderspy=True)
        self.assertEqual(decode.call_count, 2)
        outer, = groups
        self.assertEqual((outer.chance, outer.flags, outer.templates), (0.5, ["Fallback"], []))
        child, = outer.child_groups
        self.assertEqual((child.is_pvp, len(child.templates)), ("PVE_ONLY", 1))
        last, = child.child_groups
        self.assertEqual((last.chance, last.is_pvp, len(last.templates)), (0.25, "PVP_ONLY", 1))


if __name__ == "__main__":
    unittest.main()

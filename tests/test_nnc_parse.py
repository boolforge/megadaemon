import struct
import tempfile
import unittest
from pathlib import Path

from tools import nnc_parse


def tlv(key, value):
    key_bytes = key.encode("ascii")
    value_bytes = value.encode("ascii")
    return struct.pack("<I", len(key_bytes)) + key_bytes + bytes([len(value_bytes)]) + value_bytes


def container(*records):
    header = bytearray(0x20)
    struct.pack_into("<I", header, 0, 0x1C)
    header[4:8] = b"ENNC"
    struct.pack_into("<H", header, 0x0A, 18)
    struct.pack_into("<I", header, 0x1C, 18)
    return bytes(header) + b"".join(records)


class NncParserTests(unittest.TestCase):
    def test_metadata_requires_complete_known_length_prefixed_record(self):
        blob = b"noise:NPUC_VERSION\x00\x04fake" + tlv("SOC_TYPE", "Olympus")
        metadata, offsets, conflicts = nnc_parse.parse_metadata(blob)
        self.assertEqual(metadata, {"SOC_TYPE": "Olympus"})
        self.assertTrue(offsets["SOC_TYPE"])
        self.assertEqual(conflicts, {})

    def test_conflicting_metadata_is_reported_and_not_selected(self):
        blob = tlv("SOC_TYPE", "Olympus") + tlv("SOC_TYPE", "Other")
        metadata, _offsets, conflicts = nnc_parse.parse_metadata(blob)
        self.assertNotIn("SOC_TYPE", metadata)
        self.assertEqual(conflicts["SOC_TYPE"], ["Olympus", "Other"])

    def test_bad_magic_and_truncated_header_are_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "bad.nnc"
            path.write_bytes(b"short")
            self.assertIn("truncada", nnc_parse.parse(path)["error"])
            path.write_bytes(bytes(0x20))
            self.assertIn("no es ENNC", nnc_parse.parse(path)["error"])

    def test_valid_header_and_metadata_are_reported_with_offsets(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "model.nnc"
            path.write_bytes(container(tlv("SOC_TYPE", "Olympus"), tlv("NCP_NAME", "model.ncp")))
            result = nnc_parse.parse(path)
        self.assertNotIn("error", result)
        self.assertEqual(result["metadata_candidates"]["SOC_TYPE"], "Olympus")
        self.assertEqual(result["ncp_name_candidate"], "model.ncp")
        self.assertTrue(result["metadata_offsets"]["SOC_TYPE"])


if __name__ == "__main__":
    unittest.main()

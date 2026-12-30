import unittest

from objects import Changed, Missing, SERVER, emulator
from test_sync import ProtocolCases


@unittest.skipUnless(SERVER.is_file(), "install fake-gcs-server next to the Python interpreter")
class EmulatorTests(ProtocolCases, unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.remote = cls.enterClassContext(emulator())

    def test_generation_preconditions(self):
        b = self.remote
        slot = "trial/slot"
        empty = b.put(slot, b"", 0)
        self.assertEqual((empty, b""), b.read(slot))
        current = b.put(slot, b"content", empty)
        self.assertNotEqual(empty, current)
        self.assertEqual([(slot, current)], b.list("trial/"))
        with self.assertRaises(Changed):
            b.put(slot, b"stale", empty)
        with self.assertRaises((Changed, Missing)):
            b.delete(slot, empty)
        self.assertEqual((current, b"content"), b.read(slot))
        b.delete(slot, current)
        with self.assertRaises((Changed, Missing)):
            b.put(slot, b"late", empty)
        self.assertFalse(b.list("trial/"))

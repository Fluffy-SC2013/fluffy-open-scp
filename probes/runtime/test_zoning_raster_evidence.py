import copy
from pathlib import Path
import tempfile
import unittest

from zoning_raster_evidence import extract, validate_values


BINARY = Path('D:/ea-games/simcity_dev/[WIN] SimCity 2013 (Dev Beta) (v253660365) [2013-01-14] (PDB)/SimCity.unwrapped.exe')


class ZoningRasterEvidenceTest(unittest.TestCase):
    def test_wrong_binary_identity_fails_before_address_use(self):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d) / 'wrong.exe'
            p.write_bytes(b'MZ wrong binary')
            with self.assertRaisesRegex(ValueError, 'identity_mismatch'):
                extract(p)

    @unittest.skipUnless(BINARY.is_file(), 'requires pinned local development EXE')
    def test_extracts_real_tables_and_twelve_references(self):
        report = extract(BINARY)
        self.assertEqual(len(report['tables']), 6)
        self.assertEqual(sum(len(e['references']) for e in report['evidence']), 12)
        self.assertFalse(report['nativeExecutionCompared'])
        self.assertFalse(report['retailAddressesVerified'])
        tables = copy.deepcopy(report['tables'])
        tables['insertUp1'][8] = 1
        with self.assertRaisesRegex(ValueError, 'content_mismatch'):
            validate_values(tables)


if __name__ == '__main__':
    unittest.main()

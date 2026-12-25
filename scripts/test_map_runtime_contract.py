import json
from pathlib import Path
import shutil
import tempfile
import unittest
from unittest.mock import patch
from types import SimpleNamespace

import map_runtime_contract as runtime

ROOT = Path(__file__).resolve().parents[1]
FIXTURE = Path('D:/ea-games/simcity_offline/HalfCoast-JointTest-20261129')


class MapRuntimeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.base = (FIXTURE/'archive/SimCity-HalfCoast-8192-Frontage-ec73512e.exe').read_bytes()
        cls.proven = (FIXTURE/'SimCity/SimCity-HalfCoast-8192-Frontage.exe').read_bytes()
        assert runtime.sha(cls.proven) == 'e65cc90ed14fc7d3bad13b5293149ceb3f08129b6fbdfd28eb06cc60078eda0f'
        (ROOT/'tmp/map-runtime-contract-20261203').mkdir(parents=True,exist_ok=True)

    def test_reproduce_user_confirmed_runtime_exactly(self):
        self.assertEqual(runtime.build(self.base,[runtime.GOLDEN,0xD818B3A4]),self.proven)

    def test_multiple_new_maps_preserve_every_existing_environment(self):
        required = {runtime.GOLDEN,0xD818B3A4,0x12345678,0x87654321}
        candidate = runtime.build(self.base,required)
        self.assertEqual(runtime.supported(self.base,candidate),required)
        self.assertEqual(runtime.build(self.base,list(reversed(sorted(required)))),candidate)

    def test_unrelated_executable_changes_are_rejected(self):
        candidate = bytearray(self.proven);candidate[10000] ^= 1
        with self.assertRaisesRegex(ValueError,'runtimeUnsupported'):
            runtime.supported(self.base,bytes(candidate))
        with self.assertRaisesRegex(ValueError,'runtimeUnsupported'):
            runtime.supported(b'not the pinned baseline',self.proven)

    def test_prepare_is_additive_idempotent_and_does_not_touch_installation(self):
        with tempfile.TemporaryDirectory(dir=ROOT/'tmp/map-runtime-contract-20261203') as folder:
            game = Path(folder);data=game/'SimCityData';data.mkdir();(game/'SimCity').mkdir();(game/'archive').mkdir()
            exe=game/'SimCity/SimCity-HalfCoast-8192-Frontage.exe';exe.write_bytes(self.proven)
            baseline=game/'archive/SimCity-HalfCoast-8192-Frontage-ec73512e.exe';baseline.write_bytes(self.base)
            staging=game/'staging';staging.mkdir()
            cities=[{'environment':0x12345678,'width':8192,'height':8192}]
            plan=runtime.prepare(data,cities,staging)
            self.assertTrue(plan['changed']);self.assertEqual(exe.read_bytes(),self.proven)
            self.assertEqual(set(plan['environments']),{runtime.GOLDEN,0xD818B3A4,0x12345678})
            shutil.copyfile(plan['candidate'],exe)
            again=runtime.prepare(data,cities,staging)
            self.assertFalse(again['changed']);self.assertEqual(again['sha256'],plan['sha256'])

    def test_unverified_dimensions_fail_before_any_executable_access(self):
        with self.assertRaisesRegex(ValueError,'runtimeSizeUnsupported'):
            runtime.prepare(Path('missing'),[{'environment':1,'width':4096,'height':4096}],Path('missing'))
        self.assertIsNone(runtime.prepare(Path('missing'),[],Path('missing')))

    def test_apply_archives_and_verifies_runtime_and_refuses_a_running_game(self):
        with tempfile.TemporaryDirectory(dir=ROOT/'tmp/map-runtime-contract-20261203') as folder:
            game=Path(folder);data=game/'SimCityData';data.mkdir();(game/'SimCity').mkdir()
            exe=game/'SimCity/SimCity-HalfCoast-8192-Frontage.exe';exe.write_bytes(self.base)
            staging=game/'staging';staging.mkdir()
            plan=runtime.prepare(data,[{'environment':0xD818B3A4,'width':8192,'height':8192}],staging)
            with patch.object(runtime.subprocess,'run',return_value=SimpleNamespace(stdout=b'"SimCity-HalfCoast.exe","1"')):
                with self.assertRaisesRegex(ValueError,'runtimeGameRunning'):runtime.apply(plan)
            self.assertEqual(exe.read_bytes(),self.base)
            with patch.object(runtime.subprocess,'run',return_value=SimpleNamespace(stdout=b'')):
                runtime.apply(plan)
            self.assertEqual(exe.read_bytes(),self.proven)
            self.assertEqual(Path(plan['baseline']).read_bytes(),self.base)
            self.assertIn(plan['sha256'],(game/'MANIFEST.md').read_text(encoding='utf-8'))

    def test_shared_ui_uses_archive_ledger_and_checks_source_identity(self):
        with tempfile.TemporaryDirectory(dir=ROOT/'tmp/map-runtime-contract-20261203') as folder:
            game=Path(folder);data=game/'SimCityData';data.mkdir();stage=game/'stage';stage.mkdir()
            name='000_LauncherTweak.package';target=data/name;target.write_bytes(b'old')
            candidate=stage/name;candidate.write_bytes(b'merged')
            plan={'name':name,'directory':str(data),'candidate':str(candidate),'previousSha256':runtime.sha(b'old'),'sha256':runtime.sha(b'merged')}
            script=(ROOT/'scripts/archive_test_package.py').read_text(encoding='utf-8')
            with patch.object(runtime.subprocess,'run',return_value=SimpleNamespace(stdout=b'')):
                runtime.apply_ui([plan],script)
            self.assertEqual(target.read_bytes(),b'merged')
            self.assertTrue(list((game/'archive').glob('*.package')))
            self.assertIn(runtime.sha(b'merged')[:16],(game/'MANIFEST.md').read_text(encoding='utf-8'))
            with patch.object(runtime.subprocess,'run',return_value=SimpleNamespace(stdout=b'')):
                with self.assertRaisesRegex(ValueError,'runtimeChanged'):runtime.apply_ui([plan],script)


if __name__ == '__main__':
    unittest.main()

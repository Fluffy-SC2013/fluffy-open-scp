import hashlib,json,struct,tempfile,unittest
from pathlib import Path
import city_basic_behavior_audit as a
from city_snapshot_dump import DumpReader,slot_ref,stamp_key

def keyfield(pid,refs):return {pid:{'type':32,'flags':0x30,'value':refs}}
class AuditTests(unittest.TestCase):
 def test_inherited_templates_and_explicit_exclusion(self):
  parent='00B1B104:48E0C000:EBCE40EB';leaf='00B1B104:40E0C000:11111111'
  rows={parent:{'fields':keyfield('0A0209A5',[[0,0,0x75D22FD2]])},leaf:{'fields':keyfield('00B2CCCB',[[0x00B1B104,0x48E0C000,0xEBCE40EB]])}}
  f,owners,ch=a.effective(leaf,rows);self.assertEqual(set(a.classify(ch,f)[0]),{'residence','tourism'})
  f.update(keyfield('0A0209B2',[[0,0,0x75D22FD2]]));self.assertEqual(a.classify(ch,f)[0],['residence'])
 def test_missing_parent_and_cycle_do_not_silently_classify(self):
  key='00B1B104:40E0C000:00000001';rows={key:{'fields':keyfield('00B2CCCB',[[0,0,1]])}}
  with self.assertRaisesRegex(ValueError,'parent_cycle'):a.effective(key,rows)
  with self.assertRaises(KeyError):a.effective('absent',rows)
 def test_resources_alone_do_not_assign_behavior(self):
  self.assertEqual(a.classify(['00B1B104:40E0C000:12345678'],{'07E0AD23':{'type':32,'flags':0x30,'value':[[0,0,0x0439AD84]]}})[0],[])
 def test_capture_highest_script_and_payload_hash(self):
  with tempfile.TemporaryDirectory(prefix='openscp-city-audit-') as td:
   p=Path(td);rows=[]
   for version,parent in [(9,0x97E741B3),(10,0xEBCE40EB)]:
    name=f'SimCity-Scripts_{version}.package';raw=struct.pack('>IIHHIII',1,0x00B2CCCB,32,0x8000,parent,0x00B1B104,0x48E0C000)
    rows.append({'source':name,'tgi':'00B1B104:40E0C000:11111111','rawHex':raw.hex(),'sha256':hashlib.sha256(raw).hexdigest()})
   a.write(p/'package-identities.json',[{'path':r['source']} for r in rows]);(p/'all-package-properties.jsonl').write_text('\n'.join(json.dumps(r) for r in rows),encoding='utf-8')
   records,meta=a.load_properties(p);self.assertEqual(next(iter(records.values()))['source'],'SimCity-Scripts_10.package')
   rows[-1]['sha256']='0'*64;(p/'all-package-properties.jsonl').write_text('\n'.join(json.dumps(r) for r in rows),encoding='utf-8')
   with self.assertRaisesRegex(ValueError,'captured_property_hash'):a.load_properties(p)
 def test_nonatomic_and_long_gap_intervals_rejected(self):
  left={'tickBefore':1,'tickAfter':1,'sameTick':True,'stableUnitVector':True};right={**left,'tickBefore':10,'tickAfter':10}
  self.assertTrue(a.interval_allowed(left,right));self.assertFalse(a.interval_allowed(left,{**right,'sameTick':False}));self.assertFalse(a.interval_allowed(left,{**right,'tickBefore':256}))
 def test_unit_stamp_matches_even_or_odd_but_not_a_reused_slot(self):
  unit={'slot':4,'stamp':3,'id':'ABC','inactive':False};self.assertEqual(slot_ref(4,3,{4:unit}),unit)
  self.assertIsNone(slot_ref(4,2,{4:unit}));self.assertIsNone(slot_ref(-1,3,{4:unit}));self.assertNotEqual(stamp_key(unit),stamp_key({**unit,'stamp':4}))
 def test_minidump_cross_range_and_missing_address(self):
  with tempfile.TemporaryDirectory(prefix='openscp-dump-audit-') as td:
   p=Path(td)/'fixture.dmp';header=struct.pack('<6IQ',0x504D444D,0,1,32,0,0,0)
   directory=struct.pack('<III',9,48,44);table=struct.pack('<QQQQQQ',2,92,0x1000,4,0x1004,4)
   p.write_bytes(header+directory+table+b'ABCDEFGH');r=DumpReader(p)
   try:
    self.assertEqual(r.read(0x1002,4),b'CDEF')
    with self.assertRaisesRegex(ValueError,'address_missing'):r.read(0x1008,1)
    with self.assertRaisesRegex(ValueError,'read_size_limit'):r.read(0x1000,1048577)
   finally:r.close()
if __name__=='__main__':unittest.main()

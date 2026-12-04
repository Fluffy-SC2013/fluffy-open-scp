import struct,unittest
from city_transaction_contracts import rule_pointer,pool_read,continuity,cargo_families,decode_rule,residential_return_candidates

class Memory:
 def __init__(self):self.data={}
 def put(self,at,data):self.data.update({at+i:v for i,v in enumerate(data)})
 def read(self,at,n):return bytes(self.data[at+i] for i in range(n))
 def u32(self,at):return struct.unpack('<I',self.read(at,4))[0]

class ContractsTests(unittest.TestCase):
 def test_deque_partial_first_block_and_cross_block(self):
  r=Memory();rs=0x10000;block=0x20000;other=0x30000;table=0x40000
  r.put(rs+0x20,struct.pack('<4I',block+156,block,block+624,table))
  r.put(rs+0x30,struct.pack('<4I',other+312,other,other+624,table+4))
  r.put(table,struct.pack('<2I',block,other))
  self.assertEqual(rule_pointer(r,rs,0),block+156)
  self.assertEqual(rule_pointer(r,rs,3),other)
  self.assertEqual(rule_pointer(r,rs,4),other+156)
  for index in [-1,5]:
   with self.assertRaisesRegex(ValueError,'rule_index_bounds'):rule_pointer(r,rs,index)
  r.put(rs+0x20,struct.pack('<I',block+1))
  with self.assertRaisesRegex(ValueError,'rule_deque_bounds'):rule_pointer(r,rs,0)

 def test_pool_zero_offset_is_valid_but_nonempty_sentinel_is_rejected(self):
  r=Memory();r.put(0x10004,struct.pack('<III',0x20000,0x2000c,0x2000c));r.put(0x20000,b'123456789012')
  self.assertEqual(pool_read(r,0x10000,0,1,12),b'123456789012')
  self.assertEqual(pool_read(r,0x10000,-1,0,12),b'')
  for offset,count in [(-1,1),(1,1),(0,65536)]:
   with self.assertRaisesRegex(ValueError,'rule_pool_bounds'):pool_read(r,0x10000,offset,count,12)

 def test_same_slot_changed_generation_is_never_joined(self):
  a={'tick':1,'transactions':[{'slot':5,'stamp':2},{'slot':6,'stamp':4}]}
  b={'tick':2,'transactions':[{'slot':5,'stamp':4},{'slot':6,'stamp':4}]}
  result=continuity(a,b);self.assertEqual(result['same_generation_slots'],[6]);self.assertEqual(result['different_stamp'],1)

 def test_mixed_cargo_can_have_multiple_families_and_profit_needs_creator(self):
  t={'cargo':[{'name':'SimShopperW1','amount':1},{'name':'TouristW2','amount':1},{'name':'ProfitToken','amount':2}]}
  self.assertEqual(cargo_families(t),['shopper','tourist'])
  t['creator']={'classification':{'kinds':['industrial']}}
  self.assertEqual(cargo_families(t),['shopper','tourist','industrial_profit'])

 def test_runtime_record_layout_signed_amounts_and_transport_tail(self):
  r=Memory();rs=0x10000;block=0x20000;table=0x30000;pool=0x40000;plan=0x50000
  r.put(rs+0x20,struct.pack('<4I',block,block,block+624,table))
  r.put(rs+0x30,struct.pack('<4I',block+156,block,block+624,table))
  r.put(table,struct.pack('<I',block));r.put(rs+4,struct.pack('<III',pool,pool+12,pool+12))
  raw=bytearray(156);struct.pack_into('<I',raw,0,0x12345678);struct.pack_into('<ii',raw,12,0,1)
  struct.pack_into('<II',raw,60,1,30);struct.pack_into('<III',raw,132,plan,plan+12,plan+12)
  struct.pack_into('<II',raw,148,0x999,0x888);r.put(block,raw)
  r.put(pool,struct.pack('<Iii',7,1,-2));r.put(plan,struct.pack('<Iff',1,15,15))
  rule=decode_rule(r,rs,0,{'7':'test'})
  self.assertEqual(rule['operations'][0]['output'],-2);self.assertEqual(rule['max_apply'],30)
  self.assertEqual(rule['transport_id'],'00000999');self.assertEqual(rule['transport_ops'][0]['id'],'00000001')

 def test_return_plan_overlap_does_not_assert_arrival(self):
  tx={'slot':1,'stamp':2,'cargo_families':['shopper'],'cargo':[{'name':'HappinessToken','amount':1}],
    'creator':{'id':'R','classification':{'kinds':['residence']}},'source':{'id':'C','classification':{'kinds':['commercial']}},
    'transport_rule_index':9,'transport_rule_id':'A'}
  rules={'9':{'transport_ops':[{'id':'00000003'}]}};buildings={'R':{'sinks':[{'sink':3,'rule':4}]}}
  result=residential_return_candidates([tx],rules,buildings)
  self.assertEqual(result[0]['native_creator_receiver_candidates'],[{'sink':3,'rule':4}])
  self.assertIn('unobserved',result[0]['limit'])

if __name__=='__main__':unittest.main()

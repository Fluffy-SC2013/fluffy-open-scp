"""Decode already recorded Memory64 dumps; never opens a live process.

Retail offsets are shared with school_resource_watch and hero_villain_agent.
Transaction header is independently checked against cEcoTransaction_ord5399.h.
Requires stamp/slot agreement; does not reconstruct a transaction trajectory.
"""
import argparse,bisect,collections,json,struct
from pathlib import Path
from city_basic_behavior_audit import read,write,digest,ROOT

class DumpReader:
 def __init__(self,path):
  self.file=Path(path).open('rb');header=self.file.read(32)
  signature,version,count,directory,checksum,timestamp,flags=struct.unpack('<6IQ',header)
  if signature!=0x504D444D or count>1000:raise ValueError('unsupported_dump_header')
  self.timestamp=timestamp;self.file.seek(directory);streams=self.file.read(count*12);self.ranges=[]
  for kind,size,rva in struct.iter_unpack('<III',streams):
   if kind!=9:continue
   self.file.seek(rva);n,base=struct.unpack('<QQ',self.file.read(16))
   if n>100000:raise ValueError('memory_range_limit')
   for start,length in struct.iter_unpack('<QQ',self.file.read(n*16)):
    self.ranges.append((start,start+length,base));base+=length
  self.ranges.sort();self.starts=[r[0] for r in self.ranges]
  if not self.ranges:raise ValueError('no_Memory64List')
 def read(self,address,size):
  if size<0 or size>1048576:raise ValueError('read_size_limit')
  data=[]
  while size:
   i=bisect.bisect_right(self.starts,address)-1
   if i<0:raise ValueError('address_missing')
   start,end,offset=self.ranges[i]
   if not start<=address<end:raise ValueError('address_missing')
   n=min(size,end-address);self.file.seek(offset+address-start);chunk=self.file.read(n)
   if len(chunk)!=n:raise ValueError('truncated_memory')
   data.append(chunk);address+=n;size-=n
  return b''.join(data)
 def u32(self,at):return struct.unpack('<I',self.read(at,4))[0]
 def close(self):self.file.close()
def vector(r,at,stride,limit):
 a,b,c=struct.unpack('<III',r.read(at,12))
 if a<0x10000 or b<a or c<b or (b-a)%stride or (b-a)//stride>limit:raise ValueError(f'vector_bounds:{at:08X}')
 return a,(b-a)//stride
def rows(r,at,n,stride):
 for start in range(0,n,max(1,1048576//stride)):
  count=min(n-start,1048576//stride);data=r.read(at+start*stride,count*stride)
  for i in range(count):yield start+i,data[i*stride:(i+1)*stride]
def slot_ref(slot,stamp,units):
 u=units.get(slot)
 return u if u and u['stamp']==stamp and not u['inactive'] else None
def stamp_key(unit):return (unit['slot'],unit['stamp'],unit['id'])
def audit_dump(capture,out,name,classifications,names):
 status=read(capture/'status.json');r=DumpReader(capture/name);g=status['game'];errors=[]
 try:
  scripts=r.u32(g+0x10);resource_start,n=vector(r,scripts+0x90,8,100000)
  resources={index:f'{iid:08X}' for _,raw in rows(r,resource_start,n,8) for iid,index in [struct.unpack('<Ii',raw)]}
  a,n=vector(r,scripts+0x194,8,100000);entry_ids={iid:idx for _,raw in rows(r,a,n,8) for iid,idx in [struct.unpack('<Ii',raw)]}
  def bins(address):
   start,count=vector(r,address,12,65535);result=[]
   for _,raw in rows(r,start,count,12):
    idx,link,amount,capacity=struct.unpack('<hHii',raw)
    if idx not in resources:raise ValueError(f'resource_index:{idx}')
    rid=resources[idx];result.append({'id':rid,'name':names.get(str(int(rid,16))),'amount':amount,'capacity':capacity})
   return result
  unit_start,n=vector(r,g+0x554,0x380,100000);stamp_start,sn=vector(r,g+0x584,4,100000)
  if n!=sn:raise ValueError('unit_stamp_size')
  stamps=struct.unpack('<'+'I'*n,r.read(stamp_start,n*4));units={};entry_mismatches=[]
  for slot,raw in rows(r,unit_start,n,0x380):
   iid=f'{struct.unpack_from("<I",raw,12)[0]:08X}';inactive=bool(raw[0x65]) or iid=='00000000';entry=struct.unpack_from('<i',raw)[0]
   if not inactive and entry_ids.get(int(iid,16))!=entry:entry_mismatches.append({'slot':slot,'id':iid,'entry':entry,'registry':entry_ids.get(int(iid,16))})
   unit={'slot':slot,'stamp':stamps[slot],'id':iid,'inactive':inactive,'entry_index_from_record0':entry,'classification':classifications.get(iid),
      'control_flags':f'{struct.unpack_from("<Q",raw,0x200)[0]:016X}','bound_transaction':struct.unpack_from('<i',raw,0x358)[0]}
   try:unit['bins']=bins(unit_start+slot*0x380+0x210)
   except ValueError as e:unit['bin_error']=str(e);errors.append({'unit':slot,'error':str(e)})
   units[slot]=unit
  ta,tn=vector(r,g+0x166c,0xc8,1000000);sa,sn=vector(r,g+0x165c,4,1000000)
  if tn!=sn:raise ValueError('transaction_stamp_size')
  ts=[struct.unpack('<I',raw)[0] for _,raw in rows(r,sa,sn,4)]
  transactions=[];count=collections.Counter();actor_resources=collections.Counter()
  for slot,raw in rows(r,ta,tn,0xc8):
   if ts[slot]&1:count['inactive_slots']+=1;continue
   count['active_slots']+=1;entry,handler,cs,ct,ss,st,rule=struct.unpack_from('<iIiIiIi',raw)
   creator=slot_ref(cs,ct,units);source=slot_ref(ss,st,units)
   count['valid_creator_refs']+=int(creator is not None);count['valid_source_refs']+=int(source is not None)
   try:cargo=bins(ta+slot*0xc8+0x1c)
   except ValueError as e:errors.append({'transaction':slot,'error':str(e)});continue
   positive=[b for b in cargo if b['amount']>0]
   for b in positive:actor_resources[b['name'] or b['id']]+=1
   def actor(u):return {k:u[k] for k in ['slot','stamp','id','classification']} if u else None
   transactions.append({'slot':slot,'stamp':ts[slot],'transport_entry_index':entry,'handler':f'{handler:08X}','rule_index_unresolved':rule,
      'creator_ref':[cs,ct],'source_ref':[ss,st],'creator':actor(creator),'source':actor(source),'cargo':positive,
      'bound_at_units':[u['slot'] for u in units.values() if not u['inactive'] and u['bound_transaction']==slot]})
  report={'file':str(capture/name),'sha256':digest(capture/name),'dump_header_timestamp':r.timestamp,'tick':r.u32(g+0x17a0),
    'scope':'single recorded full-memory dump; not an atomic freeze or movement trace','active_units':sum(not u['inactive'] for u in units.values()),
    'entry_index_mismatches':entry_mismatches,'odd_unit_stamps_not_treated_as_inactive':sum(bool(u['stamp']&1) and not u['inactive'] for u in units.values()),'transaction_counts':dict(count),
    'positive_cargo_resources_by_transaction_count':dict(actor_resources),'global_flags':f'{struct.unpack("<Q",r.read(g+0x530,8))[0]:016X}',
    'global_bins':bins(g+0x478),'units':list(units.values()),'transactions':transactions,'errors':errors,
   'limits':['References are stamp-checked within this dump; no cross-dump transaction identity or route history is inferred.',
      'Unit stamps are not tested for even/odd activity; slot arrays for transactions have a separate allocation convention.',
      'Rule indices may refer to specialized runtime clones; they remain unresolved, not mapped by an assumed original AEB ordinal.',
      'Cargo stocks and source/creator roles show a state, not a successful arrival, rule execution or commercial cause.']}
  write(out/(name.replace('.dmp','')+'-decoded.json'),report)
  print(json.dumps({k:report[k] for k in ['file','tick','active_units','transaction_counts','entry_index_mismatches','errors']}),flush=True)
  return report
 finally:r.close()
def main(capture,out):
 classifications=read(out/'classifications.json');names=read(ROOT/'src-tauri/resources/sc5/behavior-bin-catalog.json')['names']
 reports=[audit_dump(capture,out,name,classifications,names) for name in ['initial-full-memory.dmp','final-full-memory.dmp']]
 # Compare only stamped identities that exist in both dumps.
 old={stamp_key(u):u for u in reports[0]['units'] if not u['inactive']};new={stamp_key(u):u for u in reports[1]['units'] if not u['inactive']}
 write(out/'dump-comparison-scope.json',{'ticks':[r['tick'] for r in reports],'stable_stamped_unit_identities':len(old.keys()&new.keys()),
   'same_slot_id_changed_stamp':len({(u['slot'],u['id']) for u in old.values()}&{(u['slot'],u['id']) for u in new.values()})-len(old.keys()&new.keys()),
   'limits':'No transaction path is reconstructed across dumps; JSONL frames have no per-frame unit stamp.'})
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('--capture',type=Path,required=True);p.add_argument('--out',type=Path,required=True);a=p.parse_args();main(a.capture,a.out)

"""Resolve transport-bound rules in archived dumps; no process access or hooks.

The transport's mRuleIndex describes its configured transport operations, not
the rule currently executing. Cross-dump generations are never joined by slot.
"""
import argparse,collections,struct
from pathlib import Path
from city_basic_behavior_audit import ROOT,read,write,digest
from city_snapshot_dump import DumpReader,vector

SOURCE=Path('D:/ea-games/simcity_dev/new-cource/SimCity2013-source-tree')
EVIDENCE=[
 'include/GB/cEcoRuleSet_ord5207.h','include/GB/cEcoUnitRule_ord5221.h',
 'src/GB/cEcoGameScripts/UnitRuleFromIndex.c','src/GB/cEcoGameScripts/IndexFromUnitRuleID.c',
 'src/GB/cEcoRuleSet/IndexForSpecialisedUnitRule.c','src/anonymous/SpecialiseUnitRule.c',
 'src/GB/cSlotArrayRefBase/ReleaseSlot.c','src/GB/cSlotArrayRefBase/NewSlot.c',
 'src/GB/cSlotArrayRefBase/InvalidateSlotRefs.c','src/GB/cEcoGame/DoRedirectTransaction.c',
 'src/GB/cEcoGame/DoRevertTransaction.c','src/GB/cEcoGame/DoDestroyTransaction.c',
 'src/GB/cEcoGame/SlotFromTransactionRef.c','src/GB/cEcoGame/RunTransactionOps.c',
 'src/GB/cEcoGame/SendTransaction.c','src/GB/GetNextDestinations.c','src/GB/GetInitialDestinations.c',
]

def rule_pointer(r,rule_set,index):
 # Same deque layout as school_timed_watch.rule_pointer, independently bounded.
 a=struct.unpack('<4I',r.read(rule_set+0x20,16));b=struct.unpack('<4I',r.read(rule_set+0x30,16))
 for current,begin,end,node in (a,b):
  if begin<0x10000 or node<0x10000 or end-begin!=624 or not 0<=current-begin<624 or (current-begin)%156:
   raise ValueError('rule_deque_bounds')
 distance=b[3]-a[3]
 if distance<0 or distance%4 or distance>1000000:raise ValueError('rule_deque_map_bounds')
 first=(a[0]-a[1])//156;count=distance+(b[0]-b[1])//156-first
 if not 0<=index<count:raise ValueError('rule_index_bounds')
 pos=first+index;block=r.u32(a[3]+(pos//4)*4)
 if block<0x10000:raise ValueError('rule_block_null')
 return block+(pos%4)*156

def pool_read(r,rule_set,offset,count,width):
 if count==0:return b''
 start,size=vector(r,rule_set+4,1,67108864)
 if offset<0 or count<0 or count>65535 or offset+count*width>size:raise ValueError('rule_pool_bounds')
 return r.read(start+offset,count*width)

def decode_rule(r,rule_set,index,names):
 ptr=rule_pointer(r,rule_set,index);raw=r.read(ptr,156);words=struct.unpack('<39I',raw)
 ops=[]
 for scope in range(4):
  offset,count=struct.unpack_from('<ii',raw,12+scope*8)
  for rid,amount,output in struct.iter_unpack('<Iii',pool_read(r,rule_set,offset,count,12)):
   ops.append({'scope':scope,'resource':rid,'name':names.get(str(rid)),'input':amount,'output':output})
 ta,tb,tc=struct.unpack_from('<III',raw,132)
 if not(ta<=tb<=tc) or (tb-ta)%12 or (tb-ta)//12>65535:raise ValueError('transport_ops_bounds')
 transport=[{'id':f'{rid:08X}','life':[a,b]} for rid,a,b in struct.iter_unpack('<Iff',r.read(ta,tb-ta))] if tb>ta else []
 return {'id':f'{words[0]:08X}','pointer':f'{ptr:08X}','raw_hex':raw.hex(),
   'operations':ops,'min_apply':words[15],'max_apply':words[16],
   'success':f'{words[19]:08X}','failure':f'{words[23]:08X}',
   'transport_ops':transport,'transport_id':f'{words[37]:08X}','handler_id':f'{words[38]:08X}'}

def continuity(old,new):
 a={t['slot']:t for t in old['transactions']};b={t['slot']:t for t in new['transactions']}
 overlap=sorted(a.keys()&b.keys());same=[s for s in overlap if a[s]['stamp']==b[s]['stamp']]
 return {'ticks':[old['tick'],new['tick']],'active_slot_overlap':len(overlap),'same_slot_and_stamp':len(same),
   'different_stamp':len(overlap)-len(same),'same_generation_slots':same,
   'limit':'Changed stamp may mean release/reallocation or transport-entry redirect invalidation. Neither lineage nor trip outcome follows from slot reuse.'}

def cargo_families(tx):
 cargo={b['name']:b['amount'] for b in tx['cargo'] if b['name']}
 labels=[]
 if any(cargo.get('SimShopperW'+str(i),0)>0 for i in [1,2,3]):labels.append('shopper')
 if any(cargo.get('TouristW'+str(i),0)>0 for i in [1,2,3]):labels.append('tourist')
 if cargo.get('Freight',0)>0:labels.append('freight')
 creator=set(((tx.get('creator') or {}).get('classification') or {}).get('kinds',[]))
 if cargo.get('ProfitToken',0)>0 and 'industrial' in creator:labels.append('industrial_profit')
 return labels

def residential_return_candidates(txs,rules,buildings):
 result=[]
 for t in txs:
  cargo={b['name']:b['amount'] for b in t['cargo']}
  creator=t.get('creator') or {};source=t.get('source') or {}
  if 'shopper' not in t['cargo_families'] or cargo.get('HappinessToken',0)<=0:continue
  if 'residence' not in (creator.get('classification') or {}).get('kinds',[]):continue
  if 'commercial' not in (source.get('classification') or {}).get('kinds',[]):continue
  b=buildings.get(creator['id']);plan=rules[str(t['transport_rule_index'])]['transport_ops']
  ids={int(o['id'],16) for o in plan}
  matches=[s for s in (b or {}).get('sinks',[]) if s['sink'] in ids]
  result.append({'slot':t['slot'],'stamp':t['stamp'],'transport_rule_id':t['transport_rule_id'],
    'creator_id':creator['id'],'source_id':source['id'],'native_creator_receiver_candidates':matches,
    'limit':'Native static mount and current transport plan overlap; target selection, arrival, eligibility and rule execution are unobserved.'})
 return result

def resolve_dump(capture,out,d,names,static):
 r=DumpReader(Path(d['file']));g=read(capture/'status.json')['game'];resolved={};sets=[];txs=[]
 try:
  start,n=vector(r,r.u32(g+16)+0x5c,4,64)
  for i in range(n):
   rs=r.u32(start+i*4);m,count=vector(r,rs+0x74,8,100000);base={};mismatches=[]
   for off in range(count):
    rid,idx=struct.unpack('<Ii',r.read(m+off*8,8));actual=r.u32(rule_pointer(r,rs,idx))
    if actual!=rid:mismatches.append({'id':rid,'index':idx,'actual':actual})
    base.setdefault(rid,[]).append(idx)
   if mismatches:raise ValueError(f'base_registry_mismatch:{i}')
   sets.append({'index':i,'pointer':f'{rs:08X}','base_id_map':base,'verified_id_map_entries':count})
  for tx in d['transactions']:
   index=tx['rule_index_unresolved']
   if index<0:raise ValueError('negative_transport_rule_index')
   si,local=index>>20,index&0xfffff
   if si>=n:raise ValueError('rule_set_index_bounds')
   if str(index) not in resolved:
    rs=int(sets[si]['pointer'],16);rule=decode_rule(r,rs,local,names);rid=int(rule['id'],16)
    base_indices=sets[si]['base_id_map'].get(rid,[])
    if len(base_indices)!=1:raise ValueError(f'base_id_ambiguous:{si}:{rid:08X}')
    base=decode_rule(r,rs,base_indices[0],names)
    compare_fields=['operations','min_apply','max_apply','transport_ops','transport_id','handler_id','success','failure']
    differences={k:{'base':base[k],'runtime':rule[k]} for k in compare_fields if rule[k]!=base[k]}
    candidates=static.get(rule['id'],[])
    resolved[str(index)]={**rule,'set_index':si,'local_index':local,'base_local_index':base_indices[0],
       'specialized_record':local!=base_indices[0],'selected_field_differences_from_runtime_base':differences,
       'static_id_candidates':candidates}
   txs.append({**tx,'transport_rule_index':index,'transport_rule_id':resolved[str(index)]['id'],
     'cargo_families':cargo_families(tx)})
  summaries={}
  for family in ['shopper','tourist','freight','industrial_profit']:
   group=[t for t in txs if family in t['cargo_families']];counts=collections.Counter(t['transport_rule_id'] for t in group)
   summaries[family]={'transactions':len(group),'transport_rule_counts':dict(counts.most_common()),
      'examples':[{k:t[k] for k in ['slot','stamp','creator_ref','source_ref','transport_rule_id','cargo']} for t in group[:3]]}
  result={'tick':d['tick'],'dump_sha256_recorded':d['sha256'],'decoded_input_sha256':digest(out/(Path(d['file']).stem+'-decoded.json')),
   'transaction_count':len(txs),'resolved_rule_variants':len(resolved),'rule_sets_checked':len(sets),
   'base_id_map_entries_checked':sum(s['verified_id_map_entries'] for s in sets),
   'rule_sets':[{k:v for k,v in s.items() if k!='base_id_map'} for s in sets],
   'rules':resolved,'cargo_summary':summaries,'transactions':txs}
  buildings={b['tgi'].split(':')[-1]:b for b in read(ROOT/'tmp/building-behavior-contracts-20261128/buildings.json')}
  result['residential_return_candidates']=residential_return_candidates(txs,resolved,buildings)
  result['specialized_rule_variants']=sum(v['specialized_record'] for v in resolved.values())
  result['variants_with_selected_field_changes']=sum(bool(v['selected_field_differences_from_runtime_base']) for v in resolved.values())
  write(out/(Path(d['file']).stem+'-transaction-contracts.json'),result)
  return result
 finally:r.close()

def main(capture,out):
 prior=read(out/'four-behavior-findings.json')
 for item in prior['static_artifact_identities']+prior['derived_input_hashes']:
  if digest(Path(item['path']))!=item['sha256']:raise ValueError('prior_analysis_input_changed:'+item['path'])
 names=read(ROOT/'src-tauri/resources/sc5/behavior-bin-catalog.json')['names'];static=collections.defaultdict(list)
 for library,rules in read(ROOT/'tmp/building-behavior-contracts-20261128/rules.json').items():
  for rule in rules.values():static[f'{rule["id"]:08X}'].append({'library':library,'operations':rule['operations'],'transport_ops':rule['transport_ops']})
 decoded=[read(out/name) for name in ['initial-full-memory-decoded.json','final-full-memory-decoded.json']]
 for d in decoded:
  if digest(Path(d['file']))!=d['sha256']:raise ValueError('archived_dump_identity_changed')
 reports=[resolve_dump(capture,out,d,names,static) for d in decoded]
 result={'continuity':continuity(*decoded),'dumps':[{k:d[k] for k in ['tick','transaction_count','resolved_rule_variants','base_id_map_entries_checked','cargo_summary','specialized_rule_variants','variants_with_selected_field_changes','residential_return_candidates']} for d in reports],
   'source_evidence':[{'path':str(SOURCE/p),'sha256':digest(SOURCE/p)} for p in EVIDENCE],
   'probe_sha256':digest(Path(__file__)),
   'input_identities':[{'path':str(ROOT/p),'sha256':digest(ROOT/p)} for p in [
     'tmp/building-behavior-contracts-20261128/buildings.json','tmp/building-behavior-contracts-20261128/rules.json',
     'src-tauri/resources/sc5/behavior-bin-catalog.json']],
   'limits':['mRuleIndex is the transport operation configuration, not an executing-unit-rule program counter.',
     'Same slot/stamp continuity still requires a common session and unbroken collection evidence; sparse snapshots do not establish route events.',
     'Base versus specialized selected-field comparison does not compare every rule field or prove behavioral equivalence.',
     'No live game access, event hooks or package changes were performed.']}
 write(out/'transaction-contract-findings.json',result)
 print('continuity',result['continuity'])
 for d in result['dumps']:
  print('tick',d['tick'],'tx',d['transaction_count'],'rules',d['resolved_rule_variants'],'registry checks',d['base_id_map_entries_checked'])
  for k,v in d['cargo_summary'].items():print(k,v['transactions'],v['transport_rule_counts'])

if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('--capture',type=Path,required=True);p.add_argument('--out',type=Path,required=True);a=p.parse_args();main(a.capture,a.out)

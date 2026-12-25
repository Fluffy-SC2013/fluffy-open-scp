"""Join audited capture states with version-matched static business anchors."""
import argparse,collections,struct,sys
from pathlib import Path
from city_basic_behavior_audit import read,write,digest,basename,R,C,I,TOWER_R,ROOT,METRICS

def kinds(actor):return set(((actor or {}).get('classification') or {}).get('kinds',[]))
def anchors(row):return {v for e in (row['classification'] or {}).get('evidence',[]) for v in e.get('template_or_unit_anchors',[])}
def stock_summary(rows,metrics):
 result={}
 for name in metrics:
  values=[b for r in rows for b in r['bins'].values() if b.get('name')==name]
  if values:result[name]={'tracks_with_bin':len(values),'positive_tracks':sum(b['max']>0 for b in values),'changing_tracks':sum(b['min']!=b['max'] for b in values),
    'min':min(b['min'] for b in values),'max':max(b['max'] for b in values),'capacity_values':sorted({v for b in values for v in b['capacities']})}
 return result
def compare(capture,out):
 summary=read(out/'summary.json');rows=read(out/'units.json');frames=read(out/'frames.json');intervals=read(out/'net-intervals.json')
 assert summary['actual_samples']==summary['status_samples']==len(frames)
 assert frames[-1]['tickAfter']==read(capture/'status.json')['lastTick']
 inputs=read(capture/'package-identities.json');static=read(ROOT/'tmp/building-behavior-contracts-20261128/summary.json')
 current={basename(i['path']):i for i in static['inputs']};matches=[]
 for name in ['SimCity-Scripts_287520926.package','SimCityDLCEP1-Scripts_287520926.package']:
  captured=[i for i in inputs if basename(i['path'])==name];assert len(captured)==1
  assert captured[0]['sha256']==current[name]['sha256']==digest(Path(current[name]['path']));matches.append({'name':name,'sha256':captured[0]['sha256'],'captured_and_static_inputs_match':True})
 cohorts={
  'residence_ground':[r for r in rows if anchors(r)&R],
  'residence_tower':[r for r in rows if r['id'] in TOWER_R],
  'commercial_ground':[r for r in rows if anchors(r)&C],
  'industrial_ground':[r for r in rows if anchors(r)&I],
  'tourism_non_rci_native':[r for r in rows if 'tourism' in kinds(r) and not anchors(r)&C and '-Scripts_' in (r['classification'] or {}).get('source','')],
  'historical_custom':[r for r in rows if basename((r['classification'] or {}).get('source','')).startswith('000_')],
 }
 cohort_results={}
 for name,units in cohorts.items():
  cohort_results[name]={'tracks':len(units),'unique_unit_ids':sorted({u['id'] for u in units}),
   'template_anchors':dict(collections.Counter(v for r in units for v in anchors(r)&(R|C|I))),
   'stocks':stock_summary(units,set(sum(METRICS.values(),[]))),
   'example_tracks':[{'slot':r['slot'],'id':r['id'],'name':r['classification']['name'],'source':r['classification']['source'],'parameters':r['classification']['parameters']} for r in units[:5]]}
 clocks=[f['clock'] for f in frames];wraps=sum(b<a for a,b in zip(clocks,clocks[1:]));duration=clocks[-1]-clocks[0]+wraps*86400
 dump_results=[]
 for name in ['initial-full-memory-decoded.json','final-full-memory-decoded.json']:
  d=read(out/name);assert not d['errors'] and not d['entry_index_mismatches']
  assert d['transaction_counts']['active_slots']==d['transaction_counts']['valid_creator_refs']==d['transaction_counts']['valid_source_refs']
  stats=collections.Counter();examples={}
  for t in d['transactions']:
   cargo={b['name']:b['amount'] for b in t['cargo'] if b['name']};shopper=any(cargo.get('SimShopperW'+str(i),0)>0 for i in [1,2,3])
   checks={
    'shopper_cargo_transactions':shopper,
    'shopper_with_happiness':shopper and cargo.get('HappinessToken',0)>0,
    'R_creator_C_source_shopper_with_happiness':shopper and cargo.get('HappinessToken',0)>0 and 'residence' in kinds(t['creator']) and 'commercial' in kinds(t['source']),
    'R_creator_R_source_shopper_money_no_happiness':shopper and cargo.get('MoneyToken',0)>0 and cargo.get('HappinessToken',0)==0 and 'residence' in kinds(t['creator']) and 'residence' in kinds(t['source']),
    'freight_cargo_transactions':cargo.get('Freight',0)>0,
    'I_creator_freight_cargo':cargo.get('Freight',0)>0 and 'industrial' in kinds(t['creator']),
    'I_creator_C_source_profit_cargo':cargo.get('ProfitToken',0)>0 and 'industrial' in kinds(t['creator']) and 'commercial' in kinds(t['source']),
    'tourist_cargo_transactions':any(cargo.get('TouristW'+str(i),0)>0 for i in [1,2,3]),
    'tourist_cargo_from_commercial_or_landmark':any(cargo.get('TouristW'+str(i),0)>0 for i in [1,2,3]) and bool(kinds(t['source'])&{'commercial','tourism'}),
   }
   for label,value in checks.items():
    if value:stats[label]+=1;examples.setdefault(label,{'slot':t['slot'],'stamp':t['stamp'],'creator_ref':t['creator_ref'],'source_ref':t['source_ref'],
        'creator_id':t['creator']['id'],'source_id':t['source']['id'],'cargo':t['cargo'],'rule_index_unresolved':t['rule_index_unresolved']})
  dump_results.append({'tick':d['tick'],'file':d['file'],'sha256':d['sha256'],'active_units':d['active_units'],'transaction_counts':d['transaction_counts'],'phase_stock_counts':dict(stats),'examples':examples,
    'global_stocks':[b for b in d['global_bins'] if b['name'] in ['HappinessFromShop','TotalResidents','TotalShoppers','Freight','TouristW1','TouristW2','TouristW3']]})
 raw_rules=read(ROOT/'tmp/building-behavior-contracts-20261128/rules.json');names=read(ROOT/'src-tauri/resources/sc5/behavior-bin-catalog.json')['names'];core=[]
 for label,ids in [('residence',['07A49947','7A41EB3A','104D6998','88D12BAC']),('commercial',['DF11DD1F','693772AB','9D3A54DC','2D0AB10A','6A449AC0']),('industrial',['11514BA4','722BAA7C','CC81DEE2','B28602D7']),('tourism',['64E8EB50','64E8EB51','64E8EB52'])]:
  for rid in ids:
   matched=[r for lib in raw_rules.values() for r in lib.values() if r['id']==int(rid,16)];assert len(matched)==1
   r=matched[0];core.append({'family':label,'rule':rid,'raw_flags':f'{r["raw"][1]:08X}','operations':[{**o,'name':names.get(str(o['resource']))} for o in r['operations']],
       'property_ops':r['properties'],'from_bin_ops':r['from_bin_ops'],'success':f'{r["raw"][19]:08X}','failure':f'{r["raw"][23]:08X}',
       'limit':'base rule definitions only; per-instance runtime specialization and execution not reconstructed'})
 residence_keys={f'{r["slot"]}:{r["id"]}' for r in cohorts['residence_ground']}
 local_gains=[v for v in intervals if v['track'] in residence_keys and any(c['name']=='HappinessFromShop' and c['delta']>0 for c in v['changes'])]
 # Only the control-prefix pool is read with the historical parser. Its known
 # transport-tail naming error is not used here; the record/pool boundaries
 # were independently checked by the Rust probe.
 sys.path.insert(0,str(ROOT/'tmp/school-dissection'))
 from parse_rules import parse_aeb
 from package_io import index
 package=Path(current['SimCity-Scripts_287520926.package']['path'])
 assert digest(package)==matches[0]['sha256']
 aebs=[parse_aeb(e.read()) for e in index(package) if e.key[0]==0x08068AEB];assert len(aebs)==1
 pool=aebs[0]['pool'];gates=[]
 for rid in ['07A49947','7A41EB3A']:
  r=raw_rules['SimCity'][str(int(rid,16))];offset=r['raw'][13]
  local_mask,local_expected,_,_=struct.unpack_from('<4Q',pool,offset)
  custom=next(u for u in rows if u['id']=='08087D40')
  results=[{'flags':f,'passes_local_mask':(int(f,16)&local_mask)==local_expected,'mismatch_bits':[bit for bit in range(64) if (((int(f,16)&local_mask)^local_expected)>>bit)&1]} for f in custom['control_flags']]
  gates.append({'unit':'08087D40','rule':rid,'local_mask':f'{local_mask:016X}','local_expected':f'{local_expected:016X}','states':results,
                'limit':'Local control-mask test only; not full CanRunRule or diagnosis of a later package.'})
 result={'scope':'state snapshots and version-matched static contracts; not a diagnosis of current deployed custom buildings',
    'matched_rule_package_inputs':matches,'cohorts':cohort_results,'game_clock_wraps':wraps,'observed_clock_span_seconds':duration,
    'ground_residence_unit_intervals_with_shop_happiness_gain':len(local_gains),'shop_happiness_gain_examples':local_gains[:5],
    'historical_peace_residence_local_gate_checks':gates,
    'dump_business_stocks':dump_results,'core_rule_definitions':core,
    'limits':summary['limits']+['No city-name/save-GUID binding was recorded; scope uses the capture session and decoded game object.',
     'A shopper with happiness and a commercial source is a compatible state, not proof of a unique payment rule or successful home receipt.',
     'Freight stock, transport cargo and HotItems retail replenishment are separate contracts; no direct one-for-one conversion is assumed.'],
    'analysis_sources':[{'path':str(ROOT/'probes/runtime'/name),'sha256':digest(ROOT/'probes/runtime'/name)} for name in ['city_basic_behavior_audit.py','city_snapshot_dump.py','city_basic_behavior_compare.py','test_city_basic_behavior_audit.py']],
    'derived_input_hashes':[{'path':str(out/name),'sha256':digest(out/name)} for name in ['summary.json','units.json','net-intervals.json','initial-full-memory-decoded.json','final-full-memory-decoded.json']]}
 source=Path('D:/ea-games/simcity_dev/new-cource/SimCity2013-source-tree')
 result['native_source_evidence']=[{'path':str(source/name),'sha256':digest(source/name)} for name in [
   'include/GB/cEcoTransaction_ord5399.h','src/GB/cEcoGame/SlotFromUnitRef.c','src/GB/cEcoGame/UnitIsValid.c',
   'src/GB/cSlotArrayRefBase/IsValid.c','src/GB/cEcoUnit/CanRunRule.c','src/GB/BinRuleCount.c','src/GB/ApplyAmountsFromBins.c']]
 result['static_artifact_identities']=[{'path':str(ROOT/name),'sha256':digest(ROOT/name)} for name in [
   'tmp/building-behavior-contracts-20261128/summary.json','tmp/building-behavior-contracts-20261128/rules.json',
   'src-tauri/resources/sc5/behavior-bin-catalog.json','tmp/behavior-taxonomy-20261128/registry-names.json']]
 result['verification']={'capture_sample_count_and_last_tick_match_status':True,'current_original_scripts_match_capture_hashes':True,
    'dump_nonzero_unit_entry_registry_matches':True,'dump_creator_source_stamp_checks':True,
    'no_game_or_save_mutation':'offline read-only code path; original inputs were opened only for reading'}
 write(out/'four-behavior-findings.json',result)
 print('cohorts',{k:v['tracks'] for k,v in cohort_results.items()},'game_clock_span',round(duration),'R_shop_happiness_gains',len(local_gains))
 for d in dump_results:print('dump',d['tick'],d['phase_stock_counts'])
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('--capture',type=Path,required=True);p.add_argument('--out',type=Path,required=True);a=p.parse_args();compare(a.capture,a.out)

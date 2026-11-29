"""Offline captured-city R/C/I/tourism audit. Never attaches to a process.

python probes/runtime/city_basic_behavior_audit.py --capture <directory> --out <tmp>
Uses captured property rawHex and capture-time package identities, not current mods.
Slot+ID keys are observation tracks, not stamped UnitRefs or agent trajectories.
"""
from __future__ import annotations
import argparse,collections,datetime,hashlib,json,statistics,struct,sys
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/'investigation/sc5-asset-packager-0.8.0/engine'))
from inspect_park_route import parse as parse_property

R={'2BD3221D','2BD0E3B2','EBCE40EB','513BE7DA','513E2625','1140004C','CAC4879B','CACB43D4','0AC9698D'}
C={'97E741B3','97EDFDCC','66549E0C','664C4FF3','A64EF29A','7F496E35','BF4794EA','BF455583'}
I={'0846121C','483FBB03','608C65C3','20944FDC','9FC315E2','DFC5B88D'}
TOWER_R={'93E3DB12','E41C0CB3','2B0E9B85','30857CEE'}
TOWER_C={'BBF5B017','4FE60F90','8A807C96','29CF9867'}
TOURISM={'75D22FD0','75D22FD1','75D22FD2','02E94AD8'}
METRICS={
 'residence':['TotalResidents','ResidentWorkerW1','ResidentWorkerW2','ResidentWorkerW3','ResidentShopperW1','ResidentShopperW2','ResidentShopperW3','TotalResidentWorkersW1','TotalResidentShoppersW1','HappinessToken','HappinessFromShop','SadnessFromNoShop','MoneyToken','Kid','Student'],
 'commercial':['TotalWorkers','TotalShoppers','OpenShoppers','ShoppersNeeded','HotItemsW1','HotItemsW2','HotItemsW3','ProfitToken','HappinessFromCustomers','HappinessFromTouristCustomers','MoneyToken'],
 'industrial':['TotalWorkers','Freight','ProfitToken','OreRaw','OilCrude','Processor','FreightProduced','FreightToSend'],
 'tourism':['TouristW1','TouristW2','TouristW3','TotalGuests','OpenGuestsW1','OpenGuestsW2','OpenGuestsW3','SouvenirsW1','SouvenirsW2','SouvenirsW3','IncomeFromLandMarks','IncomeFromTourism','AttractionLevel'],
 'shared':['Power','Water','Sewage','Garbage','Abandoned','Rubble','UnderConstruction','Vacant','Density','Wealth','OpenForBusiness','ActiveBuilding'],
}
def digest(path):
 h=hashlib.sha256()
 with Path(path).open('rb') as f:
  for block in iter(lambda:f.read(1024*1024),b''):h.update(block)
 return h.hexdigest()
def read(path):return json.loads(Path(path).read_text(encoding='utf-8'))
def write(path,data):Path(path).write_text(json.dumps(data,ensure_ascii=False,indent=2),encoding='utf-8')
def json_lines(path):
 with Path(path).open(encoding='utf-8') as stream:
  for line in stream:yield json.loads(line)
def basename(path):return path.replace('\\','/').split('/')[-1]
def key_refs(fields,pid):
 p=fields.get(pid)
 if not p or p['type']!=32:return []
 v=p['value'];return v if p['flags']&0x30 else [v]
def effective(key,records,trail=()):
 if key in trail:raise ValueError('parent_cycle:'+key)
 if len(trail)>128:raise ValueError('parent_depth')
 if key not in records:raise KeyError('missing_parent:'+key)
 r=records[key];f={};owners={};chain=[key]
 refs=key_refs(r['fields'],'00B2CCCB')
 if refs:
  t,g,i=refs[0];parent=f'{t or 0x00B1B104:08X}:{g or int(key.split(":")[1],16):08X}:{i:08X}'
  f,owners,pc=effective(parent,records,trail+(key,));f=f.copy();owners=owners.copy();chain+=pc
 for h,p in r['fields'].items():f[h]=p;owners[h]=key
 return f,owners,chain
def classify(chain,fields):
 ids={k.split(':')[-1] for k in chain};bundles={v[2] for h in ['0A0209A2','0A0209A3','0A0209A4','0A0209A5'] for v in key_refs(fields,h)}
 excluded={v[2] for v in key_refs(fields,'0A0209B2')};bundles-=excluded
 kinds=[];evidence=[]
 for label,anchors in [('residence',R|TOWER_R),('commercial',C|TOWER_C),('industrial',I)]:
  hit=sorted(ids&anchors)
  if hit:kinds.append(label);evidence.append({'kind':label,'template_or_unit_anchors':hit})
 resident_providers=sorted(f'{v:08X}' for v in bundles if f'{v:08X}' in {'999F8484','999F8485','999F8486'})
 if resident_providers and 'residence' not in kinds:
  kinds.append('residence');evidence.append({'kind':'residence','native_resident_generation_providers':resident_providers})
 shopping_providers=sorted(f'{v:08X}' for v in bundles if f'{v:08X}' in {'3A8263E1','3A8263E2','3A8263E3','1C1F5978','1C1F597B','1C1F597A'})
 if shopping_providers and 'commercial' not in kinds:
  kinds.append('commercial');evidence.append({'kind':'commercial','native_shopping_providers':shopping_providers})
 hit=sorted(f'{v:08X}' for v in bundles if f'{v:08X}' in TOURISM)
 if hit:kinds.append('tourism');evidence.append({'kind':'tourism','active_reception_or_crown_bundles':hit})
 return kinds,evidence,sorted(f'{v:08X}' for v in bundles)
def load_properties(capture):
 identities=read(capture/'package-identities.json');latest={}
 for p in identities:
  name=basename(p['path'])
  if '-Scripts_' in name:
   prefix,version=name.removesuffix('.package').rsplit('-Scripts_',1)
   if version.isdigit() and int(version)>latest.get(prefix,(-1,None))[0]:latest[prefix]=(int(version),name)
 selected={name for _,name in latest.values()};candidates=collections.defaultdict(list);errors=[]
 for row in json_lines(capture/'all-package-properties.jsonl'):
  t,g,i=row['tgi'].split(':');suffix=int(g,16)&0xFFFF
  if t!='00B1B104' or suffix not in (0xC000,0xC700,0xC500,0xC600,0x0200,0x0201):continue
  source=basename(row['source'])
  if '-Scripts_' in source and source not in selected:continue
  raw=bytes.fromhex(row['rawHex'])
  if hashlib.sha256(raw).hexdigest()!=row['sha256']:raise ValueError('captured_property_hash:'+row['tgi'])
  try:fields=parse_property(raw)
  except Exception as e:errors.append({'tgi':row['tgi'],'source':source,'error':str(e)});continue
  candidates[row['tgi']].append({'fields':fields,'source':row['source'],'sha256':row['sha256'],'isScript':source in selected})
 records={};ambiguous=[]
 for key,rs in candidates.items():
  script=[r for r in rs if r['isScript']];options=script or rs;unique={r['sha256']:r for r in options}
  if len(unique)!=1:ambiguous.append({'tgi':key,'sources':[{'path':r['source'],'sha256':r['sha256']} for r in options]});continue
  records[key]=next(iter(unique.values()))
 return records,{'identities':identities,'selected_disk_script_names':sorted(selected),'property_errors':errors,'ambiguous_properties':ambiguous,
                 'priority_assumption':'captured highest disk script version over non-script properties; not proof of actual loaded precedence'}
def stat_add(stat,b):
 amount=b['amount'];cap=b['capacity']
 if not stat:return {'first':amount,'last':amount,'min':amount,'max':amount,'capacities':[cap],'positive_samples':int(amount>0),'samples':1}
 stat['last']=amount;stat['min']=min(stat['min'],amount);stat['max']=max(stat['max'],amount);stat['samples']+=1;stat['positive_samples']+=int(amount>0)
 if cap not in stat['capacities']:stat['capacities'].append(cap)
 return stat
def interval_allowed(previous,current):
 delta=current['tickBefore']-previous['tickAfter']
 return previous.get('sameTick') and current.get('sameTick') and previous.get('stableUnitVector') and current.get('stableUnitVector') and 0<delta<=64
def audit(capture,out):
 out.mkdir(parents=True,exist_ok=True);records,provenance=load_properties(capture)
 names=read(ROOT/'src-tauri/resources/sc5/behavior-bin-catalog.json')['names']
 registry=read(ROOT/'tmp/behavior-taxonomy-20261128/registry-names.json')['instances']
 unit_groups=set()
 for key in records:
  if key.split(':')[1][-4:] in ('0200','0201'):
   f,_,_=effective(key,records);unit_groups.update(v[1] for v in key_refs(f,'07E0AC00'))
 by_id=collections.defaultdict(list)
 for key in records:
  if int(key.split(':')[1],16) in unit_groups:by_id[key.split(':')[2]].append(key)
 classification={};class_errors=[]
 for iid,keys in by_id.items():
  if len(keys)!=1:continue
  try:
   f,o,ch=effective(keys[0],records);kinds,ev,bundles=classify(ch,f)
   classification[iid]={'unit':keys[0],'name':registry.get(str(int(iid,16)),iid),'kinds':kinds,'evidence':ev,'parent_chain':ch,'bundles':bundles,
      'source':records[keys[0]]['source'],'payload_sha256':records[keys[0]]['sha256'],
      'parameters':{h:{'value':p['value'],'owner':o[h]} for h,p in f.items() if h in ['0A7917C3','0A7917C5','0A7917C6','0A7917C7','0A7917C8','0A7917CB','0AD6A725','0DA3EE15','0E542F39']}}
  except (ValueError,KeyError) as e:class_errors.append({'id':iid,'error':str(e)})
 summaries={};frames=[];previous=None;net_intervals=[];seen_slots={};slot_changes=[];ids=set();intervals=0
 wanted_names=set(sum(METRICS.values(),[]))
 for line_no,sample in enumerate(json_lines(capture/'all-city-units.jsonl'),1):
  frame={k:sample.get(k) for k in ['time','tickBefore','tickAfter','sameTick','stableUnitVector','clock']};frame['line']=line_no
  frame['active_units']=sum(not u['inactive'] and u['id']!='00000000' for u in sample['units']);frames.append(frame)
  snapshot={}
  for u in sample['units']:
   if u['inactive'] or u['id']=='00000000':continue
   iid=u['id'];ids.add(iid);key=f'{u["slot"]}:{iid}';meta=classification.get(iid)
   if u['slot'] in seen_slots and seen_slots[u['slot']]!=iid:slot_changes.append({'line':line_no,'slot':u['slot'],'before':seen_slots[u['slot']],'after':iid})
   seen_slots[u['slot']]=iid
   record=summaries.setdefault(key,{'slot':u['slot'],'id':iid,'samples':0,'first_line':line_no,'last_line':line_no,'first_tick':sample['tickBefore'],'last_tick':sample['tickAfter'],
      'classification':meta,'control_flags':[],'bins':{},'read_errors':[]})
   record['samples']+=1;record['last_line']=line_no;record['last_tick']=sample['tickAfter']
   if u['controlFlags'] not in record['control_flags']:record['control_flags'].append(u['controlFlags'])
   if u.get('binError'):record['read_errors'].append({'line':line_no,'error':u['binError']})
   bins={b['id']:b for b in u.get('bins',[]) if b['id']}
   # Keep all resource statistics for selected cohorts; only named diagnostics
   # for other units. Presence alone never assigns a family.
   selected=bool(meta and meta['kinds'])
   for rid,b in bins.items():
    name=names.get(str(int(rid,16)))
    if not selected and name not in wanted_names:continue
    stat=stat_add(record['bins'].get(rid),b);stat['name']=name;record['bins'][rid]=stat
   if selected:snapshot[key]={'flags':u['controlFlags'],'bins':bins}
  if previous and interval_allowed(previous[0],sample):
   intervals+=1
   for key,current in snapshot.items():
    if key not in previous[1]:continue
    old=previous[1][key]
    changes=[]
    for rid,b in current['bins'].items():
     if rid not in old['bins']:continue
     delta=b['amount']-old['bins'][rid]['amount']
     name=names.get(str(int(rid,16)))
     if delta and name in wanted_names:changes.append({'id':rid,'name':name,'before':old['bins'][rid]['amount'],'after':b['amount'],'delta':delta})
    if changes:net_intervals.append({'track':key,'from_line':line_no-1,'to_line':line_no,'from_tick':previous[0]['tickAfter'],'to_tick':sample['tickBefore'],'changes':changes})
  previous=(frame,snapshot)
 cohort=collections.Counter(kind for r in summaries.values() if r['classification'] for kind in r['classification']['kinds'])
 gaps=[{'before_line':a['line'],'after_line':b['line'],'tick_gap':b['tickBefore']-a['tickAfter']} for a,b in zip(frames,frames[1:]) if b['tickBefore']-a['tickAfter']>64]
 status=read(capture/'status.json');tz=datetime.timezone(datetime.timedelta(hours=8))
 summary={'scope':'offline recorded city samples; no process attach, game launch, save writes or inference of current deployed behavior',
   'capture':str(capture),'capture_started_local':datetime.datetime.fromtimestamp(status['started'],tz).isoformat(),'exe_sha256':status['sha256'],
   'actual_samples':len(frames),'status_samples':status['samples'],'same_tick_samples':sum(bool(f['sameTick']) for f in frames),
   'stable_unit_vector_samples':sum(bool(f['stableUnitVector']) for f in frames),'strict_adjacent_intervals':intervals,'first_frame':frames[0],'last_frame':frames[-1],
   'large_gaps':gaps,'observation_tracks':len(summaries),'unique_unit_ids':len(ids),'cohort_track_counts':dict(cohort),'slot_id_changes':slot_changes,
   'unresolved_observed_ids':sorted(ids-classification.keys()),'classification_errors':class_errors,'provenance':provenance,
   'limits':['slot+ID is an observation track, not a per-frame stamped UnitRef; same-ID reuse between samples is not excluded.',
   'Same tick and stable vector are consistency checks, not an atomic process snapshot.',
   'Amounts and deltas are stocks/net changes, not executed rule counts or transaction attribution.',
   'Family assignment uses native template ancestry or enabled reception providers; bins alone do not classify.',
   'Missing families in this capture remain an evidence gap; not a claim about all cities or game support.']}
 write(out/'summary.json',summary);write(out/'units.json',list(summaries.values()));write(out/'frames.json',frames);write(out/'net-intervals.json',net_intervals)
 write(out/'captured-properties.json',records)
 write(out/'classifications.json',classification)
 for filename in ['all-city-units.jsonl','all-package-properties.jsonl','status.json','package-identities.json','resource-index.json']:
  print('Hashing',filename,flush=True)
 write(out/'input-identities.json',[{'path':str(capture/name),'sha256':digest(capture/name),'bytes':(capture/name).stat().st_size} for name in ['all-city-units.jsonl','all-package-properties.jsonl','status.json','package-identities.json','resource-index.json']])
 print(json.dumps({k:summary[k] for k in ['actual_samples','same_tick_samples','strict_adjacent_intervals','cohort_track_counts','observation_tracks','large_gaps']},ensure_ascii=False),flush=True)
if __name__=='__main__':
 p=argparse.ArgumentParser();p.add_argument('--capture',type=Path,required=True);p.add_argument('--out',type=Path,required=True);a=p.parse_args();audit(a.capture,a.out)

const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const path = require('node:path');
const pure = {module:{exports:{}}};
vm.runInNewContext(fs.readFileSync(path.join(__dirname,'hero_villain_agent.js'),'utf8'),pure);
const {bounds} = pure.module.exports;

function fixture(limit = 20, extra = {}) {
  const memory = new Map(), hooks = {}, sent = [];
  const put = (a, n, bytes = 4) => { for (let i = 0; i < bytes; i++) memory.set(a + i, (n >>> (i * 8)) & 255); };
  const read = (a, n) => { let v = 0; for (let i = 0; i < n; i++) v += (memory.get(a + i) || 0) * (2 ** (i * 8)); return v; };
  class P {
    constructor(a) { this.a = a >>> 0; }
    add(n) { return new P(this.a + n); }
    readPointer() { return new P(read(this.a, 4)); }
    readU32() { return read(this.a, 4) >>> 0; }
    readS32() { return this.readU32() | 0; }
    readS16() { return (read(this.a, 2) << 16) >> 16; }
    readByteArray(n) { return Uint8Array.from({length:n}, (_,i)=>memory.get(this.a+i)||0).buffer; }
    toUInt32() { return this.a; }
    toInt32() { return this.a | 0; }
    equals(p) { return this.a === p.a; }
    toString() { return '0x' + this.a.toString(16); }
  }
  const pointer = a => new P(a);
  const vec = (a, begin, size) => { put(a, begin); put(a + 4, begin + size); };
  const game=0x10000000, unit=0x11000000, scripts=0x12000000, vt=0x12010000;
  const tx=0x13000000, txbins=0x13010000, unitbins=0x13020000, globalbins=0x13030000;
  const stamps=0x14000000, unitstamps=0x14010000, map=0x14020000, sets=0x15000000, set=0x16000000;
  const rule=0x17000000, run=0x17010000, stack=0x18000000;
  put(game+0x10,scripts);put(scripts,vt);put(vt+0xd0,0x5f76b0);
  vec(game+0x554,unit,0x380);put(unit+12,0xf9cf2544);put(unit+0x358,0);
  vec(game+0x165c,stamps,4);put(stamps,20);vec(game+0x584,unitstamps,4);put(unitstamps,12);
  vec(game+0x166c,tx,0xc8);put(tx,3);put(tx+4,0x54abdf8c);
  for (const [owner, begin] of [[tx+0x1c,txbins],[unit+0x210,unitbins],[game+0x478,globalbins]]) {
    vec(owner,begin,12);put(begin,1,2);put(begin+4,1);put(begin+8,10);
  }
  vec(scripts+0x90,map,8);put(map,0x2581e047);put(map+4,1);
  vec(scripts+0x5c,sets,8);put(sets+4,set);put(set+0x14c,0x8a65f150);put(set+0x150,0x08068ae9);put(set+0x154,0x40800201);
  put(rule,0x45c15d55);put(run,1);put(run+0x14,1);
  const sandbox={rpc:{exports:{}},Process:{arch:'ia32',id:123,getCurrentThreadId:()=>5,getModuleByName:()=>({base:pointer(0x400000),path:'fixture.exe'})},
    Interceptor:{attach:(at,callbacks)=>{hooks[at.a]=callbacks;return {detach(){}};},flush(){}},
    send:batch=>sent.push(...batch.records),setInterval:()=>1,clearInterval(){},Uint8Array,ptr:pointer};
  vm.runInNewContext(fs.readFileSync(path.join(__dirname,'hero_villain_agent.js'),'utf8'),sandbox);
  const config={maxRecords:limit,ruleIds:[0x45c15d55],resourceIds:[0x2581e047],actorResourceIds:[0x2581e047],
    transactionStampOffset:0x165c,unitStampOffset:0x584,
    hooks:{eligibility:{rva:0x21f5f0,bytes:'00'},execution:{rva:0x21db00,bytes:'00'},transactionOp:{rva:0x1da8c0,bytes:'00'},redirect:{rva:0x1e53e0,bytes:'00'},destroy:{rva:0x1e5280,bytes:'00'}}};
  Object.assign(config, extra);
  sandbox.rpc.exports.arm(config);
  function invoke(kind, retval=1, between=()=>{}, unitOffset=0) {
    const index=kind==='eligibility'?0:1;
    if(kind==='transactionOp') {
      [2,0,0,0x100000].forEach((x,i)=>put(stack+4+i*4,x));
    } else if(kind==='redirect'||kind==='destroy') {
      [0,0,0x100000].forEach((x,i)=>put(stack+4+i*4,x));
    } else {
      put(stack+4+index*4,0x100000);put(stack+4+(index+1)*4,rule);put(stack+4+(index+2)*4,run);put(stack+4+(index+3)*4,game);
      if(kind==='execution')put(stack+4,0);
    }
    const callback=hooks[0x400000+config.hooks[kind].rva], frame={context:{ecx:pointer(['transactionOp','redirect','destroy'].includes(kind)?game:unit+unitOffset),esp:pointer(stack)}};
    callback.onEnter.call(frame);between();callback.onLeave.call(frame,pointer(retval));
  }
  return {invoke,put,tx,rule,unit,game,txbins,stamps,unitstamps,progress:()=>sandbox.rpc.exports.progress(),finish:()=>{const summary=sandbox.rpc.exports.stop();return {summary,sent};}};
}

test('invalid vectors are rejected rather than sampled with guessed bounds',()=>{
  assert.throws(()=>bounds(0x10000,0x1000b,12,100),/vector_bounds/);
  assert.throws(()=>bounds(0x10000,0x10000+120,12,9),/vector_bounds/);
});
test('failed eligibility is retained and execution has selected cargo before/after',()=>{
  const f=fixture();f.invoke('eligibility',0);f.invoke('execution',1,()=>f.put(f.txbins+4,2));
  const {sent,summary}=f.finish();assert.equal(summary.errors,0);assert.equal(sent[0].nativeAllowed,false);
  assert.equal(sent[1].before.transaction.stamp,20);assert.equal(sent[1].after.transaction.bins.selected[0].amount,2);
  assert.equal(sent[1].sameUnit,true);assert.equal(sent[1].before.unitStamp,12);
});
test('recycled unit identity is marked and queued operation is not reported executed',()=>{
  const f=fixture();f.invoke('transactionOp');f.invoke('execution',1,()=>f.put(f.unitstamps,14));
  const {sent}=f.finish();assert.equal(sent[0].phase,'transaction-op-queued');
  assert.match(sent[0].limitation,/does not prove/);assert.equal(sent[1].sameUnit,false);
});
test('cap reports dropped events without unbounded record growth',()=>{
  const f=fixture(1);f.invoke('eligibility');f.invoke('eligibility');const {sent,summary}=f.finish();
  assert.equal(sent.length,1);assert.equal(summary.dropped,1);
});
test('native redirect bridges stamps while destroy retains inactive final identity',()=>{
  const f=fixture();f.invoke('redirect',0,()=>f.put(f.stamps,22));f.invoke('destroy',0,()=>f.put(f.stamps,23));
  const {sent,summary}=f.finish();assert.equal(summary.errors,0);assert.equal(sent[0].beforeTransaction.stamp,20);
  assert.equal(sent[0].afterTransaction.stamp,22);assert.equal(sent[0].nativeBoundaryObserved,true);
  assert.equal(sent[1].afterTransaction.active,false);assert.equal(sent[1].afterTransaction.stamp,23);
});
test('identity cargo consumption does not hide destruction of an observed transaction',()=>{
  const f=fixture();f.invoke('execution',1,()=>f.put(f.txbins+4,0));
  f.invoke('destroy',0,()=>f.put(f.stamps,21));
  const {sent,summary}=f.finish();assert.equal(summary.errors,0);
  assert.equal(sent[1].phase,'transaction-destroy');assert.equal(sent[1].beforeTransaction.bins.selected[0].amount,0);
  assert.equal(sent[1].afterTransaction.active,false);
});
const focus = {game:0x10000000,slot:0,stamp:12,entryId:0xf9cf2544,criminalResourceId:0x2581e047};
test('creator-owned criminal main rules and post-consumption destruction are retained',()=>{
  const f=fixture(20,{focus});f.put(f.tx+8,0);f.put(f.tx+12,12);f.put(f.rule,0x12345678);
  f.invoke('execution',1,()=>f.put(f.txbins+4,0));f.invoke('destroy',0,()=>f.put(f.stamps,21));
  const {sent,summary}=f.finish();assert.equal(summary.errors,0);assert.equal(sent.length,2);
  assert.equal(sent[0].before.transaction.creator.stamp,12);assert.equal(sent[1].phase,'transaction-destroy');
});
test('source match cannot replace creator ownership and recycled creator is rejected',()=>{
  for (const stale of [false,true]) {
    const f=fixture(20,{focus});f.put(f.rule,0x12345678);f.put(f.tx+8,stale?0:1);
    f.put(f.tx+12,12);f.put(f.tx+16,0);f.put(f.tx+20,12);
    if(stale)f.put(f.unitstamps,14);
    f.invoke('execution');const {sent,summary}=f.finish();assert.equal(summary.errors,0);assert.equal(sent.length,0);
  }
});
test('focus excludes ordinary commuters and a different city',()=>{
  for (const otherCity of [false,true]) {
    const f=fixture(20,{focus:otherCity?{...focus,game:0x20000000}:focus});
    f.put(f.tx+12,12);f.put(f.rule,0x12345678);if(!otherCity)f.put(f.txbins+4,0);
    f.invoke('execution');const {sent,summary}=f.finish();assert.equal(summary.errors,0);assert.equal(sent.length,0);
  }
});
test('actual recipient remains observed after unbinding and its return transaction is selected',()=>{
  const f=fixture(20,{focus,followLocal:true,localRuleIds:[0x12345678]});
  f.put(f.game+0x558,f.unit+2*0x380);f.put(f.game+0x588,f.unitstamps+8);
  f.put(f.unitstamps+4,8);f.put(f.unit+0x380+12,0xabcdef);f.put(f.unit+0x380+0x358,0);
  f.put(f.tx+12,12);f.put(f.rule,0x12345678);
  f.invoke('execution',1,()=>f.put(f.unit+0x380+0x358,0xffffffff),0x380);
  f.invoke('execution',1,()=>{},0x380);
  f.put(f.tx+8,1);f.put(f.tx+12,8);f.put(f.stamps,22);f.invoke('transactionOp');
  f.put(f.unitstamps+4,10);f.invoke('execution',1,()=>{},0x380);
  const {sent,summary}=f.finish();assert.equal(summary.errors,0);assert.equal(sent.length,3);
  assert.equal(sent[1].before.transaction,null);assert.equal(sent[2].phase,'transaction-op-queued');
});
test('robot unit native rules are retained even when absent from DLC rule IDs',()=>{
  const f=fixture(20,{observedGame:0x10000000,robot:{entryIds:[0xf9cf2544]}});
  f.put(f.rule,0x12345678);f.invoke('execution');
  const {sent,summary}=f.finish();assert.equal(summary.errors,0);assert.equal(sent.length,1);
  assert.equal(sent[0].ruleId,'0x12345678');
});
test('robot city pin excludes other game contexts before reading rule state',()=>{
  const f=fixture(20,{observedGame:0x20000000,robot:{entryIds:[0xf9cf2544]}});
  f.invoke('execution');f.invoke('destroy');
  const {sent,summary}=f.finish();assert.equal(summary.errors,0);assert.equal(sent.length,0);
});
test('robot completion signals exclude watched ordinary character activity',()=>{
  const f=fixture(20,{observedGame:0x10000000,robot:{entryIds:[],globalIds:{DrVu_Robot:0x2581e047},signalResourceIds:[]}});
  f.invoke('execution');const progress=f.progress();f.finish();
  assert.equal(progress.activeSignals.length,0);assert.equal(progress.globals.DrVu_Robot,1);
  assert.equal(progress.robots.length,0);assert.equal(progress.sameTick,true);
});

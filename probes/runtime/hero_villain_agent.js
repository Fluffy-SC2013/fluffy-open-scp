'use strict';
// Bounded observer: native functions run normally. Only Interceptor entry patches.
const mod = typeof Process === 'undefined' ? null : Process.getModuleByName('SimCity.exe');
let cfg = null, handles = [], timer = null, stopped = true, queue = [];
let total = 0, dropped = 0, errors = 0, sequence = 0;
const counters = {};
const resourceCache = new Map();
const watchedTransactions = new Set();
const watchedUnits = new Map();
let localRules = new Set(), dispatches = 0;
const robotExecuted = new Set();
let selectedRules = new Set();
function bounds(begin, end, stride, limit) {
    const size = end - begin;
    if (!Number.isInteger(begin) || !Number.isInteger(end) || size < 0 || size % stride || size / stride > limit || (size && begin < 0x10000)) throw Error('vector_bounds');
    return size / stride;
}
function vector(at, stride, limit) {
    const begin = at.readPointer(), end = at.add(4).readPointer();
    return {begin, count: bounds(begin.toUInt32(), end.toUInt32(), stride, limit)};
}
function arg(context, index) { return context.esp.add(4 + index * 4).readPointer(); }
function hex(value) { return '0x' + (value >>> 0).toString(16).padStart(8, '0'); }
function bytes(at, count) { return Array.from(new Uint8Array(at.readByteArray(count)), x => x.toString(16).padStart(2, '0')).join(''); }
function flush() { if (queue.length) { send({kind: 'batch', records: queue}); queue = []; } }
function emit(row) {
    if (stopped) return;
    if (total >= cfg.maxRecords) { dropped++; return; }
    queue.push({...row, sequence: ++sequence}); total++;
    if (queue.length >= 64) flush();
}
function bins(at, indices) {
    const v = vector(at, 12, 65535), values = [];
    for (let i = 0; i < v.count; i++) {
        const b = v.begin.add(i * 12), index = b.readS16();
        if (indices.has(index)) values.push({resourceIndex: index, amount: b.add(4).readS32(), capacity: b.add(8).readS32()});
    }
    return {count: v.count, selected: values, selectionComplete: true};
}
function resources(game) {
    const scripts = game.add(0x10).readPointer();
    if (!scripts.readPointer().add(0xd0).readPointer().equals(mod.base.add(0x1f76b0))) throw Error('scripts_vtable_mismatch');
    const v = vector(scripts.add(0x90), 8, 100000), indices = new Set(), map = {};
    const key = game.toString() + ':' + scripts.toString() + ':' + v.begin.toString() + ':' + v.count;
    if (resourceCache.has(key)) return resourceCache.get(key);
    for (let i = 0; i < v.count; i++) {
        const p = v.begin.add(i * 8), id = p.readU32();
        if (cfg.resourceIds.includes(id)) { const index = p.add(4).readS32(); indices.add(index); map[hex(id)] = index; }
    }
    const mapping = {indices, map, scripts: scripts.toString()};
    resourceCache.set(key, mapping);
    return mapping;
}
function transaction(game, slot, indices, allowInactive = false) {
    if (slot < 0) return null;
    const v = vector(game.add(0x166c), 0xc8, 1000000);
    if (slot >= v.count) throw Error('transaction_slot_bounds');
    const p = v.begin.add(slot * 0xc8);
    let stamp = null;
    if (cfg.transactionStampOffset !== null) {
        const s = vector(game.add(cfg.transactionStampOffset), 4, 1000000);
        if (slot >= s.count) throw Error('transaction_stamp_bounds');
        stamp = s.begin.add(slot * 4).readU32();
        if (stamp & 1) {
            if (allowInactive) return {slot, stamp, identityComplete: true, active: false};
            throw Error('transaction_inactive');
        }
    }
    return {slot, stamp, identityComplete: stamp !== null, active: true, pointer: p.toString(),
        transportEntryIndex: p.readS32(), handlerId: hex(p.add(4).readU32()),
        creator: {slot: p.add(8).readS32(), stamp: p.add(12).readU32()},
        source: {slot: p.add(16).readS32(), stamp: p.add(20).readU32()},
        creationRuleIndex: p.add(24).readS32(),
        rawHeaderHex: bytes(p, 28), bins: bins(p.add(0x1c), indices)};
}
function focusedGame(game) { return (!cfg.observedGame || game.toUInt32() === cfg.observedGame) && (!cfg.focus || game.toUInt32() === cfg.focus.game); }
function focusedCreator(game, tx, mapping) {
    if (!cfg.focus || !tx || !tx.creator || !focusedGame(game)) return false;
    const f = cfg.focus, ref = tx.creator;
    const tracked = watchedUnits.get(ref.slot);
    if (!(ref.slot === f.slot && ref.stamp === f.stamp) && !(tracked && tracked.stamp === ref.stamp)) return false;
    const units = vector(game.add(0x554), 0x380, 100000);
    const stamps = vector(game.add(cfg.unitStampOffset), 4, 100000);
    if (ref.slot < 0 || ref.slot >= units.count || ref.slot >= stamps.count) return false;
    const expectedEntry = ref.slot === f.slot ? f.entryId : tracked.entryId;
    if (stamps.begin.add(ref.slot * 4).readU32() !== ref.stamp || units.begin.add(ref.slot * 0x380 + 12).readU32() !== expectedEntry) return false;
    const criminalIndex = mapping.map[hex(f.criminalResourceId)];
    return tx.bins.selected.some(b => b.resourceIndex === criminalIndex && b.amount > 0);
}
function transactionKey(game, tx) { return game.toString() + ':' + tx.slot + ':' + tx.stamp; }
function watchTransaction(game, tx) {
    if (tx && tx.identityComplete && tx.active) watchedTransactions.add(transactionKey(game, tx));
}
function selectedTransaction(game, tx, mapping) {
    if (!tx) return false;
    if (cfg.focus) return focusedGame(game) && (watchedTransactions.has(transactionKey(game, tx)) || focusedCreator(game, tx, mapping));
    const actors = new Set(cfg.actorResourceIds.map(id => mapping.map[hex(id)]));
    return watchedTransactions.has(transactionKey(game, tx)) || tx.bins.selected.some(b => actors.has(b.resourceIndex) && b.amount > 0);
}
function state(unit, game, mapping) {
    const tickBefore = game.add(0x17a0).readU32(), v = vector(game.add(0x554), 0x380, 100000);
    const delta = unit.toUInt32() - v.begin.toUInt32();
    if (delta < 0 || delta % 0x380 || delta / 0x380 >= v.count) throw Error('unit_identity_bounds');
    const slot = delta / 0x380, entry = unit.add(12).readU32(), bound = unit.add(0x358).readS32();
    let stamp = null;
    if (cfg.unitStampOffset !== null) {
        const s = vector(game.add(cfg.unitStampOffset), 4, 100000);
        if (slot >= s.count) throw Error('unit_stamp_bounds');
        stamp = s.begin.add(slot * 4).readU32();
    }
    const result = {game: game.toString(), tickBefore, unitSlot: slot, unitPointer: unit.toString(),
        unitEntryId: hex(entry), unitStamp: stamp, unitIdentityComplete: stamp !== null,
        flags: [unit.add(0x200).readU32(), unit.add(0x204).readU32()],
        globalFlags: [game.add(0x530).readU32(), game.add(0x534).readU32()],
        local: bins(unit.add(0x210), mapping.indices), global: bins(game.add(0x478), mapping.indices),
        transaction: transaction(game, bound, mapping.indices)};
    result.tickAfter = game.add(0x17a0).readU32();
    result.sameTick = result.tickBefore === result.tickAfter;
    result.stableUnitEntry = unit.add(12).readU32() === entry;
    if (stamp !== null) result.stableUnitStamp = game.add(cfg.unitStampOffset).readPointer().add(slot * 4).readU32() === stamp;
    if (result.transaction && result.transaction.stamp !== null) {
        const now = game.add(cfg.transactionStampOffset).readPointer().add(bound * 4).readU32();
        result.transaction.stableStamp = now === result.transaction.stamp;
    }
    if (result.transaction && result.transaction.stableStamp) watchTransaction(game, result.transaction);
    return result;
}
function enter(kind, context) {
    if (total >= cfg.maxRecords) { dropped++; return null; }
    if (kind === 'redirect' || kind === 'destroy') {
        const game = context.ecx;
        if (!focusedGame(game)) return null;
        const mapping = resources(game), slot = arg(context, 0).toInt32();
        const before = transaction(game, slot, mapping.indices);
        if (!selectedTransaction(game, before, mapping)) return null;
        watchTransaction(game, before);
        return {lifecycle: true, game, mapping, slot, row: {
            channel: 'hero-villain.native', schema: 1, phase: 'transaction-' + kind,
            game: game.toString(), simTicks: game.add(0x17a0).readU32(),
            threadId: Process.getCurrentThreadId(), resourceMap: mapping.map,
            beforeTransaction: before, readErrors: [],
            sourceUnitSlot: kind === 'redirect' ? arg(context, 1).toInt32() : null,
            redirectRuleIndex: kind === 'redirect' ? arg(context, 2).toInt32() : null,
        }};
    }
    if (kind === 'transactionOp') {
        const game = context.ecx;
        if (!focusedGame(game)) return null;
        const mapping = resources(game), slot = arg(context, 1).toInt32();
        const tx = transaction(game, slot, mapping.indices);
        if (!selectedTransaction(game, tx, mapping)) return null;
        watchTransaction(game, tx);
        emit({channel: 'hero-villain.native', schema: 1, phase: 'transaction-op-queued',
            game: game.toString(), simTicks: game.add(0x17a0).readU32(),
            threadId: Process.getCurrentThreadId(), operation: arg(context, 0).toInt32(),
            unitSlot: arg(context, 2).toInt32(), redirectRuleIndex: arg(context, 3).toInt32(),
            transaction: tx, resourceMap: mapping.map,
            limitation: 'Scheduling observed; does not prove native operation executed'});
        counters[kind].matched++;
        return null;
    }
    const rule = arg(context, kind === 'eligibility' ? 1 : 2), id = rule.readU32();
    const game = arg(context, kind === 'eligibility' ? 3 : 4), unit = context.ecx;
    if (!focusedGame(game)) return null;
    const robotUnit = cfg.robot && cfg.robot.entryIds.includes(unit.add(12).readU32());
    if (!cfg.focus && !selectedRules.has(id) && !robotUnit) return null;
    const mapping = resources(game);
    if (cfg.focus) {
        const units = vector(game.add(0x554), 0x380, 100000);
        const own = unit.toUInt32() === units.begin.toUInt32() + cfg.focus.slot * 0x380;
        const slot = (unit.toUInt32() - units.begin.toUInt32()) / 0x380;
        const tracked = watchedUnits.get(slot);
        const followLocal = kind === 'execution' && localRules.has(id) && tracked &&
            game.add(cfg.unitStampOffset).readPointer().add(slot * 4).readU32() === tracked.stamp &&
            unit.add(12).readU32() === tracked.entryId;
        const bound = unit.add(0x358).readS32();
        const tx = transaction(game, bound, mapping.indices);
        if (!(own && selectedRules.has(id)) && !followLocal && !selectedTransaction(game, tx, mapping)) return null;
    }
    const row = {channel: 'hero-villain.native', schema: 1, phase: kind,
        threadId: Process.getCurrentThreadId(), time: Date.now(), ruleId: hex(id),
        ruleIndex: arg(context, kind === 'eligibility' ? 0 : 1).toUInt32(),
        rulePointer: rule.toString(), ruleRawHeaderHex: bytes(rule, 68), resourceMap: mapping.map,
        readErrors: []};
    const scripts = game.add(0x10).readPointer(), sets = vector(scripts.add(0x5c), 4, 64);
    const setIndex = row.ruleIndex >>> 20;
    if (setIndex >= sets.count) throw Error('rule_set_bounds');
    const set = sets.begin.add(setIndex * 4).readPointer(), resource = set.add(0x144);
    row.loadedRuleResourceKey = {instance: hex(resource.add(8).readU32()),
        type: hex(resource.add(12).readU32()), group: hex(resource.add(16).readU32())};
    row.before = state(unit, game, mapping);
    if (cfg.followLocal && kind === 'execution' && row.before.unitSlot !== cfg.focus.slot &&
        row.before.transaction && focusedCreator(game, row.before.transaction, mapping)) {
        watchedUnits.set(row.before.unitSlot, {stamp: row.before.unitStamp, entryId: parseInt(row.before.unitEntryId, 16)});
    }
    if (kind === 'execution' && id === 0x2cdc7bfa) dispatches++;
    return {row, game, unit, rule, mapping, run: arg(context, kind === 'eligibility' ? 2 : 3)};
}
function leave(frame, retval) {
    if (!frame) return;
    const row = frame.row;
    if (frame.lifecycle) {
        try {
            row.afterTransaction = transaction(frame.game, frame.slot, frame.mapping.indices, true);
            row.nativeBoundaryObserved = true;
            if (row.phase === 'transaction-redirect') watchTransaction(frame.game, row.afterTransaction);
            else watchedTransactions.delete(transactionKey(frame.game, row.beforeTransaction));
        } catch (e) { errors++; row.readErrors.push(String(e)); }
        emit(row); return;
    }
    if (row.phase === 'eligibility') row.nativeAllowed = !!(retval.toUInt32() & 255);
    else row.nativeRunReturn = retval.toUInt32() & 255; // Not equivalent to success-chain dispatch.
    try {
        row.applyCount = frame.run.readS32();
        row.maxApply = frame.run.add(0x14).readS32();
        row.after = state(frame.unit, frame.game, frame.mapping);
        row.sameUnit = row.before.unitPointer === row.after.unitPointer && row.before.unitEntryId === row.after.unitEntryId && row.before.unitStamp === row.after.unitStamp;
        row.sameRule = frame.rule.readU32() === parseInt(row.ruleId, 16);
        if (cfg.robot && row.phase === 'execution' && row.applyCount > 0 && row.sameUnit && row.sameRule) robotExecuted.add(parseInt(row.ruleId, 16));
    } catch (e) { errors++; row.readErrors.push(String(e)); }
    emit(row);
}
function stop() {
    stopped = true; handles.forEach(h => h.detach()); handles = [];
    if (timer !== null) clearInterval(timer); timer = null;
    flush(); return {total, dropped, errors, channels: counters};
}
function progress() {
    if (cfg.robot) return robotProgress();
    if (!cfg.focus) return {total, dropped, errors, dispatches};
    const game = ptr(cfg.focus.game), tickBefore = game.add(0x17a0).readU32(), mapping = resources(game), criminal = mapping.map[hex(cfg.focus.criminalResourceId)];
    const units = vector(game.add(0x554), 0x380, 100000), stamps = vector(game.add(cfg.unitStampOffset), 4, 100000);
    const targets = [];
    for (const [slot, ref] of watchedUnits) {
        if (slot >= units.count || slot >= stamps.count) continue;
        const unit = units.begin.add(slot * 0x380);
        if (stamps.begin.add(slot * 4).readU32() !== ref.stamp || unit.add(12).readU32() !== ref.entryId) continue;
        const value = bins(unit.add(0x210), mapping.indices).selected.find(b => b.resourceIndex === criminal);
        targets.push({slot, stamp: ref.stamp, criminal: value ? value.amount : 0});
    }
    const txs = vector(game.add(0x166c), 0xc8, 1000000), txStamps = vector(game.add(cfg.transactionStampOffset), 4, 1000000);
    const active = [];
    for (let slot = 0; slot < Math.min(txs.count, txStamps.count); slot++) {
        if (txStamps.begin.add(slot * 4).readU32() & 1) continue;
        const tx = transaction(game, slot, mapping.indices);
        if (selectedTransaction(game, tx, mapping) && tx.bins.selected.some(b => b.resourceIndex === criminal && b.amount > 0)) active.push({slot, stamp: tx.stamp, creator: tx.creator});
    }
    const tick = game.add(0x17a0).readU32();
    return {total, dropped, errors, dispatches, tick, sameTick: tick === tickBefore, targets, activeCriminalTransactions: active};
}
function robotProgress() {
    const game = ptr(cfg.observedGame), tickBefore = game.add(0x17a0).readU32(), mapping = resources(game);
    const units = vector(game.add(0x554), 0x380, 100000), stamps = vector(game.add(cfg.unitStampOffset), 4, 100000);
    const robots = [];
    for (let slot = 0; slot < Math.min(units.count, stamps.count); slot++) {
        const unit = units.begin.add(slot * 0x380);
        if (!cfg.robot.entryIds.includes(unit.add(12).readU32()) || (unit.add(0x64).readU32() & 0xff00)) continue;
        robots.push({slot, stamp: stamps.begin.add(slot * 4).readU32(), entryId: hex(unit.add(12).readU32())});
    }
    const global = bins(game.add(0x478), mapping.indices).selected;
    const globals = {};
    for (const [name, id] of Object.entries(cfg.robot.globalIds)) {
        const index = mapping.map[hex(id)], bin = global.find(b => b.resourceIndex === index);
        globals[name] = bin ? bin.amount : null;
    }
    const txs = vector(game.add(0x166c), 0xc8, 1000000), txStamps = vector(game.add(cfg.transactionStampOffset), 4, 1000000);
    const signalIds = cfg.robot.signalResourceIds || cfg.actorResourceIds;
    const actorIndices = new Set(signalIds.map(id => mapping.map[hex(id)]));
    const activeSignals = [];
    for (let slot = 0; slot < Math.min(txs.count, txStamps.count); slot++) {
        if (txStamps.begin.add(slot * 4).readU32() & 1) continue;
        const tx = transaction(game, slot, mapping.indices);
        if (watchedTransactions.has(transactionKey(game, tx)) && tx.bins.selected.some(b => actorIndices.has(b.resourceIndex) && b.amount > 0)) activeSignals.push({slot, stamp: tx.stamp});
    }
    const tick = game.add(0x17a0).readU32();
    return {total, dropped, errors, tick, sameTick: tickBefore === tick, robots, globals, activeSignals, executedRules: Array.from(robotExecuted)};
}
if (typeof rpc !== 'undefined') rpc.exports = {
    progress,
    identity() { return {pid: Process.id, arch: Process.arch, path: mod.path, base: mod.base.toString()}; },
    arm(config) {
        if (cfg) throw Error('already_armed');
        if (Process.arch !== 'ia32') throw Error('expected_x86');
        for (const hook of Object.values(config.hooks)) if (bytes(mod.base.add(hook.rva), hook.bytes.length / 2) !== hook.bytes) throw Error('entry_mismatch');
        cfg = config; selectedRules = new Set(config.ruleIds); localRules = new Set(config.localRuleIds || []); stopped = false;
        try {
            for (const [kind, hook] of Object.entries(cfg.hooks)) {
                counters[kind] = {hits: 0, matched: 0, errors: 0};
                handles.push(Interceptor.attach(mod.base.add(hook.rva), {
                    onEnter() {
                        if (stopped) return;
                        counters[kind].hits++;
                        try { this.frame = enter(kind, this.context); if (this.frame) counters[kind].matched++; }
                        catch (e) { errors++; counters[kind].errors++; emit({channel: 'hero-villain.error', phase: kind, error: String(e)}); }
                    },
                    onLeave(rv) { if (!stopped) { try { leave(this.frame, rv); } catch (e) { errors++; counters[kind].errors++; emit({channel: 'hero-villain.error', phase: kind, error: String(e)}); } } },
                }));
            }
            timer = setInterval(flush, 100); Interceptor.flush();
            return {hooks: Object.keys(cfg.hooks), phase: 'native-eligibility-and-execution'};
        } catch (e) { stop(); throw e; }
    },
    stop,
};
if (typeof module !== 'undefined') module.exports = {bounds, hex};

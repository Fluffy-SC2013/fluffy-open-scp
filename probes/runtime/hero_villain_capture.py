"""Bounded attach-only H&V native eligibility/execution observer.

No spawn, game calls, save edits, package deployment or thread suspension.
Frida Interceptor temporarily patches the checked native entries.
--preflight checks offline identity and creates the exact capture configuration.
"""
import argparse
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import struct
import threading
import time

from capture_lock import acquire_capture_lock, release_capture_lock
from package_loader_probe import PE
from hero_villain_source_audit import fnv1

ROOT = Path(__file__).resolve().parents[2]
EXE = Path('D:/ea-games/simcity_offline/SimCity：Cites of Tomorrow/SimCity/SimCity.exe')
RETAIL_SHA = '2b0aff527baa3aa536aca6c68332c208d1dbd904695f0f985d17d56b128d48ab'
# Verified from retail ApplyRule call sites, not development addresses.
HOOKS = {'eligibility': 0x21F5F0, 'execution': 0x21DB00, 'transactionOp': 0x1DA8C0,
         'redirect': 0x1E53E0, 'destroy': 0x1E5280}
RESOURCE_NAMES = '''MaxisMan DrVu MaxisMan_Out DrVu_Out MaxisMan_Escape DrVu_Escape
HeroPoints VillainPoints DrVu_Imprisoned HealthOutreach PoliceOutreach FireRetardant
Injury InjuryW1 InjuryW2 InjuryW3 InjuryHealed Criminal CriminalXP CriminalsArrested
CriminalsIncarcerated ProfitToken DrVu_HighTechTarget DrVuHenchman CriminalHome
Ambulance MaxisMan_Attacking DisasterActiveRobot MaxisMan_OutToNeedsAmbulance
MaxisMan_OutToCrimeInProgress Hero_Garage_Built Hero_Reticulator_Built
Villain_Garage_Built Villain_Lab_Built'''.split()
RESOURCE_NAMES += '''Simoleons ExpenseHour1 ExpenseHourTotal Hero_Base_Built Villain_Base_Built
DrVuHenchman_Max CriminalsAtLarge Villain_HenchmenSent Temp Hero_Garage_Unlocked
Hero_Reticulator_Unlocked Villain_Garage_Unlocked Villain_Lab_Unlocked
MaxisMan_InjuriesHealed MaxisMan_CriminalsArrested MaxisMan_NumberOfFiresExtinguished
NumberOfFires Heat FireLevel FireFuel DisasterActive NumberOfFiresExtinguished
MoneyToken CriminalWealthLevel
DisasterMode
DrVu_Robot CriminalLevel PoliceNeeded PrisonTerm_2 OpenCells OverCrowding
CriminalShoplifter CriminalArsonistLight CriminalRobber CriminalArsonist
CriminalTaxEvader CriminalMugger CriminalEmbezzler CriminalMurderer
SkillTokenE2 SkillTokenE3 MaxisMan_Cost_Health MaxisMan_Cost_Police
MaxisMan_Cost_Fire MaxisMan_Cost_DrVu'''.split()


def rule_ids(data):
    if data[:13] != struct.pack('>III', 5, 2, 14) + b'\0':
        raise ValueError('unsupported_rule_layout')
    count = struct.unpack_from('>I', data, 13)[0]
    if count > 100000:
        raise ValueError('rule_count_limit')
    offset, ids = 17, []
    for _ in range(count):
        ids.append(struct.unpack_from('>I', data, offset)[0])
        transports = struct.unpack_from('>I', data, offset + 132)[0]
        offset += 144 + 12 * transports
        if offset > len(data):
            raise ValueError('rule_record_bounds')
    if struct.unpack_from('>I', data, offset)[0] != 5:
        raise ValueError('rule_section_end')
    return ids


def configure(exe, binary, limit):
    pe = PE(exe)
    if pe.sha256 != RETAIL_SHA:
        raise ValueError('unsupported_retail_build')
    data = binary.read_bytes()
    return dict(maxRecords=limit, ruleIds=rule_ids(data),
                resourceIds=[fnv1(name) for name in RESOURCE_NAMES],
                actorResourceIds=[fnv1(name) for name in ['MaxisMan', 'DrVu']],
                transactionStampOffset=0x165C, unitStampOffset=0x584,
                hooks={name: dict(rva=rva, bytes=pe.read(rva, 24)[1].hex()) for name, rva in HOOKS.items()}), pe


def criminal_local_rules(binary):
    from unit_rule_resource_bridge import decode
    data = binary.read_bytes()
    records = decode(data, set(rule_ids(data)))['matches']
    resources = {f'0x{fnv1(n):08x}' for n in RESOURCE_NAMES if 'Criminal' in n or n == 'PoliceNeeded'}
    chosen = {r['ruleId'] for r in records if r['scope'] == 'unit' and
              any(op['resourceId'] in resources for scope in r['resourcePrefix'].values() for op in scope['values'])}
    edges = {r['ruleId']: [struct.unpack_from('>I', data, r['offset'] + i * 4)[0] for i in [19, 23]]
             for r in records if r['scope'] == 'unit'}
    while True:
        expanded = chosen | {v for k in chosen for v in edges.get(k, []) if v in edges}
        if expanded == chosen:
            return sorted(chosen)
        chosen = expanded


def settled_since(progress, quiet_tick):
    pending = bool(progress['activeCriminalTransactions'] or any(t['criminal'] > 0 for t in progress['targets']))
    if not (progress['dispatches'] > 0 and progress['targets'] and progress['sameTick']) or pending:
        return None, False
    tick = progress['tick']
    if quiet_tick is None or tick < quiet_tick:
        return tick, False
    return quiet_tick, tick - quiet_tick >= 60


def robot_settled_since(progress, quiet_tick):
    required = {fnv1(n) for n in ['RobotDisaster_DisasterActive', 'RobotDisaster_RobotLeaves',
                                 'VillainLab_RobotOnCreate', 'VillainLab_RobotDestroy']}
    if (not required.issubset(progress['executedRules']) or not progress['sameTick'] or
            progress['robots'] or progress['activeSignals'] or
            any(progress['globals'].get(n) != 0 for n in ['DisasterActive', 'DisasterActiveRobot', 'DrVu_Robot'])):
        return None, False
    tick = progress['tick']
    if quiet_tick is None or tick < quiet_tick:
        return tick, False
    return quiet_tick, tick - quiet_tick >= 60


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--pid', type=int)
    parser.add_argument('--exe', type=Path, default=EXE)
    parser.add_argument('--binary', type=Path, default=ROOT / 'tmp/rosetta/hv_277156632.aeb')
    parser.add_argument('--out', type=Path, required=True)
    parser.add_argument('--seconds', type=int, default=60)
    parser.add_argument('--max-records', type=int, default=3000)
    parser.add_argument('--preflight', action='store_true')
    parser.add_argument('--focus-game', type=lambda x: int(x, 0))
    parser.add_argument('--creator-slot', type=int)
    parser.add_argument('--creator-stamp', type=int)
    parser.add_argument('--creator-entry', type=lambda x: int(x, 0))
    parser.add_argument('--follow-local', action='store_true')
    parser.add_argument('--until-settled', action='store_true')
    parser.add_argument('--robot-game', type=lambda x: int(x, 0))
    args = parser.parse_args()
    if not 1 <= args.seconds <= 7200 or not 1 <= args.max_records <= 200000:
        parser.error('seconds 1..7200, max-records 1..200000')
    focus_args = [args.focus_game, args.creator_slot, args.creator_stamp, args.creator_entry]
    if any(x is not None for x in focus_args) and not all(x is not None for x in focus_args):
        parser.error('focus requires game, creator slot, stamp and entry')
    if all(x is not None for x in focus_args) and (args.focus_game < 0x10000 or args.creator_slot < 0 or args.creator_stamp < 0):
        parser.error('invalid focus identity')
    if (args.follow_local or args.until_settled) and args.focus_game is None:
        parser.error('local follow and settled capture require a focus identity')
    if args.until_settled and not args.follow_local:
        parser.error('settled capture requires local follow')
    if args.robot_game is not None and (args.robot_game < 0x10000 or args.focus_game is not None or args.until_settled):
        parser.error('robot game must be a separate city-pinned capture without creator focus')
    if not args.preflight and (args.pid is None or args.pid <= 0):
        parser.error('live mode requires an existing positive --pid')
    args.out.mkdir(parents=True, exist_ok=False)
    config, pe = configure(args.exe, args.binary, args.max_records)
    if args.focus_game is not None:
        config['focus'] = dict(game=args.focus_game, slot=args.creator_slot, stamp=args.creator_stamp,
                               entryId=args.creator_entry, criminalResourceId=fnv1('Criminal'))
    if args.follow_local:
        config.update(followLocal=True, localRuleIds=criminal_local_rules(ROOT / 'tmp/rule-main-287520926.bin'))
    if args.robot_game is not None:
        config.update(observedGame=args.robot_game, robot=dict(entryIds=[fnv1('DrVu_RoboTank')],
                      signalResourceIds=[fnv1('DisasterMode')],
                      globalIds={n: fnv1(n) for n in ['DisasterActive', 'DisasterActiveRobot', 'DrVu_Robot']}))
        config['actorResourceIds'].append(fnv1('DisasterMode'))
        config['ruleIds'].append(fnv1('Evacuation_BeginDisasterEvacuation'))
        # cRobot::UpdateBurningTarget invokes player action 0E142BBE;
        # the original fire bundle maps that action to UnitRule 33CBC9FD.
        config['ruleIds'].append(0x33CBC9FD)
        config['resourceIds'].extend([0x1765059E, 0xCD887E17, 0x7020F315, 0x9284DF69])
    agent_path = Path(__file__).with_name('hero_villain_agent.js')
    agent = agent_path.read_text(encoding='utf-8')
    status = dict(pid=args.pid, preflight=args.preflight, startedUtc=datetime.now(timezone.utc).isoformat(),
                  exePath=str(pe.path), exeSha256=pe.sha256, binaryPath=str(args.binary),
                  binarySha256=hashlib.sha256(args.binary.read_bytes()).hexdigest(),
                  agentSha256=hashlib.sha256(agent.encode()).hexdigest(), errors=[], records=0,
                  limitations=['Native before/after snapshots include nested side effects; not per-op proof',
                               'Eligibility checks include transport prechecks, not just scheduled attempts',
                               'Abstract loaded resource key does not establish winning package path',
                               'Missing stamp means identity incomplete; do not join by slot alone',
                               'Selected resource bins only; focus mode also includes creator-owned criminal main rules',
                               'Creator focus excludes ordinary commuters; watched native redirects retain lineage'])
    (args.out / 'config.json').write_text(json.dumps(config, indent=2), encoding='utf-8')
    (args.out / 'agent-as-armed.js').write_text(agent, encoding='utf-8')
    (args.out / 'resource-names.json').write_text(json.dumps({f'{fnv1(n):08X}': n for n in RESOURCE_NAMES}, indent=2), encoding='utf-8')
    if args.preflight:
        status.update(offlinePreflightPassed=True, liveVerified=False, ruleCount=len(config['ruleIds']))
        (args.out / 'status.json').write_text(json.dumps(status, indent=2), encoding='utf-8')
        print(json.dumps(status))
        return 0
    import frida
    session = script = None
    locked = False
    gone = threading.Event()
    with (args.out / 'trace.jsonl').open('w', encoding='utf-8') as trace:
        def message(m, _):
            if m['type'] == 'send' and m['payload'].get('kind') == 'batch':
                for row in m['payload']['records']:
                    trace.write(json.dumps(row) + '\n')
                    status['records'] += 1
                trace.flush()
            elif m['type'] == 'error':
                status['errors'].append(m)

        def detached(reason, crash=None):
            status['detachReason'] = reason
            if not status.get('cleanupStarted'):
                status['errors'].append('unexpected_detach:' + str(reason))
            if crash:
                status['errors'].append(str(crash))
            gone.set()

        try:
            acquire_capture_lock()
            locked = True
            device = frida.get_local_device()
            process = next((p for p in device.enumerate_processes() if p.pid == args.pid), None)
            if process is None or process.name.lower() != 'simcity.exe':
                raise ValueError('selected_pid_is_not_running_simcity')
            session = device.attach(args.pid)
            session.on('detached', detached)
            script = session.create_script(agent, runtime='qjs')
            script.on('message', message)
            script.load()
            identity = script.exports_sync.identity()
            actual = PE(Path(identity['path']))
            if actual.sha256 != RETAIL_SHA or identity['arch'] != 'ia32':
                raise ValueError('unsupported_live_identity')
            status['identity'] = identity
            status['ready'] = script.exports_sync.arm(config)
            print(json.dumps(dict(ready=True, pid=args.pid)), flush=True)
            deadline = time.monotonic() + args.seconds
            quiet_tick = None
            while time.monotonic() < deadline:
                if gone.wait(min(10, max(0, deadline - time.monotonic()))):
                    status['stopReason'] = 'process-detached'
                    break
                if (args.out / 'stop').exists():
                    status['stopReason'] = 'operator-stop'
                    break
                if args.until_settled or args.robot_game is not None:
                    try:
                        progress = script.exports_sync.progress()
                        with (args.out / 'progress.jsonl').open('a', encoding='utf-8') as stream:
                            stream.write(json.dumps(progress) + '\n')
                        if progress['dropped'] or progress['errors']:
                            status['stopReason'] = 'capture-loss-incomplete'
                            break
                        quiet_tick, settled = (robot_settled_since(progress, quiet_tick) if args.robot_game is not None
                                               else settled_since(progress, quiet_tick))
                        if settled:
                            status['stopReason'] = 'observed-states-settled'
                            break
                    except Exception as exc:
                        status.setdefault('progressReadErrors', []).append(str(exc))
                        quiet_tick = None
            else:
                status['stopReason'] = 'time-ceiling-incomplete' if args.until_settled or args.robot_game is not None else 'timed-window'
        except KeyboardInterrupt:
            status['interrupted'] = True
        except Exception as exc:
            status['errors'].append(str(exc))
        finally:
            status['cleanupStarted'] = True
            if script and not gone.is_set():
                try:
                    status['summary'] = script.exports_sync.stop()
                except Exception as exc:
                    status['errors'].append('stop:' + str(exc))
            if script:
                try:
                    script.unload()
                    status['scriptUnloaded'] = True
                except Exception as exc:
                    status['errors'].append('unload:' + str(exc))
            if session and not gone.is_set():
                try:
                    session.detach()
                    status['detached'] = True
                except Exception as exc:
                    status['errors'].append('detach:' + str(exc))
            if locked:
                release_capture_lock()
            status['finishedUtc'] = datetime.now(timezone.utc).isoformat()
            status['matchingEventsObserved'] = status['records'] > 0
            status['gameplayAcceptance'] = 'pending'
            (args.out / 'status.json').write_text(json.dumps(status, indent=2), encoding='utf-8')
    print(json.dumps(dict(records=status['records'], errors=status['errors'], summary=status.get('summary'))))
    return int(bool(status['errors'] or status.get('summary', {}).get('errors') or status.get('summary', {}).get('dropped')))


if __name__ == '__main__':
    raise SystemExit(main())

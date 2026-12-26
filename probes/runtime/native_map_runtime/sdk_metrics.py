"""Read-only SDK performance inventory. Run the standalone owner, never the game."""
import argparse
import hashlib
import json
import os
import re
import statistics as stats
import subprocess
import time
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
# One cost and one unit of useful work per adapter family. A new adapter must
# acquire a metric before reports can silently claim complete coverage.
SPEC = """
纹理 | 队列深度、完成张数、锁等待和取消次数 | textures::drain textures::hasPending textures::cancelAll textures::destroy textures::force
文件 | 打开、底层读取次数及字节、定位和回退次数 | files::begin files::end files::consume files::position files::reposition
网格 | 重载命中、失效、重建网格数及字节 | mesh::road mesh::junction
载入 | 各阶段帧数、每帧完成任务和剩余队列 | retail::graphics retail::complete
解压流 | 请求数、底层补窗数、解码字节、直读量 | retail::begin retail::read retail::finish
几何 | 曲线、命中测试、裁剪的输入和回退数 | retail::sample retail::inside retail::clip
粒子 | 更新组数、跳过数、分箱粒子数、状态提交数 | swarm::world swarm::group batch particleState::prepare
场景 | 实例数、剔除率、LOD 切换、提交数 | unitAO::layer unitAO::prepare scene::prepare terrainBand::prepare outline::prepare shadow
指令 | 原始命令数、实际提交和失败数 | postCommands::play<18> postCommands::play<20> postCommands::play<21> webComposition::render
顶点 | 分配未命中、复用字节、上传批数 | vertexGrowth::prepare quadUpload::prepare
交通显示 | 姿态复用、实例写入、插值次数 | transportPose::prepare trafficFrame::prepare
道路 | 变更、失效、邻接遍历与重建数 | road_edit::resize road_edit::refresh neighbors
交通队列 | 入堆、出堆、删除、改键和共享次数 | city14::enqueue city14::findAgent city14::share city12::pop city12::remove change
目的地 | 扫描长度、首个命中、未找到数 | destinations35::current
寻路调度 | 池数、预算、投递、计算、采用、本地出队 | pools32::regular pools32::all routes18::frontier
路口 | 候选投递、采用、回收、未确认 | routes18::junctionUpdate routes18::relax routes18::filter
路线 | 需求变更、选择、构建、更新及取消数 | routes18::choice routes18::fill routes18::construct routes18::pairUpdate routes18::demandUpdate
车道 | 投递、计算、拒绝、实际采纳和否决 | vehicles30::nextLane vehicles30::prepass
模拟 | 倍速、步数、每步耗时及超帧预算占比 | sim16::beginFrame sim16::update
并发 | 工作线程数、可运行任务、等待和执行时间 | jobs::initWorkers
地块 | 首轮触发、处理地块及积压量 | loadAccel::lots::update
界面 | 请求次数、执行次数和输入强制放行 | loadAccel::uiThrottle::update
纹理驻留 | 扫描条目、避免的扫描与重新加载数 | loadAccel::texTtl::update
AO 缓存 | 2D 写入和避免的 3D 写入次数 | loadAccel::aoCacheGuard::saveToDb
序列化 | 行数、整数个数、批次和失败次数 | streamFast::readLine streamFast::readU32 streamFast::writeU32
包解压 | 成功条目、输出字节、异常和标量耗时 | refpack::decompress
"""


# Report fixture outcomes only if the owner actually emitted the matching receipt.
FIXTURES = {
    "文件": ("100 warm index/payload switches, zero additional native reads or seeks", "100 次热切换，额外读/定位 0"),
    "模拟": ("49 fractional rule calls and 336 full ticks", "49 次分数规则调用，336 个完整步"),
    "交通显示": ("2048 idle writes skipped", "跳过 2,048 次静止姿态写入"),
    "指令": ("target and depth 21 to 7", "提交命令 21 → 7"),
    "场景": ("63 alternating crossings to 0 switches", "63 次阈值往返，切换 0 次"),
}
READOUT = {
    "文件": "文件 A/B", "解压流": "补窗次数", "几何": "四边形 A/B", "粒子": "方向分箱 A/B",
    "目的地": "扫描 A/B", "顶点": "分配策略与理论批数", "界面": "请求及执行次数",
    "序列化": "整数批写", "包解压": "资源包 A/B",
}


def inventory():
    src = (HERE / "sdk_entries.h").read_text(encoding="utf8")
    sites = re.findall(r"bindEntry\([^;]+?,\s*([\w:<>]+)\);", src)
    sites += re.findall(r"(\w+::prepare)\(\);", src)
    groups = {}
    for line in SPEC.strip().splitlines():
        group, unit, names = line.split(" | ")
        groups[group] = (unit, names.split())
    registered = [name for unit, names in groups.values() for name in names]
    if sorted(sites) != sorted(registered) or len(sites) != src.count("bindEntry(") + src.count("::prepare("):
        raise ValueError(f"SDK metric mapping out of sync {set(sites) ^ set(registered)}")
    return groups


def sha(data):
    return hashlib.sha256(data).hexdigest()


def collect(args):
    out = args.out.resolve()
    if not out.is_relative_to((ROOT / "tmp").resolve()):
        raise ValueError("Use project tmp/<task-date>")
    out.mkdir(parents=True, exist_ok=True)
    exe = args.owner.resolve(strict=True)
    if exe.name.lower() != "sdk-test.exe":
        raise ValueError("Expected the independent x86 SDK test owner")
    env = dict(os.environ, TMP=str(out), TEMP=str(out), LOCALAPPDATA=str(out))

    def replay(*params):
        run = subprocess.run([exe, *params], cwd=out, env=env, capture_output=True,
                             timeout=120, text=True, encoding="utf8", errors="replace")
        if run.returncode:
            raise RuntimeError(f"Replay failed {run.returncode}: {run.stderr[-500:]}")
        return run.stdout

    data = dict(owner=sha(exe.read_bytes()), saves=[], kernels=[], packages=[], scan=[])
    for path in args.save:
        path = path.resolve(strict=True)
        if path.suffix.lower() != ".egb" or path.stat().st_size > 64 << 20:
            raise ValueError("Expected an EGB of at most 64 MiB")
        raw = path.read_bytes()
        # Separate reference only. Limit decoded allocation and require CRC/EOF.
        times = []
        for _ in range(6):
            start = time.perf_counter_ns()
            decoder = zlib.decompressobj(31)
            result = decoder.decompress(raw, (128 << 20) + 1)
            elapsed = time.perf_counter_ns() - start
            if not decoder.eof or decoder.unused_data or len(result) > 128 << 20:
                raise ValueError("Expected a single gzip member within 128 MiB")
            decoded = len(result)
            del result
            times.append(elapsed / 1e6)
        lines = replay("--save-bench", path).splitlines()
        hz, size, unpacked = map(int, lines[0].split()[1:])
        rows = [list(map(int, row.split()[1:])) for row in lines[1:]]
        if (size, unpacked) != (len(raw), decoded) or path.read_bytes() != raw or hz <= 0:
            raise ValueError("Save changed or invalid timing")
        if len(rows) != 72 or sorted(r[:3] for r in rows) != [
                [b, t, m] for b in (4096, 65536) for t in range(12) for m in range(3)]:
            raise ValueError("Incomplete save benchmark")
        data["saves"].append(dict(sha=sha(raw), size=size, decoded=decoded, hz=hz,
                                  zlib_ms=times[1:], rows=rows))
    data["cases"] = {}
    data["fixtures"] = {}
    for _ in range(5):
        stdout = replay()
        for key, (receipt, note) in FIXTURES.items():
            if receipt in stdout:
                data["fixtures"][key] = note
        cases = {k: [int(x), int(y)] for k,x,y in re.findall(r"^CASE (\w+) (\d+) (\d+)",stdout,re.M)}
        if not cases or (data["cases"] and data["cases"] != cases):
            raise ValueError("Missing or inconsistent fixture outcomes")
        data["cases"] = cases
        pairs = re.findall(r"262144 (quad queries|particle directions) scalar=(\d+)us packed=(\d+)us", stdout)
        counts = re.findall(r"^COUNT (\w+) (\d+) (\d+)", stdout, re.M)
        if len(pairs) != 2 or len(counts) != 5:
            raise ValueError("Missing detached owner metrics")
        data["kernels"].append({k: [int(x), int(y)] for k, x, y in pairs + counts})
    for line in replay("--traffic-bench").splitlines():
        if re.match(r"^\d+,", line):
            n, hit, algorithm, ns = line.split(",")
            data["scan"].append([int(n), int(hit), int(algorithm), float(ns)])
    if args.package:
        path = args.package.resolve(strict=True)
        if path.name.lower() != "simcity_game.package":
            raise ValueError("Only the existing trusted SimCity_Game.package fixture is supported")
        with path.open("rb") as source:
            data["package_sha256"] = hashlib.file_digest(source, "sha256").hexdigest()
        for _ in range(3):
            result = replay("--package-replay", path)
            match = re.search(r"REFPACK (\d+) (\d+) (\d+) (\d+)", result)
            if not match:
                raise ValueError("Missing package record")
            data["packages"].append(list(map(int, match.groups())))
    return data

def audit41(path):
    """Only accept one complete production segment. Use the paired viewer for rotations."""
    rows = [json.loads(line) for line in path.read_bytes().splitlines()]
    if not rows or rows[0]["ea"] not in (41, 42, 43, 44, 45, 46, 47) or any(
                       s["ea"] != rows[0]["ea"] or s["replay"] or s["seq"] != i or
                       s["session"] != rows[0]["session"] or s["play"] != rows[0]["play"]
                       for i, s in enumerate(rows)):
        raise ValueError("Expected a complete single-worker Audit41, Audit42, Audit43, Audit44, Audit45, Audit46 or Audit47 log")
    last = rows[-1]
    tasks = last["tasks"]
    route = tasks["route"]
    if (last["reason"] != "stop" or last["io_errors"] or last["skipped"] or
            not route["ledger_valid"] or route["ordinal"] != 1 or route["active_calls"] or
            route["stock_fallbacks"] or not 0 <= route["accepted_pops"] <= route["computed_pops"]):
        raise ValueError("Unsettled route coverage")
    for t in tasks.values():
        if (t["overflow"] or t["posted"] != t["taken"] + t["pending"] or
                t["taken"] != t["completed"] + t["rejected"] or
                ("accepted" in t and t["completed"] != t["accepted"] + t["replaced"] + t["awaiting_ack"])):
            raise ValueError("Inconsistent audit counters")
    return dict(ea=last["ea"], tasks=tasks, hz=last["hz"], records=len(rows),
                seconds=(last["end_qpc"]-last["start_qpc"])/last["hz"])


def report(data):
    groups = inventory()
    lines = ["# SDK 优化收益与瓶颈实测", "",
             "本页按证据来源分开统计。正值表示节省，负值表示额外成本。各阶段可能重叠，禁止相加推算进城时间或帧率。",
             "", "## 存档文件对照", "",
             "每份存档按 4 KiB 和 64 KiB 两种请求顺序读完压缩数据。系统文件缓存已预热，每种 12 轮，逐字节校验。基准为独立 Win32 ReadFile，SDK 首开前清空 SDK 快照，复开保留快照。总计包含打开、读取和关闭。底层次数只计 ReadFile，不含文件映射访问。",
             "", "| 样本 SHA 前缀 | 压缩 / 解压 MiB | 请求 KiB | 首开启用快照¹ | 底层读取 基准→首开 | 基准 ms | SDK 首开 ms | 其中打开 ms | SDK 复开 ms | 首开节省 ms |",
             "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|"]
    med = stats.median
    for s in data["saves"]:
        for b in [4096, 65536]:
            rows = [r for r in s["rows"] if r[0] == b]
            def col(mode, index):
                return [r[index] for r in rows if r[2] == mode]
            def ms(mode, index=6):
                return med(col(mode, index)) * 1000 / s["hz"]
            lines.append(f'| {s["sha"][:10]} | {s["size"]/2**20:.2f} / {s["decoded"]/2**20:.2f} | {b//1024} | '
                         f'{sum(col(1,3))}/12 | {med(col(0,4)):.0f} → {med(col(1,4)):.0f} | {ms(0):.3f} | '
                         f'{ms(1):.3f} | {ms(1,5):.3f} | {ms(2):.3f} | {ms(0)-ms(1):+.3f} |')
    lines += ["", "¹ 计数表示启用压缩输入快照，首开需要完整解码校验。压缩尺寸须在 256 KiB 至 8 MiB，解码尺寸上限 32 MiB，另有可用内存检查。跳过快照后文件窗口仍可工作。复开会逐字节核验压缩输入。", "",
              "### 独立解码参考", "",
              "Python zlib 单成员 gzip 解码，内存输入，预热后 5 次中位数，包含输出分配。游戏使用原生解码流，以下数据无法代表实际游戏耗时。", ""]
    for s in data["saves"]:
        lines.append(f'- {s["sha"][:10]}　{med(s["zlib_ms"]):.2f} ms')
    lines += ["", "## 离线同工作量对照", "",
              "正负差取两组中位数之差。几何和粒子各 5 轮，目的地每种情况 10 轮。资源包完整遍历 3 轮，先验证有界解码，再运行标量参考，逐条校验输出。包内全部记录不能视为一次读档的资源需求。",
              "", "| 范围 | 基准 ms | SDK ms | 节省 ms | 节省比例 |", "|---|---:|---:|---:|---:|"]
    def compare(label, base, sdk):
        if base <= 0:
            raise ValueError("Missing baseline")
        lines.append(f"| {label} | {base:.4f} | {sdk:.4f} | {base-sdk:+.4f} | {100*(base-sdk)/base:+.1f}% |")
    def pair(key):
        return [med(sample[key][i] for sample in data["kernels"]) for i in (0,1)]
    for key,label in [("quad queries","四边形判断"),("particle directions","粒子方向分箱")]:
        compare(label+" 262,144 次",*[v/1000 for v in pair(key)])
    for hit,label in [(0,"首项命中"),(32768,"全部未命中")]:
        samples = [[r[3] for r in data["scan"] if r[:3] == [32768,hit,version]] for version in (35,36)]
        if any(len(v)!=10 for v in samples):
            raise ValueError("Incomplete scan benchmark")
        compare("目的地 32,768 行，"+label+"，折算千次",*[med(v)/1000 for v in samples])
    if data["packages"]:
        n, size, a, b = map(med,zip(*data["packages"]))
        compare(f"RefPack {n:,} 条，输出 {size/2**20:.1f} MiB",a/1e6,b/1e6)
    lines += ["","### 独立夹具工作量", "", "单位不同的指标不能换算为耗时。顶点只测分配策略，上传按源码容量折算，不包含 GPU。",""]
    for key,label in [("decoded_reads","4 字节读取请求 → 解码流补窗调用"),
                      ("loading_ui","阶段 6 无输入时界面请求 → 实际执行"),
                      ("write_u32","大端整数个数 → 底层写入调用"),
                      ("vertex_misses","48 个尺寸请求、空闲 4/8 KiB 缓冲时的分配未命中"),
                      ("quad_batches","16,384 个四边形的理论上传批数")]:
        a,b = pair(key)
        lines.append(f"- {label}　{a:,} → {b:,}")
    cases = data["cases"]
    case_notes = {
        "纹理": "阶段 6 合成队列，排空调用 %d 次" % cases["publication"][1],
        "载入": "阶段 6 一次发布，完成泵执行 %d 轮" % cases["publication"][0],
        "网格": "道路请求 %d 次、构建 %d 次，路口请求 %d 次、构建 %d 次" %
                tuple(cases["mesh_road"]+cases["mesh_junction"]),
        "道路": "刷新 %d 次，更新 %d 次" % tuple(cases["refresh"]),
        "交通队列": "初始节点 %d，删除与出队后剩余 %d" % tuple(cases["heap"]),
        "路线": "传播访问 %d 次，堆剩余 %d" % tuple(cases["propagation"]),
        "并发": "配置 8 线程时初始化掩码 %#x → %#x" % tuple(cases["worker_mask"]),
        "地块": "连续更新 %d 次，首轮标志触发 %d 次" % tuple(cases["lots"]),
        "纹理驻留": "阶段 6 单帧扫描额度 %d → %d" % tuple(cases["ttl"]),
        "AO 缓存": "2D 与 3D 合计 %d 次请求，实际写入 %d 次" % tuple(cases["ao"]),
    }
    for label, note in {**case_notes, **data["fixtures"]}.items():
        lines.append(f"- {label}　{note}")
    if data.get("audit"):
        a = data["audit"]
        lines += ["", f'## {a["ea"]}-EA 实机交通', "",
                  f'单个已结算 Worker 段，{a["seconds"]:.2f} 秒，{a["records"]:,} 条 SDK Infra 快照。计时只覆盖 Worker 计算。', "",
                  "| 类型 | 投递 | 领取 | 完成 | 拒绝 | 未领取 | 采用 | 回收 | 未确认 | 计算 ms |",
                  "|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|"]
        for k, label in [("route","寻路"),("junction","路口"),("lane","车道"),("upload","上传"),("page","分页")]:
            t = a["tasks"][k]
            counts = [str(t.get(j,"未知")) for j in "posted taken completed rejected pending accepted replaced awaiting_ack".split()]
            lines.append(f'| {label} | '+" | ".join(counts)+f' | {1000*t["compute_ticks"]/a["hz"]:.3f} |')
        t = a["tasks"]["route"]
        x,total = t["accepted_pops"],t["accepted_pops"]+t["local_pops"]
        lines += ["", f"受管寻路实际采用 {x:,} / {total:,} 次出队，接管率 **{100*x/total:.8f}%**。" if total else "无出队，接管率未知。"]
    coverage = dict(READOUT)
    if not data["packages"]:
        coverage.pop("包解压")
    coverage.update(dict.fromkeys(case_notes,"独立夹具，净节省未知"))
    for key in data["fixtures"]:
        coverage.setdefault(key, "独立夹具计数")
    if data.get("audit"):
        for key in ["寻路调度", "路口", "车道"]:
            coverage[key] = "实机任务量，净节省未知"
    lines += ["","## SDK 入口指标清单","",
              f"本轮 {len(coverage)}/{len(groups)} 类至少有一项工作量或耗时数据，另有 {len(groups)-len(coverage)} 类缺少定量结果。分组有数据不代表组内所有入口都已测量。", "",
              f"按 sdk_entries.h 静态登记 {sum(len(g[1]) for g in groups.values())} 个入口或安装组，分为 {len(groups)} 类。含可选项，实际安装和触发次数未知。每组均需对照同样输入的耗时与工作量。只在上表有对应证据时报告实测值，未测项目保持未知。",
              "", "| 范围 | 工作量与瓶颈指标 | 当前证据 | 对应源码入口 |", "|---|---|---|---|"]
    for group,(unit,names) in groups.items():
        lines.append(f"| {group} | {unit} | {coverage.get(group,'未测')} | "+ "、".join(f"`{k}`" for k in names)+" |")
    lines += ["", "## 仍缺少的实机证据", "",
              "现有回执没有选档、首个 EGB、模拟状态恢复结束、资源就绪和首次可交互的同一时钟时间戳。缺少同机、同档、相同模组和冷热条件下的游戏原版与 SDK 对照。无法计算整段净收益，亦不能认定社区约 1 秒与这里使用同一计时边界。",
              "", "独立 x86 测试程序 SHA-256 为 `"+data["owner"]+"`。"]
    if data.get("package_sha256"):
        lines.append(f'资源包 SHA-256 为 `{data["package_sha256"]}`。')
    return "\n".join(lines)+"\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--owner", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--save", type=Path, action="append", required=True)
    parser.add_argument("--package", type=Path, help="Trusted local SimCity_Game.package fixture")
    parser.add_argument("--audit", type=Path, help="One complete non-rotated Audit41, Audit42, Audit43, Audit44, Audit45, Audit46 or Audit47 segment")
    args = parser.parse_args()
    inventory()
    data = collect(args)
    if args.audit:
        data["audit"] = audit41(args.audit)
    summary = report(data)
    (args.out/"metrics.json").write_text(json.dumps(data,indent=2), encoding="utf8")
    (args.out/"metrics.md").write_text(summary, encoding="utf8")

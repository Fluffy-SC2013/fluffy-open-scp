"""Read-only Windows HUD for the existing SimCity process. No keyboard hooks."""
import argparse
from collections import deque
import ctypes as c
import hashlib
import json
import math
import os
from pathlib import Path
import queue
import statistics
import subprocess
import threading
import time
import tkinter as tk

import retail_frames


class Series:
    """A single continuous CPU-start timeline. Never splice focus or swap chains."""
    def __init__(self):
        self.events = deque(maxlen=4000)
        self.key = None
        self.last = 0

    def add(self, row, now):
        key = tuple(row[k] for k in ('pid', 'chain', 'qpc_hz', 'foreground_at_poll'))
        t, hz = row['cpu_start_qpc'], row['qpc_hz']
        if hz <= 0 or t <= 0:
            self.events.clear()
            return
        if self.events and (key != self.key or now-self.last > 2 or
                            not 0 < t-self.events[-1]['cpu_start_qpc'] <= 2*hz):
            self.events.clear()
        self.key, self.last = key, now
        self.events.append(row)
        while t-self.events[0]['cpu_start_qpc'] > 10*hz:
            self.events.popleft()

    def stats(self, now):
        if now-self.last > 2 or len(self.events) < 2:
            return {}
        recent = [r for r in self.events if
                  self.events[-1]['cpu_start_qpc']-r['cpu_start_qpc'] <= r['qpc_hz']]
        shown = [r['displayed_ms'] for r in recent
                 if math.isfinite(r['displayed_ms']) and r['displayed_ms'] > 0]
        try:
            result = next(retail_frames.report(self.events))
        except (ValueError, StopIteration):
            return {}
        result['window_displayed_fps'] = result['displayed_fps']
        result['displayed_fps'] = round(1000*len(shown)/sum(shown), 1) if len(shown) >= 2 else None
        result['foreground'] = self.key[-1]
        result['begin_qpc'] = self.events[0]['cpu_start_qpc']
        result['end_qpc'] = self.events[-1]['cpu_start_qpc']
        for name in ('cpu_busy_ms', 'cpu_wait_ms'):
            values = [r.get(name) for r in list(self.events)[:-1]]
            if all(v is not None and math.isfinite(v) and v >= 0 for v in values):
                result[name] = round(statistics.median(values), 3)
        return result


def counters(proc, bus):
    for line in proc.stdout:
        bus.put(('counter', json.loads(line)))
    bus.put(('counter', {'count': -1}))


def frames(args, pid, bus, stop):
    class Sink:
        def writerow(self, values):
            if isinstance(values[0], str):
                self.fields = values
            else:
                bus.put((stop, dict(zip(self.fields, values))))
    try:
        lib = c.CDLL(str(args.api.resolve(strict=True)))
        retail_frames.capture(lib, pid, args.pipe, float('inf'), Sink(), stop)
    except Exception as exc:
        bus.put((stop, str(exc)))


TEXT = {
    'zh-CN': ('性能监测', '等待游戏', '多个游戏实例', '采样中断', '前台', '后台',
              '采集中', '显示 FPS', '帧间隔 · 最近 10 秒', '最忙线程', 'GPU 3D',
              '工作集', '专用显存', '阶段 / 模拟速度 / Tick 不可用',
              '等待帧事件', '帧数据不可用', '记录失败', '已记录', '条', '仅系统数据'),
    'en-US': ('Performance', 'Waiting for game', 'Multiple games', 'Sampling lost',
              'Foreground', 'Background', 'Live', 'Display FPS', 'Frame intervals · 10 s',
              'Top thread', 'GPU 3D', 'Working set', 'Dedicated GPU', 'Phase / speed / tick unavailable',
              'Waiting for frames', 'Frames unavailable', 'Log failed', 'Recorded', 'samples', 'Counters only')
}
BG, FG, MUTED, GREEN, BLUE, GOLD = '#101820', '#eef4fa', '#acbdcb', '#6de3bc', '#7dbbff', '#ffc06d'


def fmt(value, suffix='', divisor=1):
    return '—' if value is None else f'{value/divisor:.1f}{suffix}'


TICK_LABELS = {
    'zh-CN': dict(search='正在定位城市', missing='未确认当前城市', denied='无法读取进程',
                  unsupported='版本不支持', sampling='正在采样', stalled='未推进', moving='推进中',
                  gap='采样中断'),
    'en-US': dict(search='Locating city', missing='No confirmed city', denied='Read denied',
                  unsupported='Unsupported build', sampling='Sampling', stalled='No advance',
                  moving='Advancing', gap='Sample gap')
}


def clock_value(query):
    value = c.c_int64()
    if not query(c.byref(value)):
        raise OSError('QPC unavailable')
    return value.value


def offline_ticks(pid, bus, stop):
    # discover_game expects a cancellation token with a Path-like exists method.
    class Cancel:
        exists = stop.is_set

    def send(value):
        bus.put(('tick', (stop, value)))

    try:
        from map_resource_watch import Reader, EXE_HASH, TICK_OFFSET, discover_game, assert_city
        reader = Reader(pid)
        try:
            module = next(m for m in reader.modules if m['name'].lower() == 'simcity.exe')
            if hashlib.sha256(Path(module['path']).read_bytes()).hexdigest() != EXE_HASH:
                send('unsupported')
                return
            hz = clock_value(c.windll.kernel32.QueryPerformanceFrequency)
            base = module['base']
            while not stop.is_set():
                send('search')
                try:
                    binding = discover_game(reader, base, Cancel())
                    if not binding or not binding[2]:
                        raise ValueError('no rendered city')
                    game, scripts, graphics = binding
                    env = reader.u32(game + 0x3D4)
                    while not stop.is_set():
                        assert_city(reader, base, game, scripts, graphics, env)
                        tick = reader.u32(game + TICK_OFFSET)
                        at = clock_value(c.windll.kernel32.QueryPerformanceCounter)
                        assert_city(reader, base, game, scripts, graphics, env)
                        send((env, hz, at, tick))
                        stop.wait(.1)
                except PermissionError:
                    raise
                except (OSError, ValueError):
                    send('missing')
                    stop.wait(15)
        finally:
            reader.close()
    except PermissionError:
        send('denied')
    except (OSError, ValueError, StopIteration, ImportError):
        send('unsupported')


class TickSeries:
    def __init__(self):
        self.points = deque(maxlen=160)
        self.status = 'search'
        self.last = 0

    def append(self, value, now):
        if isinstance(value, str):
            self.points.clear()
            self.status = value
            return
        city, hz, at, tick = value
        if self.points:
            prev = self.points[-1]
            if (prev[:2] != (city, hz) or not 0 < at-prev[2] <= hz/2 or tick < prev[3]):
                self.points.clear()
        self.points.append(value)
        self.last, self.status = now, 'sampling'

    def summary(self, now, frame=None):
        if not self.points:
            return dict(status=self.status)
        if now-self.last > .5:
            return dict(status='gap')
        city, hz, end, _ = self.points[-1]
        begin = end-2*hz
        if frame:
            if frame['qpc_hz'] != hz:
                return dict(status='gap')
            begin, end = frame['begin_qpc'], frame['end_qpc']
        selected = [v for v in self.points if begin <= v[2] <= end]
        if (len(selected) < 2 or selected[0][2]-begin > .25*hz
                or end-selected[-1][2] > .25*hz):
            return dict(status='sampling')
        first, last = selected[0], selected[-1]
        span = (last[2]-first[2])/hz
        delta = last[3]-first[3]
        return dict(status='moving' if delta else 'stalled', environment=city,
                    begin_qpc=first[2], end_qpc=last[2], qpc_hz=hz, samples=len(selected),
                    first_tick=first[3], last_tick=last[3], delta=delta,
                    ticks_per_second=round(delta/span, 2), seconds=round(span, 3))


class Diagnostic:
    target = 3
    limit = 120

    def __init__(self):
        self.samples = deque(maxlen=32)
        self.windows = []
        self.key = None

    def counter(self, row):
        if row.get('window'):
            self.samples.append(row)

    def thread_summary(self, frames, current):
        rows = [r for r in self.samples
                if (r['pid'], r['start']) == (current['pid'], current['start'])
                and r['window']['hz'] == frames['qpc_hz']
                and frames['begin_qpc'] <= r['window']['begin'] < r['window']['end'] <= frames['end_qpc']]
        tids = {r['window']['tid'] for r in rows}
        if len(tids) != 1:
            return None
        tid = tids.pop()
        summary = dict(tid=tid, samples=len(rows), hottest=sum(r['tid'] == tid for r in rows))
        for field in ('cpu', 'user', 'kernel', 'switches', 'other_threads'):
            values = [r['window'].get(field) for r in rows]
            if all(v is not None and math.isfinite(v) for v in values):
                summary[field] = round(statistics.median(values), 2)
        return summary

    def observe(self, entry):
        f, c = entry['frames'], entry['counters']
        if not f:
            return
        key = (c['start'], c['pid'], f['chain'], f['qpc_hz'])
        if self.key != key:
            self.key = key
            self.windows.clear()
        if (not f['foreground'] or f['span_s'] < 9.8 or f['intervals'] < 100
                or f['timing_mismatches'] or f['displayed_fps'] is None
                or c.get('cpu') is None or c.get('gpu') is None
                or (self.windows and f['begin_qpc'] < self.windows[-1]['frames']['end_qpc'])):
            return
        self.windows.append(dict(entry, window_thread=self.thread_summary(f, c)))

    def remaining(self, f):
        partial = 0
        if f.get('foreground'):
            start = self.windows[-1]['frames']['end_qpc'] if self.windows else f['begin_qpc']
            partial = min(f['span_s'], max(0, (f['end_qpc']-start)/f['qpc_hz']))
        return max(0, 10*(self.target-len(self.windows))-min(9, partial))

    def report(self, reason):
        return dict(reason=reason, target=self.target, accepted=len(self.windows),
                    slow_windows=sum(w['frames']['over_50ms']*2 > w['frames']['intervals']
                                     for w in self.windows), windows=self.windows)


PROGRESS = {
    'zh-CN': ('有效段', '还需约', '秒前台数据', '超时上限剩', '完成 · 采集已停止',
              '超时 · 样本不足', '报告已保存', '低帧段', '打开报告', '已停止 · 写入失败'),
    'en-US': ('Valid', 'Need ~', 's in focus', 'Timeout in', 'Complete · stopped',
              'Timeout · partial', 'Report saved', 'Slow', 'Open report', 'Stopped · write failed')
}


class Monitor:
    def __init__(self, root, args):
        self.root, self.args = root, args
        self.lang = args.lang
        self.diag = Diagnostic() if args.api else None
        self.ticks = TickSeries() if getattr(args, 'ticks', False) else None
        self.started = time.monotonic()
        self.finished = None
        self.report_path = args.output.with_suffix(args.output.suffix+'.report.json')
        self.row, self.series, self.bus = {}, Series(), queue.SimpleQueue()
        self.last, self.logged, self.stamp = 0, 0, 0
        self.stop, self.error, self.write_error = threading.Event(), None, False
        self.log = args.output.open('x', encoding='utf-8', buffering=1)
        self.canvas = tk.Canvas(root, width=346, height=390 if self.diag else 328, bg=BG, highlightthickness=0)
        self.canvas.pack()
        root.configure(bg=BG)
        root.geometry(f'+{max(0, root.winfo_screenwidth()-370)}+55')
        root.attributes('-topmost', True)
        self.canvas.bind('<Button-1>', self.language)
        root.protocol('WM_DELETE_WINDOW', self.close)
        shell = Path(os.environ['SystemRoot']) / 'System32/WindowsPowerShell/v1.0/powershell.exe'
        self.proc = subprocess.Popen([str(shell), '-NoProfile', '-NonInteractive', '-File',
                                      str(Path(__file__).with_name('live_counters.ps1'))],
                                     stdout=subprocess.PIPE, creationflags=subprocess.CREATE_NO_WINDOW)
        threading.Thread(target=counters, args=(self.proc, self.bus), daemon=True).start()
        self.update()

    def language(self, event):
        if event.x >= 290 and event.y <= 36:
            self.lang = 'en-US' if self.lang == 'zh-CN' else 'zh-CN'

            if self.finished:
                self.draw({}, {})
        elif self.finished and not self.write_error and event.y >= 320:
            os.startfile(self.report_path)

    def finish(self, reason):
        self.finished = reason
        self.stop.set()
        self.proc.terminate()
        try:
            self.log.close()
            with self.report_path.open('x', encoding='utf8') as out:
                json.dump(self.diag.report(reason), out, indent=2, allow_nan=False)
        except OSError:
            self.write_error = True

    def close(self):
        if self.diag and not self.finished:
            self.finish('cancelled')
        if self.finished:
            self.root.destroy()
            return
        self.stop.set()
        self.proc.terminate()
        self.log.close()
        self.root.destroy()

    def receive(self, now):
        for _ in range(5000):
            try:
                src, data = self.bus.get_nowait()
            except queue.Empty:
                break
            if src == 'counter':
                if self.row.get('start') != data.get('start') or self.row.get('pid') != data.get('pid'):
                    if self.diag and data.get('pid') and self.diag.key and self.diag.key[:2] != (data['start'], data['pid']):
                        self.diag = Diagnostic()
                    self.stop.set()
                    self.series, self.stop, self.error = Series(), threading.Event(), None
                    if self.ticks:
                        self.ticks = TickSeries()
                        if data.get('pid'):
                            threading.Thread(target=offline_ticks, daemon=True,
                                             args=(data['pid'], self.bus, self.stop)).start()
                    if data.get('pid') and self.args.api:
                        threading.Thread(target=frames, daemon=True,
                                         args=(self.args, data['pid'], self.bus, self.stop)).start()
                if self.diag:
                    self.diag.counter(data)
                self.row, self.last = data, now
            elif src == 'tick':
                token, value = data
                if token is self.stop:
                    self.ticks.append(value, now)
            elif src is self.stop:
                if isinstance(data, str):
                    self.error = data
                else:
                    self.series.add(data, now)

    def update(self):
        now = time.monotonic()
        self.receive(now)
        row = self.row if not self.last or now-self.last < 4 else {'count': -1}
        stat = self.series.stats(now) if row.get('pid') and not self.error else {}
        if row.get('pid') and now-self.stamp >= 1:
            self.stamp = now
            try:
                entry = dict(utc_ms=time.time_ns()//1000000, counters=row, frames=stat, error=self.error)
                if self.ticks:
                    entry['tick_live'] = self.ticks.summary(now)
                    entry['tick_window'] = self.ticks.summary(now, stat) if stat else None
                self.log.write(json.dumps(entry, allow_nan=False)+'\n')
                if self.diag:
                    tick = entry.get('tick_window')
                    if not tick or tick['status'] in ('moving', 'stalled', 'denied', 'unsupported'):
                        self.diag.observe(entry)
                self.logged += 1
            except (OSError, ValueError):
                self.write_error = True
        if self.diag:
            if self.write_error:
                self.finish('write_error')
            elif len(self.diag.windows) >= self.diag.target:
                self.finish('complete')
            elif now-self.started >= self.diag.limit:
                self.finish('timeout')
            if self.finished:
                self.draw({}, {})
                return
        self.draw(row, stat)
        self.root.after(250, self.update)

    def draw(self, row, stat):
        t = TEXT[self.lang]
        self.root.title('OpenSCP  /  '+t[0])
        canvas = self.canvas
        canvas.delete('all')

        def label(x, y, text, color=FG, size=13, bold=False, anchor='w'):
            canvas.create_text(x, y, text=text, fill=color, anchor=anchor,
                               font=('Microsoft YaHei UI', -size, 'bold' if bold else 'normal'))

        status = {0: t[1], 1: t[6], -1: t[3]}.get(row.get('count', 0), t[2])
        if stat:
            status += '  ·  '+t[4 if stat['foreground'] else 5]
        elif row.get('pid'):
            status = t[15] if self.error else t[14] if self.args.api else t[19]
        if self.finished:
            self.summary(label, canvas)
            return
        if self.diag:
            p = PROGRESS[self.lang]
            left = math.ceil(self.diag.remaining(stat))
            timeout = max(0, math.ceil(self.diag.limit-(time.monotonic()-self.started)))
            label(16, 333, f'{p[0]} {len(self.diag.windows)}/3   {p[1]} {left} {p[2]}', FG, 12)
            canvas.create_rectangle(16, 348, 330, 353, fill='#31414e', width=0)
            canvas.create_rectangle(16, 348, 16+314*(30-left)/30, 353, fill=GREEN, width=0)
            label(16, 370, f'{p[3]} {timeout} s', MUTED, 12)
        color = GREEN if stat.get('foreground') else GOLD
        canvas.create_oval(15, 14, 23, 22, fill=color, outline='')
        label(32, 18, status, color, 13, True)
        label(278, 18, time.strftime('%H:%M:%S'), MUTED, 12, anchor='e')
        label(330, 18, 'EN' if self.lang == 'zh-CN' else '中文', BLUE, 13, True, 'e')
        for x, name, value in ((16, t[7], 'displayed_fps'), (131, '1% Low', 'one_percent_low_fps'),
                               (238, 'P95 · ms', 'p95_ms')):
            label(x, 49, name, MUTED, 12)
            label(x, 76, fmt(stat.get(value)), FG, 24, True)
        label(16, 110, t[8], MUTED, 12)
        for ms in (16.67, 33.33, 50):
            y = 178-ms
            canvas.create_line(16, y, 288, y, fill='#31414e')
            label(331, y, f'{ms:.1f}', MUTED, 10, anchor='e')
        if stat:
            events = list(self.series.events)
            end, hz = events[-1]['cpu_start_qpc'], stat['qpc_hz']
            points = []
            for a, b in zip(events, events[1:]):
                ms = (b['cpu_start_qpc']-a['cpu_start_qpc'])*1000/hz
                x = 288-27.2*(end-b['cpu_start_qpc'])/hz
                points.extend((x, 178-min(58, ms)))
                if ms > 58:
                    canvas.create_line(x, 120, x, 126, fill=GOLD)
            if len(points) >= 4:
                canvas.create_line(*points, fill=GREEN, width=1.5)
        for i, key in enumerate(('cpu', 'gpu', 'ram', 'vram')):
            x, y = 16+(i%2)*164, 201+(i//2)*30
            label(x, y, t[9+i], MUTED, 12)
            label(x+148, y, fmt(row.get(key), '%') if i < 2 else fmt(row.get(key), ' GiB', 2**30),
                  BLUE if i%2 else FG, 13, True, 'e')
        canvas.create_line(16, 252, 330, 252, fill='#31414e')
        if self.ticks and row.get('pid'):
            tick = self.ticks.summary(time.monotonic())
            label(16, 272, TICK_LABELS[self.lang][tick['status']], MUTED, 12)
            label(330, 272, fmt(tick.get('ticks_per_second'), ' Tick/s'), GREEN, 14, True, 'e')
        else:
            label(16, 272, t[13], MUTED, 12)
        label(16, 303, t[16] if self.write_error else f'{t[17]} {self.logged} {t[18]}',
              GOLD if self.write_error else GREEN, 12)
        label(330, 303, 'PID '+str(row.get('pid', '—')), MUTED, 12, anchor='e')


    def summary(self, label, canvas):
        p = PROGRESS[self.lang]
        done = self.finished == 'complete' and not self.write_error
        label(16, 20, p[9] if self.write_error else p[4 if done else 5], GREEN if done else GOLD, 16, True)
        label(330, 18, 'EN' if self.lang == 'zh-CN' else '中文', BLUE, 13, True, 'e')
        report = self.diag.report(self.finished)
        label(16, 63, f"{p[0]} {report['accepted']}/3      {p[7]} {report['slow_windows']}", FG, 14)
        label(45, 107, 'Tick/s' if self.ticks else ('帧间隔 ms' if self.lang == 'zh-CN' else 'Frame ms'), MUTED)
        label(155, 107, ('显示 FPS' if self.lang == 'zh-CN' else 'Display FPS') if self.ticks else '1% Low', MUTED)
        label(250, 107, 'P95 ms', MUTED)
        for i, entry in enumerate(self.diag.windows):
            f = entry['frames']
            y = 143+i*39
            label(16, y, str(i+1), MUTED)
            for x, k in zip((50, 155, 250), ('median_ms', 'one_percent_low_fps', 'p95_ms')):
                v = f[k]
                if self.ticks and k == 'median_ms':
                    v = (entry.get('tick_window') or {}).get('ticks_per_second')
                if self.ticks and k == 'one_percent_low_fps':
                    v = f.get('window_displayed_fps')
                label(x, y, fmt(v), FG, 16, True)
        if not self.write_error:
            label(16, 281, p[6], GREEN)
            label(16, 307, self.report_path.name, MUTED, 11)
            canvas.create_rectangle(16, 327, 330, 374, fill='#203954', width=0)
            label(173, 350, p[8], BLUE, 14, True, 'center')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--api', type=Path, help='trusted Intel PresentMon API 3.3 DLL')
    parser.add_argument('--pipe')
    parser.add_argument('--ticks', action='store_true', help='Read simulation ticks on verified offline build')
    parser.add_argument('--lang', choices=TEXT, default='zh-CN')
    options = parser.parse_args()
    if options.pipe and not options.pipe.startswith('\\\\.\\pipe\\'):
        parser.error('expected a local pipe')
    root = tk.Tk()
    monitor = Monitor(root, options)
    root.mainloop()

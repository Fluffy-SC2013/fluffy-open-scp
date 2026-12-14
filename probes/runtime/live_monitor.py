"""Read-only Windows HUD for the existing SimCity process. No keyboard hooks."""
import argparse
from collections import deque
import ctypes as c
import json
import math
import os
from pathlib import Path
import queue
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
        result['displayed_fps'] = round(1000*len(shown)/sum(shown), 1) if len(shown) >= 2 else None
        result['foreground'] = self.key[-1]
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


class Monitor:
    def __init__(self, root, args):
        self.root, self.args = root, args
        self.lang = args.lang
        self.row, self.series, self.bus = {}, Series(), queue.SimpleQueue()
        self.last, self.logged, self.stamp = 0, 0, 0
        self.stop, self.error, self.write_error = threading.Event(), None, False
        self.log = args.output.open('x', encoding='utf-8', buffering=1)
        self.canvas = tk.Canvas(root, width=346, height=328, bg=BG, highlightthickness=0)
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

    def close(self):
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
                    self.stop.set()
                    self.series, self.stop, self.error = Series(), threading.Event(), None
                    if data.get('pid') and self.args.api:
                        threading.Thread(target=frames, daemon=True,
                                         args=(self.args, data['pid'], self.bus, self.stop)).start()
                self.row, self.last = data, now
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
                self.log.write(json.dumps(dict(utc_ms=time.time_ns()//1000000, counters=row,
                                               frames=stat, error=self.error), allow_nan=False)+'\n')
                self.logged += 1
            except (OSError, ValueError):
                self.write_error = True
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
        label(16, 272, t[13], MUTED, 12)
        label(16, 303, t[16] if self.write_error else f'{t[17]} {self.logged} {t[18]}',
              GOLD if self.write_error else GREEN, 12)
        label(330, 303, 'PID '+str(row.get('pid', '—')), MUTED, 12, anchor='e')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--api', type=Path, help='trusted Intel PresentMon API 3.3 DLL')
    parser.add_argument('--pipe')
    parser.add_argument('--lang', choices=TEXT, default='zh-CN')
    options = parser.parse_args()
    if options.pipe and not options.pipe.startswith('\\\\.\\pipe\\'):
        parser.error('expected a local pipe')
    root = tk.Tk()
    monitor = Monitor(root, options)
    root.mainloop()

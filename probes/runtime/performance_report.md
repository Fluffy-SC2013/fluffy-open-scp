# 进城计时与帧性能对照

只观察已由玩家启动的游戏。每次切换存档、视角、模拟速度或图形后端都另建记录。保持同一存档、分辨率、帧率上限和相机，记录实际生效的后端。不要为测量替换游戏文件或 MOD。下列 PowerShell 在本目录运行。

```powershell
$env:TMP = $env:TEMP = (New-Item -ItemType Directory -Force "D:/rust/packages/fluffy-open-scp/tmp/perf-check-$(Get-Date -Format yyyyMMdd)").FullName
$game = @(Get-Process SimCity)
if ($game.Count -ne 1) { throw 'Expected one game process' }
$run = Join-Path $env:TMP (Get-Date -Format yyyyMMdd-HHmmss)
python -B load_marks.py $game[0].Id "$run-load.json"
./sample_cpu.ps1 -ProcessId $game[0].Id -OutputFile "$run-cpu.csv" -Seconds 30
python -B performance_report.py paused --pid $game[0].Id --cpu "$run-cpu.csv" --load "$run-load.json" | Set-Content -Encoding utf8 "$run.json"
```

游戏前台按三次 Ctrl+Alt+F8，依次标记点击进入前、首次看见城市、首次确认可操作。第三次后立即开始 CPU 采样，保持暂停和视角不变。计时包含人工反应误差，不能推导解压或 GPU 上传耗时。五分钟超时自动释放热键。冷热进城分开，各三次取中位数。

另用新文件分别采集暂停平移、乌龟和猎豹，各 30 秒。CPU 以单个逻辑核心为 100%，每秒在两端可见的线程中选最高者，允许线程切换。无法读取时为空。前台标记只代表采样时刻。工作集下降无法单独证明换页。

报告按需传入同一场景的来源，保留独立统计，不推断时间同步。

- `--frames` 接受 retail_frames.py 或 retail_present.py 的 CSV。每条交换链单列。P99 取最近秩，1% Low 取最慢 1% 间隔均值的倒数，不满 100 个间隔返回空。间隔速率不能代表真实独立绘制率。
- `--pilot` 读取 frame_pilot 的完整窗口。与 CPU、帧事件一样必须提供 PID。
- `--ticks` 读取无表头的 elapsed_ns,tick，使用前后差。只用已验证游戏版本的探针。计数器回退时重新采样。
- `--counters` 读取历史 Vegas 的 top、thread 或带 user 的 cpu 列及 gpu 列。历史 CSV 和 Tick 没有 PID，需由记录者核对来源。
- 对比前检查前台覆盖、计时异常、输出设备和实际加载后端。不具备 PresentMon 或帧探针时只报告 CPU 与手动计时，不推断帧率、GPU 瓶颈或优化增益。

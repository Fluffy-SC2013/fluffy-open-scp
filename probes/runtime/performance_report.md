# 实时性能监测

首选独立置顶窗口，无需按键、倒计时或按指定顺序切换速度。关闭窗口即停止本次采集。
在 Windows x64、Python 3.10+（含 Tk）环境下，从本目录运行。输出必须是新文件。

```powershell
$env:TMP = $env:TEMP = (New-Item -ItemType Directory -Force "D:/rust/packages/fluffy-open-scp/tmp/perf-check-$(Get-Date -Format yyyyMMdd)").FullName
$log = Join-Path $env:TMP "monitor-$(Get-Date -Format HHmmss).jsonl"
python -B live_monitor.py $log
```

默认显示 Windows 计数器。启用帧统计时在命令末尾追加 `--api <可信的PresentMonAPI2.dll绝对路径>`，Intel Graphics Software 的已有服务可追加 `--pipe \\.\pipe\pm2_igs`。需要 API 3.3，不启动新服务。右上角 EN / 中文切换语言。

- 自动跟踪唯一 SimCity 进程，每秒记录一条 JSON。多实例时不猜测。前后台为事件拉取时的窗口状态。进程、焦点、交换链、计时频率改变或超过两秒的中断切断帧序列。丢失数据时显示横线。
- 显示 FPS 取最近一秒有效显示时长计算（1000 除以平均毫秒数）。曲线、P95、1% Low 使用最近最多十秒的 CPU 起帧间隔，超过 58 ms 的尖峰在图顶标色。不足 100 个间隔时不报 1% Low。日志中各秒窗口互有重叠，不可直接相加。
- CPU 为每次采样最忙线程占一个逻辑核的比例，GPU 为该进程最忙 3D 引擎占用，专用显存按设备求和。系统计数器与帧事件独立采样。无法确认当前城市、阶段、模拟速度或 Tick 时不推断。独占全屏可能遮挡独立窗口。
- 仅观察与记录，不改游戏文件、设置、模拟速度或存档。

## 帧诊断自动结束

带 `--api` 启动时，进度条显示有效段数、预计仍需前台采样秒数与最长剩余等待时间。收满三个互不重叠的窗口后停止，最长 120 秒（包含后台等待）。每段至少 9.8 秒、100 个帧间隔，有显示帧率和系统 CPU、GPU 读数，计时偏差计数为零。按 QPC 首尾时间去重，进程或交换链变化后重新计数。后台或数据缺失会延长等待。未带 API 时仍为连续系统计数器模式，关闭窗口停止。

在日志名后附加 `.report.json` 保存结果。complete、timeout、cancelled 分别表示达标、超时、手动关闭。每段过半帧间隔超过 50 ms 记为低帧段。达到采样目标不代表达到性能目标。各段可跨不同场景，不能据此认定模拟速度。系统线程和 GPU 占用是入选时的最近一次观测，不是整段平均值。

`cpu_busy_ms` 和 `cpu_wait_ms` 是 PresentMon 帧级指标的中位数，不能解释为指定线程的 CPU 执行时间和全部等待时间。不同指标的中位数不能直接加减。模块归因还需要同一时段的函数采样或游戏内分段计时。

### 游戏窗口线程

`counters.window` 通过游戏主窗口反查所属线程，并校验进程 ID。每次读取重新确认线程身份，独立于最忙线程排名。报告中的 `window_thread` 只汇总同一进程实例、同一 QPC 频率且整个计数器查询都在当前帧窗口内的样本。没有完整样本或出现多个窗口线程时返回 null。报告里的样本来自实时计数器流，每秒日志有可能重复或跳过部分计数器记录。

- `samples` 为纳入的查询数，`hottest` 为窗口线程同时排名第一的次数。
- `cpu`、`user`、`kernel` 是 Windows 线程 CPU 总占用、用户态和内核态占用百分比的中位数，单核为 100%。计数器可能有少量测量误差。
- `other_threads` 是同进程其余有效线程占用合计的中位数，`switches` 是窗口线程每秒上下文切换次数的中位数。未取得的指标不补零。
- 窗口线程可能执行游戏代码、UI、驱动和其他用户态库。用户态占用不能单独归因给某个子系统。

### 离线版模拟推进速率

在已有帧诊断命令后追加 `--ticks`。该选项只对与现有离线版探针 EXE_HASH 一致的 SimCity 进程启用外部只读采样，默认关闭。进程重启后重新定位当前渲染城市。城市不明确时等待并重试。版本不匹配或权限不足会标明状态，帧诊断仍可独立完成。

- 数据源为 `map_resource_watch.TICK_OFFSET` 指向的 EcoGame 计数器。读取前后检查同一城市与渲染对象。城市变化、计数回退、采样间隙超过 500 ms 均切断序列。
- `tick_live` 显示最近约 2 秒测量值。`tick_window` 限定在 PresentMon 帧窗口内，使用同频 QPC 对齐，首尾允许各 250 ms 采样误差，速率按实际覆盖秒数计算。定位城市期间的帧窗口不会当作配对结果。
- 推进中表示该段净增长，未推进表示样本有效且没有增长。两者都不判定玩家所选档位。帧率与模拟速度分开记录，`window_displayed_fps` 对应整段的有效显示时长，`displayed_fps` 对应最近一秒。
- 三段收满自动停止。单个窗口可能跨越模拟速度变化，比较档位前仍需另有档位证据。

## 历史人工计时与离线报告（可选）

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

## SCP-5 与 8K 采样

游戏运行时不要调用 RunAs。管理员授权切回游戏后曾出现黑屏和 8K 图层、地形退化。
在游戏未启动时由用户启动一次只读采集器并完成授权。启动器在申请权限前检查
SimCity 进程，发现已有进程时直接退出。采集器调用
`retail_prearm.wait_for_game(GAME)`，等待用户自行启动游戏、进入城市并在游戏前台按
F9。返回本次 PID 和窗口句柄后，仍须核验程序哈希和城市身份。
快捷键仅生效一次，15 分钟未触发则注销。此流程用于避开游戏内授权，设备重建后的
地形和图层恢复仍需单独验证。不要将新进程的窗口和上次进程地址混用。

`retail_city_stream.capture` 的可选 observe 回调在每次采样时返回
`{qpc, size:[width,height], pose}`，时间使用 Windows QueryPerformanceCounter，
尺寸使用物理客户区。使用新文件前缀，将游戏和独立窗口的输出分开保存。
`scp5_capture.py PID SimCity STEM API --pipe PIPE` 在普通权限下记录 PresentMon
3.3 的 Present 起点和 Windows 计数器。`STEM` 与 .graphics.jsonl 文件同名去掉后缀。

使用 bake_traffic.mjs 的 --live 模式将已录制数据经二进制管道输出到 STREAM。
`scp5_replay.py STEM STREAM OUTPUT VIEWER SAVE MAP DATA API --pipe PIPE`
按采样 QPC 间隔在独立 Vulkan 窗口回放。仅允许同环境、不含建筑编辑的相机轨迹，
静态存档 tick 与源 tick 分开记录。独立窗口的 tick 来自回放，没有运行模拟。
`scp5_report.py STEM FIRST STOP --replay OUTPUT` 对照 [FIRST,STOP) 对应序号段。
只取完整落在段内的最忙线程（单核百分比）与最忙 3D 引擎使用率中位数。
Present 间隔由起点 QPC 差分并校验，P95/P99 用最近秩法。实际重绘只来自
独立窗口几何提交标记，游戏端缺失。画面异常、前后台不同或轨迹不同的结果仅供排障。

### 进城阶段采样与模拟推进

给上面的 load_marks.py 加上 `--process`，按原顺序标记三次。也可直接传入玩家选定的实际游戏 PID，适用于改名程序。Windows 以查询和同步权限持有同一个进程句柄。标记之间约每 50 ms 采样一次。performance_report.py 从原始计数重新计算两个阶段的墙钟、累计 CPU 时间、平均占用核心数、读取次数、读取字节、最大采样间隔及前台状态。未加选项的旧记录仍可读取。

CPU 时间累计所有线程，可能超过墙钟。first_process_read_window_ms 表示首次观测到进程读取字节增加的相邻采样时刻，相对于第一标记。无变化时为空。读计数包含其他进程内活动，无法证明存档首次读取或物理磁盘访问。与手动标记不同钟源的历史记录不合并。

scp5_report.py 在游戏端按 QPC 将每个 Present 间隔映射到覆盖它的最小 tick 采样窗口，统计窗口两端 tick 变化与否，保留超过 50 ms 的窗口明细。相邻间隔可能共用采样窗口，长间隔天然更容易跨越 tick，不凭比例推导因果。车辆总数缺样时中位数为空，报告有效样本数。独立回放不计模拟推进。

2026-12-16 的 002241 排障记录中，序号 170–478 在 16.058 秒内推进 65 tick。372 个呈现间隔中 88 个超过 50 ms，其中 tick 变化组为 38/133，未变化组为 50/239。车辆总数仅有 64/309 个采样点可读。序号 24–135 未推进，仍出现一次 144.14 ms 间隔。该次采集存在图层和地形异常，仅供定位，不作游戏性能验收。后续先在正常画面下对照同镜头暂停与推进，保留线程运行和等待证据再决定优化对象。

### 窗口线程和长呈现间隔

scp5_report.py 在 game.activity 中按 Present 起点间隔是否超过 50 ms 分组，分别输出对应 PresentMon 记录的 CPU 忙碌、等待及 GPU 忙碌时间中位数和有效条数。window_threads 按窗口所属线程编号汇总完整计数器窗口。两类测量时间尺度不同，不能用整秒窗口替代逐帧线程时间。窗口线程也未必执行模拟。

如需线程状态，在另一个 PowerShell 中与现有 SCP-5 同时运行。沿用项目内 TMP、TEMP 和本轮文件前缀。仅观察已启动的实例，每次切换程序重新确定 PID。默认采样窗口线程，手动指定 -ThreadId 时必须由宿主确认线程归属。

```powershell
./thread_states.ps1 -ProcessId $game[0].Id -OutputFile "$run.threads.csv" -Seconds 60
python -B scp5_report.py $run $first $stop --threads "$run.threads.csv"
```

本次采样使用 Windows 线程快照，默认每次查询完成后等待 10 ms。先测开关采集的开销。报告检查进程启动时间、PID、线程创建时间、线程编号、窗口归属及 QPC 频率。只计入整个查询过程落在相邻 Present 起点之间的样本。acquired 和 retained 分别表示区间内采样数和保留数。各组保留有样本的间隔数，长间隔另列最大采样空隙。Running、Ready 和 Wait 是瞬时状态，不能换算成毫秒。UserRequest 等待原因不能定位到某把锁。缺样或跨界不能算等待。

2026-12-16 002241 排障片段 170–478 中，284 条不超过 50 ms 与 88 条超过 50 ms 的记录分别显示 CPU 忙碌中位 35.715 / 54.637 ms，CPU 等待 1.693 / 2.150 ms，GPU 忙碌 7.247 / 8.080 ms。窗口线程 7764 的 7 个完整计数器窗口 CPU 中位为 97.51%。旧样本无逐次线程快照，且存在画面异常。后续优先检查 CPU 计算和忙等，仍需正常画面与线程证据。

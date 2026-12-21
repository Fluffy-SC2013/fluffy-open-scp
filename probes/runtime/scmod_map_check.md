# SCMOD 地图自检 / Map preflight

构建一次即可。Build once with `cargo build --release --locked -p probes --example scmod-map-check`。
将一个或多个 SCMOD 拖到 `target/release/examples/scmod-map-check.exe`，或双击后拖入单个文件并回车。
Drag archives onto the executable. For noninteractive use run
`scmod-map-check.exe --cli --en <file.scmod> [...]`.

每个文件只读校验，不启动游戏。优先检查用户指定的实际文件，先报告结论和耗时，再调查警告。
Read-only, no game required. Exit codes use the most severe outcome across the batch.

- 0 静态通过 / static pass
- 1 航线水深低于 10 米、岸线方向异常或航网断开 / shallow shipping, shore orientation or connectivity warning
- 2 格式、内容或兼容性校验失败 / invalid or unsupported package
- 3 未完成，停止批次 / incomplete, stop batch (55 second deadline per file)

8K 单城检查当前编译器的运行库、INI、地图边界、地形、模拟层、统计图着色器及旧拆除规则标识。
原版尺寸多城按各城的 256² 地形和 128² 模拟数据检查。航线检查沿曲线采样地形和模拟水深，接点按端点坐标汇总。
10 米为发布预警值。实际通航、外部连接和统计图绘制仍需游戏验证。

8K checks target the bundled runtime and shader contract. Rebuild this tool after runtime changes.
Retail-size checks use individual city data. The 10 m threshold is a release warning.
Sampled depth and endpoint connectivity cannot establish in-game navigation or overlay rendering.

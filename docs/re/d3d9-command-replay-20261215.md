# SimCity 绘制提交与 OpenSCP 命令复用实验

2026-12-15。采用社区截图提出的独立模拟、场景快照、原生绘制方案作为设计假设。以下证据来自本机静态文件和 SDK 离屏实验。没有启动 SimCity、读取进程或替换游戏文件。

## 安装目录的 DLL

离线与 EA 两套安装中，下列四个 x86 文件逐一核对 SHA-256，两边对应文件哈希相同。调用关系以离线 EXE 的静态导入为准。

| 文件 | SHA-256 | 职责 |
|---|---|---|
| d3d9.dll | 266b7278565a0f46116baecd7647e2b163034d37b8863e86c056aa0b25d46880 | 本地 OpenSCP R11 代理。离线 EXE 导入 Direct3DCreate9 和三个 D3DPERF 标记接口 |
| D3DX9_43.dll | 0b28546be22c71834501f7d7185ede5d79742457331c7ee09efc14490dd64f5f | 离线 EXE 直接导入矩阵乘法、转置、版本检查及 D3DXCompileShader |
| D3DCompiler_43.dll | 2f23182ec6f4889397ac4bf03d62536136c5bdba825c7d2c4ef08c827f3a8a1c | 着色器编译库。D3DX9_43 文件包含其名称，未确认实际编译频次 |
| d3dx9_31.dll | e2065619fe6eb0034833b1dc0369deb4a6edc3110e38a1132eeafcf430c578a5 | 旧版辅助库。D3DX9_43 文件包含其名称，未见离线 EXE 直接导入 |

对应地图运行库源码在应用分支提交 `65855023` 的 `probes/runtime/native_map_runtime/`。R11 的 `proxy.cpp` 从系统目录取得 D3D9，创建设备工厂时初始化地图运行库。可选测试构建另有 graphics_test 分支。两处安装文件均含 R11 标记，均未发现 DXVK 后端文件名。开启地形修正才会绑定设备创建、像素着色器创建与设置。检查 `contour_device.h` 的 authoredMapActive、变体缓存与释放路径。R12 的外部后端链来自 `3f83a07e`，不能据此推断 R11 已经使用 Vulkan。

## 引擎内部

开发版路径相对于 `D:/ea-games/simcity_dev/new-cource/SimCity2013-source-tree/src`。

1. `SP/cAppSystem/PreInputUpdate.c:240` 调用模拟更新。`SC/cGameAppMode/HandleSimulationUpdate.c:34–80` 依次涉及分区、灾难、物理、游戏管理器、增量和道路。DLL 层拿到绘制时，这些调用有自己的执行路径。
2. `SP/cAppSystem/Draw.c:37–46` 先做 PreRenderWork，回收待释放着色器，再进入 Render。`SP/cRenderer/PreRenderWork.c:17` 进入 WaitForPlaybackAndPostPlaybackJob，检查前一轮回放和延后缓冲写任务。已完成任务不一定产生阻塞。
3. `SP/cRenderer/Init.c:101–124` 初始化录制、回放及各自缓冲区，开发版两开关均为 true。`StartRecording.c:20–37` 在禁用录制时走直接路径。`Render.c:243–322` 遍历绘制任务与图层。
4. `SP/cRenderer/StartPlayback.c:40–65` 在允许异步、下一帧无需强制等待、任务创建成功时排入回放任务，否则同步执行。分支前还要等上一轮 post-playback-and-sim 任务。`SP/cD3D9_Player/StartPlaybackJob.c` 设置回调，`SP/cD3D9_Player/Present.c` 调用真实设备并处理丢失。
5. `SC/cPhysicsWorld/Update.c:178–187` 在地形加入后的第一帧请求同步，完成后更新物理地形。不能直接删去此等待。上述静态路径不能给出实际耗时或每帧执行次数。

## 两个独立的实验

**原版命令读取**。离线 EXE 哈希见 `native_render/stream.rs`。只读核对磁盘 PE，首选映像基址 0x400000，录制器设备表 RVA 0x8F5898。设备槽与命令号分别为 81→2、82→3、100→4、102→5、87→6、104→7、41→9、42→10、57→30、65→33、67→34、69→35、92→46、107→47。DrawIndexedPrimitive 写 7 个 DWORD，SetPixelShader 写 2 个。开发版 SetPixelShader.c 中命令号是 48，不能混用。

`native_render::stream::decode_draw_span` 只接受宿主已经确定边界的命令片段，校验版本和条数，所有资源编号视为不透明数值。错误返回前不向外发出部分命令。宿主须保留原路径。未解析常量、变长资源上传、Present 及全部生命周期，无法直接翻译一帧。当前测试用人工构造的片段，未接游戏。

**独立绘制**。SDK 现有 CityPass 通过 `set_command_replay(Some(&device))` 选择 wgpu RenderBundle，传 None 关闭。已有可见绘制计划时录制并复用。相机、裁剪配置、实例变换或场景更新导致计划失效时同时丢弃录制结果。此路径沿用存档还原的场景，不消费上面的命令片段。执行后其他绘制需重绑状态。两个示例都可在参数末尾追加 `--replay`，默认关闭。

```text
city_gpu vulkan CITY.egb MAP.package SimCityData NEW.png --verify-deltas --replay
city_present vulkan CITY.egb MAP.package SimCityData 15 --replay
```

RTX 5060 Laptop，1920×1080，环境 F3EE9272，tick 36712，410 模型，2174 实例，411 批，2020931 三角形。168 项未解析。预热 5 帧，各测 60 帧。单位为毫秒，数值为中位数。

| 后端 | CPU 绘制编码，直接 → 复用 | GPU 绘制 | 提交及回读，直接 → 复用 |
|---|---:|---:|---:|
| Vulkan | 0.028 → <0.001 | 0.380 → 0.380 | 0.707 → 0.662 |
| DX12 | 0.029 → 0.001 | 0.412 → 0.412 | 0.842 → 0.805 |

同后端两种模式下 PNG SHA-256 分别一致，Vulkan 为 `01eee8892e6e4af9dd327ab0478760b2d5cb7b9e52c0fa1b0fe1810b2549a904`，DX12 为 `58177bbd93aca784dcc13ada82caa33ccfb3566ca53a8a07a7ad087fafee0722`。小样本中 DX12 提交及回读 P95 从 1.057 升至 1.128。CPU 编码只覆盖 draw 调用，其他成本可能移至提交。没有游戏实测增益结论。

优先把可变化的实例数据与固定批次分开，复用场景以及稀疏变换，避免每个显示帧重建场景。下一步用现有 playback 的相机与相邻快照插值驱动独立视图，验证暂停、跨代次、对象增删、镜头切换和 UI 拾取，再考虑游戏适配。保留原生命令回放用于未覆盖图层，不能同时重复遍历和绘制同一图层。

## 裁剪前保留实例的输入格式

只适用于离线 x86 EXE SHA-256 `2b0aff527baa3aa536aca6c68332c208d1dbd904695f0f985d17d56b128d48ab`。静态核对了实例创建、更新、移除、变换复制和距离裁剪。开发版 `all_types.h` 第 32071–32078、67613–67617 行与离线版一致。以下为小端字节偏移。

| 槽内偏移 | 数据 | 语义 |
|---|---|---|
| 0 | u32 | 槽位状态。最高位为 1 时已释放，次高位为末项标记 |
| 4 | u16 | 变换标志。保留实例进入距离判断需要位掩码 4 |
| 6 | u16 | 变换修改次数，可回绕，不用于标识生命周期 |
| 8 | 3 × f32 | 世界坐标 XYZ |
| 20 | f32 | 统一缩放 |
| 24、36、48 | 各 3 × f32 | X、Y、Z 基向量，按 ConvertToMatrix4 分别乘缩放 |

`InstanceUpdate::from_offline_slots` 按原始索引读取含空洞的槽位数组。
`from_offline_slot` 接收单个 60 字节副本和原始身份。宿主负责保证副本完整、提供实际 EXE 摘要并在创建或复用时分配代次。停用和释放需要宿主重建绑定，不能静默沿用旧位置。这里不解析即时实例或颜色向量。

`city_gpu --verify-deltas` 用存档重建测试字节，初始状态走数组解码，移动一项走单槽解码。未从游戏读入动态槽位，尚未验证宿主同步或真实帧率。

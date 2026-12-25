# 建筑、小人与载具的音频装配

原版通过 Wwise 事件驱动音频。建筑 Property 中的音频 Key 经常只有 instance，
type/group 为零；该 instance 是事件或参数 ID，不能据此查找同名 WAV 资源。
复用原版事件与引入全新录音是两项不同的工作。

## 证据与适用范围

- 只读扫描当前安装的 Game、EP1、Scripts `287520926`、Audio_Banks、Audio_SpeechBanks
  五包，命令见 `probes/property/audio_assembly_audit.py --help`。
- 结果：1,126 个含目标字段的 Property、109 个 Bank，Property 解析失败为 0。
  这是原始资源扫描数，不是继承展平后的建筑数。109 个 Bank 均为 BKHD version 65；
  Game Audio_Banks 中 83 个，EP1 中 24 个，SpeechBanks 中 2 个。
  3,618 个 HIRC Event 的动作数组长度与声明数量全部一致。
- 完整输入 SHA-256、原始值、Bank HIRC 事件/动作、DIDX 媒体索引保存在
  `tmp/audio-assembly-20261128/audit.json`。未分发原版音频媒体。
- 零售 Game UI：`67771F5C:40464200:7CCC548C`，解码内容 SHA-256
  `683c66fe0d0146b9b630bbe59e1df89848fc05d907f3028147c01ff4f407431b`。
  本轮直接从原版 Game 包提取，不能以已有 tmp/js 副本替代；两者哈希不同。
- 原生代码证据来自既有开发样本反编译
  `tmp/dev-sample-analysis/SimCity.unwrapped.exe.c`；下列行号属于该文件。
  函数和字段已与零售包/JS 相互印证，但未逐函数核验零售 EXE，也未做本轮听音验收。
- 当前会话没有可用的 REA MCP；只读 doctor 的 npm 启动遇到缓存 ENOENT。
  本文是普通离线工具与既有反编译文本证据，不冒充 REA 输出。

## 点击和查询音效

零售 `simcity.cRolloverUI` 查询当前 Unit 的 NonSimProperties：

| Property | 类型 | 作用 |
| --- | --- | --- |
| `0BFF56D5` | Key 数组 | 查询/展开面板的开启事件 |
| `0BFF56DF` | Key 数组 | 查询结束时使用的关闭事件 |

原版大量声明位于 `00B1B104:40E1C000:<建筑ID>`，不能只修改模拟 Unit 的
`40E0C000` 而遗漏它实际使用的 NonSim/Lot 属性。

`QueueAudioQueryEvent` 保存 objectID、eventID、slot，满足面板状态条件后
`PlayUnitQueryEvent` 经游戏命令桥交给 `cAudioGame::PlayUnitQueryEvent`
（839933 行）。关闭时 `StopQueryAudio` 使用 off 数组调用 `StopUnitQueryEvent`
（840132 行）；后者发送 off 事件并处理查询覆盖音的停止。
因此 off 数组是事件 ID，不是简单填写与 on 相同的 ID。

查询音还会被反馈状态覆盖：断电、缺水、燃烧、废弃、废墟等反馈有独立事件。
`RenderUnitFeedbackText`、`SetAudioQueryOverridedID` 会参与选择；不能把任何
点击无声或声音变化直接归结为自定义事件丢失。

### 原版消防局实例

`SimCity_Game.package`，Lot `00B1B104:40E1C000:E917279C`：

- on：`A82090A0`；off：`B9A7F32E`；放置：`7EF0087F`。
- on/off 在 `0A4D8D09:40490000:7C9860F3` 的 HIRC 中均为 type 4 事件。
- on 事件有 5 个动作：`143C2654/1811D161/2C302809/09E175ED/3290D241`。
  动作指向 `1FBE1024/1F8886AD/3A4B4CAC/32C13375` 等 Bank 内对象；
  type 2 与 type 5 对象并存，不能把整个查询音当作单一媒体文件。
- off 有 4 个动作，作用目标与上述声音/容器关联。
- 放置事件在另一 Bank `8EEED875`，不能把查询音 Bank 当成所有音效的依赖全集。

本轮解析了事件→动作→目标对象的结构与 ID；未完整解码目标容器、RTPC、
Source 插件与外部媒体路径，不能声称所有末端媒体已逐一解析。

## 镜头附近的声音与建筑生命周期

`cAudioUnit::ValidateSoundData`（839328 行）为 Unit 创建音频 objectID，
按世界位置加偏移设置 3D 声源和衰减。`UnitTransformUpdated`（839802 行）更新位置。

| Property | 作用与源码 |
| --- | --- |
| `0A8E881D` | 模型创建时启动的事件；`UnitCreateModel`，839748 行 |
| `0A8E881E` | 对应停止/退出事件；`UnitBeginChange`，840644 行 |
| `0E4B014F` | 音源位置偏移 |
| `0CB4EB4E` | MultiEmitter 布尔配置；`UnitCreate`，845381 行 |
| `0E7A6FDE` | 放置音事件，`AddBundle`，842166 行 |

`cAudioGame::Update`（845009 行）读取镜头位置、朝向、地面焦点、高度及缩放，
更新监听器及全局参数；选择建筑时还插值查询监听位置。
`UpdateCounters`（844866 行）统计附近 Unit、车辆、行人、铁路和地图条件。
所以“镜头指向建筑后更明显”可能是空间衰减或区域混音，不必存在一个
“镜头命中该建筑即播放”的专用字段。具体用户听到的是哪一路仍需运行期关联。

`FillFromProps`（842856 行）先对 Unit NonSimProperties 调用 `AddBundle`，
再遍历其已装配的 bundles 调用同一函数。音频配置有继承和组合来源。
同一 mod 使用宿主/内部组件时，应决定由哪个实体拥有声源，防止重复播放。

音频也可以由模拟状态驱动：

- `0CE4A3C9/0CE4A3E2`：模拟事件→音频事件映射。
- `0A8E93B1/0A8E93B2` 等配对列：资源 bin→实时音频参数，附带速度、映射及绝对值选项。
- `0E334C50/55/5A/5E`、`0E33688D`、`0E8E4E8A`：bin、事件、阈值、循环、
  绝对值、controlFlag 配对表。`UnitBinsUpdated`（839851 行）判断条件、触发事件，
  条件退出时对循环事件执行停止。本探针对 bool 仅保留字节长度，未解释其真值。

## 小人与载具

载具行驶音来自 TransportEntry 的 NonSimProperties，`StartGame` 843475–843511 行：

| Property | 作用 |
| --- | --- |
| `0CC622E2` | 交通计数对应的音频参数 ID |
| `825EAEF6` | 行驶开始事件 |
| `9FBAEB70` | 行驶停止事件 |
| `69D716BE` | 离开路口事件 |
| `0D9BD95C/0D9BD96A` | 重/轻鸣笛事件 |

`UpdateVehicleCounters`（844160 行）按距离、LOD、移动标志、拥堵状态和并发上限处理。
`StartTravelSound`（844087 行）注册车辆对象与位置；完成回调、交通移除回调清理它。
不能简单给车辆模型 RW4 增加 WAV 引用。

行人至少有两条声音来源：

1. `UpdatePedestrianCounters`（841854 行）对近处人群、恐慌人数等进行计数并驱动混音，
   不是给每个行人一直开启一个独立循环。
2. 定向演出 `cVignetteGame::FillEntryFromProps`（851260 行）的
   `0DCA0D6A`（audioToPlay）与 actor、动画、特效按行配对；演出运行代码调用
   `cAudioUnit::TriggerSoundEvent`。这是人物表演声音，不能与一般路上行人统计音混为一谈。

## 音频包与加载注册

SoundBank 类型 `0A4D8D09`，核心组 `40490000`。
Bank 的 HIRC 组织事件、动作、声音、容器等对象；媒体可能内嵌在 DIDX/DATA，
也可能由流资源提供。存在无 DIDX 或无 HIRC 的 Bank，不能把任一情况一律判坏。

`SP::cWwiseFileIOBase::OpenFile`（547710 行）根据文件类型解析资源，涉及
`0C48D3D1`、`0D9E5710`、`0C48D406`，使用资源管理器查名；
不应把所有流媒体都重新包装为普通 WAV 类型。

应用初始化 206826–206845 行明确加载 `Init/Core/CoreMusic/FrontEnd`。
城市 `StartGame`（843427–843444 行）读全局 `0A8E881C` Bank Key 数组，
取 instance 并以核心组调用 `LoadSoundBank`。
原版基础全局 `00B1B104:40E0C800:622B9CD7` 有 39 项，
EP1 `00B1B104:61F0C800:05AFD67D` 有 12 项。
虽然存在 `LoadSoundBanks(group)` 枚举函数，不能据此假定运行路径会自动加载
任意新 Bank；本轮未证明添加包即可触发该枚举。

## 建筑 mod 的接入方案

复用原版声音：选择同类建筑已加载的事件，将正确的 on/off、必要的生命周期字段
装配到自己建筑的 NonSimProperties，保留音源位置、停止与清理语义。
先用独立菜单资产验证点击、取消选择、镜头远近、关闭和拆除，不覆盖原版建筑。

全新录音需要一套完整链路：

1. 制作与游戏接受的旧版 Bank 格式兼容的媒体、声音/容器、事件和停止逻辑。
   当前实测版本为 65；仅修改 BKHD 版本号不构成格式转换，现代 Wwise 导出不能直接视为兼容。
2. 分配新 Bank ID、事件 ID 和媒体 ID；维持 Bank 内引用及外部流资源身份一致。
3. 以正确类型和组封装进新的 DBPF 包，并让它经已证明的注册路径加载。
   不覆盖共享 Init/Core 或任意原版 Bank。全局列表扩展的共存策略需单独设计和验证。
4. 将事件接入自己建筑的查询、模型生命周期、bin 条件或演出表。
   按目标音效只选必要入口，宿主和组件明确声源归属。
5. 构建期检查事件可解析、Bank/媒体依赖齐全、配对表等长和 ID 无冲突；
   写盘后回读，确认引用与媒体内容保真。
6. 游戏验收由用户启动：先确认冷启动菜单速度，再在一次性城市检查播放、停止、
   镜头衰减、多建筑并发、开关与拆除。同步保持既有渲染与行为验收，不更改健康样本城市包集合。

已有 Bank 预览器 `src-tauri/src/wwise.rs` 只提供 BKHD/DIDX/DATA 媒体解析，
不具备完整 HIRC 创作、容器重写、Bank 注册和建筑事件装配能力。
因此现阶段可以制定原版事件复用方案，不能声称 OpenSCP 已支持导入任意音频后一键装配。

## 长音频与片段选择补充

事件有多个动作不等于存在多个短媒体文件。对本轮 Bank 进一步按 v65
`CAkBankMgr::LoadSource`（1531532 行）、`CAkMusicTrack::SetInitialValues`
（1593952 行）解析：576 个 MusicTrack 的 source/clip 前缀均成功解析，
其中 295 个至少有一条非零 begin/end trim。

原版 Audio_Banks 的 Bank `BE1E8925`、Track `1FE4F052`：
源 ID 和 file ID 均为 `048D9C91`，声明源时长 312000 ms。
三条 Clip 的 `(beginTrim, endTrim, duration)` 分别是
`(62000,-210000,40000)`、`(118000,-126000,68000)`、
`(218000,0,94000)`，对应源时间区间 62–102、118–186、218–312 秒。
这是音乐轨道实证，不能直接归因于建筑查询音。

引擎 `CAkMusicTrack::AddPlaylistItem` 附近 1593635–1593663 行：
`clipDuration = sourceDuration + endTrim - beginTrim`；开始位置和持续时间
由毫秒换算成采样数，源起始裁剪按源时长取模。负 begin 或正 end 可能涉及重复，
不能用上述三个正向片段的简单裁剪公式处理所有 Clip。
`playAt` 是时间轴布局字段，不能一律当作源音频的开始时间。
普通媒体的 `uFileOffset` 和 DIDX offset 是字节定位，也不能直接当秒数。

独立短媒体同样存在。本机 vgmstream-cli 的媒体元数据检查：

| Bank | DIDX media ID | 采样率 | 源采样数 | 时长 |
| --- | --- | --- | --- | --- |
| `04EFD29A` | `080C6808` | 32000 | 5926 | 0.185 秒 |
| `04EFD29A` | `0C0EDD2F` | 32000 | 66015 | 2.063 秒 |
| `FEA1521E` | `1FB59553` | 44100 | 1618681 | 36.705 秒 |

第三条默认 vgmstream 播放时长为 83.410 秒：其默认两轮循环加 10 秒淡出
会扩展输出时长。`-i` 可忽略循环、解码源一次，不能以默认导出长度倒推原始长度。
本轮只解包并查看元数据，没有将这些短媒体归因于某个建筑或进行听音确认。

当前安装 App/Game 包没有 `0A4D8D09/0D9E5710/0C48D3D1/0C48D406`
条目；有音频触发属性不等于包含该音频媒体。此结论仅覆盖列出的类型，
不排除影片或其他复合资源携带声音，也不否定用户此前使用其他版本或导出集合。

## Rust 基础设施补充

实现与调用契约见 `docs/re/audio-infrastructure-20261128.md`。
流式 file ID 已进一步按原生调用链核验：`cWwiseFileIOBlocking::Open`
（547628 行）先将 file ID 格式化为十进制字符串，`SPKeyFromName`
（300675 行）对八位名称采用显式十六进制解析，其他十进制长度走 FNV-1。
因此 Source `048D9C91` 的 file ID 十进制 `76389521` 对应媒体资源
`0D9E5710:40490000:76389521`；`02D04489` 对应 `47203465`。
两者均已在 MusicStreams 实际定位。前者经 vgmstream 检查为双声道 44100 Hz、
13759199 帧，比 Bank 的 312000 ms 换算值少一帧。新渲染器显式报告并限制
该一帧量化边界，拒绝更大的源长度不符。

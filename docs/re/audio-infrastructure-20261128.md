# Rust 音频基础设施

音频接口提供离线转换、原版依赖解析、原生 Clip 裁切、SoundBank 创作和
DBPF/行为音频绑定写回。入口是 `src/api/audioNative.ts`；纯格式逻辑位于
`crates/sc-audio`，外部工具、文件事务和 Tauri 调度位于
`src-tauri/src/audio_native`。不修改既有资产构建配方，不自动部署或启动游戏。

## 输入和输出契约

`audio_import` 接受 OGG、MP3、带音轨的 MP4、WAV 和 WEM。
OGG/MP3/MP4/WAV 通过 FFmpeg 选择首条音轨，解码和重采样为 PCM16；
WEM 先用 vgmstream `-i` 解码一次，避免默认循环扩展。
Rust 生成 `WAVE_FORMAT_EXTENSIBLE`、PCM16、明确声道掩码、data 位于文件末尾的 WEM。

支持单/双声道，32000/44100/48000 Hz。每个输出在安装前经 vgmstream 解码，
再次转为原始 PCM，并与目标采样字节逐一比较。输出要求绝对路径且不得已存在；
工作区临时文件自动清理。沿用媒体工具的并发上限和超时控制。
FFmpeg 可从 bundled Tools 目录或 PATH 解析，vgmstream 同理。

输出是可由旧引擎 PCM 读取路径处理的候选格式；不包含 Vorbis 编码器。
编解码和静态结构通过不等于游戏内验收通过，响应 `validation` 保留运行期待确认状态。

## 调用接口

所有 request 使用 camelCase，TGI 是数字 `typeId/group/instance`。
请求的未知字段会拒绝，ID 使用 u32，Clip 时间使用毫秒。

| 命令 | 输入与结果 |
| --- | --- |
| `audio_import` | inputPath、outputPath、channels、sampleRate、可选 clip → WEM、SHA-256、PCM 元数据和裁切窗口 |
| `audio_read_bank` | path → v65 Bank 的对象、事件引用、媒体索引、Source、MusicClip 和原生父节点/总线路由 |
| `audio_extract_media` | packagePath、tgi、可选 mediaId、outputPath → 从已定位 Bank/流资源提取媒体；Bank 不允许隐式选择第一条 |
| `audio_author_bank` | templatePath、templateSha256、templateSound、wemPath、outputPath、ids → 新 Bank、输出总线依赖和 SHA-256 |
| `audio_discover` | packagePaths、root、可选 rootPackagePath → 音频声明的 owner/字段/行号、事件对象、实际已定位媒体及未完成依赖诊断 |
| `audio_write_package` | 源包及 SHA-256、Bank/绑定/Clip 编辑、新 Bank 和注册声明、显式依赖包、overlayOnly → 新 package 和写盘回读结果 |

例如转换已选择的半秒区间：

```typescript
const result = await audioNative.import({
  inputPath: "D:/project/source.wav",
  outputPath: "D:/project/click.wem",
  channels: 1,
  sampleRate: 48000,
  clip: {
    trackId: 0, sourceId: 0, playAt: -250,
    beginTrim: 250, endTrim: -250, sourceDuration: 1000,
  },
});
```

`ids` 的六项按顺序为 Bank、media、Sound、play event、stop event、首个 Action。
第二个 Action 为首个加一。所有分配身份必须非零、互异，并避开模板对象。
写包时还会对显式依赖中的 Bank、HIRC 对象和媒体做冲突检查。

## 新 Bank 与行为 bundle

首版只创作已证明的独立 Sound 拓扑：原版模板必须没有父容器、没有 FX 槽、
并显式绑定输出总线。逐字保留模板的原生节点参数，重建 PCM Source 和媒体，
使用新 ID 创建 Play/Stop 事件与动作。复杂容器的新建不在此接口支持范围内。

写包导入的新 Bank 必须具有可解析的本地事件→动作→PCM Sound→媒体闭包，
输出总线必须在显式依赖中存在。`registrations` 要将所有新增 Bank 加入已有
原生全局 NonSim 的 `0A8E881C` 数组；遗漏即失败。
此注册方式复制并扩展原版全局列表，多个 mod 的全局覆盖合并仍需统一协调，
不能把多个互不合并的全局列表覆盖视为自动共存。

`properties[].bindings` 支持修改现有查询 on/off、模型生命周期、交通、
模拟事件映射、bin 事件和演出音频字段。每项指定 property、row、expectedId、eventId；
旧值不符即失败。仅修改 Key 的 instance，保留 Key 其余字段、数组配对和编码。
该接口不创建或改变模拟行为拓扑，不把事件 ID 当作媒体 TGI。

替换已有媒体时遍历整个自有源包，联动修改分离的媒体 Bank 和 Source 定义 Bank，
同步修改 PCM codec、媒体长度及 DIDX/DATA。共享媒体涉及只读依赖、流式 Source、
MusicTrack codec 迁移或不支持的插件时失败，不允许只完成一半。
已有复杂 Bank 可无修改复制；仅未知格式或不支持的编辑被拒绝。

## 裁切语义

MusicClip 保留 `trackId/sourceId/playAt/beginTrim/endTrim/sourceDuration`：

`duration = sourceDuration + endTrim - beginTrim`

PCM 渲染按采样率换算，四舍五入，与原生 `AkTimeConv::MillisecondsToSamples`
的正负半采样舍入规则相同。负 begin 或跨源结尾时从原始完整源循环取样，
不把裁切后的片段当作新的循环源。`playAt + beginTrim` 是轨道布局位置，
通过 clipWindow 返回，不隐式在独立 WEM 中插入时间轴空白。

源采样数必须与声明时长相符；仅允许已在原版源 `048D9C91` 实测出现的一帧量化差：
312000 ms × 44100 Hz = 13759200 帧，而 vgmstream 实际输出 13759199 帧。
渲染至声明边界时只对这一帧补零或舍去多出的一帧，通过 `sourceFrameAdjustment`
明确返回调整数；更大的不符仍拒绝，避免把任意 padding 当作正确时长。
输出经 256 MiB 限额检查。Bank 内 Clip 写回保留其他字段和原始双精度数值，
拒绝修改源声明时长或不存在的子轨道/Source。
跨多个音乐 Track 的混音、过渡和完整 MusicSegment 编排不属于单 Clip 渲染。

## 源文件解析

`read_lot_editor_session` 为建筑/行为资源返回 `audioBindings` 和 `audioSources`，
保持既有渲染字段。解析本地声明、父 Property、Unit/Lot 对应身份和 bundle 声明；
同时保留来源和未解析项，结果不是模拟所有等级/状态后的有效播放配置。
还沿原版 `0D5A28B8` 演出属性文件列进入 `40E1E800`，读取演出开始/结束和
逐演员音频列；不会把配对的本地 vignette ID 或 actor ID 当作包资源。
查询面板的居民/工人/顾客进出与成交音频声明也纳入音频绑定表。
沿已打开包寻找游戏数据目录，补充原版 Game、EP1、Banks 和 SpeechBanks。
完整依赖也可显式传给 `audio_discover`。

事件→动作→Sound 可精确定位；随机/切换/混合容器可按原生 directParentID
反查子节点，列出结构上可能触达的声音。容器的实时选择状态、MusicSegment
层级和外部对象未完全解析时保留诊断，不把整个 Bank 的媒体都冒充建筑引用。
流式资源按照原生 `cWwiseFileIOBlocking::Open → SPKeyFromName` 定位：
file ID 先格式化为十进制名称，恰好八位时该名称被按显式十六进制 instance 解析，
其他长度走 FNV-1；类型由 codec 映射，组为 `40490000`。
已用原版 Source `048D9C91` 的十进制名称 `76389521` 对上实际媒体 TGI
`0D9E5710:40490000:76389521`，并核对第二个源 `02D04489 → 47203465`。
重复 TGI 不擅自选择优先级，缺包/歧义会出现在 diagnostics 中。
若指定 rootPackagePath，该源包的同身份资源优先；正常源文件解析会显式传递当前
所选包身份，使原版与同 TGI 的 mod 副本同时打开时仍分析用户实际选中的包。
最多接受 128 个只读依赖包，覆盖已有 64 个打开包加原版音频依赖的情况。

## 文件事务和回归范围

所有操作只输出新文件，不原地修改源包，不写入 SimCityData。
package 编辑开始与安装前均复核源包 SHA-256。写包后先在独立临时文件中
逐资源读回并核对完整解码 payload，再原子安装。完整拷贝模式保留未改资源；
overlayOnly 仅输出明确变化的资源，外部全局列表注册只允许此模式。

本功能影响新命令、LotEditorSession 的附加解析数据、媒体工具调用和独立写包服务。
现有 Actions、schema 编译、渲染配方、数据库启动及部署流程不接入这些新命令。
前端提供类型化调用层，本轮不增加导入面板或音频编辑界面。

验证命令：

```powershell
cargo test -p sc-audio
cargo run -p sc-audio --example retail_audit -- <Audio_Banks.package> <SimCityDataEP1.package> <Audio_SpeechBanks.package>
scripts/test_audio_infrastructure.ps1 -GameData '<游戏>/SimCityData'
pnpm run check
pnpm exec eslint src/api/audioNative.ts
```

原版回归范围包括 109 个 Bank 无修改写回字节一致、576 个 Track、711 个 Clip。
集成检查覆盖 OGG/MP3/MP4、声道/采样率转换、实际采样裁切、无音轨/坏媒体、
不覆盖已有输出、原版模板新 Bank、注册缺失和依赖缺失拒绝、事件绑定、
无关字段/资源保持、源文件字节保持、package 回读及媒体引用定位。
Windows Tauri lib test 的 Common Controls 入口点问题通过测试副本 manifest 解决，
不修改产品 EXE 或系统 DLL。

## 运行期验收

本轮不部署包、不改变游戏包集合、不启动游戏。
待用户要求制作具体测试资产时，通过唯一菜单资产与一次性城市验收，先确认冷启动菜单，
再检查点击/取消选择、镜头远近、整栋开关、拆除、并发音源及原有建筑渲染。
只有用户确认对应项目后才能标记游戏运行期通过。

原生对应依据见 `docs/re/audio-assembly-contract-20261128.md`：
`CAkBankMgr::LoadSource`、`CAkSrcBankPCM::StartStream`、
`CAkParameterNode::SetInitialFxParams`、`CAkParameterNodeBase::SetNodeBaseParams`、
`CAkMusicTrack::SetInitialValues/AddPlaylistItem` 与零售 Bank 原始事件/动作布局。

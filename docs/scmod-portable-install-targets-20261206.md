# SCMOD 的可移植安装目标

SCMOD 清单声明逻辑安装目标，不携带作者的绝对安装目录。当前应用使用
registry `openscp-sdk =0.3.2`、`scmod =0.2.1`。

| 清单目标 | 内容 | 安装时由宿主提供 |
| --- | --- | --- |
| `game-data` | 原生 `.package` 资源 | 所选实例的 `SimCityData` 目录 |
| `save-family` | 完整存档成员及相对层级 | 所选实例对应的存档根目录 |
| `none` | 图标、图库等展示内容 | 不部署进游戏 |

清单的 `files[].path` 是归档内路径，例如 `payload/packages/...`，不是磁盘安装地址。
安装文件名由 SDK 的命名/优先级策略生成；存档成员由 save-family 契约定位。
不要将归档路径直接拼到游戏根目录，也不要把内容分类当成磁盘路径。

启动器从已选实例记录中取出实际目录，传给
`openscp_sdk::distribution::install::archive_install::Targets` 的 `game_data` 和
`saves`，然后调用 `prepare_archive` / `install_archive`。同一个归档可以分别安装到
正版实例和离线实例；每次传入该实例自己的目录，不修改或重新打包 SCMOD。
存档根目录可能在游戏安装目录之外，不能仅根据游戏根目录猜测。

OpenSCP 项目内的 `distribution.deployment_directory`、`distribution.save_directory`
仅是编辑器的本机试装偏好，发布器不会复制它们进 SCMOD。设置页将它们放在可选的
“本机试装目录”区域；为空时仍可配置版本、图片并构建分发包。路径是否存在、是否为
链接及是否可安装，在真正安装时检查。

当前清单没有通用的任意 `UserData` / `Packages` 文件写入目标。需要新目标时应先扩展
SDK 清单和安装契约，再由宿主提供对应根目录，不能通过作者绝对路径或 `../` 绕过。

回归证据：`src-tauri/src/distribution/tests.rs` 中的
`portable_archive_ignores_author_paths_and_installs_into_each_selected_instance` 与
`portable_save_archive_uses_each_instance_save_root_without_an_author_directory`。
它们验证归档不包含本机路径、改变试装偏好不改变归档哈希，以及同一个资源/存档包
分别安装到两个实例的独立目录。测试不启动游戏，不构成游戏内存档验收。

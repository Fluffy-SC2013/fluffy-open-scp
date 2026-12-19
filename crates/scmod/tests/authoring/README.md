# SCP-68 · YAML 作者输入试验

保留 JSON 作为 SCMOD 发布格式。建议暂缓默认启用 YAML。这个配方在 YAML 中可以逐行编辑和注释，
但需要单独维护解析规则，体积收益很小。实际瘦包收益要从减少重复资源测量。

| 输入 | UTF-8 字节 | 原始 DEFLATE 6 字节 | 解析微秒/次 |
| --- | ---: | ---: | ---: |
| 紧凑 JSON | 310 | 176 | 8.09 |
| YAML | 312 | 171 | 1373.55 |

Windows，Python 3.14.7，PyYAML 6.0.3。每组 100 次取 5 组中位数。
YAML 包含事件预检和转换，JSON 含重复键检查。数据仅反映这个 Python 原型和单个样本，
不代表 Rust 性能或最终归档体积。计数使用 LF，JSON 去掉末尾空白。

在仓库根目录执行下列命令。PyYAML 仅供试验，不进入 SDK 依赖。

```sh
python -B crates/scmod/tests/authoring/compare.py
cargo test -p scmod --test codec authoring_comparison
```

两项检查共享 material.json。前者验证 YAML 转换后逐字节一致，后者经 MaterialSpec
校验并回读。未加引号且符合 JSON 整数语法的值才转为整数，其余标量保留为字符串。
禁止锚点、别名、标签、合并键和多文档，最多 32 层和 1 MiB。重复键报告键名，
标签和深度错误带位置。进入编辑器前仍需把类型错误映射到 YAML 行列。

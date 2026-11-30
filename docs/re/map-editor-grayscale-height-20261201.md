> 已被 map-editor-native-height-20261201.md 取代：用户要求原生自动高程，手工黑白高度组件和预览倍率均已撤回。下文只保留问题调查历史，933米不是SimCity原生自动映射规则。

# 灰度图真实高度映射与撤销工具栏

用户原图 D:/ea-games/simcity_offline/entity/圣迭戈灰度图.png 为749²、8位RGBA，无PNG高度或地理信息附加块，SHA256 9403e44dcc6f5d4645759675b8bd89c20dba9c2abaca99fa3bbc06de4a7991f3，与项目原图一致。像素范围0～254。原项目base=-870、amplitude=24导致全图高度只跨48米。

用户提供CotaMap Level面板截图：源高度约0～933米，水位0%，源海拔0米。CotaMap官网当前脚本 https://cotamap.com/assets/index-D59yU1hI.js 的归一化函数使用(source-sourceMinElevation)/normalizationElevationRange；CS2模式为fullRange。PNG像素本身无法反推未写入文件的米制高差。

灰度图配置新增黑色对应高度、白色对应高度及完整映射/高差提示，读写原有base/amplitude契约，预览和构建同源。没有新增预览夸大倍率，试做的显示倍率已完整撤回。输入不合法在字段附近显示中英错误，不改变上一个有效映射。

已在用户当前桌面草稿使用黑=-900、白=33，即高差933米(base=-433.5/amplitude=466.5)。实际三维画面已能看见山脊沟谷。该参数仍为未保存草稿供用户继续查看；没有写用户package.json。8位图量化及源图最高值254使实际采样峰值略低于白点约933米的标称高差。网站覆盖57.344公里见方，当前项目8.192公里见方，水平尺寸仍由用户项目决定，不声称保持原地理比例。黑值与海平面等高，原图没有提供海底深度，后续预构建需单独核对水深。

撤销上一笔移入MapViewer3D右上角toolbar slot，与复位视角并排，移除页脚重复按钮。普通查看器没有slot内容时仍只有复位视角。桌面HMR已实际确认。

验证：相关前端3文件14项通过，类型和相关ESLint通过；另有地图坐标3项通过。日志tmp/map-stage1-audit/grayscale-height-final-*.log。本轮无后端算法变化、无打包部署或启动游戏。

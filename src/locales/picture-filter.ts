export const filterStudioZh = {
  setup: {
    title: "滤镜项目配置",
    initialHint: "已配置的SimCityData 文件夹会自动识别资源，确认后开始开发。",
    settingsHint: "修改源资源配置时，保留已有滤镜、参数和菜单词条。",
    directory: "SimCityData 文件夹",
    directoryPlaceholder: "选择 SimCityData 目录",
    detecting: "正在识别游戏资源…",
    detected: "源包已就绪。语言包可选，缺失词条使用内置名称。",
    missing: "请选择SimCityData 文件夹，或补齐下方文件。",
    detect: "重新检测",
    snapshotHint: "配置保存到本项目，游戏源文件保持不变。",
    start: "开始开发",
    save: "保存源配置",
    saved: "源配置已保存。",
    settings: "项目配置",
  },
  title: "画面滤镜",
  add: "添加",
  collection: "滤镜集合",
  custom: "自定义滤镜",
  original: "原版菜单词条",
  noEntries: "添加一个滤镜开始调整。",
  removeEntry: "删除滤镜：{name}",
  menuEntry: "菜单词条",
  zhName: "中文名称",
  enName: "英文名称",
  parameters: "颜色参数",
  base: "基底滤镜",
  reset: "重置参数",
  originalHint:
    "此处编辑原版滤镜的菜单名称。选择“添加”可基于原版风格制作独立滤镜。",
  before: "原图",
  after: "滤镜预览",
  comparison: "对比位置",
  comparisonHint:
    "左右拖动分隔线；方向键微调，Shift 加速，Home / End 移到两端。",
  preview: "滤镜效果对比",
  previewHint: "截图预览用于调色；游戏内后处理与截图可能存在差异。",
  calibrationHint:
    "当前显示色卡。载入一张关闭滤镜的游戏截图，可直接比较调色效果。",
  unsaved: "未保存",
  saved: "已保存",
  importSource: "导入源包",
  loadImage: "载入截图",
  sourceOptions: "源包与语言表",
  appPath: "SimCity_App.package",
  menuPath: "菜单覆盖包（可选）",
  enPath: "英文语言包（可选）",
  zhPath: "中文语言包（可选）",
  sourceHint:
    "默认读取同一安装目录的语言包及 000_LauncherTweak 菜单覆盖包；也可指定其他源文件。项目保存源资源副本。",
  sourceMenu: "菜单源包",
  entryCount: "{count} 个自定义滤镜",
  empty: "导入游戏的 SimCity_App.package 后，编辑菜单词条或添加新滤镜。",
  replaceSource: "重新导入将替换当前集合，包括已编辑的词条和滤镜。是否继续？",
  compileStage: "滤镜与菜单打包",
  actionsHint: "构建已保存的滤镜集合，生成 LUT、菜单档位和中英文词条。",
  browse: "浏览",
  controls: {
    exposure: "曝光",
    contrast: "对比度",
    saturation: "饱和度",
    temperature: "色温",
    tint: "色调",
    gamma: "中间调",
    strength: "滤镜强度",
  },
  errors: {
    filter_source_missing: "请选择源包；已有项目需要其保存的源资源副本。",
    filter_source_invalid: "源包缺少完整的滤镜配置。",
    filter_source_changed: "项目源资源已被修改，请重新导入。",
    filter_locale_missing:
      "所选语言包无法读取 Settings 词条。请选择有效文件，或清空该可选项以使用内置名称。",
    filter_registry_conflict:
      "源菜单已包含自定义滤镜注册。请使用对应的原项目编辑整个集合，避免覆盖其注册信息。",
    filter_menu_invalid: "源包中的滤镜菜单结构不受支持，请检查菜单覆盖包。",
    filter_lut_invalid: "源 LUT 格式不受支持或数据不完整。",
    filter_project_invalid: "当前项目不是画面滤镜项目。",
    filter_project_game_folder: "项目不能保存在游戏 SimCityData 目录中。",
    filter_schema_invalid: "滤镜项目配置无效，请检查文件后重新载入。",
    filter_entry_invalid:
      "滤镜标识重复或基底无效；色盲档位仅支持菜单词条编辑。",
    filter_parameters_invalid: "颜色参数超出支持范围。",
    filter_name_invalid:
      "中英文名称均需填写，最多 80 字；请勿包含换行、标记符号或 HTML。",
    filter_id_collision: "资源标识发生冲突，请重新添加该滤镜。",
    filter_project_changed: "项目已被其他编辑器修改，请重新载入。",
    filter_save_required: "请先在 Develop 中保存滤镜集合。",
    filter_preview_missing: "项目截图文件缺失，请重新载入截图。",
    filter_preview_invalid:
      "无法读取截图，请选择有效且不超过 16 MB、8192×8192 的图片。",
    filter_readback_failed: "写入后的滤镜数据与项目设置不一致。请核对源包和菜单覆盖包，重新保存滤镜集合后构建。",
    filter_operation_failed: "操作未完成，请检查源文件后重试。",
  },
};
export const filterStudioEn = {
  setup: {
    title: "Filter project setup",
    initialHint:
      "Resources are detected from the configured SimCityData folder. Confirm to start editing.",
    settingsHint:
      "Changing source settings preserves your filters, parameters and menu names.",
    directory: "SimCityData folder",
    directoryPlaceholder: "Select the SimCityData directory",
    detecting: "Detecting game resources…",
    detected:
      "Source package is ready. Locale packages are optional; missing labels use built-in names.",
    missing: "Select the SimCityData folder or complete the files below.",
    detect: "Detect again",
    snapshotHint:
      "Settings are saved in this project. Game source files stay unchanged.",
    start: "Start editing",
    save: "Save source settings",
    saved: "Source settings saved.",
    settings: "Project setup",
  },
  title: "Picture filters",
  add: "Add",
  collection: "Filter collection",
  custom: "Custom filters",
  original: "Original menu entries",
  noEntries: "Add a filter to start adjusting colors.",
  removeEntry: "Remove filter: {name}",
  menuEntry: "Menu entry",
  zhName: "Chinese name",
  enName: "English name",
  parameters: "Color parameters",
  base: "Base preset",
  reset: "Reset parameters",
  originalHint:
    "Edit original preset names here. Add a filter to create a separate preset based on an original style.",
  before: "Original",
  after: "Filter preview",
  comparison: "Compare",
  comparisonHint:
    "Drag the divider horizontally; use arrow keys to adjust, Shift for larger steps, and Home / End for either edge.",
  preview: "Filter comparison",
  previewHint:
    "Screenshot previews guide color editing. In-game postprocessing may differ.",
  calibrationHint:
    "Color chart shown. Load an unfiltered game screenshot to compare the result.",
  unsaved: "Unsaved",
  saved: "Saved",
  importSource: "Import source",
  loadImage: "Load screenshot",
  sourceOptions: "Source and language tables",
  appPath: "SimCity_App.package",
  menuPath: "Menu overlay (optional)",
  enPath: "English locale (optional)",
  zhPath: "Chinese locale (optional)",
  sourceHint:
    "Uses locale packages from the same installation and the 000_LauncherTweak menu overlay when present. Other source files can be selected. Source copies are saved in the project.",
  sourceMenu: "Menu source",
  entryCount: "{count} custom filters",
  empty: "Import SimCity_App.package to edit menu names or add filters.",
  replaceSource:
    "Importing again replaces the current collection, including edited names and filters. Continue?",
  compileStage: "Compile filters and menu",
  actionsHint:
    "Build the saved collection into LUTs, menu presets and Chinese/English entries.",
  browse: "Browse",
  controls: {
    exposure: "Exposure",
    contrast: "Contrast",
    saturation: "Saturation",
    temperature: "Temperature",
    tint: "Tint",
    gamma: "Midtones",
    strength: "LUT strength",
  },
  errors: {
    filter_source_missing:
      "Select a source package. Existing projects require their saved source copy.",
    filter_source_invalid: "The source lacks a complete filter configuration.",
    filter_source_changed:
      "The source copy has changed. Import the source again.",
    filter_locale_missing:
      "The selected locale package has no readable Settings table. Select a valid file or clear this optional field to use built-in names.",
    filter_registry_conflict:
      "The source menu already registers custom filters. Edit the complete collection in its original project to preserve the registry.",
    filter_menu_invalid:
      "The source filter menu is unsupported. Check the selected menu overlay.",
    filter_lut_invalid: "The source LUT format is unsupported or incomplete.",
    filter_project_invalid: "This is not a picture filter project.",
    filter_project_game_folder:
      "Projects cannot be stored inside the game's SimCityData directory.",
    filter_schema_invalid:
      "Invalid filter configuration. Check the saved file and reload.",
    filter_entry_invalid:
      "Duplicate filter ID or invalid base. Color blind presets support menu name editing only.",
    filter_parameters_invalid:
      "Color parameters are outside the supported ranges.",
    filter_name_invalid:
      "Both names are required, up to 80 characters each. Do not include line breaks, markup or HTML.",
    filter_id_collision:
      "Resource IDs collided. Remove and add the filter again.",
    filter_project_changed:
      "Another editor changed this project. Reload it first.",
    filter_save_required: "Save the filter collection in Develop first.",
    filter_preview_missing: "The project screenshot is missing. Load it again.",
    filter_preview_invalid:
      "Select a valid image up to 16 MB and 8192×8192 pixels.",
    filter_readback_failed: "The written filter data differs from the project settings. Check the source and menu overlay packages, then save the filter collection and rebuild.",
    filter_operation_failed:
      "The operation failed. Check the source files and retry.",
  },
};

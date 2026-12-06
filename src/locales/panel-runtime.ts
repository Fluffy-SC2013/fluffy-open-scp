export const panelRuntimeZh = {
  required: '需要共享 Uni Panel 运行库',
  instruction: '每套游戏安装只加载一份 Uni Panel，供所有自定义建筑面板共用。',
  installation: '先选择游戏的 SimCityData 作为读取来源，再选择SimCityData 所在的游戏文件夹之外的文件夹保存导出包。导出后，关闭游戏并按共享运行库归档流程安装到 SimCityData。',
  export: '导出共享 Uni Panel',
  selectGameData: '第 1 步：选择游戏的 SimCityData（读取来源）',
  selectExportFolder: '第 2 步：选择导出保存位置（SimCityData 所在的游戏文件夹之外）',
  exportFailed: '无法导出共享 Uni Panel。{detail}',
};

export const panelRuntimeEn = {
  required: 'Shared Uni Panel runtime required',
  instruction: 'Each game installation loads one Uni Panel runtime for all custom building panels.',
  installation: 'First select the game’s SimCityData as the source, then choose a folder outside the game installation to save the export. After exporting, close the game and install the runtime into SimCityData through the shared-runtime archive workflow.',
  export: 'Export shared Uni Panel',
  selectGameData: 'Step 1: Select the game’s SimCityData (source)',
  selectExportFolder: 'Step 2: Select an export destination outside the game installation',
  exportFailed: 'Could not export shared Uni Panel. {detail}',
} satisfies Record<keyof typeof panelRuntimeZh, string>;

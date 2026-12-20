---
title: OpenSCP · 专业全栈资产开发工具
description: "面向模拟城市 2013 创作者，将资源解析、项目管理、场景编辑与构建记录连接在同一个工作流。"
product: true
---
<script setup>
import { withBase } from "vitepress"
</script>

# OpenSCP · 专业全栈资产开发工具

面向模拟城市 2013 创作者，将资源解析、项目管理、场景编辑与构建记录连接在同一个工作流。

<img :src="withBase('/images/openscp/dashboard/zhcn.webp')" alt="OpenSCP 概览">

## 项目管理，把创作组织成项目。

在开发工作台中集中查看项目、分组和状态。让建筑、地图与资源开发拥有清晰的项目结构，再进入具体资产的创作流程。

<img :src="withBase('/images/openscp/mod-studio/zhcn.webp')" alt="项目管理，把创作组织成项目。" loading="lazy">

## 编辑，在场景里编辑资产。

项目文件、三维场景和组件树放在同一个工作区。检查模型尺寸、地块、灯光、道具和路径，在场景中选择组件，再查看属性与坐标。

<img :src="withBase('/images/openscp/mod-studio/mod-develop-tab/zhcn.webp')" alt="编辑，在场景里编辑资产。" loading="lazy">

## 构建，让构建过程可追溯。

从保存的项目进入构建，查看编译、资源身份、场景配置、行为绑定、材质检查与资源写盘的阶段结果。构建记录保留任务状态与详细步骤，方便回到问题发生的位置。

<img :src="withBase('/images/openscp/mod-studio/openscp-actions/zhcn.webp')" alt="构建，让构建过程可追溯。" loading="lazy">

## 源文件解析，读懂游戏资源。

浏览 .package 中的资源，按类型与 TGI 定位内容。结合属性查看器阅读资源字段，为资产开发建立依据。

<img :src="withBase('/images/openscp/source-viewer/zhcn.webp')" alt="源文件解析，读懂游戏资源。" loading="lazy">

## 属性查看，深入每个字段。

在资源上下文中查看 Property 数据，让模型、材质与游戏行为背后的配置可以被阅读和核对。

<img :src="withBase('/images/openscp/source-viewer/property-viewer/zhcn.webp')" alt="属性查看，深入每个字段。" loading="lazy">

## 地图面板，从区域看到地块。

在三维区域视图中查看地形、城市边界、道路与资源图层。选择城市地块，查看尺寸、坐标和资源信息，为地图创作建立空间上下文。

<img :src="withBase('/images/openscp/map-viewer/zhcn.webp')" alt="地图面板，从区域看到地块。" loading="lazy">

## Raster 绘制，编辑地表细节。

在专用绘制工作区处理 Raster 数据，把地表与遮罩细节放进可视化编辑流程。

<img :src="withBase('/images/openscp/raster-editor/zhcn.webp')" alt="Raster 绘制，编辑地表细节。" loading="lazy">

## OpenSCP + 中的创作端

OpenSCP 为资产开发者提供创作工具，[Dawn](./dawn) 为玩家连接游戏与内容管理。Rust 提供底层基础设施，Node SDK 与插件扩展仍是规划方向。

桌面应用使用 Rust、Tauri 2 与 Vue 3。地图、存档、建筑资产、道路等组件的开发已基本支持并完成游戏测试；Blender 资产开发插件是指定的模型与贴图开发套件。

[快速上手](./guide/quick-start) · [开始使用](./guide/getting-started) · [阅读研究档案](./research/) · [查看源码](https://github.com/FluffyChi-Xing/fluffy-open-scp)

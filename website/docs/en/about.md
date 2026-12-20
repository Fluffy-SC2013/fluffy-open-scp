---
title: OpenSCP · Full-stack asset development
description: "A workspace for SimCity (2013) creators: connect resource inspection, project management, scene editing and build records."
product: true
---
<script setup>
import { withBase } from "vitepress"
</script>

# OpenSCP · Full-stack asset development

A workspace for SimCity (2013) creators: connect resource inspection, project management, scene editing and build records.

<img :src="withBase('/images/openscp/dashboard/en.webp')" alt="OpenSCP dashboard">

## Project management. Give every creation a home.

Organize projects, groups and status in the development workbench. Keep building, map and resource development in a clear project structure before working on individual assets.

<img :src="withBase('/images/openscp/mod-studio/en.webp')" alt="Project management. Give every creation a home." loading="lazy">

## Edit. Work directly in the scene.

Project files, a 3D scene and the component tree share one workspace. Inspect dimensions, lots, lights, props and paths, then select components to examine their properties and coordinates.

<img :src="withBase('/images/openscp/mod-studio/mod-develop-tab/en.webp')" alt="Edit. Work directly in the scene." loading="lazy">

## Build. Follow the build through every stage.

Build from the saved project and inspect compilation, resource identity, scene configuration, behavior binding, material checks and package writing. Task status and individual steps help trace where a problem occurred.

<img :src="withBase('/images/openscp/mod-studio/openscp-actions/en.webp')" alt="Build. Follow the build through every stage." loading="lazy">

## Source inspection. Read the game resources.

Browse resources inside .package files and locate content by type and TGI. Read resource fields with the property viewer to ground your asset development in the source data.

<img :src="withBase('/images/openscp/source-viewer/en.webp')" alt="Source inspection. Read the game resources." loading="lazy">

## Property inspection. Look inside each field.

Inspect Property data in its resource context, making the configuration behind models, materials and game behavior easier to read and check.

<img :src="withBase('/images/openscp/source-viewer/property-viewer/en.webp')" alt="Property inspection. Look inside each field." loading="lazy">

## Map viewer. From a region to its city lots.

Explore terrain, city boundaries, roads and resource layers in a 3D region view. Select a city lot to inspect dimensions, coordinates and resource information.

<img :src="withBase('/images/openscp/map-viewer/en.webp')" alt="Map viewer. From a region to its city lots." loading="lazy">

## Raster painting. Work on the ground details.

Use a dedicated painting workspace for Raster data, bringing surface and mask details into a visual editing workflow.

<img :src="withBase('/images/openscp/raster-editor/en.webp')" alt="Raster painting. Work on the ground details." loading="lazy">

## Part of OpenSCP +

OpenSCP serves asset creators; [Dawn](./dawn) brings game and content management to players. Rust supports the infrastructure. The Node SDK and plugin extensions remain planned directions.

The desktop application uses Rust, Tauri 2 and Vue 3. Core map, save, building and road component development has been tested in game. The Blender Asset Plugin is the designated modeling and texturing toolkit.

[Quick Start](./guide/quick-start) · [Get started](./guide/getting-started) · [Explore the research](./research/) · [View source](https://github.com/FluffyChi-Xing/fluffy-open-scp)

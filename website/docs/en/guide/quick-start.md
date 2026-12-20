---
title: OpenSCP Quick Start
description: Make a building, picture filter, road or map in OpenSCP, edit its metadata and build a native game package or SCMOD archive.
updated: "Updated Dec 20, 2026"
---

<script setup>
import GuideShot from '../../.vitepress/theme/components/GuideShot.vue'
</script>

# Quick Start

Choose one project below, follow its editing steps, then [add metadata](#metadata) and [build your mod](#build). For a first project, try a picture filter. You can preview your changes using a stock filter as a starting point.

**[Buildings](#building) · [Picture filters](#filter) · [Roads](#road) · [Maps](#map)**

[Install OpenSCP](./getting-started) and select the game's `SimCityData` folder. In **Mod studio → New project**, choose a task and enter a project name. Expand the optional section to add an author, group and description. Create the project and open **Edit**. The screenshots show OpenSCP 1.0.0-beta.4.

## Buildings {#building}

Choose **Buildings and assets**. Import the model and open **LOD1** in the main building overview. Check the model scale, wall and roof textures, and which side has the entrance.

<GuideShot src="/images/openscp/mod-studio/mod-develop-tab/en.webp" alt="Building viewport with component tree">Rotate the model in the center. Select an item in the component tree on the right to inspect it below.</GuideShot>

### Set the Lot and street edge

Open **Lot** on the right. Enter width and depth in meters. Leave room for the entrance, sidewalks and parking. Choose the street placement edge that faces the main entrance.

<GuideShot src="/images/quick-start/lot-en.webp" alt="Lot dimensions and street edge">The highlighted edge faces the street. Rotate the view to check it against the entrance.</GuideShot>

Open **Lot drawings → Draw → Auto ground**. Wait for the building footprint, then adjust Lawn and Parking. Try **Next layout** until the driveway faces the street. **Apply and paint** replaces the current ground and paint materials. Make any manual corrections, then finish the drawing.

<GuideShot src="/images/quick-start/auto-en.webp" alt="Auto ground preview with parking and lawn">Check the stall count. After applying the ground, use Props in the component library to set occupancy, tree limit and spacing, then generate cars and trees.</GuideShot>

### Place lights and decals

In **Component library → Lights**, choose **Place lights**. The editor looks for space under canopies, along colonnades and in facade recesses. Switch to the refined night view to inspect coverage. If no suitable space is found, place a light manually.

<GuideShot src="/images/quick-start/light-en.webp" alt="Light placement and tuning controls">Tune all lights or just the selected one to adjust brightness and range while preserving placement and direction.</GuideShot>

Open **Component library → Decals**. Paint a poster or draw a neon sign, then finish the drawing. Drag its thumbnail onto a wall or roof to snap it to the surface. Hold **Shift** while dropping to place it on the ground.

<GuideShot src="/images/quick-start/decal-en.webp" alt="Project decal library and neon sign">Only placed decals are packaged. Check the sign orientation and visibility before saving.</GuideShot>

### Configure jobs and behavior

Open **package.json** at the bottom of the project file tree. In **Building**, enter the number of low-, medium- and high-wealth jobs. For example, 30, 15 and 5 give 50 jobs. Drag both ends of **Shift hours** to set a shift such as 06:00–18:00. Outside those hours the schedule has zero jobs.

<GuideShot src="/images/quick-start/labor-en.webp" alt="Job counts by wealth tier and shift slider">A matching hiring behavior is required. Job counts alone may only change the displayed statistics.</GuideShot>

In **Behavior**, enable **Use single-building behaviors** for an ordinary building. Check power, water and garbage settings. Add one compatible behavior, open its settings and apply your changes. For a residence, choose a wealth tier first. With 100 residents, for example, assign 60 workers and 40 shoppers. These are residents of the building, separate from jobs it offers.

<GuideShot src="/images/quick-start/behavior-en.webp" alt="Single-building behavior switch and utility settings">Behaviors share a street entrance and utilities. Resolve any conflicts before saving.</GuideShot>

### Add a menu entry

In **Menu**, enable the entry and enter its in-game label, description, construction cost and upkeep. Upload an icon and background, then choose the target menu. Use a distinct name so players can find the building. Choose **Save config**.

<GuideShot src="/images/quick-start/menu-en.webp" alt="Building menu icon, background and destination">These images appear in the game menu. The archive has its own avatar and gallery.</GuideShot>

[Add building metadata →](#metadata)

## Picture filters {#filter}

1. Choose **Picture filters** and follow the prompts to capture a copy of the game source files. Add a custom filter to the collection.
2. Enter both menu names, for example “Clear Day” and “晴日”. Pick a stock filter as the base.
3. Start with saturation alone. Compare the sky and walls in the same preview, then save. You can add several filters to one collection. Each needs its own base selection.

<GuideShot src="/images/quick-start/filter-en.webp" alt="Picture filter list and street scene preview">Select a custom filter on the left to edit its parameters. Drag the divider to compare the original on the left with the preview on the right.</GuideShot>

[Add filter collection metadata →](#metadata)

## Roads {#road}

1. Choose **Roads** and select a supported base recipe in the editor. Keep the default cross section for your first build.
2. Read the section from left to right. Check sidewalks, lane directions and widths. Adjust the section or streetlights as needed, check the total width and save.
3. Set the icon, order and construction cost in the road menu. Review build checks for any extra runtime requirements for custom sections or frontage.

<GuideShot src="/images/quick-start/road-en.webp" alt="Road cross section and lane arrows">All four lanes here run in one direction. A two-way road needs both forward and reverse lanes.</GuideShot>

[Add road metadata →](#metadata)

## Maps {#map}

**New map (full-map expansion)** requires an expanded runtime. The official game executable may be unable to load the result. Include this requirement in your mod description.

1. Import a heightmap or generate terrain. Try an 8,192 m region first. Check sea level and how much buildable land remains.
2. In CityBox, name the city and set its boundaries to 8,192 × 8,192 m. Draw a regional highway and check that it connects to the city entrances.
3. Upload the region cover and other images in their respective slots in map project settings. Save the map. The in-game region cover and the distribution cover below are separate settings.

<GuideShot src="/images/quick-start/map-en.webp" alt="Terrain viewport and CityBox panel in the map editor">Select the city under CityBox on the right. Check the highway under Transport against the city boundary.</GuideShot>

## Add metadata {#metadata}

All four project types use **Publish & install**. Defaults work for a first local build. Before sharing, check the following details.

- **Name, authors and description** come from the project's `package.json`. Tell players where to find the mod, for example “Adds a two-way street to the Roads menu.” List any runtime requirements.
- **Mod version** uses a format such as `1.0.0`. Increase it for updates and keep the same mod ID.
- **Cover and gallery** images can show a filter comparison or road cross section. Each image can be up to 8 MiB and 4,096 pixels on either side.

<GuideShot src="/images/quick-start/basic-en.webp" alt="Building project basics">For buildings, open package.json → Basics. Enter the name, version, description and author, then save the configuration.</GuideShot>

<GuideShot src="/images/quick-start/info-en.webp" alt="Road SCMod information form">For roads, open Edit → SCMod information. Enter the name, author, version and description, then add an avatar and gallery images.</GuideShot>

<GuideShot src="/images/quick-start/publish-en.webp" alt="Version, avatar and gallery in Publish & install">In Publish & install, select a gallery thumbnail, enter Chinese and English captions and arrange the images in order.</GuideShot>

## Build and package {#build}

1. To share an installer, enable **Package as .scmod** in **Publish & install**. Leave it off for native game files alone. You can leave the local test installation folder blank when packaging.
2. Save your edits and publishing settings. Open **Build** and start a project build. Rebuild after changing the version or images.
3. Check the generated `.package` in the latest successful run. If you enabled SCMOD, return to **Publish & install**, verify the version and share the `.scmod` archive.

<GuideShot src="/images/openscp/mod-studio/openscp-actions/en.webp" alt="Build project button and build stages in Build">If the latest build failed, expand the failed stage and read the original error. Fix the error, save and rebuild. Check the new run before sharing.</GuideShot>

After a successful build, verify the result in a compatible game environment. Use a disposable test city to check the building or road menu and filter appearance, or check the new region in region selection.

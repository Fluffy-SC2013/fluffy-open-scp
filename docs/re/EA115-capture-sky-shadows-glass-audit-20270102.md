# OpenSCP Native SDK Dawn 115-EA — P0/P1 Rendering & Capture Forensic Audit and Fix Report

- **Target Baseline**: `dev/native-sdk` (`658127b4`, code baseline `d828aa7a`)
- **Retail Target**: 32-bit SimCity 2013 EA App build (`ImageBase = 0x00400000`, `SizeOfImage = 0x00C6E000`, `TimeDateStamp = 0x69EBFE4D`) + `SimCity_App.package`, `SimCity_Game.package`, `SimCity_Graphics.package`
- **Scope**: Root-cause forensics, implemented fixes, fallback contracts, and hardware verification for all four items in the Dawn 115-EA community report (P0 Capture Stability, P0 Sky & Clouds, P0 Shadows Group A & B, P1 Glass Reflections & Building Materials), plus clean-room architectural synthesis of the reference Cities: Skylines II `LUX` and `NOX` packages (zero copied code, shaders, or assets).

---

## Executive Summary

| Priority | Track | Confirmed Root Cause(s) | Implemented in This PR | Verification Status |
|---|---|---|---|---|
| **P0** | **1. BK City Video Capture Crash** | Silent fallback in `movieKey()` handed requests back to retail 32-bit `MovieEncoder_Avi` (which has an unchecked null indirect call at `0x00574FD3` when 32-bit VA is tight, leaving 0-byte AVI + crash); plus `Resolve::~Resolve()` early-return GPU UAF, unguarded D3D12 allocator `Reset()`, fixed 3 s `Reader::wait()` timeout on 8K hitches, hardcoded `vulkan=vk:NVIDIA`, unbounded `VideoPump::push()` deadlock on hung codec, and uncleaned `.video.mp4` orphans. | Fail-closed `resolveMovieKey()` (opt-in legacy fallback via `OPENSCP_ALLOW_RETAIL_AVI_FALLBACK=1`), per-slot fence + `drainGpu(2000)` on all teardown paths, 4-slot CAS saturation, positive `nextSession` wraparound, 8 s first-frame timeout, 30×1 s sliced `Reader::wait()`, GPU `VendorId` Vulkan device selection, `Video::cancel()` + polled `VideoPump::push()` parent-abort, orphan `.video.mp4` cleanup. | **PASS**: `CaptureTest86.exe` clean (`184 -> 184 MiB`), codec-fail (`0` orphans), hung-codec abrupt kill (`627 ms` drain, `0` zombies/orphans), `sdk-test.exe` capture wire + 7/7 EA site checks. |
| **P0** | **2. Sky & Clouds Not Showing Live** | **RC-1 (Primary)**: SimCity 2013 runs `BeginScene` on the Main Thread (`0x00421E6E`) and plays back `SetPixelShader`/`SetPixelShaderConstantF`/`DrawPrimitive`/`EndScene` on a Render Worker Thread (`RenderCmdQueue::Play` `0x0047A520`). Because `draw::current`, `skyReady`, `weather`, `ocean::enabledSky`, `showReference`, `cityWind`, and `composite::frame` were `thread_local`, `c215` stayed `(0,0,0,0)` on worker frames → `sdk_sky.inl` evaluated as a 100% no-op (`float4(0,0,0,1)`).<br>**RC-2**: `P038 ApplyBloom` hard-clips `HDRColor` at `c7.w = 1/exposure` (`~0.3333`), clipping unscaled sRGB sky/clouds to flat white and lifting night clouds to a milky veil.<br>**RC-3**: SimCity world sea-level datum is `Z = -870.0 m` (city ground `~-856 m`), whereas `sdk_clouds.hlsl` assumed `Z = 0 m`.<br>**RC-4 (D3D9On12 IEEE-754)**: Retail `Atmosphere (323)` executes `rcp_pp r1.x, r1.y` without a zero floor; when `r1.y == 0` under D3D9On12, `0 * +INF = NaN` poisons `mad_pp oC0.xyz, r0.x, r1, r31` and zeros out all clouds/sky RGB! | Device-scoped `SRWLOCK` + atomic-serial `SceneSnapshot` across `sdk_draw.h`, `sdk_ocean.h`, `sdk_scene_composite.h`, `sdk_facade_compare.h`, `contour_device.h` (zero-lock same-thread fast path); `c14.w` (`1/exposure`) linear HDR scaling + `-870.0 m` world-Z datum (`380/620 m AGL`, smooth deck-crossing) + dark nocturnal veil & subtle urban night cloud glow in `sdk_clouds.hlsl` (`1843/2048` & `2042/2048` words); 4-word `max r1.y, r1.y, c8.z` D3D9On12 NaN guard in `sdk_weather_material.h::compose()`. | **PASS**: `draw-test.exe` on hardware D3D9On12 (both `sdk_clouds.inl` & `sdk_sky.inl`, `c14.w = 1/3` HDR clip test, dark nocturnal clouds, real cross-thread Main→Worker RCQ sky + `rainSky::adjust` + `Ctrl+F9` test). |
| **P0** | **3. Shadows Jumping (Group A) & Disappearing (Group B)** | **A1+A2**: Retail uses a 24-hour discrete lighting schedule (`0x0c24000f`, **0/24** presets define `sunLatLon` `0x0d0592b3`), freezing sun direction for `58.5 s` then jumping `13°–17°` in `1.50 s` every hour (`sdk_sun.h`'s `20.0 -> 1.0` patch sat inside `[day_sky+0xe5] != 0`, 100% dead code).<br>**A3**: Cloud shadows (`Cloud(134)`) drift smoothly via `gameInfo.x` then jump `50–90+ m` horizontally when `obj+0x19c` jumps.<br>**B1**: Ultra sets `numShadowCascades = 3` (`[256, 512, 2048] m`, skipping `128 m`) with fixed `D3DRS_DEPTHBIAS = 0.001f`, `SLOPE = 2.0f` → `1.73–2.10 m` (C0) / `3.45–4.21 m` (C1) world bias at SimCity's `≤ 29.2°` peak sun.<br>**B2**: `cSimpleMeshWorld::Update` (`0x0081E8A4`) culls casters with **MAIN CAMERA** frustum; `0xb1e9e2d6` disabled past C0.<br>**B3**: `OPENSCP_SCENE111` only suspended `D3DCULL_CW` on building color passes, leaving single-sided balcony slabs back-face culled in shadow maps.<br>**B4**: `contact.rs` (`REJECT=10`) & `city_resolve.wgsl::trace_city` (`break;` on `plane <= 0` / `abs(gap)`) abruptly zero screen-space contact AO on close zoom or oblique angles. | Continuous 24 h `slerp` hook on `cGraphicsGame::UpdateSunSky` (`0x282740`, mod-safe, `OPENSCP_DISABLE_SMOOTH_SUN` opt-out) re-asserted across 1.50 s hourly blends; 4-hook `shadowTune` (`OPENSCP_DISABLE_SHADOW_TUNING` opt-out): 4 cascades `[128, 256, 512, 2048] m` on Ultra, `0xb1e9e2d6` kept through C1 (`≤ 260 m`), per-cascade scaled `BeginRender` depth/slope bias, and `cSimpleMeshWorld` `512 m + r` shadow-caster keep; `D3DRS_DEPTHBIAS`-scoped two-sided `D3DCULL_CW -> D3DCULL_NONE` (preserving terrain `D3DCULL_CCW`); smooth `trace_city` falloff, `contact.rs` `REJECT 10 -> 4`, tighter `shadow.rs` PCF (`1.5 -> 1.15`). | **PASS**: `sdk-test.exe` detached EA replay (`verifySunMotion` 86,400 sim-second sweep `< 0.006°/s`, `verifyShadowTune` 4/4 hooks + tamper guards), `draw-test.exe` shadow two-sided cull test, `openscp-sdk` (`22/22`) & `openscp-map-bridge` (`45/45`). |
| **P1** | **4. Glass Reflections & Building Materials** | Retail `s6` is a **static precomputed `128×128×6` `A8R8G8B8` RW4 cubemap** in `SimCity_App.package` (`DCA30895` city / `096858E3` menu, bound by `textureReflectionMap` `0x00681390`, zero dynamic probe path). `building.rs` Ultra `Finish::Mineral` squared `s6` (`mul r26.xyz r2 r2`), crushing residential glass dark/blocky while dropping `film` waviness due to the 1800-word SM3 ceiling. | Removed destructive `s6` cubemap squaring in `Finish::Mineral` `reflection()`, added footprint-filtered glass-pane waviness strictly masked by `r27.x` (0 change on opaque walls/roofs, stays `≤ 1800` words on all 9 profiles), softened grazing saturation (`c206.x 0.78->0.58`, `c217.xy 0.40/0.60->0.34/0.64`), plus complete Wire v2 Glass-Only Half-Res SSR + `PlaneMap` blueprint (respecting `RT[9].a` FXAA/DoF overwrite constraint). | **PASS**: `openscp-sdk` `22/22` (all 9 Ultra `Finish::Mineral` profiles within 1800-word / 2048-word relief caps), `draw-test.exe` (`75×2` materials, `28` retail facades, `checkBuildingPixels`, `checkFacadeRelief`). |

---

## 1. P0 Stability — BK City Video Capture Crash

### 1.1 Exact Root Cause of `MP4 (21:41:05) → 640×360 AVI (21:45:29) → 0-byte AVI + Crash (21:46:01)`

1. **21:41:05 MP4 (1920×1080, H.264/AAC, 60 fps)**: Produced cleanly by the external 64-bit `Capture86.exe` + FFmpeg `h264_vulkan` + WASAPI process-loopback path (`sdk_capture_video.h`).
2. **21:45:29 AVI (640×360, MJPEG/PCM, 24 fps)**: Whenever `Capture86` becomes unavailable (`Publisher::open()` failure ignored at `sdk_vulkan.h:367`, `Capture86` exit/disconnect clearing `available = 0`, device reset, or a `Reader::wait()` 3 s timeout during an 8K BK hitch), the previous `sdk_capture_keys.h::movieKey()` explicitly returned `native` (`if (!ReadAcquire(&available) && !ReadAcquire(&recording)) return native;` and `return toggle(scene) ? nullptr : native;`). That silently handed the V-key press back to SimCity's **in-process 32-bit retail AVI recorder** (`640×360` MJPEG/PCM).
3. **21:46:01 0-byte AVI + Crash**: Disassembly of retail `SimCity.exe`'s `MovieEncoder_Avi` initialization around `0x00574F45..0x00574FDE` confirms an **unchecked indirect call** through an allocator/factory pointer saved to `[esp+0x50]`:
   ```asm
   00574F45  mov  ebx, dword ptr [0x00CEE434]
   00574F52  call ebx                        ; allocator / factory lookup
   00574F5E  mov  dword ptr [esp+0x50], eax  ; stored without NULL check
   ...
   00574FD3  call dword ptr [esp+0x50]       ; indirect call -> AV if NULL under tight 32-bit VA!
   00574FDC  test edi, edi
   ```
   Under tight 32-bit virtual address headroom in a BK/8K city, retail `MovieEncoder_Avi` opens/creates the `.avi` file before failing allocator/compression-buffer setup (`AVI Index Buffer` / `AVI Compression Buffer`) and crashing before writing a single header byte — leaving a 0-byte `.avi`.

### 1.2 Answers to Community Questions (Section 1)

1. **Retail AVI bypass paths & start/stop authority**:
   - All 7/7 retail screenshot & movie key call sites verified against `TimeDateStamp = 0x69EBFE4D` (`screenshot::sites` 4/4 + `frame_export::keys` 3/3, all whole-function hash-checked in `sdk-test.exe`).
   - Only `movieKey()` should own start/stop transitions: when external capture is unavailable (`!available`), a **fresh** recording request must **fail closed** (return `nullptr`, rejecting the new recording without invoking 32-bit retail AVI), while an **already-active** native movie (`recording == 0 && nativeActive`) is still allowed to stop cleanly. Legacy fallback remains available exclusively via explicit opt-in `OPENSCP_ALLOW_RETAIL_AVI_FALLBACK=1`.
   - During city reload, reset, or teardown, `Resolve::retireOnLoad()` and `~Resolve()` call `capture.beginShutdown()` + `capture.drainGpu(2000)` before releasing any D3D12 allocator, shared buffer, or fence.
2. **Independent fault-injection & GPU/lifecycle race audit**:
   - Found and fixed **seven** concurrency/lifecycle hazards in the capture stack:
     1. **GPU allocator UAF on early `~Resolve()` returns** (`sdk_vulkan.h`): Added `capture.busy()` to `Resolve::busy()` and `retireOnLoad()`, and `capture.beginShutdown(); capture.drainGpu(2000);` before *every* early return in `~Resolve()`.
     2. **Per-slot allocator reset race** (`sdk_capture_publisher.h`): Stored per-slot `Slot::fence` and verified `done->GetCompletedValue() >= s.fence` before `s.allocator->Reset()`.
     3. **Non-fatal transient surface mismatch** (`sdk_capture_publisher.h`): Stopped permanently calling `disconnect()` on transient dimension/surface mismatches during device reset/resize; skip the frame cleanly instead.
     4. **3 s `Reader::wait()` timeout killing capture on BK 8K hitches** (`sdk_capture_worker.cpp`): Replaced single `3000 ms` wait with 30×1 s sliced waits checking `c.quit`, device removal (`UINT64_MAX`), and `parent` liveness on every slice (survives up to 30 s large-city hitches while aborting within 1 s on exit).
     5. **Unbounded `VideoPump::push()` deadlock on hung codec** (`sdk_capture_worker.cpp` & `sdk_capture_video.h`): Discovered via live hung-codec fault injection! When FFmpeg stalls without reading stdin, the pipe fills, `WriteFile` blocks, and `consume()` previously blocked forever in `VideoPump::push()`'s `ready.wait()`, preventing parent-exit detection. Fixed with a 500 ms polled `wait_for` in `push()` + `Video::cancel()` (terminates hung codec first so `WriteFile` wakes with `ERROR_BROKEN_PIPE` without racing `CloseHandle`, plus `CancelIoEx`).
     6. **Vendor-hardcoded `vulkan=vk:NVIDIA` & orphaned `.video.mp4` files** (`sdk_capture_video.h` & `sdk_capture_worker.cpp`): Query `DXGI_ADAPTER_DESC1::VendorId` on the shared LUID adapter and select `vulkan=vk:NVIDIA` only when `vendorId == 0x10de` (otherwise `vulkan=vk:0`); unlink orphaned `.video.mp4` whenever `Video::finish()` returns `!ok`.
     7. **Wire state hardening** (`sdk_capture_wire.h` & `sdk_capture_audio.h`): Added `captureDenied` / `firstFrameFailed` diagnostics, 4-slot CAS saturation in `photo()`, positive wraparound `1..0x3fffffff` in `toggle()`, 8 s `firstFrameTimeoutMs` clearing stalled `awaitingSession`, and `HRESULT` check on `IAudioClient::Stop()`.
3. **Failure separation under tight 32-bit VA**:
   - `sdk_vulkan.h` now explicitly sets `frame_export::captureDenied = 1` when `capture.open()` fails (D3D12 shared resource / VA / hash check / spawn), `Publisher::service()` distinguishes worker startup exit (`ready < 0` / child exited) from first-frame timeout (`firstFrameFailed`) and encoder failure (`wire->failed`), and `resolveMovieKey()` refuses to fall back to 32-bit AVI on any of these states.

---

## 2. P0 Sky & Clouds — Why 115-EA Sky Was Invisible Live

### 2.1 Answers to Community Questions (Section 2)

1. **Shader variants across quality / weather / map / photo mode & pass ordering**:
   - Exhaustive extraction of `SimCity_App.package` `T=0x0469A3F7` (`G=0x40212004`, `I=0..3`) confirms **SimCity 2013 has no sky dome geometry**. All visible sky, sun halo, and aerial fog are drawn by a **single** fullscreen pass **`mat=0xc99de647` (`PS 323 words`, FNV-1a `0xac9128143a45bc3c`)**, byte-identical across all 4 shader collections (`T0..T3`), all weather presets, 2K/8K maps, and standard photo mode.
   - **Pass order (`G=0x40212005`, `SCMain` layer `0x2492c2a6`)**:
     - `P012`: G-Buffer `depth` (`RT[14]`, cleared to `rgba = [1.0, 0, 0, 0]` — empty sky depth is **exact `1.0`**!) + `normal` (`RT[15]`).
     - `P023`: Opaque HDR geometry + `Skirt (191a)` + `Table (191b)` (note: Skirt/Table are drawn *before* Atmosphere, not after).
     - `P030`: Water (`PS 688`) + alpha foliage → **`Atmosphere (323)`** (`DS = NULL`, `SRCBLEND = ONE`, `DESTBLEND = SRCALPHA`: `HDR_new = PS.rgb + PS.a * HDR_old`) → smoke/particles (`P030–P032`) → Bloom (`P033–P038`, **`ApplyBloom` clips `HDRColor` at `c7.w = 1/exposure`**) → `ToneMap` (`P124`, multiplies by `c8.w = exposure`, Hejl-Burgess-Dawson curve) → `ColorLUT/Luma` (`P125`) → `FXAA` (`P126`) → `DoF` (`P127–P131`) → `TAA` (`P132`) → `simpleQuad` (`P136`, pre-UI Vulkan hook) → HUD/UI.
   - **Exceptions**: Lighting=Min (`Tier 0` forward LDR script `0x327902b7`), data views (`codeDataLayer`), and green-screen (`chromaKey`) skip `mat=0xc99de647`.
   - **Exonerated**: SM3 compilation (`437` slots, `2006/2048` words), `c215` readback, and 4-offset unaligned packing all succeed cleanly on both native D3D9 and D3D9On12; nothing overwrites sky after `P030`.
2. **Four Verified Root Causes (RC-1 through RC-4)**:
   - **RC-1 (Primary — Cross-Thread RCQ Playback Killing `thread_local` State)**:
     Disassembly of `SimCity.exe` confirms `mUseRCQ = 1` (`0x0041FC2E`) and `mMultithreadedRCQ = 1` (`0x0041FC45`) by default. The **Main Thread** calls real `IDirect3DDevice9::BeginScene()` directly (`0x00421E6E`) *before* swapping `[0x00E738A8]` to the RCQ recorder (`0x00421E82`), records all draw/shader/constant/`EndScene` commands, and submits `RenderCmdQueue::Play` (`0x0047A520`) to a **Render Worker Thread** (`0x0047BC10 → 0x0047BD0A → 0x0046F6A0`). Because `draw::current`, `skyReady`, `weather`, `ocean::enabledSky`, `showReference`, `cityWind`, `facadeCompare::held`, `city_vk::illuminate`, and `composite::frame` were `thread_local`, **every worker-thread call saw `current != d`**:
     - `ocean::update()` / `ocean::cloudOnly()` never ran → `c215` stayed `(0, 0, 0, 0)` → every `[branch]` in `sdk_sky.inl` evaluated false → **100% no-op (`float4(0,0,0,1)`)**!
     - `rainSky::adjust()` (115 low-sun color temperature & rain darkening) and `Ctrl+F9` never ran on worker frames!
     - `composite::frame` stayed empty on worker frames, silently forcing Vulkan fallback to post-UI `EndScene`!
     *(This also explains why `sdk_draw_test.cpp` passed offline — single-threaded — and why balcony back-face culling worked live: `facadeScene` had already been converted to `std::atomic<Device*>`.)*
   - **RC-2 (Linear HDR Exposure Clipping)**:
     `P038 ApplyBloom (184)` executes `min r0.xyz, c7.w, r2` where `c7.w = 1/exposure` (`~0.3333` in daylight), which is **already bound as `c14.w`** in `P030 Atmosphere (323)`! Unscaled sRGB outputs `[0.45..1.20]` from `sdk_clouds.hlsl` all clipped flat at `0.3333`, destroying cloud shading and sunset gradients, while night cloud floor `(0.012, 0.019, 0.037)` got multiplied by `exposure = 3.0` + Hejl gamma into a milky veil.
   - **RC-3 (`-870.0 m` World-Z Sea-Level Datum)**:
     Retail `Atmosphere (323)` defines `c8.w = 870.0` and `Skirt VS` uses `c0.x = -870.0`; SimCity ground sits at `Z ≈ -856 m` (street camera `~-826 m`). `sdk_clouds.hlsl` assumed `Z = 0 m`, placing `230/350 m` cloud decks at `1,086/1,206 m AGL` and pinning fog height attenuation `saturate((hit.z - 55)/185)` to `0.0` for all city geometry.
   - **RC-4 (D3D9On12 Strict IEEE-754 `rcp(0) -> NaN` Poisoning in Retail `Atmosphere (323)`)**:
     Hardware testing on D3D9On12 uncovered a genuine driver-semantics bug in retail `Atmosphere (323)` at body offset `299`: `rcp_pp r1.x, r1.y` divides by `r1.y = saturate((xy.y - 1/3) * c16.y + 1/3)`. Whenever `r1.y == 0` (e.g., low/zero night Perez `c12.y` or extreme saturation), native D3D9 uses legacy `0 * +INF = 0`, whereas **D3D9On12 (IEEE-754)** produces `0 * +INF = NaN`, and the final `mad_pp oC0.xyz, r0.x, r1, r31` evaluates **`0.0 * NaN + r31 = NaN → 0x000000`**, completely erasing `r31.rgb` (all clouds and sky)!
3. **Implemented Fixes (Path A — Immediate SM3 + Cross-Thread Fix) & Path B (Wire v2 Blueprint)**:
   - **Path A (Implemented & Verified)**:
     - Added device-scoped `SRWLOCK` + atomic-serial `SceneSnapshot` (`publishScene` / `clearScene` / `syncSceneThread`, zero-lock fast path when `adoptedSerial == sceneSerial`) across `sdk_draw.h`, `sdk_ocean.h`, `sdk_scene_composite.h`, `sdk_facade_compare.h`, and `contour_device.h` (pure numeric dedup caches remain `thread_local`; semantic scene/sky/weather/comparison/composite state is cleanly handed off to the RCQ worker thread).
     - Bound `c14.w` (`invExp = invExpVec.w > .01 ? saturate(invExpVec.w) : 1`, guarding SM3 `cmp >= 0` when `c14.w == 0`) in `sdk_clouds.hlsl` to scale linear sky/cloud radiance cleanly below `ApplyBloom`'s `1/exposure` clip; aligned world-Z datum to `-870.0 m` (`380/620 m AGL`, smooth deck-crossing `saturate((abs(gap)-15)/80)`); darkened nocturnal rain veil and added subtle warm urban night cloud under-glow (`nightGlow`).
     - Inserted a 4-word `max r1.y, r1.y, c8.z` (`1/1024`, reusing retail `c8.z`) guard immediately before `rcp_pp r1.x, r1.y` in `sdk_weather_material.h::compose()` — zero visual change for all valid chromaticities (`r1.y >= 0.001`), 100% immune to D3D9On12 `NaN` wipeout (`sdk_clouds.inl = 1843/2048`, `sdk_sky.inl = 2042/2048` words).
   - **Path B (Next-Stage Wire v2 Blueprint for Full Volumetric Clouds)**:
     - Extend `city_vk::Wire` (`64 B → 256 B`) with `SkyUniforms` captured at `P030` (`clipToWorld`, `eye`, `nearFar`, `sun`, `sunlight/exposure`, `atmo`, `weather`, `invExp`).
     - In `city_resolve.wgsl`, linearize `D24S8`, cap cloud raymarch at `min(t_exit, dist_m - 25.0)` with 25 m soft roof fade + 15–95 m camera near-fade (zero roof clipping, zero camera-crossing pop), preserve pre-existing smoke particles via inverse-Hejl incremental compositing rather than hard replacing `RT[9]`, and apply LUX Rayleigh polarization / Earth Shadow / Belt of Venus + NOX `0.5 * c_norm(4300K) * (1 - n_y)` urban cloud under-glow.

---

## 3. P0 Shadows — Group A (Time Continuity) & Group B (View/Zoom Dropout)

### 3.1 Group A Root Causes (Fixed Camera, Advancing Time)

- **A1 (Discrete 24-Hour Schedule)**: `cGameManager::UpdateLightingSchedule` (`0x00C244D0`) reads continuous `cEcoGame::PeriodTime(0)` (`0x005E49F0`), bins it to integer hours `0..23`, and swaps presets from `0x40e0c800:0x622b9cd7`. Inspection of all 24 presets (`0x53d5af06..0x51d5ac23`) in `SimCity_Game.package` proves **0/24 define `sunLatLon` (`0x0d0592b3`)**; all 24 use static Euler vectors (`0x0c24000f`). Consequently, `cLightingWorld::Update` (`0x004EEA80`) linearly blends sun direction over **1.50 wall-clock seconds** (`13.0°–16.9°` jump, `4.8–29.1 m` on a 10 m roof / `14.3–87.4 m` on a 30 m building), then **freezes motionless for 58.5 s** at 1× speed (`18.5 s` at 2×, `8.5 s` at 3×). Peak midday sun elevation is only **29.2°** (14:00) and **14°–22°** most of the day.
- **A2 (Dead `sdk_sun.h` Patch)**: `sdk_sun.h`'s `0x2827ef` (`20.0 -> 1.0`) patch sits inside `if ([cSunSky+0xe5] != 0)` at `0x00682769..0x00682816`. Because `[cSunSky+0xe5]` is always `0` on retail city presets, `je 0x682816` unconditionally skipped the patch.
- **A3 (Cloud Shadow Parallax Jump)**: `cloudShadowPS` (`Cloud(134)`) drifts smoothly via `cloudVelocity[i] * gameInfo.x`, then whips `50–90+ m` horizontally at each hour boundary via `-(cloudHeight[i] - worldPos.z) * shadowFrustumInfo.xy` (`cloudHeight = {200, 230, 350} m`) when `obj+0x19c` jumps.
- **A4 (`city12::shadow()` Cadence Cache)**: Not the cause of hourly jumps (invalidates immediately on any 1-bit `obj+0x19c` change), though on `numCascades >= 2` its shared `outputs()` key (`obj+0x90 = float(d)`) misses between cascades.

### 3.2 Group B Root Causes (Paused Time, Orbit/Zoom Dropout)

- **B1 (Skipped 128 m Cascade + 1.73–13.8 m Depth Bias)**: `RenderGlobalShadows` (`0x006643A4..0x0066445C`) already holds the 4-radii table `[128, 256, 512, 2048] m`, yet Ultra sets `numShadowCascades = 3`, selecting **`[256, 512, 2048] m`** and **skipping `128 m` completely**. Simultaneously, `cGlobalShadowRenderer::BeginRender` (`0x0079E44F`) hardcodes `D3DRS_DEPTHBIAS = 0.001f` and `D3DRS_SLOPESCALEDEPTHBIAS = 2.0f` across every cascade with `zFar = 4R`. At SimCity's low sun (`14°–29.2°`), world-space depth bias reaches **`1.73–2.10 m` (C0)**, **`3.45–4.21 m` (C1)**, and **`13.80 m` (C2)** — completely erasing `0.3–0.6 m` window sills and wiping out `1.0–1.5 m` recessed balconies the moment camera distance crosses the C0→C1 split (~300 m).
- **B2 (Main-Camera Frustum Caster Culling & C1 Detail Layer Disable)**: `cSimpleMeshWorld::Update` (`0x0081E820`, called once/frame with `MAIN_CAMERA`) tests `0x004AC290(MAIN_CAM_FRUSTUM)` at `0x0081E8A4` and drops off-screen instances (`[entry+0x70] = -1`) from the shared draw set used by `RenderGlobalShadows` — causing up-sun off-screen neighbor buildings to lose their entire cast shadow on pure camera rotation. Additionally, `0x00664522` disables shadow detail sub-layer `0xb1e9e2d6` for `cascadeIndex > 0`.
- **B3 (`OPENSCP_SCENE111` Two-Sided Shadow Cull Asymmetry)**: `facadeSides()` forced `D3DCULL_NONE` only while a building color PS was bound, restoring `D3DCULL_CW` before shadow-map rendering — leaving single-sided balcony slabs/eaves visible in color but back-face culled in shadows.
- **B4 (Screen-Space Contact AO Cliffs)**: With real shadow-map detail suppressed by B1, close/medium balcony shadows relied on `contact.rs` (`REJECT = 10.0` → 100% rejected for `viewZ <= 10 × ΔZ`, i.e., `< 15 m` for a `1.5 m` balcony) and `city_resolve.wgsl::trace_city` (up to `68%` darkening, hard `break;` when `plane <= 0` on oblique walls or `abs(gap) > inv_z * 0.24 + span * 3` on close zoom), plus wide `±1.5` texel PCF (`shadow.rs`).
- **Ruled Out**: Light-space ortho frustum clipping (`0x0079EB40`), stencil cascade slicing (`0x006639E0`), `sdk_terrain_frustum.h`, `sdk_volume_visibility.h`, `sdk_outline.h`, and `sdk_photo_camera.h` were quantitatively verified and exonerated.

### 3.3 5-Step Live In-Game Diagnostic Playbook (Caster Missing vs Depth-Bias Rejection)

| Step | Live Action / Toggle | If Shadow Reappears → Proven Cause |
|---|---|---|
| 1 | Pause at 10:00–15:00; hold **`Ctrl+F8`** (Vulkan split) | Visible only on Vulkan side → **`trace_city` screen-space AO (B4)**, not shadow map. |
| 2 | Toggle **`OPENSCP_DISABLE_SHADOW_TUNING=1`** vs default (`0`) | Balcony/sill shadows snap in with tuning on → **B1 (4-cascade + per-cascade depth bias)**. |
| 3 | Pan slightly so an up-sun neighbor building enters viewport edge | Whole inter-building shadow block pops in → **B2 (`cSimpleMeshWorld` main-camera frustum cull)**. |
| 4 | Compare thin balcony slab shadow with `D3DRS_DEPTHBIAS` two-sided cull enabled vs disabled | Slab immediately casts shadow → **B3 (`OPENSCP_SCENE111` shadow-cull asymmetry)**. |
| 5 | Fix camera at 09:55 (1× speed), toggle `OPENSCP_DISABLE_SMOOTH_SUN=1` vs default (`0`) | Frozen 58.5 s then 1.50 s lurch (off) vs continuous motion of both roof & cloud shadows (on) → **A1+A2+A3**. |

### 3.4 Implemented Fixes (Group A & Group B)

1. **`sdk_sun.h` + `sdk_entries.h` (Continuous 24 h `slerp` Sun)**:
   - Kept the `0x2827ef` simple-orbit patch and added a signature-verified hook on `cGraphicsGame::UpdateSunSky` (`0x282740`, FNV `0xb32445ea`) that reads continuous `PeriodTime(0)`, spherically interpolates the 24 retail `0x0c24000f` unit sun vectors (`< 0.0056°/s` across all visible hours, below-horizon flips `04:00–05:00` and `22:00–23:00` stay `z < 0` where retail `0x00664138` suppresses shadows), checks `retailScheduleMatch()` so custom sun mods are untouched, and re-asserts `smoothDir` across retail's 1.50 s hourly config transitions (`[world+0x604] > 0`) into both `cPreethamSky::SetSunDir` (`0x7eaa30`) and `world+0x14c4`. Stateless on pause/speed-change/reload; opt-out via `OPENSCP_DISABLE_SMOOTH_SUN=1`.
2. **`sdk_city_draw.h::shadowTune` + `sdk_entries.h` (4 Signature-Verified Hooks, `OPENSCP_DISABLE_SHADOW_TUNING=1` Opt-Out)**:
   - **Cascade count (`0x2643b3`)**: Promotes Ultra `numShadowCascades` from `3` → `4` (`[128, 256, 512, 2048] m`).
   - **Detail sub-layer (`0x264531`)**: Keeps `0xb1e9e2d6` enabled through C1 (`activeRadius <= 260 m` / `activeIndex <= 1`).
   - **Per-cascade bias (`0x39e3c0` `BeginRender`)**: Replaces fixed `0.001 / 2.0` with cascade-scaled bias: `C0 (128 m): 0.00025 / 1.10`, `C1 (256 m): 0.00030 / 1.35`, `C2 (512 m): 0.00040 / 1.60`, `C3 (2048 m): 0.00060 / 1.85` (4–5× tighter world bias on C0/C1).
   - **Off-screen caster keep (`0x41e8a4` `cSimpleMeshWorld::Update`)**: Keeps off-screen shadow casters within `512 m + radius` of `MAIN_CAMERA + 0x30` (`frustum - 0x150`) in the draw set; `SimpleMeshRenderDrawSet` (`0x00819E20`) still culls them against the active camera frustum during the main pass (zero extra main-pass draws) while rendering them in the shadow pass.
3. **`sdk_draw.h` (Two-Sided Shadow Culling)**:
   - Under `OPENSCP_SCENE111`, non-zero `D3DRS_DEPTHBIAS` (`>= 0x34000000u`) suspends `D3DCULL_CW → D3DCULL_NONE` (fixing single-sided balcony/eave shadow casters) while strictly preserving terrain `D3DCULL_CCW` and restoring on `D3DRS_DEPTHBIAS == 0` / `EndScene` / `Reset`.
4. **Contact AO & PCF (`city_resolve.wgsl`, `contact.rs`, `shadow.rs`)**:
   - Replaced `trace_city`'s hard `break;` with `if (plane <= 0.) { continue; }` + smooth thickness falloff `thick = 1. - smoothstep(inv_z*0.18 + span*2.5, inv_z*0.55 + span*6., abs(gap))`.
   - Lowered `contact.rs` `REJECT` `10.0 → 4.0` and `STRENGTH` `0.24 → 0.18` (preventing double-darkening now that B1 restores real shadow detail).
   - Tightened `shadow.rs` outer PCF ring `c221.x` `1.5 → 1.15`.

---

## 4. P1 Glass Reflections & Building Materials + LUX / NOX Clean-Room Audit

### 4.1 `s6` Cubemap Provenance (Resolved)

Full package scan of `SimCity_App.package` (26 cubemaps), `SimCity_Graphics.package` (0), and `SimCity_Game.package` (0) plus `RenderScript` (`G=0x40212005`) and binary disassembly proves **`s6` is a static, precomputed `128×128×6` `D3DFMT_A8R8G8B8` (8 mips, `524,280 B` raster, constant `alpha = 255`) RW4 cubemap**:
- **City**: `FC1FB65E → 2C09938C → 0FBDC914` → `0x2F4E681B:00000000:DCA30895` (`SHA-256 3ac2cd47e0753b52f674fc7a834b750868c8a27651162dc9ca6c7bcbdbf396`).
- **Menu**: `54D5B0FB → AC6F305B → 0FBDC914` → `0x2F4E681B:00000000:096858E3` (`SHA-256 d17bd69fdb15419e4ccedca7bd70be81989c58dbbe8018c67ace12007c0fd207`).
- Bound by `textureReflectionMap` (`0x00681390`, cleanup `0x0067E750`) on stage 6 with **zero dynamic probe capture**. It has no stored camera or surrounding city geometry; `OPENSCP_CUBE_LOD_BIAS` (correctly scoped to stage-6 `D3DRTYPE_CUBETEXTURE`) can sharpen mip selection but cannot conjure neighbor silhouettes out of a static global cube.

### 4.2 Implemented SM3 Fix (`crates/openscp-sdk/src/resource/material/building.rs`)

- **Removed destructive cubemap squaring (`mul r26.xyz r2 r2` → linear `r2`)** in Ultra `Finish::Mineral::reflection()`: squaring low-luminance `s6` samples crushed residential windows dark/flat and distorted hue; removing it saves 3 DWORDs and restores natural linear glass luminance without touching interior maps or night lights.
- **Restored footprint-filtered architectural glass waviness in Ultra `Finish::Mineral`**: Perturbs the reflected ray along world-space pane coordinates strictly masked by `r27.x` (0% on opaque brick, concrete, and industrial metal roofs; smooth pixel-footprint fade at distance to prevent shimmer), staying strictly under the `1800`-word pre-relief and `2048`-word post-relief SM3 limits across all 9 reflective layouts (`790..877`).
- **Balanced grazing tint & contrast**: Tuned `c206.x` (`0.78 → 0.58`) and `c217.xy` (`0.40/0.60 → 0.34/0.64`) so curved curtain walls retain smooth sky/horizon gradients without clipping or tint-blocking.

### 4.3 Clean-Room Synthesis of `LUX` & `NOX` (Cities: Skylines II) & Wire v2 Architecture

Static inspection of the reference `LUX` & `NOX` packages (zero code/assets copied) clarifies how their cited parameters actually work and how each maps to SimCity 2013's 32-bit D3D9 + 64-bit Vulkan split:

| Mod Setting | Actual Underlying Mechanism | Clean-Room Porting Verdict for SimCity 2013 |
|---|---|---|
| `LUX · GlassReflectBoost` | **Dead legacy schema** (0 runtime consumers; actual glass boost is `ReflectBoost × 8/7` gated by `ReflectMinSmoothness = 0.75`). | Ignore dead flag; gate reflections strictly on glass mask (`r27.x` / `smoothness ≥ 0.75`) so matte brick & industrial metal roofs stay untouched. |
| `LUX · ReflectWaviness=0.15` | 2-octave world-tangent value-noise normal tilt (`1.5 m` & rotated `0.65 m`, max `0.018 rad`), each octave footprint-attenuated by `smoothstep(2, 6, px/m)`. | **Single-octave footprint-filtered version already added in SM3 `building.rs`**; full 2-octave + 1/8-res `PlaneMap` macro-normal smoothing belongs in Wire v2 Vulkan. |
| `LUX · SkyHdriFollowSun`, `SkyBrightness=1.25` | Analytical 2nd-order SH9 Y-axis azimuth rotation (no cubemap re-render) + sky-only post-pass (`depth == sky`) adding Rayleigh polarization `(1-cos²θ)/(1+cos²θ)` and Earth Shadow / Belt of Venus without shifting scene exposure. | Matches our `P030 Atmosphere` / Wire v2 sky design: scale sky radiance by `c14.w = 1/exposure` so `ApplyBloom` never clips and foreground exposure stays intact. |
| `LUX · CloudMultiScattering=0.8`, `NOX · CloudCityLight=0.1` | Dual-lobe HG + powder scattering on curved shell; `CloudCityLight` is 3 lines of SH math: `0.5 * c_norm(4300K) * (1 - n_y)` (100% cloud bottom, 0% top). | Compact urban night cloud under-glow already added to `sdk_clouds.hlsl`; full multi-scatter + `0.5 * c_norm(4300K) * (1 - n_y)` fits cleanly in Wire v2 Vulkan (`0 B` 32-bit VA). |
| `LUX · InterleavedShadows`, `DistantShadows`, `NativeShadowReach=2000` | Sun-anchored orthonormal light basis snapped to integer shadow texels (`StabilizeShadow`) + `[0.925×, 1.0×]` range hysteresis + GPU Kogge-Stone parallel prefix-max heightfield horizon sweep (`h'_i = h_i + i · drop`) re-swept only on `ΔL ≥ 0.0086°–0.25°`. | Near-term 4-cascade + per-cascade bias + off-screen caster keep already fixes Group B; sun-anchored texel snapping & 64-bit Vulkan heightfield horizon sweep are clean Tier-2 upgrades for 8K overviews. |
| `NOX · NightReflectionsOffscreenOn`, `GlassReflectStrength=0.5` | `GlassF0 = lerp(0.04, 0.50, 0.5) = 0.27` energy-safe lift preserving interior windows + half-res SSR falling back to a max-height mip-skip rooftop/window proxy (`ReflTops`) + depth-sign bilateral upsample. | **Wire v2 Glass-Only Half-Res SSR Blueprint** (`~0.35–0.55 ms` @ 1440p in 64-bit `Skyline109`). **Important SC2013 pipeline constraint**: `P125 ColorLUT/Luma` and `P127 AdaptiveDoF` overwrite `RT[9] LDRColor.a` (FXAA luma / DoF CoC), so Wire v2 must **not** pack a glass mask into `RT[9].a` past `P125`; instead capture `RT[15]` (`ScreenSpaceNormalMap`) + a dedicated lightweight `R8`/`RGBA8` glass mask at `P012`/`P023` (falling back bitwise-identically to retail `s6` whenever unavailable). |

---

## 5. Build & Hardware Verification Matrix

All builds compiled with MSVC `/W4 /WX` (zero warnings) and verified on Windows with D3D9On12, native D3D9, Vulkan `Skyline109.exe`, and `Capture86.exe`:

| Suite | Scope Verified | Result |
|---|---|---|
| `cargo test -p openscp-sdk --all-features -- resource::material` | All 22 material/shader/budget tests incl. 9 Ultra `Finish::Mineral` profiles (`≤ 1800` words pre-relief, `≤ 2048` post-relief), `contact.rs`, `shadow.rs` | **22 / 22 PASS** |
| `cargo test --manifest-path tools/sdk-map-bridge/Cargo.toml --features skyline-photo` | `city_resolve.wgsl` (`naga` SPIR-V validation), Vulkan bridge (`16`), `traffic64` (`29`) | **45 / 45 PASS** |
| `python compile_clouds.py` | Regenerated `sdk_clouds.inl` (`1843/2048` words) & `sdk_sky.inl` (`2042/2048` words) incl. `c14.w` & `max r1.y, r1.y, c8.z` guard | **PASS** |
| `proxy-smoke.exe d3d9.dll` | All 23 D3D9 exports, forwarding, recursion guard | **PASS** |
| `draw-test.exe` (Hardware D3D9On12 + Vulkan `Skyline109.exe`) | `75×2` materials, `15×2` nature, `28` retail facades, `12` roads, `11` trees, `4/4` packed sky offsets, both `sdk_clouds.inl` & `sdk_sky.inl` under D3D9On12 (`c14.w = 1/3` HDR clip, dark nocturnal clouds), **cross-thread Main→Worker RCQ sky + `rainSky::adjust` + `Ctrl+F9` + `EndScene` restore**, **`D3DRS_DEPTHBIAS` two-sided culling (`CW→NONE`, `CCW` preserved)**, managed 2048 textures, 1080p/759p/721p/4K Vulkan resolves | **100% PASS** |
| `screenshot-test.exe` (D3D9On12 & native D3D9) | 1080p×32 + 1351×759×8 pixel-exact readback, fragmented 182 MiB VA guard (`184 → 184 MiB`) | **100% PASS** |
| `CaptureTest86.exe` (Clean + Fault Injection) | **FI-1 Clean**: 2 modes (`scene=0/1`), `mp4=2`, `png=4`, `orphans=0`, `184 → 184 MiB`.<br>**FI-2 Codec Fail (`OPENSCP_MOCK_CODEC_FAIL=1`)**: clean exit, `0` orphaned `.video.mp4`, `0` zombies.<br>**FI-3 Hung Codec + Abrupt Parent Kill (`OPENSCP_MOCK_CODEC_HANG=1`)**: `Capture86` + hung codec self-terminated cleanly in **`627 ms`**, `0` zombies, `0` orphans. | **3 / 3 PASS** |
| `sdk-test.exe` (Standalone + Detached EA PE Replay) | Normal (`prepared=153`), Stock (`prepared=134`), Mismatch (`prepared=21`), `--package-replay SimCity_Game.package` (`17,512` DBPF entries, `10,839` RefPack records), `--mesh-test write/read`, plus new **`verifySunMotion`** (86,400 sim-second 24 h `slerp` `< 0.006°/s`, zero hourly jumps, below-horizon flip check, mod-safety), **`verifyShadowTune`** (4/4 hooks + tamper rejection + bias table + `512 m` caster keep), and **capture wire** (4-slot CAS saturation, wraparound, fail-closed AVI guard). | **100% PASS** |

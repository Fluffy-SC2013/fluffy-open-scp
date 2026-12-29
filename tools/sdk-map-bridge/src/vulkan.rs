//! Native Vulkan resolve on the same physical adapter as the game. The caller
//! owns the NT handles and loader. No host mapping, frame copies to RAM or
//! retained game pointers. All entry points run under the renderer's lock.
use ash::{Entry, khr, vk};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    slice,
};

const HEAP: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::D3D12_HEAP;
const FENCE: vk::ExternalSemaphoreHandleTypeFlags =
    vk::ExternalSemaphoreHandleTypeFlags::D3D12_FENCE;
const STORAGE: vk::BufferUsageFlags = vk::BufferUsageFlags::STORAGE_BUFFER;
type Result<T> = std::result::Result<T, i32>;

#[derive(Default)]
struct Resolve {
    instance: Option<ash::Instance>,
    device: Option<ash::Device>,
    queue: vk::Queue,
    timeline: vk::Semaphore,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    descriptor_layout: vk::DescriptorSetLayout,
    descriptors: vk::DescriptorPool,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    pool: vk::CommandPool,
    commands: Vec<vk::CommandBuffer>,
    last: u64,
}

impl Drop for Resolve {
    fn drop(&mut self) {
        // All objects are private to this instance. Partial initialization
        // leaves null handles, which Vulkan destroy/free operations accept.
        unsafe {
            if let Some(d) = &self.device {
                if self.last != 0 {
                    let _ = d.device_wait_idle();
                }
                d.destroy_command_pool(self.pool, None);
                d.destroy_pipeline(self.pipeline, None);
                d.destroy_pipeline_layout(self.layout, None);
                d.destroy_descriptor_pool(self.descriptors, None);
                d.destroy_descriptor_set_layout(self.descriptor_layout, None);
                d.destroy_semaphore(self.timeline, None);
                d.destroy_buffer(self.buffer, None);
                d.free_memory(self.memory, None);
                d.destroy_device(None);
            }
            if let Some(i) = &self.instance {
                i.destroy_instance(None);
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Output {
    Sdr,
    Scene,
    #[cfg(feature = "skyline-hdr10")]
    Hdr10 {
        white: f32,
        peak: f32,
    },
}

impl Output {
    fn shader(self, width: u32, pitch: u32) -> Result<(&'static [u8], u32)> {
        match self {
            Self::Sdr | Self::Scene if width <= pitch => Ok((
                include_bytes!(concat!(env!("OUT_DIR"), "/city_resolve.spv")),
                16,
            )),
            #[cfg(feature = "skyline-hdr10")]
            Self::Hdr10 { white, peak }
                if width <= pitch / 2 && white >= 1. && white < peak && peak <= 10000. =>
            {
                Ok((
                    include_bytes!(concat!(env!("OUT_DIR"), "/city_hdr10.spv")),
                    20,
                ))
            }
            _ => Err(1),
        }
    }

    fn required_bytes(self, width: u32, height: u32, pitch: u32) -> Option<u64> {
        // Pitch is counted in words. Keep the second D3D12 footprint
        // 512-byte aligned even when SDR has an odd number of 256-byte rows.
        let out_pitch = match self {
            Self::Sdr | Self::Scene => pitch,
            #[cfg(feature = "skyline-hdr10")]
            Self::Hdr10 { .. } if pitch.is_multiple_of(128) => pitch / 2,
            #[cfg(feature = "skyline-hdr10")]
            Self::Hdr10 { .. } => return None,
        };
        if width == 0 || height == 0 || width > out_pitch {
            return None;
        }
        let rows = u64::from(height);
        let input = (u64::from(pitch) * rows).checked_next_multiple_of(128)?;
        let words = if matches!(self, Self::Scene) {
            let depth_pitch = u64::from(pitch).next_multiple_of(128);
            input
                .checked_mul(2)?
                .checked_add(depth_pitch.checked_mul(rows)?)?
        } else {
            input.checked_add(u64::from(out_pitch) * rows)?
        };
        words.checked_mul(4).filter(|&size| size <= u32::MAX as u64)
    }
}

struct Frame {
    width: u32,
    height: u32,
    pitch: u32,
    output: Output,
}

impl Resolve {
    unsafe fn init(
        &mut self,
        entry: &Entry,
        luid: u64,
        heap: isize,
        fence: isize,
        bytes: u64,
        frame: Frame,
    ) -> Result<()> {
        let Frame {
            width,
            height,
            pitch,
            output,
        } = frame;
        let (shader, push_bytes) = output.shader(width, pitch)?;
        let size = output.required_bytes(width, height, pitch).ok_or(1)?;
        if size > bytes {
            return Err(1);
        }
        unsafe {
            if entry
                .try_enumerate_instance_version()
                .map_err(|_| 2)?
                .unwrap_or(0)
                < vk::API_VERSION_1_2
            {
                return Err(2);
            }
            let app = vk::ApplicationInfo::default()
                .application_name(c"OpenSCP City")
                .api_version(vk::API_VERSION_1_2);
            self.instance = Some(
                entry
                    .create_instance(
                        &vk::InstanceCreateInfo::default().application_info(&app),
                        None,
                    )
                    .map_err(|_| 3)?,
            );
            let inst = self.instance.as_ref().unwrap();
            let gpu = inst
                .enumerate_physical_devices()
                .map_err(|_| 4)?
                .into_iter()
                .find(|&gpu| {
                    let mut id = vk::PhysicalDeviceIDProperties::default();
                    let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
                    inst.get_physical_device_properties2(gpu, &mut props);
                    props.properties.api_version >= vk::API_VERSION_1_2
                        && u64::from(props.properties.limits.max_storage_buffer_range) >= size
                        && id.device_luid_valid != 0
                        && id.device_luid == luid.to_le_bytes()
                })
                .ok_or(4)?;
            let family = inst
                .get_physical_device_queue_family_properties(gpu)
                .iter()
                .position(|q| q.queue_flags.contains(vk::QueueFlags::COMPUTE))
                .ok_or(5)? as u32;
            let mut ext = vk::ExternalBufferProperties::default();
            inst.get_physical_device_external_buffer_properties(
                gpu,
                &vk::PhysicalDeviceExternalBufferInfo::default()
                    .usage(STORAGE)
                    .handle_type(HEAP),
                &mut ext,
            );
            let flags = ext.external_memory_properties.external_memory_features;
            if !flags.contains(vk::ExternalMemoryFeatureFlags::IMPORTABLE)
                || flags.contains(vk::ExternalMemoryFeatureFlags::DEDICATED_ONLY)
            {
                return Err(6);
            }
            let mut ty =
                vk::SemaphoreTypeCreateInfo::default().semaphore_type(vk::SemaphoreType::TIMELINE);
            let mut caps = vk::ExternalSemaphoreProperties::default();
            inst.get_physical_device_external_semaphore_properties(
                gpu,
                &vk::PhysicalDeviceExternalSemaphoreInfo::default()
                    .handle_type(FENCE)
                    .push_next(&mut ty),
                &mut caps,
            );
            if !caps
                .external_semaphore_features
                .contains(vk::ExternalSemaphoreFeatureFlags::IMPORTABLE)
            {
                return Err(7);
            }
            let extensions = [
                khr::external_memory_win32::NAME.as_ptr(),
                khr::external_semaphore_win32::NAME.as_ptr(),
            ];
            let queues = [vk::DeviceQueueCreateInfo::default()
                .queue_family_index(family)
                .queue_priorities(&[1.0])];
            let mut features =
                vk::PhysicalDeviceTimelineSemaphoreFeatures::default().timeline_semaphore(true);
            let create = vk::DeviceCreateInfo::default()
                .queue_create_infos(&queues)
                .enabled_extension_names(&extensions)
                .push_next(&mut features);
            self.device = Some(inst.create_device(gpu, &create, None).map_err(|_| 8)?);
            let d = self.device.as_ref().unwrap();
            self.queue = d.get_device_queue(family, 0);

            let mut external = vk::ExternalMemoryBufferCreateInfo::default().handle_types(HEAP);
            self.buffer = d
                .create_buffer(
                    &vk::BufferCreateInfo::default()
                        .size(size)
                        .usage(STORAGE)
                        .sharing_mode(vk::SharingMode::EXCLUSIVE)
                        .push_next(&mut external),
                    None,
                )
                .map_err(|_| 9)?;
            let limits = d.get_buffer_memory_requirements(self.buffer);
            if limits.size > bytes {
                return Err(10);
            }
            let mut info = vk::MemoryWin32HandlePropertiesKHR::default();
            khr::external_memory_win32::Device::new(inst, d)
                .get_memory_win32_handle_properties(HEAP, heap, &mut info)
                .map_err(|_| 11)?;
            let types = info.memory_type_bits & limits.memory_type_bits;
            if types == 0 {
                return Err(12);
            }
            let mut import = vk::ImportMemoryWin32HandleInfoKHR::default()
                .handle_type(HEAP)
                .handle(heap);
            self.memory = d
                .allocate_memory(
                    &vk::MemoryAllocateInfo::default()
                        .allocation_size(bytes)
                        .memory_type_index(types.trailing_zeros())
                        .push_next(&mut import),
                    None,
                )
                .map_err(|_| 13)?;
            d.bind_buffer_memory(self.buffer, self.memory, 0)
                .map_err(|_| 14)?;
            self.timeline = d
                .create_semaphore(&vk::SemaphoreCreateInfo::default().push_next(&mut ty), None)
                .map_err(|_| 15)?;
            khr::external_semaphore_win32::Device::new(inst, d)
                .import_semaphore_win32_handle(
                    &vk::ImportSemaphoreWin32HandleInfoKHR::default()
                        .semaphore(self.timeline)
                        .handle_type(FENCE)
                        .handle(fence),
                )
                .map_err(|_| 16)?;
            let stage = vk::ShaderStageFlags::COMPUTE;
            let kind = vk::DescriptorType::STORAGE_BUFFER;
            let bindings = [vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(kind)
                .descriptor_count(1)
                .stage_flags(stage)];
            self.descriptor_layout = d
                .create_descriptor_set_layout(
                    &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                    None,
                )
                .map_err(|_| 17)?;
            let sizes = [vk::DescriptorPoolSize {
                ty: kind,
                descriptor_count: 1,
            }];
            self.descriptors = d
                .create_descriptor_pool(
                    &vk::DescriptorPoolCreateInfo::default()
                        .max_sets(1)
                        .pool_sizes(&sizes),
                    None,
                )
                .map_err(|_| 18)?;
            let layouts = [self.descriptor_layout];
            let sets = d
                .allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(self.descriptors)
                        .set_layouts(&layouts),
                )
                .map_err(|_| 19)?;
            let buffers = [vk::DescriptorBufferInfo::default()
                .buffer(self.buffer)
                .range(size)];
            d.update_descriptor_sets(
                &[vk::WriteDescriptorSet::default()
                    .dst_set(sets[0])
                    .dst_binding(0)
                    .descriptor_type(kind)
                    .buffer_info(&buffers)],
                &[],
            );
            let ranges = [vk::PushConstantRange::default()
                .size(push_bytes)
                .stage_flags(stage)];
            self.layout = d
                .create_pipeline_layout(
                    &vk::PipelineLayoutCreateInfo::default()
                        .set_layouts(&layouts)
                        .push_constant_ranges(&ranges),
                    None,
                )
                .map_err(|_| 20)?;
            let words = ash::util::read_spv(&mut std::io::Cursor::new(shader)).map_err(|_| 21)?;
            let module = d
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)
                .map_err(|_| 22)?;
            let cs = vk::PipelineShaderStageCreateInfo::default()
                .stage(stage)
                .module(module)
                .name(c"main");
            let pipeline = d.create_compute_pipelines(
                vk::PipelineCache::null(),
                &[vk::ComputePipelineCreateInfo::default()
                    .layout(self.layout)
                    .stage(cs)],
                None,
            );
            d.destroy_shader_module(module, None);
            self.pipeline = match pipeline {
                Ok(ok) => ok[0],
                Err((partial, _)) => {
                    for p in partial {
                        d.destroy_pipeline(p, None);
                    }
                    return Err(23);
                }
            };
            self.pool = d
                .create_command_pool(
                    &vk::CommandPoolCreateInfo::default().queue_family_index(family),
                    None,
                )
                .map_err(|_| 24)?;
            let cmds = d
                .allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default()
                        .command_pool(self.pool)
                        .command_buffer_count(match output {
                            Output::Scene => 8,
                            // The color-only pre-UI variants use the same two
                            // planes as SDR. Never dispatch depth on this heap.
                            Output::Sdr => 4,
                            #[cfg(feature = "skyline-hdr10")]
                            Output::Hdr10 { .. } => 2,
                        }),
                )
                .map_err(|_| 25)?;
            self.commands.clone_from(&cmds);
            for (variant, &cmd) in cmds.iter().enumerate() {
                d.begin_command_buffer(
                    cmd,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::SIMULTANEOUS_USE),
                )
                .map_err(|_| 26)?;
                let compute = vk::PipelineStageFlags::COMPUTE_SHADER;
                let access = vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE;
                let barrier = vk::BufferMemoryBarrier::default()
                    .buffer(self.buffer)
                    .size(vk::WHOLE_SIZE);
                let acquire = barrier
                    .src_queue_family_index(vk::QUEUE_FAMILY_EXTERNAL)
                    .dst_queue_family_index(family)
                    .dst_access_mask(access);
                d.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::TOP_OF_PIPE,
                    compute,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[acquire],
                    &[],
                );
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.pipeline);
                d.cmd_bind_descriptor_sets(
                    cmd,
                    vk::PipelineBindPoint::COMPUTE,
                    self.layout,
                    0,
                    &sets,
                    &[],
                );
                let pc = match output {
                    Output::Sdr | Output::Scene => [width, height, pitch, variant as u32, 0],
                    #[cfg(feature = "skyline-hdr10")]
                    Output::Hdr10 { white, peak } => {
                        [width, height, pitch, white.to_bits(), peak.to_bits()]
                    }
                };
                // The byte slice borrows only initialized u32 words.
                let constants = slice::from_raw_parts(pc.as_ptr().cast(), size_of_val(&pc));
                d.cmd_push_constants(
                    cmd,
                    self.layout,
                    stage,
                    0,
                    &constants[..push_bytes as usize],
                );
                // The SDR comparison borrows only [width/2, width) in both
                // directions. Include the divider itself even for odd widths.
                let columns = match output {
                    Output::Sdr | Output::Scene if variant & 1 != 0 => width - width / 2,
                    _ => width,
                };
                d.cmd_dispatch(cmd, columns.div_ceil(16), height.div_ceil(16), 1);
                let release = barrier
                    .src_queue_family_index(family)
                    .dst_queue_family_index(vk::QUEUE_FAMILY_EXTERNAL)
                    .src_access_mask(access);
                d.cmd_pipeline_barrier(
                    cmd,
                    compute,
                    vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[release],
                    &[],
                );
                d.end_command_buffer(cmd).map_err(|_| 27)?;
            }
        }
        Ok(())
    }
    fn submit(&mut self, wait: u64, mode: usize) -> bool {
        if mode >= self.commands.len() || wait <= self.last || wait == u64::MAX {
            return false;
        }
        let input = [wait];
        let output = [wait + 1];
        let sem = [self.timeline];
        let mut values = vk::TimelineSemaphoreSubmitInfo::default()
            .wait_semaphore_values(&input)
            .signal_semaphore_values(&output);
        let submit = vk::SubmitInfo::default()
            .wait_semaphores(&sem)
            .signal_semaphores(&sem)
            .wait_dst_stage_mask(&[vk::PipelineStageFlags::ALL_COMMANDS])
            .command_buffers(slice::from_ref(&self.commands[mode]))
            .push_next(&mut values);
        if unsafe {
            self.device
                .as_ref()
                .unwrap()
                .queue_submit(self.queue, &[submit], vk::Fence::null())
        }
        .is_err()
        {
            return false;
        }
        self.last = wait + 1;
        true
    }
}

// SAFETY: the caller keeps the system loader active until close, transfers
// neither Win32 handle, and serializes submit, reset and destruction.
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_vk_open(
    proc: Option<vk::PFN_vkGetInstanceProcAddr>,
    luid: u64,
    heap: isize,
    fence: isize,
    bytes: u64,
    width: u32,
    height: u32,
    pitch: u32,
    out: *mut *mut Resolve,
) -> i32 {
    unsafe {
        open(
            proc,
            luid,
            heap,
            fence,
            bytes,
            Frame {
                width,
                height,
                pitch,
                output: Output::Sdr,
            },
            out,
        )
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_vk_open_scene(
    proc: Option<vk::PFN_vkGetInstanceProcAddr>,
    luid: u64,
    heap: isize,
    fence: isize,
    bytes: u64,
    width: u32,
    height: u32,
    pitch: u32,
    out: *mut *mut Resolve,
) -> i32 {
    unsafe {
        open(
            proc,
            luid,
            heap,
            fence,
            bytes,
            Frame {
                width,
                height,
                pitch,
                output: Output::Scene,
            },
            out,
        )
    }
}

// Requires an explicit, separate RGB10A2 destination. The SDR entry point
// never selects the HDR pipeline based on the display or pixel count.
#[cfg(feature = "skyline-hdr10")]
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_vk_open_hdr10(
    proc: Option<vk::PFN_vkGetInstanceProcAddr>,
    luid: u64,
    heap: isize,
    fence: isize,
    bytes: u64,
    width: u32,
    height: u32,
    pitch: u32,
    white: f32,
    peak: f32,
    out: *mut *mut Resolve,
) -> i32 {
    unsafe {
        open(
            proc,
            luid,
            heap,
            fence,
            bytes,
            Frame {
                width,
                height,
                pitch,
                output: Output::Hdr10 { white, peak },
            },
            out,
        )
    }
}

unsafe fn open(
    proc: Option<vk::PFN_vkGetInstanceProcAddr>,
    luid: u64,
    heap: isize,
    fence: isize,
    bytes: u64,
    frame: Frame,
    out: *mut *mut Resolve,
) -> i32 {
    catch_unwind(|| {
        let Some(get_instance_proc_addr) = proc else {
            return 1;
        };
        if out.is_null() || heap == 0 || fence == 0 {
            return 1;
        }
        let mut renderer = Box::<Resolve>::default();
        unsafe {
            let entry = Entry::from_static_fn(ash::StaticFn {
                get_instance_proc_addr,
            });
            if let Err(code) = renderer.init(&entry, luid, heap, fence, bytes, frame) {
                return code;
            }
            *out = Box::into_raw(renderer);
        }
        0
    })
    .unwrap_or(-1)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_vk_submit(context: *mut Resolve, wait: u64, split: bool) -> bool {
    catch_unwind(AssertUnwindSafe(|| unsafe {
        context
            .as_mut()
            .is_some_and(|r| r.submit(wait, split as usize))
    }))
    .unwrap_or(false)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_vk_submit_scene(context: *mut Resolve, wait: u64, mode: u32) -> bool {
    catch_unwind(AssertUnwindSafe(|| unsafe {
        context
            .as_mut()
            .is_some_and(|r| r.submit(wait, mode as usize))
    }))
    .unwrap_or(false)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_vk_close(context: *mut Resolve) {
    if !context.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| unsafe { drop(Box::from_raw(context)) }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligned_scene_footprint_includes_the_last_depth_row() {
        assert_eq!(
            Output::Scene.required_bytes(1282, 721, 1344),
            Some(2 * (1344 * 721 * 4 + 256) + 1408 * 721 * 4)
        );
        assert_eq!(
            Output::Scene.required_bytes(1920, 1080, 1920),
            Some(3 * 1920 * 1080 * 4)
        );
        assert_eq!(Output::Scene.required_bytes(1921, 1080, 1920), None);
        assert_eq!(Output::Scene.required_bytes(1, u32::MAX, u32::MAX), None);
    }
    #[test]
    fn required_bytes_validates_dimensions_and_bounds() {
        let required_bytes = |w, h, p| Output::Sdr.required_bytes(w, h, p);
        assert_eq!(required_bytes(1282, 721, 1344), Some(1344 * 721 * 8 + 256));
        assert_eq!(required_bytes(1, u32::MAX, u32::MAX), None);
        assert_eq!(required_bytes(0, 1080, 1920), None);
        assert_eq!(required_bytes(1920, 0, 1920), None);
        assert_eq!(required_bytes(1921, 1080, 1920), None);
        assert_eq!(required_bytes(u32::MAX, 2, u32::MAX), None);
        assert_eq!(required_bytes(1920, 1080, 1920), Some(1920 * 1080 * 8));
        assert_eq!(required_bytes(3840, 2160, 3840), Some(3840 * 2160 * 8));
        assert_eq!(required_bytes(8192, 8192, 8192), Some(8192 * 8192 * 8));
    }

    #[cfg(feature = "skyline-hdr10")]
    #[test]
    fn hdr10_requires_fp16_pitch_and_finite_display_levels() {
        let hdr = |white, peak| Output::Hdr10 { white, peak };
        let screen = hdr(203., 1000.);
        assert_eq!(
            screen.required_bytes(3840, 2160, 7680),
            Some(3840 * 2160 * 12)
        );
        assert_eq!(
            screen.required_bytes(1351, 759, 2816),
            Some(1408 * 759 * 12)
        );
        assert_eq!(screen.required_bytes(1351, 759, 2702), None);
        assert_eq!(screen.required_bytes(1351, 759, 2688), None);
        assert!(screen.shader(1351, 2701).is_err());
        assert_eq!(screen.shader(1351, 2702).unwrap().1, 20);
        assert_eq!(Output::Sdr.shader(1351, 1351).unwrap().1, 16);
        for (white, peak) in [
            (0., 1000.),
            (203., 203.),
            (1000., 203.),
            (203., 10001.),
            (f32::NAN, 1000.),
            (203., f32::INFINITY),
        ] {
            assert!(hdr(white, peak).shader(1351, 2702).is_err());
        }
    }
}

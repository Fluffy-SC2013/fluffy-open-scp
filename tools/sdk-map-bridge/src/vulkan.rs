//! Native Vulkan resolve on the same physical adapter as the game. The caller
//! owns the NT handles and loader. No host mapping, frame copies to RAM or
//! retained game pointers. All entry points run under the renderer's lock.
use ash::{Entry, khr, vk};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    slice,
};
#[cfg(target_arch = "x86_64")]
#[path = "vulkan_cache.rs"]
mod cache;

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
    sync2: bool,
    sync_ext: Option<khr::synchronization2::Device>,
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

fn instance_api(loader: u32) -> Result<u32> {
    match loader {
        vk::API_VERSION_1_3.. => Ok(vk::API_VERSION_1_3),
        vk::API_VERSION_1_2.. => Ok(vk::API_VERSION_1_2),
        _ => Err(2),
    }
}

// An ownership transfer has one Vulkan side. The imported D3D12 timeline
// covers the other side, including the external copies of the shared heap.
fn storage_barrier(
    buffer: vk::Buffer,
    family: u32,
    acquire: bool,
) -> vk::BufferMemoryBarrier2<'static> {
    let stage = vk::PipelineStageFlags2::COMPUTE_SHADER;
    let access = vk::AccessFlags2::SHADER_STORAGE_READ | vk::AccessFlags2::SHADER_STORAGE_WRITE;
    let barrier = vk::BufferMemoryBarrier2::default()
        .buffer(buffer)
        .size(vk::WHOLE_SIZE);
    if acquire {
        barrier
            .src_queue_family_index(vk::QUEUE_FAMILY_EXTERNAL)
            .dst_queue_family_index(family)
            .dst_stage_mask(stage)
            .dst_access_mask(access)
    } else {
        barrier
            .src_queue_family_index(family)
            .dst_queue_family_index(vk::QUEUE_FAMILY_EXTERNAL)
            .src_stage_mask(stage)
            .src_access_mask(access)
    }
}

fn compute_queues(families: &[vk::QueueFamilyProperties]) -> Result<(u32, u32)> {
    let usable = |q: &vk::QueueFamilyProperties| {
        q.queue_count != 0 && q.queue_flags.contains(vk::QueueFlags::COMPUTE)
    };
    let first = families.iter().position(usable).ok_or(5)? as u32;
    // The shared heap is externally owned between dispatches. No graphics
    // or presentation commands are recorded by the compute owner.
    let compute = families
        .iter()
        .position(|q| usable(q) && !q.queue_flags.contains(vk::QueueFlags::GRAPHICS))
        .map_or(first, |i| i as u32);
    Ok((compute, first))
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
            let api = instance_api(
                entry
                    .try_enumerate_instance_version()
                    .map_err(|_| 2)?
                    .unwrap_or(0),
            )?;
            let app = vk::ApplicationInfo::default()
                .application_name(c"OpenSCP City")
                .api_version(api);
            self.instance = Some(
                entry
                    .create_instance(
                        &vk::InstanceCreateInfo::default().application_info(&app),
                        None,
                    )
                    .map_err(|_| 3)?,
            );
            let inst = self.instance.as_ref().unwrap();
            let (gpu, gpu_api) = inst
                .enumerate_physical_devices()
                .map_err(|_| 4)?
                .into_iter()
                .find_map(|gpu| {
                    let mut id = vk::PhysicalDeviceIDProperties::default();
                    let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
                    inst.get_physical_device_properties2(gpu, &mut props);
                    let version = props.properties.api_version;
                    (version >= vk::API_VERSION_1_2
                        && u64::from(props.properties.limits.max_storage_buffer_range) >= size
                        && id.device_luid_valid != 0
                        && id.device_luid == luid.to_le_bytes())
                    .then_some((gpu, version))
                })
                .ok_or(4)?;
            let (preferred, fallback) =
                compute_queues(&inst.get_physical_device_queue_family_properties(gpu))?;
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
            let core = api.min(gpu_api) >= vk::API_VERSION_1_3;
            let optional = inst
                .enumerate_device_extension_properties(gpu)
                .unwrap_or_default();
            let advertised = |name| {
                optional
                    .iter()
                    .any(|ext| ext.extension_name_as_c_str() == Ok(name))
            };
            let khr_sync = !core && advertised(khr::synchronization2::NAME);
            let ext_feedback = !core && advertised(ash::ext::pipeline_creation_feedback::NAME);
            let push = advertised(khr::push_descriptor::NAME);
            let mut sync = vk::PhysicalDeviceSynchronization2Features::default();
            if core || khr_sync {
                inst.get_physical_device_features2(
                    gpu,
                    &mut vk::PhysicalDeviceFeatures2::default().push_next(&mut sync),
                );
            }
            let mut extended = extensions.to_vec();
            if khr_sync {
                extended.push(khr::synchronization2::NAME.as_ptr());
            }
            if ext_feedback {
                extended.push(ash::ext::pipeline_creation_feedback::NAME.as_ptr());
            }
            if push {
                extended.push(khr::push_descriptor::NAME.as_ptr());
            }
            let create = |family, modern| {
                let queues = [vk::DeviceQueueCreateInfo::default()
                    .queue_family_index(family)
                    .queue_priorities(&[1.0])];
                let mut timeline =
                    vk::PhysicalDeviceTimelineSemaphoreFeatures::default().timeline_semaphore(true);
                let mut feature =
                    vk::PhysicalDeviceSynchronization2Features::default().synchronization2(true);
                let mut info = vk::DeviceCreateInfo::default()
                    .queue_create_infos(&queues)
                    .enabled_extension_names(if modern { &extended } else { &extensions })
                    .push_next(&mut timeline);
                if modern {
                    info = info.push_next(&mut feature);
                }
                inst.create_device(gpu, &info, None)
            };
            let mut family = preferred;
            if sync.synchronization2 != 0 {
                match create(family, true) {
                    Ok(device) => {
                        let names = if core {
                            [c"vkQueueSubmit2", c"vkCmdPipelineBarrier2"]
                        } else {
                            [c"vkQueueSubmit2KHR", c"vkCmdPipelineBarrier2KHR"]
                        };
                        self.sync2 = names.iter().all(|name| {
                            inst.get_device_proc_addr(device.handle(), name.as_ptr())
                                .is_some()
                        });
                        if self.sync2 && khr_sync {
                            self.sync_ext = Some(khr::synchronization2::Device::new(inst, &device));
                        }
                        self.device = Some(device);
                    }
                    Err(
                        vk::Result::ERROR_FEATURE_NOT_PRESENT
                        | vk::Result::ERROR_EXTENSION_NOT_PRESENT
                        | vk::Result::ERROR_INITIALIZATION_FAILED,
                    ) => {}
                    Err(_) => return Err(8),
                }
            }
            let feedback = core || (ext_feedback && self.device.is_some());
            let enable_push = push && self.device.is_some();
            if self.device.is_none() {
                family = fallback;
                self.device = Some(create(family, false).map_err(|_| 8)?);
            }
            let d = self.device.as_ref().unwrap();
            // All variants read the same immutable buffer binding. Bake it into
            // the command lists once. The legacy path owns a normal pool.
            let mut push_api = (enable_push
                && inst
                    .get_device_proc_addr(d.handle(), c"vkCmdPushDescriptorSetKHR".as_ptr())
                    .is_some())
            .then(|| khr::push_descriptor::Device::new(inst, d));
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
            let layout = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
            if push_api.is_some() {
                match d.create_descriptor_set_layout(
                    &layout.flags(vk::DescriptorSetLayoutCreateFlags::PUSH_DESCRIPTOR_KHR),
                    None,
                ) {
                    Ok(handle) => self.descriptor_layout = handle,
                    Err(_) => push_api = None,
                }
            }
            if push_api.is_none() {
                self.descriptor_layout = d
                    .create_descriptor_set_layout(&layout, None)
                    .map_err(|_| 17)?;
            }
            let layouts = [self.descriptor_layout];
            let buffers = [vk::DescriptorBufferInfo::default()
                .buffer(self.buffer)
                .range(size)];
            let write = vk::WriteDescriptorSet::default()
                .dst_binding(0)
                .descriptor_type(kind)
                .buffer_info(&buffers);
            let mut set = vk::DescriptorSet::null();
            if push_api.is_none() {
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
                let sets = d
                    .allocate_descriptor_sets(
                        &vk::DescriptorSetAllocateInfo::default()
                            .descriptor_pool(self.descriptors)
                            .set_layouts(&layouts),
                    )
                    .map_err(|_| 19)?;
                set = sets[0];
                d.update_descriptor_sets(&[write.dst_set(set)], &[]);
            }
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
            let compile = |cache| {
                // A valid disk header only guarantees compatibility, not
                // that the driver could reuse this particular pipeline.
                let mut report = vk::PipelineCreationFeedback::default();
                let mut request = vk::PipelineCreationFeedbackCreateInfo::default()
                    .pipeline_creation_feedback(&mut report);
                let mut info = vk::ComputePipelineCreateInfo::default()
                    .layout(self.layout)
                    .stage(cs);
                if feedback && cache != vk::PipelineCache::null() {
                    info = info.push_next(&mut request);
                }
                match d.create_compute_pipelines(cache, &[info], None) {
                    Ok(mut ok) => ok.pop().map(|pipeline| (pipeline, report.flags)),
                    Err((partial, _)) => {
                        for p in partial {
                            d.destroy_pipeline(p, None);
                        }
                        None
                    }
                }
            };
            #[cfg(target_arch = "x86_64")]
            let cached = cache::build(inst, gpu, d, shader, push_bytes, &compile);
            #[cfg(not(target_arch = "x86_64"))]
            let cached = None;
            // Cache I/O, import and driver rejection are all optional.
            let pipeline = cached.or_else(|| compile(vk::PipelineCache::null()).map(|v| v.0));
            d.destroy_shader_module(module, None);
            self.pipeline = pipeline.ok_or(23)?;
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
                            Output::Scene => 16,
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
                self.transfer(d, cmd, family, true);
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, self.pipeline);
                if let Some(api) = &push_api {
                    api.cmd_push_descriptor_set(
                        cmd,
                        vk::PipelineBindPoint::COMPUTE,
                        self.layout,
                        0,
                        &[write],
                    );
                } else {
                    d.cmd_bind_descriptor_sets(
                        cmd,
                        vk::PipelineBindPoint::COMPUTE,
                        self.layout,
                        0,
                        &[set],
                        &[],
                    );
                }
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
                self.transfer(d, cmd, family, false);
                d.end_command_buffer(cmd).map_err(|_| 27)?;
            }
        }
        Ok(())
    }
    unsafe fn transfer(&self, d: &ash::Device, cmd: vk::CommandBuffer, family: u32, acquire: bool) {
        let scope = storage_barrier(self.buffer, family, acquire);
        if self.sync2 {
            let dependency =
                vk::DependencyInfo::default().buffer_memory_barriers(slice::from_ref(&scope));
            if let Some(ext) = &self.sync_ext {
                unsafe { ext.cmd_pipeline_barrier2(cmd, &dependency) };
            } else {
                unsafe { d.cmd_pipeline_barrier2(cmd, &dependency) };
            }
            return;
        }
        let compute = vk::PipelineStageFlags::COMPUTE_SHADER;
        let access = vk::AccessFlags::SHADER_READ | vk::AccessFlags::SHADER_WRITE;
        let barrier = vk::BufferMemoryBarrier::default()
            .buffer(scope.buffer)
            .size(scope.size)
            .src_queue_family_index(scope.src_queue_family_index)
            .dst_queue_family_index(scope.dst_queue_family_index);
        let (from, to, barrier) = if acquire {
            (
                vk::PipelineStageFlags::TOP_OF_PIPE,
                compute,
                barrier.dst_access_mask(access),
            )
        } else {
            (
                compute,
                vk::PipelineStageFlags::BOTTOM_OF_PIPE,
                barrier.src_access_mask(access),
            )
        };
        unsafe {
            d.cmd_pipeline_barrier(
                cmd,
                from,
                to,
                vk::DependencyFlags::empty(),
                &[],
                &[barrier],
                &[],
            )
        };
    }

    fn submit(&mut self, wait: u64, mode: usize) -> bool {
        if mode >= self.commands.len() || matches!(mode, 8 | 9) || wait <= self.last || wait == u64::MAX {
            return false;
        }
        let device = self.device.as_ref().unwrap();
        let cmd = self.commands[mode];
        let result = if self.sync2 {
            // Keep the external ownership transfers inside both semaphore
            // scopes. The D3D12 queue consumes exactly wait+1 in either API.
            let sem = vk::SemaphoreSubmitInfo::default()
                .semaphore(self.timeline)
                .stage_mask(vk::PipelineStageFlags2::ALL_COMMANDS);
            let input = [sem.value(wait)];
            let output = [sem.value(wait + 1)];
            let commands = [vk::CommandBufferSubmitInfo::default()
                .command_buffer(cmd)
                .device_mask(1)];
            let submit = vk::SubmitInfo2::default()
                .wait_semaphore_infos(&input)
                .signal_semaphore_infos(&output)
                .command_buffer_infos(&commands);
            if let Some(ext) = &self.sync_ext {
                unsafe { ext.queue_submit2(self.queue, &[submit], vk::Fence::null()) }
            } else {
                unsafe { device.queue_submit2(self.queue, &[submit], vk::Fence::null()) }
            }
        } else {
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
                .command_buffers(slice::from_ref(&cmd))
                .push_next(&mut values);
            unsafe { device.queue_submit(self.queue, &[submit], vk::Fence::null()) }
        };
        // Never resubmit a failed timeline operation through another API.
        if result.is_err() {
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
    fn compute_owner_prefers_a_separate_family_and_keeps_the_original_fallback() {
        let general = vk::QueueFamilyProperties {
            queue_flags: vk::QueueFlags::COMPUTE | vk::QueueFlags::GRAPHICS,
            queue_count: 1,
            ..Default::default()
        };
        let dedicated = vk::QueueFamilyProperties {
            queue_flags: vk::QueueFlags::COMPUTE,
            ..general
        };
        let empty = vk::QueueFamilyProperties {
            queue_count: 0,
            ..dedicated
        };
        assert_eq!(compute_queues(&[general, empty, dedicated]), Ok((2, 0)));
        assert_eq!(compute_queues(&[empty, general]), Ok((1, 1)));
        assert_eq!(compute_queues(&[dedicated]), Ok((0, 0)));
        assert_eq!(compute_queues(&[empty]), Err(5));
    }

    #[test]
    fn keeps_timeline_minimum_and_caps_core_api() {
        assert_eq!(instance_api(0), Err(2));
        assert_eq!(instance_api(vk::API_VERSION_1_1), Err(2));
        assert_eq!(
            instance_api(vk::make_api_version(0, 1, 2, 249)),
            Ok(vk::API_VERSION_1_2)
        );
        assert_eq!(instance_api(vk::API_VERSION_1_3), Ok(vk::API_VERSION_1_3));
        assert_eq!(
            instance_api(vk::make_api_version(0, 1, 4, 0)),
            Ok(vk::API_VERSION_1_3)
        );
    }

    #[test]
    fn shared_heap_has_paired_external_transfers() {
        use vk::Handle;
        let buffer = vk::Buffer::from_raw(98);
        let acquire = storage_barrier(buffer, 2, true);
        let release = storage_barrier(buffer, 2, false);
        for barrier in [acquire, release] {
            assert!(barrier.buffer == buffer);
            assert_eq!(barrier.offset, 0);
            assert_eq!(barrier.size, vk::WHOLE_SIZE);
        }
        let access = vk::AccessFlags2::SHADER_STORAGE_READ | vk::AccessFlags2::SHADER_STORAGE_WRITE;
        assert_eq!(acquire.src_queue_family_index, vk::QUEUE_FAMILY_EXTERNAL);
        assert_eq!(acquire.dst_queue_family_index, 2);
        assert_eq!(release.src_queue_family_index, 2);
        assert_eq!(release.dst_queue_family_index, vk::QUEUE_FAMILY_EXTERNAL);
        assert!(acquire.src_stage_mask.is_empty() && acquire.src_access_mask.is_empty());
        assert!(release.dst_stage_mask.is_empty() && release.dst_access_mask.is_empty());
        assert!(acquire.dst_stage_mask == vk::PipelineStageFlags2::COMPUTE_SHADER);
        assert!(release.src_stage_mask == acquire.dst_stage_mask);
        assert!(acquire.dst_access_mask == access && release.src_access_mask == access);
    }

    #[test]
    fn stale_or_invalid_submissions_never_reach_either_queue_api() {
        for sync2 in [false, true] {
            let mut resolve = Resolve::default();
            resolve.commands.push(vk::CommandBuffer::null());
            resolve.sync2 = sync2;
            resolve.last = 4;
            for (wait, mode) in [(3, 0), (4, 0), (5, 1), (u64::MAX, 0)] {
                assert!(!resolve.submit(wait, mode));
                assert_eq!(resolve.last, 4);
            }
        }
    }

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

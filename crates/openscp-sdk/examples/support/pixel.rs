//! On-demand synchronous pick. Never hold a mapped buffer across frames.
use openscp_sdk::native_render::{CityPass, wgpu::*};
use std::time::Duration;
pub fn pick(
    device: &Device,
    queue: &Queue,
    city: &CityPass,
    [width, height]: [u32; 2],
    [x, y]: [u32; 2],
) -> Result<Option<u64>, Box<dyn std::error::Error>> {
    let target = |format, usage| {
        device.create_texture(&TextureDescriptor {
            label: None,
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let ids = target(
        TextureFormat::R32Uint,
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
    );
    let id_view = ids.create_view(&Default::default());
    let dv = target(
        TextureFormat::Depth32Float,
        TextureUsages::RENDER_ATTACHMENT,
    )
    .create_view(&Default::default());
    let buffer = device.create_buffer(&BufferDescriptor {
        label: None,
        size: 4,
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    let frame = {
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &id_view,
                resolve_target: None,
                depth_slice: None,
                ops: Operations {
                    load: LoadOp::Clear(Color::TRANSPARENT),
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: &dv,
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(1.),
                    store: StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_scissor_rect(x, y, 1, 1);
        city.draw_pick(device, &mut pass)
    };

    let mut src = ids.as_image_copy();
    src.origin = Origin3d { x, y, z: 0 };
    encoder.copy_texture_to_buffer(
        src,
        TexelCopyBufferInfo {
            buffer: &buffer,
            layout: Default::default(),
        },
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    let index = queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device.poll(PollType::Wait {
        submission_index: Some(index),
        timeout: Some(Duration::from_secs(5)),
    })?;
    rx.recv_timeout(Duration::from_secs(1))??;
    let id = u32::from_le_bytes(buffer.slice(..).get_mapped_range()[..].try_into()?);
    buffer.unmap();
    Ok(frame.resolve(city, id)?)
}

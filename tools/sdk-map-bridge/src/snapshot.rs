//! Validate the immutable EA source only. Never transplant a simulation.
use openscp_sdk::save::{Limits, Save};

/// The host owns a stable, private copy, never a faultable file mapping.
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_snapshot_supported(bytes: *const u8, length: u32) -> bool {
    unsafe { validate(bytes, length, 32 << 20) }
}

// Only the EA owner with extra address-space headroom selects this path.
// Save::validate_gzip checks actual decoded length, structure, trailing data and CRC.
#[unsafe(no_mangle)]
unsafe extern "C" fn sdk_snapshot_large(bytes: *const u8, length: u32) -> bool {
    unsafe { validate(bytes, length, 64 << 20) }
}

unsafe fn validate(bytes: *const u8, length: u32, limit: usize) -> bool {
    if bytes.is_null() || !(262144..=8 << 20).contains(&length) {
        return false;
    }
    std::panic::catch_unwind(|| {
        let src = unsafe { std::slice::from_raw_parts(bytes, length as usize) };
        src.starts_with(&[31, 139, 8, 0])
            && Save::validate_gzip(
                src,
                Limits {
                    max_input_bytes: 8 << 20,
                    max_decoded_bytes: limit,
                    ..Limits::default()
                },
            )
            .is_ok()
    })
    .unwrap_or(false)
}

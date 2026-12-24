//! Where the model runs.

/// The processor that runs the model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Compute {
    #[default]
    Cpu,
    /// The [`Gpu::index`] of one of [`gpus`].
    Gpu(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gpu {
    /// Its position among the GPUs, which is how whisper.cpp names it.
    pub index: usize,
    pub name: String,
    /// Shares the memory of the system.
    pub integrated: bool,
    /// Bytes.
    pub memory: u64,
}

/// The GPUs whisper.cpp can use, in its own order. Empty in a build without the `vulkan` feature
/// and on a machine without a working Vulkan driver.
pub fn gpus() -> Vec<Gpu> {
    crate::silence_native_logs();
    registry::gpus()
}

/// The only native calls this crate makes itself.
///
/// `whisper_rs::vulkan::list_devices` does the same through safe functions, but it ends the
/// process on a machine without a Vulkan driver: a C++ exception crosses into Rust. The registry
/// of ggml catches that exception and simply lists no GPU.
#[expect(
    unsafe_code,
    reason = "whisper-rs has no safe equivalent that survives a missing driver"
)]
mod registry {
    use std::ffi::CStr;

    use whisper_rs::whisper_rs_sys as sys;

    use super::Gpu;

    pub(super) fn gpus() -> Vec<Gpu> {
        // SAFETY: takes no arguments; the registry initializes itself once, thread-safely.
        let devices = unsafe { sys::ggml_backend_dev_count() };
        let mut gpus = Vec::new();
        for device in 0..devices {
            // SAFETY: `device` is under the count, and devices are never removed.
            let device = unsafe { sys::ggml_backend_dev_get(device) };
            // SAFETY: `device` came from the registry, which owns it until the process ends.
            let integrated = match unsafe { sys::ggml_backend_dev_type(device) } {
                sys::ggml_backend_dev_type_GGML_BACKEND_DEVICE_TYPE_GPU => false,
                sys::ggml_backend_dev_type_GGML_BACKEND_DEVICE_TYPE_IGPU => true,
                _ => continue,
            };
            let (mut free, mut total) = (0, 0);
            // SAFETY: as above, and both pointers are valid for writes during the call.
            unsafe { sys::ggml_backend_dev_memory(device, &raw mut free, &raw mut total) };
            // SAFETY: as above; the description is a C string that lives as long as the device.
            let name = unsafe { CStr::from_ptr(sys::ggml_backend_dev_description(device)) };
            gpus.push(Gpu {
                index: gpus.len(),
                name: name.to_string_lossy().into_owned(),
                integrated,
                memory: total as u64,
            });
        }
        gpus
    }
}

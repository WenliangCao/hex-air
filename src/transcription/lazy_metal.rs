//! Hex Air: starts ggml's Metal backend only when a local model needs it.
//!
//! ggml registers every backend on first use, even for a model that asks for
//! the CPU. The speech detector is such a model, and every dictation runs it,
//! so cloud transcription kept about 40 MB of Metal shaders it never used.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use color_eyre::eyre::Result;
use transcribe_cpp::{Backend, BackendMask};

/// Whether Metal is registered. Held while ggml's list of backends changes
/// and while the detector's load reads it: ggml doesn't lock that list.
static STARTED: Mutex<bool> = Mutex::new(false);

// ggml-backend.h and ggml-metal.h, linked in by transcribe-cpp.
unsafe extern "C" {
    fn ggml_backend_metal_reg() -> *mut std::ffi::c_void;
    fn ggml_backend_register(reg: *mut std::ffi::c_void);
}

fn started() -> MutexGuard<'static, bool> {
    STARTED.lock().unwrap_or_else(|error| error.into_inner())
}

/// Registers Metal. Call it before anything that loads a model on the GPU or
/// lists the GPUs.
pub(crate) fn start() {
    let mut started = started();
    if !*started {
        // SAFETY: Both take no borrowed data, the registration is ggml's own
        // static, and `STARTED` keeps the detector's load out meanwhile.
        unsafe { ggml_backend_register(ggml_backend_metal_reg()) };
        *started = true;
    }
}

/// Keeps Metal from starting for a model that needs only the CPU. Hold the
/// guard while it loads.
pub(crate) fn cpu_only() -> Result<MutexGuard<'static, bool>> {
    let started = started();
    if !*started {
        transcribe_cpp::init_backends_with(None::<&Path>, BackendMask::for_backend(Backend::Cpu))?;
    }
    Ok(started)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has_metal() -> bool {
        transcribe_cpp::backend_available(Backend::Metal)
    }

    /// Nextest gives each test its own process, so ggml starts afresh here.
    #[test]
    fn metal_starts_only_for_a_local_model() {
        drop(cpu_only().unwrap());
        assert!(!has_metal(), "the speech detector started Metal");
        start();
        assert!(has_metal(), "a local model has no Metal");
        // The detector still loads beside a local model, and Metal stays.
        drop(cpu_only().unwrap());
        assert!(has_metal());
    }
}

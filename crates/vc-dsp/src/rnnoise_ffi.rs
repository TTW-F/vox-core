//! Minimal hand-written RNNoise 0.2 FFI.
//!
//! This module is the only place in `vc-dsp` allowed to use `unsafe`. The C
//! engine is compiled by `build.rs` from `third_party/rnnoise/`; model data is
//! loaded from the gitignored `models/weights/rnnoise2/` directory at build
//! time, so no bindgen/libclang is required.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::ptr::null_mut;

/// Opaque RNNoise state. Only ever used behind a pointer.
#[repr(C)]
struct DenoiseState {
    _private: [u8; 0],
}

/// Opaque RNNoise model. `null_mut()` selects the compiled-in default model.
#[repr(C)]
struct RnnModel {
    _private: [u8; 0],
}

extern "C" {
    fn rnnoise_create(model: *mut RnnModel) -> *mut DenoiseState;
    fn rnnoise_destroy(state: *mut DenoiseState);
    fn rnnoise_process_frame(state: *mut DenoiseState, output: *mut f32, input: *const f32) -> f32;
}

/// Owned, single-threaded RNNoise state.
pub(crate) struct RnnoiseState {
    ptr: *mut DenoiseState,
}

impl RnnoiseState {
    pub(crate) fn try_new() -> Result<Self, &'static str> {
        // SAFETY: the C engine is linked by build.rs; a null model asks it to
        // use the default weights compiled into the static library.
        let ptr = unsafe { rnnoise_create(null_mut::<RnnModel>()) };
        if ptr.is_null() {
            Err("rnnoise_create returned null")
        } else {
            Ok(Self { ptr })
        }
    }

    pub(crate) fn process(&mut self, input: &[f32; 480], output: &mut [f32; 480]) -> f32 {
        // SAFETY: `ptr` is a live state owned by this wrapper; input/output are
        // exactly RNNoise's 480-sample frame contract and do not alias.
        unsafe { rnnoise_process_frame(self.ptr, output.as_mut_ptr(), input.as_ptr()) }
    }
}

impl Drop for RnnoiseState {
    fn drop(&mut self) {
        // SAFETY: `ptr` came from rnnoise_create and is destroyed exactly once.
        unsafe { rnnoise_destroy(self.ptr) };
    }
}

// SAFETY: the state is owned exclusively by the audio thread after
// construction; no aliasing or concurrent access is possible.
unsafe impl Send for RnnoiseState {}

// Keep the FFI declaration honest for platforms where a C `void*` model is
// passed through a future runtime-model API.
#[allow(dead_code)]
fn _assert_c_void_is_pointer(_: *mut c_void) {}

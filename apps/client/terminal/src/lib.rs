//! A terminal drawn natively: libghostty-vt holds the screen, and frames of
//! cells come out for a GPU renderer.

#[allow(
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
    dead_code,
    unsafe_op_in_unsafe_fn,
    clippy::all
)]
mod ffi {
    include!("ffi_generated.rs");
}

pub mod atlas;
pub mod font;
mod frame;
pub mod input;
pub mod osc;
pub mod pointer;
pub mod preedit;
pub mod protocol;
pub mod renderer;
#[cfg(not(target_arch = "wasm32"))]
pub mod stream;
#[cfg(target_arch = "wasm32")]
#[path = "web_stream.rs"]
pub mod stream;
mod stream_types;
pub mod theme;
#[cfg(not(target_arch = "wasm32"))]
pub mod vt;
#[cfg(target_arch = "wasm32")]
#[path = "web_vt.rs"]
pub mod vt;

// Links the pinned libghostty-vt archive the bindings call into.
#[cfg(not(target_arch = "wasm32"))]
use pm_ghostty as _;

pub use wgpu as gpu;

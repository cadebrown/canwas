//! Minimal WebGPU pan demo entrypoint.
//!
//! WASM build contains the real app in [`app_wasm`]. Host `cargo check` uses a stub `main`.

#[cfg(target_arch = "wasm32")]
mod app_wasm;

#[cfg(target_arch = "wasm32")]
fn main() {
    console_error_panic_hook::set_once();
    app_wasm::run();
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    println!(
        "wgpu-pan-minimal is a WASM demo. Run: cd examples/wgpu-pan-minimal && dx serve\n\
         Check: cargo check -p wgpu-pan-minimal --target wasm32-unknown-unknown"
    );
}

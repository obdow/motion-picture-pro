# A changed copy

This is egui-wgpu 0.38.1 from crates.io (MIT or Apache-2.0) with one change, marked "Motion Picture Pro" in `src/lib.rs` and `src/winit.rs`: while a window changes its size, other threads must not send work to the graphics chip. Without this, wgpu stops the program when somebody changes the size of the window during playback.

When updating egui, copy the new version here and make the same change, or remove this folder if egui does it by itself.

---

# egui-wgpu

[![Latest version](https://img.shields.io/crates/v/egui-wgpu.svg)](https://crates.io/crates/egui-wgpu)
[![Documentation](https://docs.rs/egui-wgpu/badge.svg)](https://docs.rs/egui-wgpu)
![MIT](https://img.shields.io/badge/license-MIT-blue.svg)
![Apache](https://img.shields.io/badge/license-Apache-blue.svg)

This crates provides bindings between [`egui`](https://github.com/emilk/egui) and [wgpu](https://crates.io/crates/wgpu).

This was originally hosted at https://github.com/hasenbanck/egui_wgpu_backend

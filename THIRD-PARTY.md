# Third-party components

Motion Picture Pro is licensed under GPL-3.0-or-later. It ships with, or is built from, these projects:

| Component | Use | License |
| --- | --- | --- |
| FFmpeg 8.1 (BtbN "gpl-shared" build, with x264, x265, SVT-AV1, vid.stab and others) | Import, decoding of professional formats, encoding | GPL-3.0; its full license is in `resources/ffmpeg/LICENSE.txt`. Source: https://github.com/BtbN/FFmpeg-Builds and https://ffmpeg.org |
| Electron, Chromium, Node.js | Application shell | MIT, BSD and others; see `LICENSES.chromium.html` |
| Mediabunny | Container reading and frame access | MPL-2.0 |
| React, Zustand, Immer | Interface | MIT |
| sherpa-onnx, ONNX Runtime | Speech and vision engines | Apache-2.0, MIT |
| DirectML, DirectX Shader Compiler | Runs the vision models on the graphics card | Microsoft redistributable terms; DirectX Shader Compiler is under the LLVM license |
| Microsoft Visual C++ runtime | Needed by ONNX Runtime | Microsoft redistributable terms |
| YuNet (OpenCV Zoo) | Finds faces for auto reframe | MIT |
| Robust Video Matting | Background removal | GPL-3.0 |
| EdgeTAM (Meta), converted to ONNX | Magic select and following | Apache-2.0 |
| LaMa (Samsung AI Center), converted to ONNX | Paints in the background when erasing | Apache-2.0 |
| pyannote segmentation 3.0 | Tells speakers apart | MIT |
| 3D-Speaker CAM++ | Tells speakers apart | Apache-2.0 |
| NVIDIA Parakeet TDT-CTC 110M (English) | Included transcription model | CC-BY-4.0, NVIDIA |
| NVIDIA Parakeet TDT 0.6B v3 | Optional download | CC-BY-4.0, NVIDIA |
| OpenAI Whisper small | Optional download | MIT |
| Silero VAD | Speech detection | MIT |
| DPDFNet (Ceva) | Voice isolation | Apache-2.0 |
| Archivo, IBM Plex, Anton, Cormorant Garamond, Caveat, Bebas Neue, Playfair Display, Oswald, Poppins | Fonts | SIL Open Font License 1.1 |
| Roboto Slab, Permanent Marker | Fonts | Apache-2.0 |

## Version 2 (`native/`)

Version 2 has no Electron, Chromium, Mediabunny or React. It ships the same FFmpeg, AI engines, models and fonts as above, and these Rust libraries:

| Component | Use | License |
| --- | --- | --- |
| egui, eframe (`egui-wgpu` with a small change, in `native/patched`), winit, accesskit, rfd | Window, controls, screen readers, file dialogs | MIT or Apache-2.0 |
| wgpu, naga | Drawing on the graphics chip | MIT or Apache-2.0 |
| rusty_ffmpeg | Connects to FFmpeg | MIT |
| cpal, rtrb | Sound in and out | Apache-2.0, MIT |
| tiny-skia, kurbo, png, image, half | Shapes and pictures | BSD-3-Clause, MIT or Apache-2.0 |
| fontdb, harfrust, skrifa, unicode-bidi and similar | Text in all languages | MIT, Apache-2.0 |
| ort, libloading | Connect to ONNX Runtime and sherpa-onnx | MIT or Apache-2.0, ISC |
| ureq, rustls, aws-lc, webpki-roots | Downloads of optional speech models | MIT, Apache-2.0, ISC; the certificate list is under CDLA-Permissive-2.0 |
| bzip2, tar, roxmltree, serde, windows-sys | Archives, files, Windows functions | MIT or Apache-2.0, bzip2 license |

`native/licenses.py` checks the license of every library that is built in, stops the build at one that nobody has checked, and collects all texts into `LICENSES.txt` beside the program.

H.264, H.265 and AAC are covered by patents in some countries. If you distribute Motion Picture Pro widely or commercially, check whether you need a license there.

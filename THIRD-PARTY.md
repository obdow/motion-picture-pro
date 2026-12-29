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

The trial of version 2 (`native/`) uses FFmpeg and Rust libraries, mainly egui, wgpu, cpal and rusty_ffmpeg, all under MIT, Apache-2.0 or similar licenses. `native/licenses.py` checks them and collects their texts into `LICENSES.txt` beside the program.

H.264, H.265 and AAC are covered by patents in some countries. If you distribute Motion Picture Pro widely or commercially, check whether you need a license there.

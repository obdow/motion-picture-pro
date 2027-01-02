# Third-party components

Motion Picture Pro is licensed under GPL-3.0-or-later. It ships with, or is built from, these projects:

| Component | Use | License |
| --- | --- | --- |
| FFmpeg 8.1 (BtbN "gpl-shared" build, with x264, x265, SVT-AV1, vid.stab and others) | Import, decoding of professional formats, encoding | GPL-3.0; its license is in `LICENSE.txt`. Source: https://github.com/BtbN/FFmpeg-Builds and https://ffmpeg.org |
| sherpa-onnx, ONNX Runtime | Speech and vision engines | Apache-2.0, MIT |
| DirectML | Runs the vision models on the graphics card | Microsoft redistributable terms |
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
| egui, eframe (`egui-wgpu` with a small change, in `native/patched`), winit, accesskit, rfd | Window, controls, screen readers, file dialogs | MIT or Apache-2.0 |
| wgpu, naga | Drawing on the graphics chip | MIT or Apache-2.0 |
| rusty_ffmpeg | Connects to FFmpeg | MIT |
| cpal, rtrb | Sound in and out | Apache-2.0, MIT |
| usvg (resvg) | Reads SVG files | MIT or Apache-2.0 |
| arboard | The clipboard | MIT or Apache-2.0 |
| tiny-skia, kurbo, png, image, half | Shapes and pictures | BSD-3-Clause, MIT or Apache-2.0 |
| fontdb, harfrust, skrifa, unicode-bidi and similar | Text in all languages | MIT, Apache-2.0 |
| ort, libloading | Connect to ONNX Runtime and sherpa-onnx | MIT or Apache-2.0, ISC |
| ureq, rustls, aws-lc, webpki-roots | Downloads of optional speech models and new versions | MIT, Apache-2.0, ISC; the certificate list is under CDLA-Permissive-2.0 |
| OpenFX 1.4 (The Open Effects Association) | The interface to video plug-ins, written after its headers | BSD-3-Clause |
| vst3 (coupler-rs), made from Steinberg's VST3 SDK 3.8 | Runs sound plug-ins | MIT or Apache-2.0, MIT. VST is a registered trademark of Steinberg Media Technologies GmbH |
| bzip2, tar, roxmltree, serde, windows-sys | Archives, files, Windows functions | MIT or Apache-2.0, bzip2 license |

`native/licenses.py` checks the license of every library that is built in, stops the build at one that nobody has checked, and collects all their texts into `LICENSES.txt` beside the program.

H.264, H.265 and AAC are covered by patents in some countries. If you distribute Motion Picture Pro widely or commercially, check whether you need a license there.

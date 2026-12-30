# Third-party notices

VouchLens release packages bundle the following unmodified runtime executables so users do not
need to install them separately. VouchLens itself remains under the MIT License.

| Component | Version | License | Source |
| --- | --- | --- | --- |
| `llama-server` and the `llama.cpp` shared libraries | `b13810` | MIT | <https://github.com/ggml-org/llama.cpp> |
| `ffmpeg`, `ffprobe` (static builds) | `7.1.1` / `v7.0.2` static bundle | GPL-3.0-or-later (built with `--enable-gpl`) | <https://github.com/mallory-scotton/ff-static-binaries> · source: <https://ffmpeg.org/download.html> |

The FFmpeg binaries are separate executables invoked as child processes by VouchLens. Their
complete corresponding source is available from the upstream FFmpeg project and the build
project linked above. License texts: <https://www.gnu.org/licenses/gpl-3.0.html> and the
`LICENSE` file shipped in the llama.cpp archive.

`whisper-cli` is optional and is not bundled; VouchLens works without it when using an
audio-capable model (`lfm3-omni-2b`).

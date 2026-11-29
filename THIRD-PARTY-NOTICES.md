# Third-party notices / Üçüncü taraf bildirimleri

CarlUI itself is licensed under the MIT License (see `LICENSE`). It includes or
links the following third-party components, which remain under their own
licenses.

CarlUI'nin kendisi MIT lisanslıdır (`LICENSE`). Aşağıdaki parçalar kendi
lisanslarıyla gelir.

## PawnIO IntelMSR module — LGPL-2.1

`carlui-sensors.exe` embeds `IntelMSR.bin`, a signed module of the PawnIO
project, used to read Intel CPU temperatures. It is distributed unmodified under
the GNU Lesser General Public License, version 2.1. The full license text is in
`crates/carlui-sensors/IntelMSR.COPYING.txt` (installed as
`IntelMSR.COPYING.txt`). Source code: https://github.com/namazso/PawnIO.Modules

The PawnIO kernel driver and the AMD module (`AMDFamily17.bin`, LGPL-2.1+) are
**not** bundled. Only when the user opts in, `carlui-sensors.exe --setup`
downloads them from the official GitHub releases (namazso/PawnIO.Setup 2.2.0,
namazso/PawnIO.Modules 0.2.12; size and SHA-256 pinned) and opens PawnIO's own
installer. Without them, CarlUI runs normally and simply shows no CPU
temperature (or reads it from HWiNFO / ACPI).

`carlui-sensors.exe`, Intel CPU sıcaklığını okumak için PawnIO projesinin
imzalı `IntelMSR.bin` modülünü değiştirilmeden içerir (LGPL-2.1). PawnIO
sürücüsü ve AMD modülü kurucuda yoktur; kullanıcı isterse resmî GitHub
sürümlerinden (sabit boyut ve SHA-256) indirilir.

## Rust crates

All of the following are used under the MIT license (most are dual-licensed
"MIT OR Apache-2.0"; CarlUI uses them under MIT).

| Crate | License | Source |
|---|---|---|
| windows, windows-core, windows-implement, windows-interface, windows-result, windows-strings, windows-targets, windows_x86_64_msvc | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| serde, serde_core, serde_derive | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| serde_json | MIT OR Apache-2.0 | https://github.com/serde-rs/json |
| toml, toml_edit, toml_datetime, toml_write, serde_spanned | MIT OR Apache-2.0 | https://github.com/toml-rs/toml |
| winnow | MIT | https://github.com/winnow-rs/winnow |
| indexmap, equivalent | Apache-2.0 OR MIT | https://github.com/indexmap-rs/indexmap |
| hashbrown | MIT OR Apache-2.0 | https://github.com/rust-lang/hashbrown |
| itoa, zmij | MIT OR Apache-2.0 / MIT | https://github.com/dtolnay |
| memchr | Unlicense OR MIT | https://github.com/BurntSushi/memchr |
| num-complex, num-integer, num-traits | MIT OR Apache-2.0 | https://github.com/rust-num |
| once_cell, smallvec, parking_lot, parking_lot_core, lock_api, scopeguard, cfg-if, array-init, generic_singleton | MIT OR Apache-2.0 | crates.io |
| anymap3 | BlueOak-1.0.0 OR MIT OR Apache-2.0 | https://github.com/reivilibre/anymap3 |
| ort, ort-sys (ONNX Runtime bindings) | MIT OR Apache-2.0 | https://github.com/pykeio/ort |
| ndarray, matrixmultiply, rawpointer | MIT OR Apache-2.0 | https://github.com/rust-ndarray/ndarray |
| portable-atomic, portable-atomic-util | Apache-2.0 OR MIT | https://github.com/taiki-e/portable-atomic |
| tracing, tracing-core | MIT | https://github.com/tokio-rs/tracing |
| jxl-oxide, jxl-bitstream, jxl-coding, jxl-color, jxl-frame, jxl-grid, jxl-image, jxl-jbr, jxl-modular, jxl-oxide-common, jxl-render, jxl-threadpool, jxl-vardct (Photos: JPEG XL) | MIT OR Apache-2.0 | https://github.com/tirr-c/jxl-oxide |
| image_dds, ddsfile, bcdec_rs (Photos: DDS textures) | MIT | https://github.com/ScanMountGoat/image_dds |
| rayon, rayon-core, crossbeam-deque, crossbeam-epoch, crossbeam-utils, either, half, bitflags, bytemuck, byteorder, thiserror, enum-primitive-derive | MIT OR Apache-2.0 (bytemuck also Zlib, byteorder also Unlicense) | crates.io |
| brotli-decompressor | BSD-3-Clause OR MIT | https://github.com/dropbox/rust-brotli-decompressor |
| alloc-no-stdlib, alloc-stdlib (used by brotli-decompressor) | BSD-3-Clause | https://github.com/dropbox/rust-alloc-no-stdlib |
| ruzstd (setup only) | MIT | https://github.com/KillingSpark/zstd-rs |
| zstd, zstd-safe, zstd-sys (build time only, compresses the setup payload) | MIT / BSD-3-Clause | https://github.com/gyscos/zstd-rs |
| jxl-oxide, jxl-bitstream, jxl-coding, jxl-color, jxl-frame, jxl-grid, jxl-image, jxl-jbr, jxl-modular, jxl-oxide-common, jxl-render, jxl-threadpool, jxl-vardct (JPEG XL decoder) | MIT OR Apache-2.0 | https://github.com/tirr-c/jxl-oxide |
| rayon, rayon-core, crossbeam-deque, crossbeam-epoch, crossbeam-utils, either | MIT OR Apache-2.0 | https://github.com/rayon-rs/rayon |
| brotli-decompressor | BSD-3-Clause OR MIT | https://github.com/dropbox/rust-brotli-decompressor |
| bytemuck | Zlib OR Apache-2.0 OR MIT | https://github.com/Lokathor/bytemuck |
| miniz_oxide, adler2 | MIT OR Zlib OR Apache-2.0 / 0BSD OR MIT OR Apache-2.0 | https://github.com/Frommi/miniz_oxide |
| deflate64 | MIT | https://github.com/anatawa12/deflate64-rs |
| proc-macro2, quote, syn, unicode-ident (build time only) | MIT OR Apache-2.0 (unicode-ident also Unicode-3.0) | https://github.com/dtolnay |

### MIT License (applies to the crates above)

Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files (the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software is furnished to do so,
subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN
AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION
WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

## libloading — ISC

`carlui-ai` loads the ONNX Runtime library with libloading.
Source: https://github.com/nagisa/rust_libloading

```
Copyright © 2015, Simonas Kazlauskas

Permission to use, copy, modify, and/or distribute this software for any purpose with or without
fee is hereby granted, provided that the above copyright notice and this permission notice appear
in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS
SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE
AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT,
NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF
THIS SOFTWARE.
```

## alloc-no-stdlib, alloc-stdlib — BSD-3-Clause

Used by brotli-decompressor inside the JPEG XL decoder.
Source: https://github.com/dropbox/rust-alloc-no-stdlib

```
Copyright (c) 2016 Dropbox, Inc.
All rights reserved.

Redistribution and use in source and binary forms, with or without modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the following disclaimer in the documentation and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote products derived from this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

## JPEG XL encoder (not bundled) — libjxl, BSD-3-Clause

To write `.jxl`, the converter downloads `cjxl.exe` from the official libjxl
release (v0.13.0, `jxl-x64-windows-static.zip` at
https://github.com/libjxl/libjxl/releases) into `%LOCALAPPDATA%\CarlUI\jxl` the
first time it's needed. Only that file's record is fetched from the archive
(~2 MB); both the downloaded part and the extracted file are SHA-256 checked.
It is run as a separate program and isn't modified. libjxl is
Copyright (c) the JPEG XL Project Authors, BSD-3-Clause; its static build also
contains brotli (MIT), giflib (MIT), Highway (Apache-2.0), libjpeg-turbo
(BSD-style / IJG), libpng (libpng license), libwebp (BSD-3-Clause), sjpeg
(Apache-2.0), skcms (BSD-3-Clause) and zlib (zlib license). The license files
are in the same release archive.

`.jxl` yazmak için dönüştürücü, ilk gerektiğinde libjxl'in resmi sürümünden
(v0.13.0) yalnızca `cjxl.exe`'yi (~2 MB, SHA-256 doğrulamalı)
`%LOCALAPPDATA%\CarlUI\jxl` altına indirir. Ayrı bir program olarak, değiştirilmeden
çalıştırılır. `.jxl` okumak FFmpeg gerektirmez (jxl-oxide, program içinde).

## AI models and runtimes (not bundled)

No AI model, ONNX Runtime or ffmpeg file ships with the installer. When the user
turns on an AI feature, the file is downloaded from its official source (pinned
version, SHA-256 checked) into `%LOCALAPPDATA%\CarlUI\models`. Each model's
license and source are shown in the app before download. Models whose license
forbids commercial use (for example the Piper dfki Turkish voice,
CC BY-NC-SA 4.0) are marked in orange and need the user's explicit consent.

Kurucuda yapay zekâ modeli, ONNX Runtime ya da ffmpeg yoktur. Kullanıcı bir
özelliği açınca dosya resmi kaynağından (sabit sürüm, SHA-256 doğrulamalı)
indirilir. Her modelin lisansı ve kaynağı indirmeden önce gösterilir; ticari
kullanımı yasaklayan modeller turuncu işaretlidir ve açık onay ister.

## Fonts and icons

CarlUI draws its icons with the Segoe Fluent Icons / Segoe UI fonts that ship
with Windows; no font files are bundled. The CarlUI application icons in
`assets/icons` are part of this project (MIT).

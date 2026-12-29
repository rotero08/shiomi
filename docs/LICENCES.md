# Licences

Our code is GPL-3.0-only. This list names everything that is taken from others. Nothing goes into the program before it
stands here.

## In the program

| What | Where from | Version | Licence | Where in our folder |
|---|---|---|---|---|
| CuNNy models `CuNNy-*-NVL.hlsl` (four of nine) | github.com/funnyplanter/CuNNy, `magpie/normal` | commit 906031bb00c15dd6a6bbbaa21c0eb0b724ca8437 | GPL-3.0-or-later (written in every file) | `crates/filters/models` |
| ArtCNN `C4F16`, `C4F32` | github.com/Artoriuz/ArtCNN | commit 0837e5326e710f49e2ab0a8d995da0708047442e | MIT (written in both files) | `crates/filters/models` |
| FSR 1, both parts | github.com/GPUOpen-Effects/FidelityFX-FSR, `ffx-fsr/ffx_fsr1.h` (sha256 93c3922362ea7fc99cbcc698ca30c98de4f8c246d1fbb0b09e015ddef38ce3a5) | commit a21ffb8f6c13233ba336352bdff293894c706575 | MIT | written new in `crates/filters/src/fsr.rs`, the licence text stands at its top |
| Smithay | crates.io | 0.7.1, with seven repairs and one more public function, see `vendor/smithay/CHANGES-HERE.md` | MIT | `vendor/smithay` |

The models are kept unchanged (`models/SHA256SUMS`). The program translates them while it loads them.

**Only the idea, no code:** thinner lines (Anime4K, github.com/bloc97/Anime4K, MIT). Less noise, smooth colour steps, colours, old
television, hard dots, Lanczos and the plain steps are our own.

**In the package** `packaging/licences.py` writes all these texts into one file, `THIRD-PARTY.txt`: ArtCNN, FSR 1, Rust's own library,
and every library with its own text. The letters bring `OFL.txt`. `packaging/licences.py windows` does the same for the download for Windows.

### Libraries from crates.io

All of them fit GPL-3.0. The exact versions stand in `Cargo.lock`. The whole list with licences comes from `cargo metadata`
(checked on 25 December 2026, only what goes into the program for Linux):

| Licence | Libraries |
|---|---|
| MIT | smithay-client-toolkit, wayland-client, wayland-server, wayland-egl, wayland-sys, wayland-protocols (and their parts), calloop, drm, gbm, xkbcommon, tracing, slab, zmij, appendlist, quick-xml, dlib, xcursor, generic-array, memoffset |
| MIT or Apache-2.0 | anyhow, serde, serde_json, x11rb, memmap2, ttf-parser, rustix, libc, bitflags, tempfile, rand, sha2, smallvec, thiserror, encoding_rs (a part of it BSD-3-Clause) and other small ones |
| MIT, Apache-2.0 or Zlib | glow, xkeysym, cursor-icon, bytemuck |
| Apache-2.0 | ab_glyph, ab_glyph_rasterizer, owned_ttf_parser, cgmath, approx, gethostname |
| ISC / Zlib / Unlicense or MIT | libloading / slotmap / memchr |
| MIT or Apache-2.0, and Unicode-3.0 | unicode-ident |

### Only in the version for Windows

Added on 28 December 2026. The app itself brings `windows` too, because GPUI needs it there.

| Library | Version | Licence | What for |
|---|---|---|---|
| uds_windows (github.com/haraldh/rust_uds_windows), with tempfile, memoffset, fastrand, windows-sys | 1.2.1 | MIT; the others MIT or Apache-2.0 | the app talks to the engine with it. Rust's own part for this is not finished |
| windows (github.com/microsoft/windows-rs) | 0.62.2 | MIT or Apache-2.0 | everything that is asked from Windows: windows, mouse, graphics card. GPUI brings 0.57 and 0.61 of it along |
| raw-window-handle (github.com/rust-windowing/raw-window-handle) | 0.6.2 | MIT, Apache-2.0 or Zlib | the app asks its own window for its number |
| embed-resource (github.com/nabijaczleweli/rust-embed-resource) | 3.0.12 | MIT | only while building: puts icon, name and version into both programs |

Added on 30 December 2026, for the updates that Shiomi fetches: flate2 1.1 with miniz_oxide 0.9.1 (MIT or Apache-2.0; miniz_oxide also Zlib). The check of the signature and the way to the website are parts of Windows itself.

**Shaders that are compiled before**, because Microsoft's compiler needs very long for them. Both are only another form of texts that stand in this list already:

| File | Made from | Licence |
|---|---|---|
| `crates/filters/finished/windows.bin`, in the engine | our own shaders and the models of CuNNy, ArtCNN and FSR 1 | as those |
| `packaging/windows/gpui-shaders/*.cso`, put into the app while it is built | the shaders of GPUI 0.3.0 | Apache-2.0 |

**What goes into the app for Windows** was counted on 28 December 2026 with `cargo metadata`: 316 packages. All of them have licences that fit GPL-3.0: MIT, Apache-2.0, BSD, Zlib, Unlicense, Unicode-3.0, CC0.
`packaging/licences.py windows` collects their texts for the download.

**Linked into both programs for Windows by Rust itself:** the small start of a program from MinGW-w64 (several free licences, all of them fit GPL-3.0; the text is `packaging/windows/MinGW-w64-runtime.txt`, from
github.com/mingw-w64/mingw-w64 13.0.0, SHA-256 e9b2dc02451ea29092a1f25fa0f3c07207ed421f1807dffb0c4e6dce69dee7bd, the same in 12.0.0), and small parts of GCC's `libgcc` (GPL-3.0-or-later with the exception that lets every program use it).

### Only in the app Shiomi, not in the engine

| What | Where from | Version | Licence | Where in our folder |
|---|---|---|---|---|
| Look: text fields, menus, buttons, scroll bars, 32 small icons | Shiorin (`crates/look`, the same owner), changed for Shiomi | copied on 25 December 2026 | GPL-3.0-only | `crates/look` |
| Sora, three weights | Shiorin's `crates/fonts/files`, from github.com/google/fonts | as they lie there | OFL-1.1 (`crates/look/fonts/OFL.txt`) | `crates/look/fonts` |
| The wave icons | our own | | GPL-3.0-only | `docs/icons`, `crates/shiomi/icons` |
| The reader for the icons inside programs for Windows | our own, after Microsoft's description of the format | | GPL-3.0-only | `crates/shiomi/src/icon.rs` |

Its libraries from crates.io (checked with `cargo metadata` on 25 December 2026, 395 more than the engine needs). All of them fit
GPL-3.0:

| Licence | Libraries |
|---|---|
| Apache-2.0 | gpui, gpui_platform and their parts |
| MIT | zbus and its parts, and most of the small ones |
| MIT or Apache-2.0 | image, async-channel, log, unicode-segmentation, and most of the small ones |
| Unlicense | ksni |
| Unicode-3.0 | the icu parts (where a line of text may be broken) |
| BSD-2-Clause, BSD-3-Clause, Zlib, ISC, MPL-2.0 (`option-ext`) | a few small ones, unchanged |

Added on 29 December 2026, for desktops where the app's windows belong to an X server:

| Licence | Libraries |
|---|---|
| MIT | zed-xim 0.3.0 with zed-xim-ctext and zed-xim-parser |
| MIT or Apache-2.0 | ahash 0.8.17, const-random 0.1.20, hashbrown 0.14.5, as-raw-xcb-connection 1.0.1 |
| MIT, Apache-2.0 or Zlib | raw-window-handle 0.6.2 |
| CC0-1.0 | tiny-keccak 2.0.2 |

### Only in the downloads for every Linux

Three small libraries for the keyboard lie in the folder, the AppImage and the Flatpak, unchanged as Debian 11 built them. Not every system has them. Their licence texts lie
beside the others. The packages for Debian, Fedora and Arch use the ones of the system.

| Library | From Debian's package | Licence |
|---|---|---|
| `libxkbcommon.so.0`, `libxkbcommon-x11.so.0` | libxkbcommon0, libxkbcommon-x11-0 (1.0.3-2) | MIT and the older texts of the same kind of X.Org |
| `libxcb-xkb.so.1` | libxcb-xkb1 (1.14-3) | the same kind |

**The start of the AppImage** is the small program `runtime-x86_64` of the AppImage project (github.com/AppImage/type2-runtime, version 20251108, sha256 2fca8b443c92510f…), unchanged.
MIT. Built into it: musl, squashfuse, zstd, zlib and mimalloc (MIT, BSD and zlib) and libfuse (LGPL-2.1). It is a program of its own in front of ours, not linked to it. Its text lies in the
AppImage as `AppImage-runtime.txt`, with the places of the source code.

### Used from the system, not shipped

Xwayland or another X server, EGL and OpenGL ES of the graphics driver, libwayland, libxcb and libX11, libxkbcommon (see above), fontconfig's `fc-match` and the
Japanese letters it finds (for the title bars of small boxes), fcitx5 and `gnome-session-inhibit` if they are there.

## In the README

`docs/compare.webp` shows two parts of a scene in ATRI -My Dear Moments- (© Aniplex Inc.), from its page in the Steam store. `docs/app.webp` shows Shiomi with pictures of ATRI, The House in Fata
Morgana (© NOVECT) and VA-11 Hall-A (© Sukeban Games). The pictures of the games belong to their makers and do not stand under our licence. They are only there to show what
Shiomi does with a game. The words in it are set in Sora (OFL-1.1).

## Only in the drawings `app-styles.html` and `app-draft.html`

Nothing of this is in the program. A letter that the chosen style needs moves up into the first table.

| What | Where from | Version | Licence |
|---|---|---|---|
| Sora, Noto Sans JP | Shiorin's `crates/fonts/files` (read only) | as they lie there | OFL-1.1 |
| Barlow (style 2) | github.com/google/fonts, `ofl/barlow` | commit ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9 | OFL-1.1 |
| Zen Kaku Gothic New (styles 2 and 3) | github.com/google/fonts, `ofl/zenkakugothicnew` | the same | OFL-1.1 |
| Dela Gothic One (style 3) | github.com/google/fonts, `ofl/delagothicone` | the same | OFL-1.1 |
| Small icons | Shiorin's `crates/look/icons` (read only), and a few of our own | as they lie there | as Shiorin |
| `icons/*.svg`, for the app and the engine | our own, made by a small program | | GPL-3.0-only |

The pictures of games in both drawings and in `pictures/` belong to the makers of the games. So neither the drawings nor the pictures are in this repository.

## Only in the tests, not in the program and not in the package

| What | Where from | Version | Licence |
|---|---|---|---|
| The library that pretends a card (`src/drm-shim`, `src/amd/drm-shim`, `src/intel/tools`) | Mesa, archive.mesa3d.org, the same archive that Arch's package uses (sha256 36d5dd6f96244ceb3ab27e93cd20da63c8c57800151d032955d4d7adc81df025) | 26.3.3, with one small change: the pretend card says at once that it is done | MIT |
| meson, mako, markupsafe, packaging, only to build it | pypi.org | 1.13.1, 1.4.3, 3.0.4, 26.4 | Apache-2.0, MIT, BSD-3-Clause, Apache-2.0 or BSD-2-Clause |

All of it lies with the test tools, which are not in this repository.

Only inside of the test Windows, never given to anybody: Windows 11 IoT Enterprise LTSC 2024 (Microsoft's free version for testing), Microsoft's DirectX runtime of June 2010, its part for typing Japanese, and the driver `viogpudo` of the
Fedora project (virtio-win 0.1.302-1, BSD-3-Clause, SHA-256 4f4388468a7ac5286bd1f1924ef02e7281a60a600390a7cfcfd55809efc0889f).

## Read only, nothing taken

- Wine (`winex11.drv/event.c`, `window.c`, `xim.c`, `mouse.c`, `win32u/input.c`, `win32u/window.c`, `ddraw/ddraw.c`),
  LGPL-2.1-or-later: read to understand how it follows the active window and the mouse, and how it stretches small screens.
- Xwayland and the X server (`hw/xwayland`, `Xi`, `dix`, `mi`, `xfixes`, `Xext/security.c`), MIT: read to understand how the mouse gets
  into a program.
- Mesa (`src/egl`, `src/loader`), MIT, NVIDIA's `egl-wayland` (MIT) and `egl-wayland2` (Apache-2.0): read to understand which graphics card a
  program gets when it names one.
- gamescope (BSD-2-Clause), Magpie (GPL-3.0), KWin (GPL-2.0-or-later).

## Not allowed

Ani4Kv2 (no commercial use), Mirai models (no licence), lsfg-vk (no changed versions), anything without a licence file.

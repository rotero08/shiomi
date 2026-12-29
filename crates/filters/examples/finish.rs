//! Compiles shaders with Windows' own compiler, so that nobody has to wait for that later. On a Windows, not in Wine: its
//! own compiler makes ArtCNN wrong.
//!
//! `finish crates/filters/finished/windows.bin`: all of the filters, in one file. Needed after every change of a shader, the
//! test `none_is_missing` says so.
//!
//! `finish shaders.hlsl FOLDER`: those of GPUI, the library for the windows of the app. It wants them in files with these
//! names when the app is not built on a Windows (`GPUI_SHADERS_DIR`). Needed after every new version of GPUI.
#[cfg(windows)]
mod windows_only {
    use std::{
        collections::BTreeMap,
        fs,
        path::Path,
        sync::{
            Mutex,
            atomic::{AtomicUsize, Ordering},
        },
        thread,
        time::Instant,
    };

    use anyhow::{Context, Result, bail};
    use windows::{
        Win32::Graphics::Direct3D::{Fxc::*, ID3DBlob},
        core::PCSTR,
    };

    fn bytes(blob: &ID3DBlob) -> Vec<u8> {
        // SAFETY: the two answers belong together.
        unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()) }.to_vec()
    }

    /// Without everything that nobody needs for drawing.
    fn strip(code: &[u8]) -> Result<Vec<u8>> {
        let useless = D3DCOMPILER_STRIP_REFLECTION_DATA.0
            | D3DCOMPILER_STRIP_DEBUG_INFO.0
            | D3DCOMPILER_STRIP_TEST_BLOBS.0
            | D3DCOMPILER_STRIP_PRIVATE_DATA.0;
        Ok(bytes(&unsafe { D3DStripShader(code.as_ptr().cast(), code.len(), useless as u32) }?))
    }

    pub fn filters(file: &str) -> Result<()> {
        let (all, begun) = (shiocore_filters::shaders()?, Instant::now());
        let (next, ready) = (AtomicUsize::new(0), Mutex::new(BTreeMap::new()));
        let work = || -> Result<()> {
            while let Some((name, shader)) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                let since = Instant::now();
                let code = shiocore_filters::compile(shader).and_then(|code| strip(&code)).context(name.clone())?;
                println!("{name}: {} letters, {} bytes, {:.1?}", shader.text.len(), code.len(), since.elapsed());
                ready.lock().unwrap().insert(name, shiocore_filters::entry(&shader.text, &code));
            }
            Ok(())
        };
        thread::scope(|scope| {
            let threads: Vec<_> =
                (0..thread::available_parallelism().map_or(1, |n| n.get())).map(|_| scope.spawn(work)).collect();
            threads.into_iter().try_for_each(|thread| thread.join().expect("a thread broke"))
        })?;
        // By their names, so that the same shaders always make the same file.
        let ready: Vec<u8> = ready.into_inner().expect("a thread broke").into_values().flatten().collect();
        fs::write(file, &ready).with_context(|| file.to_string())?;
        println!("{} shaders, {} bytes, {:.1?}", all.len(), ready.len(), begun.elapsed());
        Ok(())
    }

    /// As in the `build.rs` of `gpui_renderer_d3d11`.
    const MODULES: [&str; 8] = [
        "quad",
        "opaque_quad",
        "shadow",
        "path_tile",
        "underline",
        "monochrome_sprite",
        "subpixel_sprite",
        "polychrome_sprite",
    ];

    pub fn gpui(text: &str, folder: &str) -> Result<()> {
        let text = fs::read(text).with_context(|| text.to_string())?;
        fs::create_dir_all(folder)?;
        for (stage, kind) in [("vertex", "vs"), ("fragment", "ps")] {
            for module in MODULES {
                let (entry, profile) = (format!("{module}_{stage}\0"), format!("{kind}_4_1\0"));
                let (mut code, mut fault) = (None, None);
                let done = unsafe {
                    D3DCompile(
                        text.as_ptr().cast(),
                        text.len(),
                        None,
                        None,
                        None,
                        PCSTR(entry.as_ptr()),
                        PCSTR(profile.as_ptr()),
                        D3DCOMPILE_OPTIMIZATION_LEVEL3,
                        0,
                        &mut code,
                        Some(&mut fault),
                    )
                };
                let Some(code) = code.filter(|_| done.is_ok()) else {
                    let said = fault.as_ref().map(bytes).unwrap_or_default();
                    bail!("{module}: {}", String::from_utf8_lossy(&said));
                };
                let (name, code) = (format!("{module}_{kind}.cso"), bytes(&code));
                println!("{name}: {} bytes", code.len());
                fs::write(Path::new(folder).join(name), code)?;
            }
        }
        Ok(())
    }
}

#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    match &words[..] {
        [text, folder] => windows_only::gpui(text, folder),
        [file] => windows_only::filters(file),
        _ => anyhow::bail!("which file?"),
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("This needs the compiler of Windows.");
}

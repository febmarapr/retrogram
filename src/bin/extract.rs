//! Extracts everything the app needs from the unpacked Instagram APKs in `ref/`:
//!
//! - `assets/filters/**`: filter textures from the 7.1.0 APK, with ETC1 `.pkm` files decoded to `.png`
//! - `extracted/shaders/**`: the decrypted GLSL source of every filter and tool, for reference
//!
//! Usage: `cargo run --release --bin extract [-- <ref dir>]`

use anyhow::{Context, Result, bail};
use retrogram::extract::{etc1, scrambler};
use std::fs;
use std::path::{Path, PathBuf};

const APK_PREFIX: &str = "com.instagram.android-7.1.0";

fn main() -> Result<()> {
    let ref_dir = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "ref".into()));
    let apk = find_apk(&ref_dir)?;
    println!("Using {}", apk.display());

    let out_textures = PathBuf::from("assets/filters");
    let (copied, decoded) = extract_textures(&apk.join("assets/filters"), &out_textures)?;
    println!(
        "Textures: {copied} copied, {decoded} decoded from ETC1 -> {}",
        out_textures.display()
    );

    let out_shaders = PathBuf::from("extracted/shaders");
    let n = extract_shaders(&apk.join("lib/armeabi-v7a/libscrambler.so"), &out_shaders)?;
    println!("Shaders: {n} decrypted -> {}", out_shaders.display());
    Ok(())
}

fn find_apk(ref_dir: &Path) -> Result<PathBuf> {
    for entry in fs::read_dir(ref_dir).with_context(|| format!("reading {}", ref_dir.display()))? {
        let path = entry?.path();
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with(APK_PREFIX))
        {
            return Ok(path);
        }
    }
    bail!("no {APK_PREFIX}* folder in {}", ref_dir.display())
}

fn extract_textures(src: &Path, dst: &Path) -> Result<(usize, usize)> {
    let (mut copied, mut decoded) = (0, 0);
    let mut stack = vec![src.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let rel = path.strip_prefix(src)?;
            let out = dst.join(rel);
            fs::create_dir_all(out.parent().unwrap())?;
            match path.extension().and_then(|e| e.to_str()) {
                Some("png") => {
                    fs::copy(&path, &out)?;
                    copied += 1;
                }
                Some("pkm") => {
                    let img = etc1::decode_pkm(&fs::read(&path)?)
                        .with_context(|| format!("decoding {}", path.display()))?;
                    img.save(out.with_extension("png"))?;
                    decoded += 1;
                }
                _ => {}
            }
        }
    }
    Ok((copied, decoded))
}

fn extract_shaders(lib_path: &Path, dst: &Path) -> Result<usize> {
    let lib = fs::read(lib_path).with_context(|| format!("reading {}", lib_path.display()))?;
    let table = scrambler::find_table(&lib).context("substitution table not found")?;
    let shaders = scrambler::decrypt_shaders(&lib, &table);
    let named = shaders.len() == scrambler::V7_SHADER_NAMES.len();
    if !named {
        eprintln!(
            "warning: found {} shaders, expected {}; writing them numbered instead of named",
            shaders.len(),
            scrambler::V7_SHADER_NAMES.len()
        );
    }
    for (i, src) in shaders.iter().enumerate() {
        let name = if named {
            scrambler::V7_SHADER_NAMES[i].to_string()
        } else {
            format!("{:02}", i + 1)
        };
        let out = dst.join(format!("{name}.glsl"));
        fs::create_dir_all(out.parent().unwrap())?;
        fs::write(&out, src.trim_end().to_string() + "\n")?;
    }
    Ok(shaders.len())
}

//! Loads the filter textures produced by `cargo run --bin extract`.

use crate::engine::lut::Lut;
use anyhow::{Context, Result, bail};
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub struct Assets {
    pub root: PathBuf,
    textures: HashMap<String, Lut>,
}

impl Assets {
    /// Looks for `assets/filters` in: `$RETROGRAM_ASSETS`, the working directory,
    /// next to the executable (and two levels up from `target/<profile>`), then the crate root.
    pub fn locate() -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(p) = std::env::var("RETROGRAM_ASSETS") {
            candidates.push(PathBuf::from(p));
        }
        candidates.push(PathBuf::from("assets/filters"));
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            candidates.push(dir.join("assets/filters"));
            candidates.push(dir.join("../../assets/filters"));
        }
        candidates.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/filters"));
        candidates.into_iter().find(|p| p.join("shared").is_dir())
    }

    pub fn load_default() -> Result<Self> {
        match Self::locate() {
            Some(root) => Self::load(&root),
            None => bail!(
                "filter textures not found (expected assets/filters). \
                 Run `cargo run --release --bin extract` first to pull them out of ref/."
            ),
        }
    }

    pub fn load(root: &Path) -> Result<Self> {
        let mut files = Vec::new();
        collect_pngs(root, root, &mut files)?;
        let textures = files
            .par_iter()
            .map(|(key, path)| {
                let img =
                    image::open(path).with_context(|| format!("loading {}", path.display()))?;
                Ok((key.clone(), Lut::from_image(&img)))
            })
            .collect::<Result<HashMap<_, _>>>()?;
        Ok(Assets {
            root: root.to_path_buf(),
            textures,
        })
    }

    /// Texture by path relative to `assets/filters`, e.g. `"amaro/map.png"`.
    pub fn get(&self, key: &str) -> Result<&Lut> {
        self.textures
            .get(key)
            .with_context(|| format!("missing texture assets/filters/{key}; re-run the extractor"))
    }

    pub fn has(&self, key: &str) -> bool {
        self.textures.contains_key(key)
    }
}

fn collect_pngs(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<()> {
    for entry in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
        let path = entry?.path();
        if path.is_dir() {
            // Video-only filters are extracted for reference but not used by the photo editor.
            if path.file_name().is_some_and(|n| n == "video") {
                continue;
            }
            collect_pngs(root, &path, out)?;
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"))
        {
            let rel = path
                .strip_prefix(root)?
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path));
        }
    }
    Ok(())
}

//! Decrypts the GLSL shaders stored in Instagram's native libraries.
//!
//! `Scrambler::getShader` keeps each shader as a NUL-terminated string encrypted with a
//! monoalphabetic substitution over 7-bit ASCII. The key is a 128-entry `u32` table stored
//! in the same library: `plain = table[cipher]` (entry 0 is unused).
//!
//! Only strings that look like GLSL are returned. The library also scrambles unrelated
//! strings (API credentials) with the same table; those are deliberately skipped.

/// Find the substitution table: 128 little-endian u32s, entries 1..=127 a permutation-ish set of values < 128.
pub fn find_table(lib: &[u8]) -> Option<[u8; 128]> {
    let mut i = 0;
    while i + 512 <= lib.len() {
        let mut seen = [false; 128];
        let mut table = [0u8; 128];
        let mut ok = true;
        for k in 0..128 {
            let v = u32::from_le_bytes(lib[i + 4 * k..i + 4 * k + 4].try_into().unwrap());
            if v >= 128 || (k > 0 && seen[v as usize]) {
                ok = false;
                break;
            }
            if k > 0 {
                seen[v as usize] = true;
            }
            table[k] = v as u8;
        }
        if ok {
            return Some(table);
        }
        i += 4;
    }
    None
}

/// Decrypt every NUL-terminated string in `lib` and keep the ones that are shader source,
/// in the order they appear in the binary.
pub fn decrypt_shaders(lib: &[u8], table: &[u8; 128]) -> Vec<String> {
    lib.split(|&b| b == 0)
        .filter(|chunk| chunk.len() >= 100 && chunk.iter().all(|&b| b < 128))
        .map(|chunk| {
            chunk
                .iter()
                .map(|&b| table[b as usize] as char)
                .collect::<String>()
        })
        .filter(|s| is_glsl(s))
        .collect()
}

fn is_glsl(s: &str) -> bool {
    (s.contains("void main") || s.contains("vec3 ") || s.contains("vec4 "))
        && s.chars()
            .all(|c| c.is_ascii_graphic() || c.is_ascii_whitespace())
}

/// Names of the 7.1.0 shaders. `initializeShaderMap` fills a `std::map`, and the encrypted blobs sit in
/// the binary in the same (alphabetical) order as the plaintext keys. Verified per shader by its
/// uniforms ↔ the filter's texture folder.
pub const V7_SHADER_NAMES: [&str; 60] = [
    // photo filters + shared libraries
    "Aden",
    "Amaro",
    "BlendOverlayShared",
    "Brannan",
    "ColorMapShared",
    "Crema",
    "Earlybird",
    "Hefe",
    "Hudson",
    "Inkwell",
    "Juno",
    "Lark",
    "LoFi",
    "LordKelvin",
    "Ludwig",
    "Mayfair",
    "Nashville",
    "Nineteen77",
    "Normal",
    "Perpetua",
    "Reyes",
    "Rise",
    "Sierra",
    "Slumber",
    "Sutro",
    "Toaster",
    "Valencia",
    "Walden",
    "Willow",
    "XPro2",
    // video filters
    "video/Ashby",
    "video/Brooklyn",
    "video/Charmes",
    "video/Clarendon",
    "video/Dogpatch",
    "video/Gingham",
    "video/Ginza",
    "video/Helena",
    "video/Maven",
    "video/Moon",
    "video/Nofilter",
    "video/Skyline",
    "video/Stinson",
    "video/Vesper",
    // tools
    "tools/BasicAdjust",
    "tools/BlurComposite",
    "tools/BlurDynamic",
    "tools/BlurDynamicFixedLoop",
    "tools/BlurredLumAdjust",
    "tools/GaussianBlur",
    "tools/GaussianBlurFixed",
    "tools/Identity",
    "tools/LanczosX",
    "tools/LanczosXFixed",
    "tools/LanczosY",
    "tools/LanczosYFixed",
    "tools/Laplacian",
    "tools/StarLight",
    // pass-through fragment shaders (camera OES texture, cropped/rotated copy)
    "misc/OESIdentity",
    "misc/TransformIdentity",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_synthetic_library() {
        // Build a table that maps cipher -> plain by reversing the 7-bit range.
        let mut table = [0u8; 128];
        for (k, t) in table.iter_mut().enumerate().skip(1) {
            *t = (128 - k) as u8;
        }
        let mut lib = vec![0xFFu8; 64];
        for v in table {
            lib.extend_from_slice(&(v as u32).to_le_bytes());
        }
        let plain = "precision highp float;\nvoid main() {\n    gl_FragColor = vec4(1.0, 0.5, 0.25, 1.0); // padding padding padding\n}\n";
        lib.push(0);
        for b in plain.bytes() {
            lib.push(128 - b); // inverse of table
        }
        lib.push(0);

        let found = find_table(&lib).expect("table");
        assert_eq!(found, table);
        let shaders = decrypt_shaders(&lib, &found);
        assert_eq!(shaders, vec![plain.to_string()]);
    }
}

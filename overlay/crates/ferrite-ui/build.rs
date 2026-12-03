use std::{env, fs, path::PathBuf};
mod bootpack;

fn main() {
    for key in ["RT950_BOOT_IMAGE", "RT950_CALLSIGN", "RT950_PALETTE"] {
        println!("cargo:rerun-if-env-changed={key}");
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=bootpack.rs");
    println!("cargo:rustc-check-cfg=cfg(rt950_boot_image)");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let call = env::var("RT950_CALLSIGN").unwrap_or_default().to_ascii_uppercase();
    assert!(call.len() <= 10 && call.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'/' | b'-')),
            "RT950_CALLSIGN must fit the 10-character radio setting (letters, digits, slash and hyphen)");
    let palette = env::var("RT950_PALETTE").unwrap_or_default();
    assert!(matches!(palette.as_str(), "" | "community" | "hacker"), "RT950_PALETTE must be community or hacker");
    let code = format!("pub const SEED_CALLSIGN: &[u8] = b{call:?};\npub const HACKER_PALETTE: bool = {};\n", palette == "hacker");
    fs::write(out.join("operator.rs"), code).unwrap();
    if let Some(file) = env::var_os("RT950_BOOT_IMAGE").filter(|s| !s.is_empty()) {
        let path = PathBuf::from(file);
        assert!(path.is_absolute(), "RT950_BOOT_IMAGE must be an absolute path to the operator .idx");
        println!("cargo:rerun-if-changed={}", path.display());
        let bytes = fs::read(path).expect("reading RT950_BOOT_IMAGE");
        assert!(valid_image(&bytes), "invalid RT950_BOOT_IMAGE: expected 240x320 indexed RLE with bottom 26 rows in palette colour zero");
        fs::write(out.join("operator.idx"), bootpack::pack(&bytes)).unwrap();
        println!("cargo:rustc-cfg=rt950_boot_image");
    }
}

fn valid_image(data: &[u8]) -> bool {
    const PIXELS: usize = 240 * 320;
    let Some(runs) = data.get(32..) else { return false };
    let mut run = runs.iter();
    let mut pixels = 0;
    while let Some(&header) = run.next() {
        let length = if header >= 16 {
            usize::from(header >> 4)
        } else if let Some(&extra) = run.next() {
            16 + usize::from(extra)
        } else {
            return false;
        };
        pixels += length;
        if pixels > PIXELS || (pixels > 240 * 294 && header & 15 != 0) {
            return false;
        }
    }
    pixels == PIXELS
}

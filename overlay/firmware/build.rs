use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=UMVOICE_MATH_DIR");
    if env::var_os("CARGO_FEATURE_C4FM_SPEECH").is_some() {
        let math = env::var_os("UMVOICE_MATH_DIR").expect("C4FM speech needs the ARM hard-float newlib library directory");
        println!("cargo:rustc-link-search=native={}", PathBuf::from(math).display());
        // umvoice's libm wrappers use newlib's errno state. No allocator or I/O
        // is called by the bounded codec subset; inspect the final link closure.
        println!("cargo:rustc-link-lib=static=c_nano");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for f in ["memory.x", "device.x"] {
        fs::copy(f, out.join(f)).unwrap();
        println!("cargo:rerun-if-changed={f}");
    }
    println!("cargo:rustc-link-search={}", out.display());
}

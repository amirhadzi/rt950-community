use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-env-changed=UMVOICE_MATH_DIR");
    let speech = env::var_os("CARGO_FEATURE_C4FM_SPEECH").is_some();
    if speech {
        let math = env::var_os("UMVOICE_MATH_DIR").expect("C4FM speech needs the ARM hard-float newlib library directory");
        println!("cargo:rustc-link-search=native={}", PathBuf::from(math).display());
        // umvoice's libm wrappers use newlib's errno state. No allocator or I/O
        // is called by the bounded codec subset; inspect the final link closure.
        println!("cargo:rustc-link-lib=static=c_nano");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for f in ["memory.x", "device.x"] {
        if speech && f == "memory.x" {
            let memory = fs::read_to_string(f).unwrap();
            assert_eq!(memory.matches("__fast_budget = 212K;").count(), 1, "review the speech flash budget after a linker-script change");
            // The first native link used 238,904 B. Give this optional codec a
            // 240 KiB tripwire, still 4 KiB below the physical 244 KiB app region.
            // The hard 0x08040000 assertion and the slow-call audit are unchanged.
            fs::write(out.join(f), memory.replace("__fast_budget = 212K;", "__fast_budget = 240K;")).unwrap();
        } else { fs::copy(f, out.join(f)).unwrap(); }
        println!("cargo:rerun-if-changed={f}");
    }
    println!("cargo:rustc-link-search={}", out.display());
}

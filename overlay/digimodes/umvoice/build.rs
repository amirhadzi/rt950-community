use std::{env, ffi::OsString, path::PathBuf, process::Command};

fn run(command: &mut Command) {
    let status = command
        .status()
        .expect("could not start umvoice C build tool");
    assert!(status.success(), "umvoice C build tool failed: {command:?}");
}

fn main() {
    for name in [
        "UMVOICE_CC",
        "UMVOICE_AR",
        "UMVOICE_C_INCLUDE_DIR",
        "UMVOICE_MATH_DIR",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    println!("cargo:rerun-if-changed=vendor/mbelib");
    if env::var_os("CARGO_FEATURE_CODEC").is_none() {
        return;
    }
    let target = env::var("TARGET").unwrap();
    let native = target == "thumbv7em-none-eabihf";
    assert!(
        native || target == env::var("HOST").unwrap(),
        "unsupported umvoice cross target: {target}"
    );
    let cc = env::var_os("UMVOICE_CC")
        .unwrap_or_else(|| OsString::from(if native { "arm-none-eabi-gcc" } else { "cc" }));
    let ar = env::var_os("UMVOICE_AR")
        .unwrap_or_else(|| OsString::from(if native { "arm-none-eabi-ar" } else { "ar" }));
    let source = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("vendor/mbelib");
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut objects = Vec::new();
    for file in ["ambe2450", "synthesis", "bridge"] {
        let object = output.join(format!("{file}.o"));
        let mut command = Command::new(&cc);
        // The per-sample oscillator loops need inlining and loop optimization
        // on Cortex-M4F. Keep the parameter decoder and bridge size-optimized.
        // Host tests use the same policy; neither path enables fast-math.
        command.arg(if file == "synthesis" { "-O3" } else { "-Os" });
        command.args([
            "-std=c11",
            "-ffunction-sections",
            "-fdata-sections",
            "-fno-common",
            "-fno-math-errno",
            "-fstack-usage",
            "-fno-strict-aliasing",
        ]);
        if native {
            command.args([
                "-mcpu=cortex-m4",
                "-mthumb",
                "-mfpu=fpv4-sp-d16",
                "-mfloat-abi=hard",
            ]);
        } else {
            command.arg("-fPIC");
        }
        command.arg("-I").arg(&source);
        if let Some(include) = env::var_os("UMVOICE_C_INCLUDE_DIR") {
            command.arg("-I").arg(include);
        }
        run(command
            .arg("-c")
            .arg(source.join(format!("{file}.c")))
            .arg("-o")
            .arg(&object));
        objects.push(object);
    }
    let archive = output.join("libumvoice_codec.a");
    run(Command::new(ar).arg("crs").arg(&archive).args(&objects));
    println!("cargo:rustc-link-search=native={}", output.display());
    println!("cargo:rustc-link-lib=static=umvoice_codec");
    if native {
        if let Some(math) = env::var_os("UMVOICE_MATH_DIR") {
            println!(
                "cargo:rustc-link-search=native={}",
                PathBuf::from(math).display()
            );
            println!("cargo:rustc-link-lib=static=m");
        }
    } else {
        println!("cargo:rustc-link-lib=m");
    }
}

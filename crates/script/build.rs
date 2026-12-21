use std::{env, fs};

fn main() {
    let is = |name: &str, wanted: &str| env::var(name).as_deref() == Ok(wanted);
    if is("CARGO_CFG_TARGET_OS", "windows")
        && is("CARGO_CFG_TARGET_ENV", "gnu")
        && env::var("CARGO_FEATURE_PYTHON").is_ok()
    {
        let folder = env::var("OUT_DIR").expect("cargo sets it");
        fs::write(format!("{folder}/libffi.a"), b"!<arch>\n").expect("the folder is writable");
        println!("cargo:rustc-link-search=native={folder}");
    }
    println!("cargo:rerun-if-changed=build.rs");
}

//! Marks the program as made for a newer Windows. Without that, its windows get the
//! edges of an older one. With more than 6.2, Windows doesn't start what the GNU
//! linker makes.

fn main() {
    let gnu = std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "gnu");
    println!("cargo:rerun-if-changed=build.rs");
    println!(
        "cargo:rustc-link-arg-bin=voidtile={}",
        if gnu { "-Wl,--major-subsystem-version=6,--minor-subsystem-version=2" } else { "/SUBSYSTEM:WINDOWS,6.2" }
    );
}

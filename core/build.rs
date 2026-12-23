//! Nothing by default. The feature `silero` compiles the shim of `speech::silero::nets` and links PyTorch Lite into the
//! package's own programs (tests and examples).

#[cfg(feature = "silero")]
mod link_torch;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    #[cfg(feature = "silero")]
    silero();
}

#[cfg(feature = "silero")]
fn silero() {
    let shim = "src/speech/silero/nets.cpp";
    println!("cargo::rerun-if-changed={shim}");
    let torch = link_torch::link();
    let out = std::env::var("OUT_DIR").unwrap();
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .file(shim)
        // The system's headers for the compiler: their warnings are not ours.
        .flag("-isystem")
        .flag(format!("{torch}/include"))
        .cargo_metadata(false)
        .compile("silero_nets");
    // Inside the static library too, for the macOS shell: macos/build.sh adds only PyTorch.
    println!("cargo::rustc-link-search=native={out}");
    println!("cargo::rustc-link-lib=static=silero_nets");
}

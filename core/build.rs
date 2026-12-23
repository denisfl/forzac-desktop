//! Nothing by default. The feature `silero` compiles the shim of `speech::silero::nets` and links PyTorch Lite into the
//! package's own programs (tests and examples).

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    #[cfg(feature = "silero")]
    silero();
}

#[cfg(feature = "silero")]
fn silero() {
    let shim = "src/speech/silero/nets.cpp";
    println!("cargo::rerun-if-changed={shim}");
    println!("cargo::rerun-if-env-changed=PYTORCH_LITE");
    let torch = std::env::var("PYTORCH_LITE").expect("PYTORCH_LITE=$(scripts/pytorch-macos.sh) is needed by the feature silero");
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
    // PyTorch's operators register themselves in static constructors, so its library is loaded whole.
    let mut args = vec![format!("-Wl,-force_load,{torch}/lib/libtorch_cpu.a"), format!("-L{torch}/lib")];
    args.extend(
        ["c10", "XNNPACK", "pytorch_qnnpack", "eigen_blas", "cpuinfo", "clog", "pthreadpool", "fmt", "c++"].map(|l| format!("-l{l}")),
    );
    args.extend(["-framework".into(), "Accelerate".into()]);
    for arg in args {
        println!("cargo::rustc-link-arg={arg}");
    }
}

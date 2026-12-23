//! For the build scripts of the core and the GTK shell: links PyTorch Lite (`PYTORCH_LITE`, the folder that
//! scripts/pytorch-macos.sh and scripts/pytorch-linux.sh print) into the package's own programs.

/// Returns the folder.
pub fn link() -> String {
    println!("cargo::rerun-if-env-changed=PYTORCH_LITE");
    let torch = std::env::var("PYTORCH_LITE").expect("the feature silero needs PYTORCH_LITE, see scripts/pytorch-*.sh");
    let macos = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "macos");
    let mut args = vec![format!("-L{torch}/lib")];
    // PyTorch's operators register themselves in static constructors, so its library is loaded whole.
    if macos {
        args.push(format!("-Wl,-force_load,{torch}/lib/libtorch_cpu.a"));
    } else {
        args.extend(["-Wl,--whole-archive", "-ltorch_cpu", "-Wl,--no-whole-archive"].map(String::from));
    }
    args.extend(["c10", "XNNPACK", "pytorch_qnnpack", "eigen_blas", "cpuinfo", "clog", "pthreadpool", "fmt"].map(|l| format!("-l{l}")));
    // rustc names the compiler's own libraries before these arguments: again for what PyTorch needs of them.
    let system: &[&str] = if macos { &["-lc++", "-framework", "Accelerate"] } else { &["-lstdc++", "-lm", "-lgcc", "-lc"] };
    args.extend(system.iter().map(|l| l.to_string()));
    for arg in args {
        println!("cargo::rustc-link-arg={arg}");
    }
    torch
}

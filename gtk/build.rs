//! Under the feature `silero`, links PyTorch Lite into the program: core/build.rs links it only into the core's own.

#[cfg(feature = "silero")]
#[path = "../core/link_torch.rs"]
mod link_torch;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    #[cfg(feature = "silero")]
    link_torch::link();
}

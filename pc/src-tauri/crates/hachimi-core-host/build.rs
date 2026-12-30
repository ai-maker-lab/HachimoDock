fn main() {
    // The photo picker lives in the shared Rust library. Cargo's rustc-link-arg
    // for a weak framework applies only to the package's own final binaries.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,UniformTypeIdentifiers");
    }
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("TARGET").as_deref() == Ok("wasm32-unknown-unknown") {
        // Debug evaluation keeps several panel snapshots on the stack and
        // exceeds the default 1 MiB stack when resolving real 3.3 combos.
        const WASM_STACK_BYTES: usize = 8 * 1024 * 1024;
        println!("cargo::rustc-link-arg-cdylib=-zstack-size={WASM_STACK_BYTES}");
    }
}

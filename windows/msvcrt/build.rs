fn main() {
    println!("cargo:rustc-link-arg-cdylib=/NOENTRY");
    println!("cargo:rustc-link-arg-cdylib=/EXPORT:__C_specific_handler=ntdll.__C_specific_handler");
}

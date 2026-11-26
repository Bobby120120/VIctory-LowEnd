fn main() {
    // An exe exports nothing by default; d3d12.dll looks these two up in the
    // process's exe to pick the Agility SDK runtime (see main.rs).
    println!("cargo:rustc-link-arg-bins=/EXPORT:D3D12SDKVersion,DATA");
    println!("cargo:rustc-link-arg-bins=/EXPORT:D3D12SDKPath,DATA");
}

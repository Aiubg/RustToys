fn main() {
    const ICON: &str = "../ui/assets/app.ico";
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-changed=Cargo.toml");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon(ICON)
            .set("CompanyName", "RustToys Contributors")
            .set("FileDescription", "RustToys")
            .set("ProductName", "RustToys")
            .set("OriginalFilename", "RustToys.exe")
            .compile()
            .expect("failed to embed RustToys Windows resources");
    }
}

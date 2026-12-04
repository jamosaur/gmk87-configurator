//! On Windows, puts the app's icon into the program file. Nothing to do elsewhere.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=packaging/windows/icon.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("packaging/windows/icon.ico");
        resource.set("ProductName", "GMK87 configurator");
        resource.set("FileDescription", "GMK87 configurator");
        if let Err(why) = resource.compile() {
            // A build without the icon still works; say why it is missing.
            println!("cargo:warning=the icon was not embedded: {why}");
        }
    }
}

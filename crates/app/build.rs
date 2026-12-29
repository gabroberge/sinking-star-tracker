//! Embeds the application icon as a Windows resource, so the executable shows it in the shell.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon/icon.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icon/icon.ico");
        res.set("ProductName", "Sinking Star Tracker");
        res.set("FileDescription", "Sinking Star Tracker");
        if let Err(error) = res.compile() {
            println!("cargo:warning=icon resource not embedded: {error}");
        }
    }
}

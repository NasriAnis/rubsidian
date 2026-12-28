//! Puts the icon into the Windows program. Other systems take it from files beside the app.
fn main() {
    println!("cargo::rerun-if-changed=assets/logo/rubsidian.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/logo/rubsidian.ico");
        resource.compile().expect("the icon can be embedded");
    }
}

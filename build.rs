fn main() {
    println!("cargo:rerun-if-changed=assets/meccha-kami.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("assets/meccha-kami.ico")
            .set("OriginalFilename", "meccha-kami.exe")
            .set("ProductName", "meccha kami")
            .compile()
            .expect("could not compile the Windows application icon");
    }
}

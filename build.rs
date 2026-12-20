fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    tauri_winres::WindowsResource::new()
        .set_icon("assets/app.ico")
        .set("ProductName", "GlassClip")
        .set("OriginalFilename", "GlassClip.exe")
        .set("InternalName", "GlassClip")
        .set("FileDescription", "GlassClip")
        .compile()
        .expect("Windows resources");
}

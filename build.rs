fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    tauri_winres::WindowsResource::new()
        .set_icon("assets/app.ico")
        .set("ProductName", "ClipNest")
        .set("FileDescription", "拾贴 · ClipNest")
        .compile()
        .expect("Windows resources");
}

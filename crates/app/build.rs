fn main() {
    slint_build::compile("ui/main.slint").expect("slint compile");
    // Executable icon
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        // The name shown in Task Manager and in the startup apps list (the default is the crate description, which is long).
        let name = std::env::var("APP_NAME").expect("APP_NAME from .cargo/config.toml");
        res.set("ProductName", &name).set("FileDescription", &name).set("OriginalFilename", &format!("{}.exe", name.to_lowercase()));
        // The installer reads the data folder name from here (installer/setup.iss).
        res.set("LegalCopyright", "Copyright (c) 2026 egowa. MIT License.");
        res.set("InternalName", &std::env::var("APP_ID").expect("APP_ID from .cargo/config.toml"));
        res.compile().expect("icon resource");
    }
}

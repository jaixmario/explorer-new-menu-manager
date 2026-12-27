fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/app.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/app.ico");
        res.set("ProductName", "Explorer New Menu Manager");
        res.set(
            "FileDescription",
            "Manage file types in Windows File Explorer's right-click -> New context menu",
        );
        res.set("LegalCopyright", "MIT License");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Failed to embed Windows resources/icon: {e}");
        }
    }
}

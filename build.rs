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

        // When building the standalone Setup installer, deflate-compress the release exe
        // so the installer download is dramatically smaller.
        if std::env::var_os("CARGO_FEATURE_INSTALLER").is_some() {
            let exe_path = std::path::Path::new("target/release/ExplorerNewMenuManager.exe");
            let out_path = std::path::Path::new("target/release/payload.deflate");
            println!("cargo:rerun-if-changed={}", exe_path.display());
            if let Ok(raw) = std::fs::read(exe_path) {
                let compressed = miniz_oxide::deflate::compress_to_vec(&raw, 9);
                let _ = std::fs::write(out_path, compressed);
            } else {
                panic!(
                    "target/release/ExplorerNewMenuManager.exe not found. Run `cargo build --release --bin ExplorerNewMenuManager` first."
                );
            }
        }
    }
}

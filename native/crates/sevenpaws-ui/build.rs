fn main() {
    println!("cargo:rerun-if-changed=../../../src-tauri/icons/icon.ico");

    #[cfg(windows)]
    {
        let mut resources = tauri_winres::WindowsResource::new();
        resources.set_icon("../../../src-tauri/icons/icon.ico");
        resources.set("ProductName", "7paws");
        resources.set("FileDescription", "7paws settings");
        resources
            .compile()
            .expect("failed to embed the Windows application icon");
    }
}

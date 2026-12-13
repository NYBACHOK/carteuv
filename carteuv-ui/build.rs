//! Embed the application icon and version metadata in Windows executables.

fn main() {
    println!("cargo:rerun-if-changed=assets/icons/icon.ico");

    #[cfg(target_os = "windows")]
    {
        let mut resources = winresource::WindowsResource::new();
        resources.set_icon("assets/icons/icon.ico");
        resources.set("ProductName", "CarteUV");
        resources.set("FileDescription", "CarteUV — MAVLink GCS");
        resources.set("LegalCopyright", "MIT");

        if let Err(error) = resources.compile() {
            panic!("failed to compile Windows resources: {error}");
        }
    }
}

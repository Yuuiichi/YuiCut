fn main() {
    #[cfg(target_os = "windows")]
    {
        use std::path::PathBuf;
        let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
        let icon_path = manifest_dir.join("../../assets/app_icon.ico");
        println!("cargo:rerun-if-changed={}", icon_path.display());

        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id(icon_path.to_str().expect("valid icon path"), "1");
        res.set("ProductName", "YuiCut");
        res.set("FileDescription", "YuiCut — Video Editor");
        res.compile_for("YuiCut")
            .expect("Failed to compile Windows icon resource for YuiCut");
    }
}

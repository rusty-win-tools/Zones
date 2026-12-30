#[path = "ui\\src\\mark.rs"]
mod mark;

fn main() {
    println!("cargo:rerun-if-changed=ui\\src\\mark.rs");
    println!("cargo:rerun-if-changed=build.rs");
    let mut name = env!("CARGO_PKG_NAME").to_owned();
    name[..1].make_ascii_uppercase();
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("app.ico");
    let mut icon = vec![0, 0, 1, 0, 1, 0, 64, 64, 0, 0, 1, 0, 32, 0];
    for word in [
        40u32 + 16384 + 512,
        22,
        40,
        64,
        128,
        0x200001,
        0,
        16384,
        0,
        0,
        0,
        0,
    ] {
        icon.extend(word.to_le_bytes());
    }
    let data = mark::pixels(&name);
    for row in data.as_chunks::<256>().0.iter().rev() {
        for p in row.as_chunks::<4>().0 {
            icon.extend([p[2], p[1], p[0], p[3]]);
        }
    }
    icon.resize(icon.len() + 512, 0);
    std::fs::write(&path, icon).unwrap();
    println!("cargo:rerun-if-env-changed=WINDOWS_RELEASE_VERSION");
    let mut resource = winresource::WindowsResource::new();
    if let Ok(version) = std::env::var("WINDOWS_RELEASE_VERSION") {
        let parts: Vec<u16> = version.split('.').map(|s| s.parse().unwrap()).collect();
        assert_eq!(parts.len(), 3, "Expected major.minor.patch");
        let number = parts
            .into_iter()
            .fold(0u64, |n, v| (n << 16) | u64::from(v))
            << 16;
        resource
            .set("FileVersion", &version)
            .set("ProductVersion", &version)
            .set_version_info(winresource::VersionInfo::FILEVERSION, number)
            .set_version_info(winresource::VersionInfo::PRODUCTVERSION, number);
    }
    resource
        .set_icon(path.to_str().unwrap())
        .set("ProductName", &name)
        .set("FileDescription", &name)
        .set("OriginalFilename", &format!("{name}.exe"))
        .compile()
        .expect("Install the Windows SDK resource compiler");
}

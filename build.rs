fn main() {
    println!("cargo:rerun-if-env-changed=ATLAS_BUILD_COMMIT");
    let rich_assets = std::path::Path::new("assets/rich-report");
    println!("cargo:rerun-if-changed={}", rich_assets.display());
    let mut assets = vec![];
    collect_assets(rich_assets, rich_assets, &mut assets);
    for (route, file) in [
        ("atlas-font.otf", "assets/fonts/Pretendard-Regular.otf"),
        (
            "atlas-font-semibold.otf",
            "assets/fonts/Pretendard-SemiBold.otf",
        ),
    ] {
        println!("cargo:rerun-if-changed={file}");
        let path = std::path::Path::new(file)
            .canonicalize()
            .expect("read report font");
        assets.push(format!("({route:?}, include_bytes!({path:?}) as &[u8])"));
    }
    assets.sort_unstable();
    let code = assets.join(",\n");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    std::fs::write(out.join("rich_assets.rs"), format!("&[{code}]"))
        .expect("write embedded report asset index");
    println!("cargo:rerun-if-env-changed=WINDRES");
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/atlas.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"))
            .join("atlas-resource.o");
        let status = std::process::Command::new(
            std::env::var_os("WINDRES").unwrap_or_else(|| "windres".into()),
        )
        .args(["-i", "assets/app.rc", "-O", "coff", "-o"])
        .arg(&out)
        .status()
        .expect("windres must be on PATH");
        assert!(status.success(), "Windows resource compilation failed");
        println!("cargo:rustc-link-arg-bin=InvestmentAtlas={}", out.display());
    } else {
        // MSVC resource compiler is provided by Windows SDK in the developer shell.
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"))
            .join("atlas.res");
        let status = std::process::Command::new("rc.exe")
            .arg("/nologo")
            .arg(format!("/fo{}", out.display()))
            .arg("assets/app.rc")
            .status()
            .expect("Windows SDK rc.exe required");
        assert!(status.success(), "Windows resource compilation failed");
        println!("cargo:rustc-link-arg-bin=InvestmentAtlas={}", out.display());
    }
}

fn collect_assets(root: &std::path::Path, dir: &std::path::Path, assets: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).expect("read report assets") {
        let path = entry.expect("report asset").path();
        if path.is_dir() {
            collect_assets(root, &path, assets);
        } else {
            let relative = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let absolute = path.canonicalize().unwrap();
            assets.push(format!(
                "({relative:?}, include_bytes!({absolute:?}) as &[u8])"
            ));
        }
    }
}

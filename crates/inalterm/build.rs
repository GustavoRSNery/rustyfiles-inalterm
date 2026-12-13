//! The icon and version resource (`inalterm.rc`), on Windows. The .rc says 0.1.0 as a placeholder: the crate's version
//! is written into a copy in OUT_DIR (with the icon next to it, so the relative path in the .rc still works).

fn main() {
    println!("cargo:rerun-if-changed=inalterm.rc");
    println!("cargo:rerun-if-changed=assets/inalterm.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let ver = std::env::var("CARGO_PKG_VERSION").unwrap();
    let nums: Vec<u32> = ver.split(['.', '-', '+']).take(3).map(|p| p.parse().unwrap_or(0)).collect();
    let commas = format!("{},{},{},0", nums.first().unwrap_or(&0), nums.get(1).unwrap_or(&0), nums.get(2).unwrap_or(&0));
    let assets = out.join("assets");
    let _ = std::fs::create_dir_all(&assets);
    std::fs::copy(dir.join("assets/inalterm.ico"), assets.join("inalterm.ico")).expect("copy the icon");
    let text = std::fs::read_to_string(dir.join("inalterm.rc"))
        .expect("read inalterm.rc")
        .replace("0,1,0,0", &commas)
        .replace("\"0.1.0\"", &format!("\"{ver}\""));
    let copy = out.join("inalterm.rc");
    std::fs::write(&copy, text).expect("write inalterm.rc");
    embed_resource::compile(&copy, embed_resource::NONE).manifest_optional().expect("embed the resources");
}

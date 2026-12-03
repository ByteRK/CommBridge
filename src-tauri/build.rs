fn main() {
    // 图标变更时必须重跑本脚本，否则 cargo 会复用缓存的 Windows 资源，
    // 导致重新构建后 exe / 任务栏图标仍是旧的。
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-changed=icons/32x32.png");
    println!("cargo:rerun-if-changed=icons/64x64.png");
    println!("cargo:rerun-if-changed=icons/128x128.png");
    println!("cargo:rerun-if-changed=icons/128x128@2x.png");
    tauri_build::build()
}

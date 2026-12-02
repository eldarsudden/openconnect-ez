use std::{env, fs, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=assets/AppIcon.ico");
    println!("cargo:rerun-if-env-changed=WINDRES");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var("PROFILE").as_deref() != Ok("release")
    {
        return;
    }
    let target = env::var("TARGET").expect("Cargo target");
    assert!(
        target.ends_with("-gnu"),
        "Windows releases are packaged using the MinGW toolchain"
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo manifest directory"));
    let icon = root
        .join("assets/AppIcon.ico")
        .to_string_lossy()
        .replace('\\', "/");
    let version = env::var("CARGO_PKG_VERSION").expect("Package version");
    let numbers = version.replace('.', ",") + ",0";
    let resource = format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904b0"
  BEGIN
   VALUE "ProductName", "OpenConnect EZ\0"
   VALUE "FileDescription", "OpenConnect EZ\0"
   VALUE "FileVersion", "{version}\0"
   VALUE "ProductVersion", "{version}\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x409, 1200
 END
END
"#
    );
    let rc = out.join("app.rc");
    let object = out.join("app-resource.o");
    fs::write(&rc, resource).expect("Write Windows resource");
    let compiler = env::var_os("WINDRES").unwrap_or_else(|| "x86_64-w64-mingw32-windres".into());
    let status = Command::new(compiler)
        .arg(&rc)
        .arg("-O")
        .arg("coff")
        .arg("-o")
        .arg(&object)
        .status()
        .expect("Windows release requires MinGW windres");
    assert!(
        status.success(),
        "Cannot compile Windows icon/version resources"
    );
    println!("cargo:rustc-link-arg={}", object.display());
}

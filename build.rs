use std::{env, fs, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=assets/AppIcon.ico");
    println!("cargo:rerun-if-env-changed=WINDRES");
    if env::var_os("CARGO_FEATURE_LIBRARY_WORKER").is_some() {
        build_library_bridge();
    }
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

fn build_library_bridge() {
    const WORKER: &str = "openconnect-ez-library-worker";
    println!("cargo:rerun-if-changed=src/library_worker/bridge.c");
    for key in [
        "OC_EZ_OPENCONNECT_DIR",
        "OC_EZ_OPENSSL_DIR",
        "OC_EZ_NATIVE_DIR",
    ] {
        println!("cargo:rerun-if-env-changed={key}");
    }
    let variable_path = |key| {
        PathBuf::from(
            env::var_os(key).expect("Build the pinned native libraries with the packaging scripts"),
        )
    };
    let openconnect = variable_path("OC_EZ_OPENCONNECT_DIR");
    let openssl = variable_path("OC_EZ_OPENSSL_DIR");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    let target = env::var("CARGO_CFG_TARGET_OS").expect("Cargo target OS");
    let object = out.join("openconnect-bridge.o");
    let compiler = match target.as_str() {
        "macos" => "/usr/bin/clang",
        "windows" => "x86_64-w64-mingw32-gcc",
        _ => "cc",
    };
    let mut command = Command::new(compiler);
    if target == "macos" {
        command.arg("-mmacosx-version-min=12.0");
    }
    let status = command
        .args(["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror", "-I"])
        .arg(&openconnect)
        .args(["-c", "src/library_worker/bridge.c", "-o"])
        .arg(&object)
        .status()
        .expect("Launch the C bridge compiler");
    assert!(status.success(), "Cannot compile the OpenConnect bridge");
    let mut archives = vec![
        openconnect.join(".libs/libopenconnect.a"),
        openssl.join("libssl.a"),
        openssl.join("libcrypto.a"),
    ];
    let libraries: &[&str] = match target.as_str() {
        "macos" => &["xml2", "z", "iconv"],
        "windows" => {
            let native = variable_path("OC_EZ_NATIVE_DIR");
            archives.push(native.join("xml-install/lib/libxml2.a"));
            archives.push(native.join("zlib-install/lib/libzs.a"));
            // rustc lists its CRT libraries before these native archives.
            // MinGW also needs them after the objects that reference them.
            &[
                "ws2_32", "shlwapi", "secur32", "iphlpapi", "crypt32", "bcrypt", "gdi32",
                "advapi32", "shell32", "user32", "kernel32", "mingw32", "gcc", "gcc_eh",
                "moldname", "mingwex", "msvcrt",
            ]
        }
        "linux" => {
            let native = variable_path("OC_EZ_NATIVE_DIR");
            archives.push(native.join("xml-install/lib/libxml2.a"));
            archives.push(native.join("zlib-install/lib/libz.a"));
            &["m"]
        }
        _ => unreachable!("Unsupported library worker target: {target}"),
    };
    println!("cargo:rustc-link-arg-bin={WORKER}={}", object.display());
    if target == "windows" {
        println!("cargo:rustc-link-arg-bin={WORKER}=-Wl,--start-group");
    }
    for archive in archives {
        println!("cargo:rerun-if-changed={}", archive.display());
        println!("cargo:rustc-link-arg-bin={WORKER}={}", archive.display());
    }
    for library in libraries {
        println!("cargo:rustc-link-arg-bin={WORKER}=-l{library}");
    }
    if target == "windows" {
        println!("cargo:rustc-link-arg-bin={WORKER}=-Wl,--end-group");
    }
}

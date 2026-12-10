fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // Every guest exec() starts a new aurora.exe: load the GUI/GPU/network DLLs only when
    // first used, so short-lived programs (sh, nice, compilers) do not pay for them.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        for dll in ["opengl32", "gdi32", "user32", "comdlg32", "shell32", "ole32", "shlwapi", "crypt32", "secur32", "imm32", "dwmapi", "uxtheme"] {
            println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{dll}.dll");
        }
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
    }
}

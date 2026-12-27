// The icon, version and manifest of the Windows program.
use std::path::Path;

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let icon = root.join("assets").join("Notepad.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={}", icon.display());
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let version = env!("CARGO_PKG_VERSION");
    let mut parts: Vec<&str> = version.split('.').collect();
    parts.resize(4, "0");
    let numbers = parts.join(",");
    // Common controls 6: the look of the system's own dialogs.
    let manifest = r#"<assembly xmlns=""urn:schemas-microsoft-com:asm.v1"" manifestVersion=""1.0""><dependency><dependentAssembly><assemblyIdentity type=""win32"" name=""Microsoft.Windows.Common-Controls"" version=""6.0.0.0"" processorArchitecture=""*"" publicKeyToken=""6595b64144ccf1df"" language=""*""/></dependentAssembly></dependency><application xmlns=""urn:schemas-microsoft-com:asm.v3""><windowsSettings><dpiAwareness xmlns=""http://schemas.microsoft.com/SMI/2016/WindowsSettings"">PerMonitorV2</dpiAwareness><longPathAware xmlns=""http://schemas.microsoft.com/SMI/2016/WindowsSettings"">true</longPathAware></windowsSettings></application></assembly>"#;
    let rc = format!(
        "#pragma code_page(65001)\n1 ICON \"{}\"\n1 24 BEGIN \"{manifest}\" END\n1 VERSIONINFO\nFILEVERSION {numbers}\nPRODUCTVERSION {numbers}\nFILEOS 0x40004\nFILETYPE 0x1\nBEGIN\n BLOCK \"StringFileInfo\" BEGIN BLOCK \"040904B0\" BEGIN\n  VALUE \"CompanyName\", \"devDocs404\"\n  VALUE \"FileDescription\", \"Notepad\"\n  VALUE \"FileVersion\", \"{version}\"\n  VALUE \"InternalName\", \"notepad-next\"\n  VALUE \"LegalCopyright\", \"© 2026 devDocs404. MIT licensed.\"\n  VALUE \"OriginalFilename\", \"notepad-next.exe\"\n  VALUE \"ProductName\", \"Notepad\"\n  VALUE \"ProductVersion\", \"{version}\"\n END END\n BLOCK \"VarFileInfo\" BEGIN VALUE \"Translation\", 0x409, 1200 END\nEND\n",
        icon.display().to_string().replace('\\', "\\\\"),
    );
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("app.rc");
    std::fs::write(&out, rc).unwrap();
    embed_resource::compile_for(&out, ["notepad-next"], embed_resource::NONE).manifest_optional().unwrap();
}

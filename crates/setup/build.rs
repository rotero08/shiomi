include!("../../packaging/windows/about.rs");

/// The letters and buttons of today for our questions, sharp on every screen. And nobody is asked for an administrator:
/// some Windows do that on their own for a program that is called "setup".
const MANIFEST: &str = r#"1 24
BEGIN
"<assembly xmlns=""urn:schemas-microsoft-com:asm.v1"" manifestVersion=""1.0"">"
"<trustInfo xmlns=""urn:schemas-microsoft-com:asm.v3""><security><requestedPrivileges>"
"<requestedExecutionLevel level=""asInvoker"" uiAccess=""false""/>"
"</requestedPrivileges></security></trustInfo>"
"<dependency><dependentAssembly><assemblyIdentity type=""win32"" name=""Microsoft.Windows.Common-Controls"""
" version=""6.0.0.0"" processorArchitecture=""*"" publicKeyToken=""6595b64144ccf1df"" language=""*""/>"
"</dependentAssembly></dependency>"
"<application xmlns=""urn:schemas-microsoft-com:asm.v3""><windowsSettings>"
"<dpiAware xmlns=""http://schemas.microsoft.com/SMI/2005/WindowsSettings"">true</dpiAware>"
"</windowsSettings></application></assembly>"
END"#;

fn main() {
    println!("cargo:rerun-if-changed=../../packaging/windows/about.rs");
    pack("Shiomi setup", "Shiomi-Setup.exe", &["../shiomi/icons/shiomi.ico"], MANIFEST);
}

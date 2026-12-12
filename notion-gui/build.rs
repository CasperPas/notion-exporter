//! Build script: embed the Windows .ico into the executable so Explorer,
//! the taskbar and shortcuts show the app icon. No-op on other platforms
//! (the runtime window icon is set from assets/app-icon.rgba in main.rs).

fn main() {
    #[cfg(windows)]
    {
        winresource::WindowsResource::new()
            .set_icon("assets/app-icon.ico")
            .compile()
            .unwrap();
    }
}

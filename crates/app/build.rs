// SPDX-License-Identifier: AGPL-3.0-or-later
//! Embeds the app icon in the Windows executable.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "Beamistry");
        res.set("FileDescription", "Beamistry laser software");
        if let Err(e) = res.compile() {
            // A missing resource compiler only costs the icon, not the build.
            println!("cargo:warning=could not embed the Windows icon: {e}");
        }
    }
}

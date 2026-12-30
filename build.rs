//! Gives the Windows program its icon and what Windows shows of it under Properties.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=packaging/icons/creative-island.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("packaging/icons/creative-island.ico")
        .set("ProductName", "creative-island")
        // (the task manager shows this one as the program's name)
        .set("FileDescription", "creative-island")
        .set("LegalCopyright", "Copyright (c) 2026 Behind-mask, MIT licence")
        .compile()
        .expect("the icon of the program");
}

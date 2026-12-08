fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=psx.ico");
        winresource::WindowsResource::new()
            .set_icon("psx.ico")
            .compile()
            .expect("Could not embed PSX icon");
    }
}

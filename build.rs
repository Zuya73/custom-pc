fn main() {
    // Layered child windows require a Windows compatibility declaration.
    // Without it GDI can return success while Explorer shows the stock background.
    println!("cargo:rerun-if-changed=app.manifest");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        embed_manifest::embed_manifest_file("app.manifest")
            .expect("embed Windows compatibility manifest");
    }
}

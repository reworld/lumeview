fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/lumeview.rc");
        println!("cargo:rerun-if-changed=assets/lumeview.ico");
        let _ = embed_resource::compile("assets/lumeview.rc", embed_resource::NONE);
    }
}

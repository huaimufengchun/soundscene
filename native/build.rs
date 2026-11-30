fn main() {
    println!("cargo:rerun-if-changed=resources.rc");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=../src/SoundScene/Assets/SoundScene.ico");
    embed_resource::compile("resources.rc", embed_resource::NONE)
        .manifest_required()
        .unwrap();
    // Use the inbox UCRT and link the compiler-specific runtime helpers statically.
    println!("cargo:rustc-link-arg-bin=SoundScene=/NODEFAULTLIB:vcruntime.lib");
    println!("cargo:rustc-link-arg-bin=SoundScene=libvcruntime.lib");
}

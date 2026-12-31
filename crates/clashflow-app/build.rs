fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=resources/app.rc");
    println!("cargo:rerun-if-changed=../../assets/app_icon.ico");

    #[cfg(feature = "embed-bundle")]
    {
        println!("cargo:rerun-if-changed=../../target/bundle/bundle.sha");
        println!("cargo:rerun-if-changed=../../target/bundle/meow.exe.gz");
        println!("cargo:rerun-if-changed=../../target/bundle/wintun.dll.gz");
        println!("cargo:rerun-if-changed=../../target/bundle/clashflow-service.exe.gz");
        println!("cargo:rerun-if-changed=../../target/bundle/msvcp140.dll.gz");
        println!("cargo:rerun-if-changed=../../target/bundle/vcruntime140.dll.gz");
        println!("cargo:rerun-if-changed=../../target/bundle/vcruntime140_1.dll.gz");
    }

    #[cfg(target_os = "windows")]
    {
        let _ = embed_resource::compile("resources/app.rc", embed_resource::NONE);
    }
}

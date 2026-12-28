use std::env;

fn main() {
    println!("cargo:rerun-if-changed=resources/icons/runtara.ico");
    println!("cargo:rerun-if-changed=resources/windows/runtara.rc");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("resources/windows/runtara.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("failed to embed the Runtara Windows icon resource");
    }
}

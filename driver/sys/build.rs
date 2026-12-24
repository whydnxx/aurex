fn main() {
    for arg in [
        "/DRIVER",
        "/SUBSYSTEM:NATIVE,10.00",
        "/ENTRY:DriverEntry",
        "/NODEFAULTLIB",
        "/MANIFEST:NO",
        "/DYNAMICBASE",
        "/NXCOMPAT",
        // Windows checks a driver's checksum, and this writes it.
        "/RELEASE",
    ] {
        println!("cargo::rustc-link-arg-bins={arg}");
    }
    println!("cargo::rerun-if-changed=version.rc");
    embed_resource::compile("version.rc", embed_resource::NONE).manifest_required().unwrap();
}

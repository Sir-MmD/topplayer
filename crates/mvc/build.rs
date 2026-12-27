fn main() {
    println!("cargo:rerun-if-changed=vendor");
    let mut build = cc::Build::new();
    build.file("vendor/edge264/src/edge264.c").std("gnu11").opt_level(3).flag("-flax-vector-conversions").flag("-pthread").warnings(false);
    // Any 64-bit PC since 2009 has these instructions. The decoder does not build without them.
    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64") {
        build.flag("-march=x86-64-v2");
    }
    build.compile("edge264");
}

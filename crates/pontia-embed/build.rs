fn main() {
    println!(
        "cargo:rustc-env=EMBED_TARGET={}",
        std::env::var("TARGET").unwrap()
    );
}

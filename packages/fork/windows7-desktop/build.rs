fn main() {
    println!("cargo:rerun-if-changed=ui/index.html");
    println!("cargo:rerun-if-changed=ui/styles.css");
    println!("cargo:rerun-if-changed=ui/app.js");
    println!("cargo:rerun-if-env-changed=MACRO_WIN7_BUILD_SHA");
}

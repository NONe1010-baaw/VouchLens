fn main() {
    slint_build::compile("ui/app.slint").expect("slint build failed");
    println!("cargo:rerun-if-changed=ui/app.slint");
    println!("cargo:rerun-if-changed=Resources/model_link.json");
}

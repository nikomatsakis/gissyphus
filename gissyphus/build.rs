use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../web/src");
    println!("cargo:rerun-if-changed=../web/index.html");
    println!("cargo:rerun-if-changed=../web/chat.html");
    println!("cargo:rerun-if-changed=../web/overview.html");

    let status = Command::new("npm")
        .args(["run", "build"])
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../web"))
        .status()
        .expect("failed to run npm run build — is npm installed?");

    assert!(status.success(), "npm run build failed");
}

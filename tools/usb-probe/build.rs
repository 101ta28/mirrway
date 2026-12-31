use std::process::Command;

fn main() {
    const REV: &str = "502a165041a86699117129d0f2e15abf1a5dd808";
    let repo = "../../target/Mirract";
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "Check Mirract checkout (README.md)");
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(git(&["rev-parse", "HEAD"]).trim(), REV);
    git(&["diff", "--exit-code", "HEAD", "--", "src/Core/src/Protocol"]);
    let src = format!("{repo}/src/Core/src");
    println!("cargo:rerun-if-changed={repo}/.git/HEAD");
    println!("cargo:rerun-if-changed={repo}/.git/refs");
    println!("cargo:rerun-if-changed={src}/Protocol");
    println!("cargo:rerun-if-changed=bridge.cpp");
    cc::Build::new()
        .cpp(true)
        .std("c++20")
        .flag("/EHsc")
        .include(&src)
        .file(format!("{src}/Protocol/QuickTimePacket.cpp"))
        .file("bridge.cpp")
        .compile("qt_probe");
}

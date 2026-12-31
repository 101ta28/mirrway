use std::process::Command;

fn main() {
    let repo = "../../../target/UxPlay";
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "Check UxPlay checkout (README.md)");
        String::from_utf8(out.stdout).unwrap()
    };
    assert_eq!(
        git(&["rev-parse", "HEAD"]).trim(),
        "026f9ba0a59d41002958e32f594c50d4be12c687"
    );
    git(&["diff", "--exit-code", "HEAD", "--", "lib"]);
    for path in [".git/HEAD", ".git/refs", "lib"] {
        println!("cargo:rerun-if-changed={repo}/{path}");
    }
    println!("cargo:rerun-if-changed=bridge.cpp");
    cc::Build::new()
        .cpp(true)
        .std("c++20")
        .include(format!("{repo}/lib"))
        .file("bridge.cpp")
        .compile("uxplay_probe");
}

fn main() {
    let resource = "../../native/mirrway.rc";
    println!("cargo:rerun-if-changed={resource}");
    embed_resource::compile_for(resource, ["mirrway"], embed_resource::NONE)
        .manifest_required()
        .expect("failed to embed mirrway version information");
}

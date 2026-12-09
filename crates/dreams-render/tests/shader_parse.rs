fn program(parts: &[&str]) -> String {
    let mut source = String::new();
    for part in parts {
        source.push_str(part);
        source.push('\n');
    }
    source
}

#[test]
fn every_wgsl_module_parses() {
    let common = include_str!("../src/shaders/common.wgsl");
    let modules = [
        ("hull", include_str!("../src/shaders/hull.wgsl")),
        ("fleck", include_str!("../src/shaders/fleck.wgsl")),
        ("bloom", include_str!("../src/shaders/bloom.wgsl")),
        ("post", include_str!("../src/shaders/post.wgsl")),
        ("deferred", include_str!("../src/shaders/deferred.wgsl")),
        (
            "sdf_gbuffer",
            include_str!("../src/shaders/sdf_gbuffer.wgsl"),
        ),
        ("ssr", include_str!("../src/shaders/ssr.wgsl")),
        ("postfx", include_str!("../src/shaders/postfx.wgsl")),
        ("taa", include_str!("../src/shaders/taa.wgsl")),
        ("lpv_inject", include_str!("../src/shaders/lpv_inject.wgsl")),
        (
            "lpv_propagate",
            include_str!("../src/shaders/lpv_propagate.wgsl"),
        ),
    ];
    for (name, source) in modules {
        let source = if name == "bloom" {
            source.to_string()
        } else {
            program(&[common, source])
        };
        let module = match naga::front::wgsl::parse_str(&source) {
            Ok(module) => module,
            Err(error) => panic!("{name} parse: {error}"),
        };
        let mut validator = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        );
        if let Err(error) = validator.validate(&module) {
            panic!("{name} validate: {error:?}");
        }
    }
}

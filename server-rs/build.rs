// 沙箱文档始终从后端源码构建，不允许外部网页目录或热补丁更换其中的脚本。
// 使用与 mori-assets 一致的块编码，使相同的 Vue 运行时可在发布链接时合并。
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut code = String::new();
    for (key, file) in [
        ("JQUERY", "vendor_jquery.min.js"),
        ("LODASH", "vendor_lodash.min.js"),
        ("VUE", "vendor_vue.global.prod.js"),
        ("YAML", "vendor_yaml.min.js"),
        ("SANDBOX", "sandbox_template.html"),
        ("RESOURCE", "resource_frame_template.html"),
        ("RENDER", "render_frame_template.html"),
    ] {
        let path = format!("src/api/{file}");
        println!("cargo:rerun-if-changed={path}");
        let raw = fs::read_to_string(&path).unwrap_or_else(|_| panic!("无法读取 {path}"));
        let name = format!("{file}.bin");
        fs::write(out.join(&name), mori_embed::pack(raw.as_bytes()))
            .expect("无法写入内嵌脚本或模板");
        writeln!(
            code,
            "const {key}: FrameText = FrameText {{ len: {}, data: include_bytes!({name:?}) }};",
            raw.len()
        )
        .unwrap();
    }
    fs::write(out.join("frames.rs"), code).expect("无法写入离线文档索引");
}

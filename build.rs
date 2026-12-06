//! Package compact built-in WGSL while retaining readable authoring assets.

use std::{env, fs, path::PathBuf};

fn main() {
    let assets = PathBuf::from("assets/shaders");
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    println!("cargo:rerun-if-changed={}", assets.display());
    for entry in fs::read_dir(assets).expect("shader asset directory") {
        let path = entry.expect("shader directory entry").path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("wgsl") {
            continue;
        }
        let source = fs::read_to_string(&path).expect("UTF-8 WGSL source");
        let compact = compact_shader(&source);
        fs::write(output.join(path.file_name().unwrap()), compact).expect("write packaged WGSL");
    }
}

fn compact_shader(source: &str) -> String {
    // WGSL has no string literals. In files containing block comments, keep all
    // comment lines intact rather than risk removing a nested delimiter. Keep
    // one newline for every authoring line so compiler diagnostics retain lines.
    let strip_line_comments = !source.contains("/*");
    let mut compact = String::with_capacity(source.len());
    for line in source.lines() {
        let line = line.trim_matches([' ', '\t']);
        if !strip_line_comments || !line.starts_with("//") {
            compact.push_str(line);
        }
        compact.push('\n');
    }
    compact
}

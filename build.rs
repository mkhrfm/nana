use std::{env, path::PathBuf};

use syntect::parsing::SyntaxSet;

fn main() {
    for syntax in [
        "TypeScript.sublime-syntax",
        "TypeScriptReact.sublime-syntax",
        "Dockerfile.sublime-syntax",
        "TOML.sublime-syntax",
        "HCL.sublime-syntax",
        "PowerShell.sublime-syntax",
        "Swift.sublime-syntax",
        "Zig.sublime-syntax",
        "WAST.sublime-syntax",
        "GitIgnore.sublime-syntax",
        "GitCommon.sublime-syntax",
        "CMake.sublime-syntax",
        "CMakeCommands.sublime-syntax",
        "SCSS.sublime-syntax",
        "SSHConfig.sublime-syntax",
    ] {
        println!("cargo:rerun-if-changed=assets/syntaxes/{syntax}");
    }

    let mut builder = SyntaxSet::load_defaults_newlines().into_builder();
    builder
        .add_from_folder("assets/syntaxes", true)
        .expect("valid bundled syntax definitions");
    let syntax_set = builder.build();
    let output =
        PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR")).join("syntax.packdump");
    syntect::dumps::dump_to_file(&syntax_set, output).expect("write compiled syntax set");
}

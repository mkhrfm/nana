use super::*;

#[test]
fn line_comment_syntax_covers_all_modes() {
    let groups: &[(&str, &[LanguageMode])] = &[
        (
            "//",
            &[
                LanguageMode::Rust,
                LanguageMode::Go,
                LanguageMode::TypeScript,
                LanguageMode::TypeScriptReact,
                LanguageMode::Swift,
                LanguageMode::Zig,
                LanguageMode::Scss,
                LanguageMode::CSharp,
                LanguageMode::Cpp,
                LanguageMode::C,
                LanguageMode::JavaScript,
                LanguageMode::Java,
                LanguageMode::ObjectiveCpp,
                LanguageMode::ObjectiveC,
                LanguageMode::Php,
            ],
        ),
        (
            "#",
            &[
                LanguageMode::Python,
                LanguageMode::Makefile,
                LanguageMode::SshConfig,
                LanguageMode::Toml,
                LanguageMode::Hcl,
                LanguageMode::Dockerfile,
                LanguageMode::PowerShell,
                LanguageMode::GitIgnore,
                LanguageMode::CMake,
                LanguageMode::Ruby,
                LanguageMode::Yaml,
                LanguageMode::Bash,
            ],
        ),
        ("--", &[LanguageMode::Lua, LanguageMode::Sql]),
        (";", &[LanguageMode::Lisp]),
        (";;", &[LanguageMode::Wat]),
        ("REM", &[LanguageMode::BatchFile]),
    ];
    for (prefix, modes) in groups {
        for mode in *modes {
            assert_eq!(mode.line_comment_prefix(), Some(*prefix), "{mode:?}");
        }
    }
    for mode in [
        LanguageMode::Text,
        LanguageMode::Html,
        LanguageMode::Css,
        LanguageMode::Xml,
        LanguageMode::MultiMarkdown,
        LanguageMode::Json,
        LanguageMode::Diff,
    ] {
        assert_eq!(mode.line_comment_prefix(), None, "{mode:?}");
    }
    assert_eq!(
        groups.iter().map(|(_, modes)| modes.len()).sum::<usize>() + 7,
        LANGUAGE_MODES.len() + 1
    ); // TSX shares the TypeScript command entry.
}

#[test]
fn make_language_mode_is_detected_from_names_and_extensions() {
    for path in [
        "Makefile",
        "makefile",
        "GNUmakefile",
        "OCamlMakefile",
        "build.mk",
        "build.MK",
        "build.mak",
    ] {
        assert_eq!(
            LanguageMode::from_path(Path::new(path), ""),
            LanguageMode::Makefile,
            "{path}"
        );
    }
    assert_eq!(
        LanguageMode::from_path(Path::new("makefile.txt"), ""),
        LanguageMode::Text
    );
}

#[test]
fn ssh_config_mode_is_detected_from_common_names_and_paths() {
    for path in [
        "/home/user/.ssh/config",
        "/home/user/.ssh/config.d/work.conf",
        "/etc/ssh/ssh_config",
        "/etc/ssh/sshd_config",
        "team.ssh",
        "team.sshconfig",
    ] {
        assert_eq!(
            LanguageMode::from_path(Path::new(path), ""),
            LanguageMode::SshConfig,
            "{path}"
        );
    }
    assert_eq!(
        LanguageMode::from_path(Path::new("project/config"), ""),
        LanguageMode::Text
    );
}

#[test]
fn canonical_language_names_resolve_to_their_selectable_mode() {
    for &mode in LANGUAGE_MODES {
        assert_eq!(
            language_mode_from_command_name(mode.command_name()),
            Some(mode)
        );
    }
    assert_eq!(
        language_mode_from_command_name(LanguageMode::TypeScriptReact.command_name()),
        Some(LanguageMode::TypeScript)
    );
    for name in ["tsx", "js", "objc", "objc++"] {
        assert_eq!(language_mode_from_command_name(name), None, "{name}");
    }
}

#[test]
fn all_modes_resolve_to_syntect_syntaxes() {
    let syntaxes = load_syntax_set();
    for mode in LANGUAGE_MODES
        .iter()
        .copied()
        .filter(|mode| *mode != LanguageMode::Text)
    {
        assert!(
            syntaxes
                .find_syntax_by_name(mode.syntax_name().unwrap())
                .is_some(),
            "missing Syntect syntax for {}",
            mode.name()
        );
    }
    assert!(syntaxes.find_syntax_by_name("TypeScriptReact").is_some());
}

#[test]
fn language_modes_are_detected_from_supported_extensions() {
    for (path, expected) in [
        ("index.html", LanguageMode::Html),
        ("style.css", LanguageMode::Css),
        ("schema.xml", LanguageMode::Xml),
        ("notes.md", LanguageMode::MultiMarkdown),
        ("build.bat", LanguageMode::BatchFile),
        ("build.cmd", LanguageMode::BatchFile),
        ("source.cs", LanguageMode::CSharp),
        ("source.cpp", LanguageMode::Cpp),
        ("source.c", LanguageMode::C),
        ("source.js", LanguageMode::JavaScript),
        ("Main.java", LanguageMode::Java),
        ("hello.rb", LanguageMode::Ruby),
        ("Rakefile", LanguageMode::Ruby),
        ("Gemfile", LanguageMode::Ruby),
        ("task.rake", LanguageMode::Ruby),
        ("library.gemspec", LanguageMode::Ruby),
        ("source.ts", LanguageMode::TypeScript),
        ("source.tsx", LanguageMode::TypeScriptReact),
        ("Main.swift", LanguageMode::Swift),
        ("main.zig", LanguageMode::Zig),
        ("build.ZIG", LanguageMode::Zig),
        ("module.wat", LanguageMode::Wat),
        ("module.wast", LanguageMode::Wat),
        (".gitignore", LanguageMode::GitIgnore),
        ("project/.gitignore", LanguageMode::GitIgnore),
        ("CMakeLists.txt", LanguageMode::CMake),
        ("src/CMakeLists.txt", LanguageMode::CMake),
        ("toolchain.cmake", LanguageMode::CMake),
        ("style.scss", LanguageMode::Scss),
        ("source.mts", LanguageMode::TypeScript),
        ("source.cts", LanguageMode::TypeScript),
        ("main.hcl", LanguageMode::Hcl),
        ("main.HCL", LanguageMode::Hcl),
        ("main.tf", LanguageMode::Hcl),
        ("main.TF", LanguageMode::Hcl),
        ("terraform.tfvars", LanguageMode::Hcl),
        ("terraform.TFVARS", LanguageMode::Hcl),
        ("main.tf.json", LanguageMode::Json),
        ("vars.tfvars.json", LanguageMode::Json),
        ("main.hcl.txt", LanguageMode::Text),
        ("Cargo.toml", LanguageMode::Toml),
        ("Cargo.lock", LanguageMode::Toml),
        ("Pipfile", LanguageMode::Toml),
        ("uv.lock", LanguageMode::Toml),
        ("settings.tml", LanguageMode::Toml),
        ("Dockerfile", LanguageMode::Dockerfile),
        ("dockerfile.dev", LanguageMode::Dockerfile),
        ("Containerfile", LanguageMode::Dockerfile),
        ("Containerfile.test", LanguageMode::Dockerfile),
        ("Dockerfile.dockerfile", LanguageMode::Dockerfile),
        ("profile.ps1", LanguageMode::PowerShell),
        ("module.psm1", LanguageMode::PowerShell),
        ("manifest.psd1", LanguageMode::PowerShell),
        ("source.lisp", LanguageMode::Lisp),
        ("source.lua", LanguageMode::Lua),
        ("source.mm", LanguageMode::ObjectiveCpp),
        ("source.m", LanguageMode::ObjectiveC),
        ("source.php", LanguageMode::Php),
        ("query.sql", LanguageMode::Sql),
        ("data.json", LanguageMode::Json),
        ("settings.jsonc", LanguageMode::Json),
        ("data.yaml", LanguageMode::Yaml),
        ("change.patch", LanguageMode::Diff),
        ("script.sh", LanguageMode::Bash),
        ("script.bash", LanguageMode::Bash),
        ("script.zsh", LanguageMode::Bash),
        ("script.fish", LanguageMode::Bash),
        ("script.ebuild", LanguageMode::Bash),
        ("script.eclass", LanguageMode::Bash),
        (".bashrc", LanguageMode::Bash),
        ("PKGBUILD", LanguageMode::Bash),
        ("header.h", LanguageMode::C),
        ("source.C", LanguageMode::Cpp),
        ("settings.sublime-settings", LanguageMode::Json),
        ("main.css.erb", LanguageMode::Css),
    ] {
        assert_eq!(
            LanguageMode::from_path(Path::new(path), ""),
            expected,
            "{path}"
        );
    }
    assert_eq!(
        LanguageMode::from_path(Path::new("header.h"), "namespace demo { class Thing {}; }"),
        LanguageMode::Cpp
    );
    assert_eq!(
        LanguageMode::from_path(Path::new("header.h"), "@interface Thing\n@end"),
        LanguageMode::ObjectiveC
    );
}

#[test]
fn zig_scopes_cover_literals_and_reset_at_line_boundaries() {
    use syntect::parsing::{ParseState, ScopeStack};
    let syntaxes = load_syntax_set();
    let syntax = syntaxes.find_syntax_by_name("Zig").unwrap();
    let mut parser = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    let cases: &[(&str, &[(&str, &str)])] = &[
        (
            "pub fn main() void {\n",
            &[
                ("pub", "keyword.control.zig"),
                ("main", "entity.name.function.zig"),
                ("void", "storage.type.zig"),
            ],
        ),
        (
            "const value: u17 = 0x1.fp+2;\n",
            &[
                ("const", "keyword.control.zig"),
                ("u17", "storage.type.zig"),
                ("0x1.fp+2", "constant.numeric.zig"),
            ],
        ),
        (
            "const std = @import(\"std\"); // note\n",
            &[
                ("@import", "support.function.builtin.zig"),
                ("std\"", "string.quoted.double.zig"),
                ("note", "comment.line.double-slash.zig"),
            ],
        ),
        (
            "/// documentation\n",
            &[("documentation", "comment.line.documentation.zig")],
        ),
        (
            "//! module\n",
            &[("module", "comment.line.documentation.zig")],
        ),
        (
            "    \\\\literal // not a comment\n",
            &[
                ("literal", "string.quoted.other.multiline.zig"),
                ("not a comment", "string.quoted.other.multiline.zig"),
            ],
        ),
        (
            "const @\"if\" = 'x';\n",
            &[
                ("const", "keyword.control.zig"),
                ("if", "variable.other.quoted.zig"),
                ("x", "string.quoted.single.zig"),
            ],
        ),
        (
            "const text = \"unterminated\n",
            &[("unterminated", "string.quoted.double.zig")],
        ),
        (
            "const flag = true;\n",
            &[
                ("const", "keyword.control.zig"),
                ("true", "constant.language.zig"),
            ],
        ),
    ];
    for (line, tokens) in cases {
        let operations = parser.parse_line(line, &syntaxes).unwrap();
        let mut scopes = Vec::new();
        let mut at = 0;
        for (offset, operation) in operations {
            while at < offset {
                scopes.push(stack.scopes.clone());
                at += 1;
            }
            stack.apply(&operation).unwrap();
        }
        while at < line.len() {
            scopes.push(stack.scopes.clone());
            at += 1;
        }
        for (token, expected) in *tokens {
            let start = line.find(token).unwrap();
            for scope in &scopes[start..start + token.len()] {
                assert!(
                    scope.iter().any(|s| s.to_string() == *expected),
                    "{token:?}: {scope:?}, expected {expected}"
                );
                if *expected == "keyword.control.zig" {
                    assert!(!scope.iter().any(|s| s.to_string().starts_with("string.")
                        || s.to_string().starts_with("comment.")));
                }
            }
        }
    }
    assert_eq!(matching_language_modes("zig"), vec![LanguageMode::Zig]);
    assert_eq!(
        language_mode_from_command_name("zig"),
        Some(LanguageMode::Zig)
    );
}

/// Check lexical scopes against HCL syntax examples, independently of rendering.
fn assert_hcl_lines(lines: &[(&str, &[(&str, &str)])]) {
    use syntect::parsing::{ParseState, ScopeStack};
    let syntaxes = load_syntax_set();
    let mut parser = ParseState::new(syntaxes.find_syntax_by_name("HCL").unwrap());
    let mut stack = ScopeStack::new();
    for (line, tokens) in lines {
        let operations = parser.parse_line(line, &syntaxes).unwrap();
        let mut scopes = Vec::new();
        let mut at = 0;
        for (offset, operation) in operations {
            while at < offset {
                scopes.push(stack.scopes.clone());
                at += 1;
            }
            stack.apply(&operation).unwrap();
        }
        scopes.resize(line.len(), stack.scopes.clone());
        for (token, expected) in *tokens {
            let start = line.find(token).unwrap();
            for scope in &scopes[start..start + token.len()] {
                assert!(
                    scope.iter().any(|s| s.to_string() == *expected),
                    "{line:?}: {token:?}: {scope:?}, expected {expected}"
                );
                if *expected == "variable.other.member.hcl" || *expected == "constant.language.hcl"
                {
                    assert!(
                        !scope.iter().any(|s| s.to_string().starts_with("string.")
                            || s.to_string().starts_with("comment.")),
                        "{token:?}: {scope:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn hcl_scopes_cover_expressions_comments_and_nested_templates() {
    assert_hcl_lines(&[
        (
            "resource \"example\" \"demo\" {\n",
            &[
                ("resource", "entity.name.type.hcl"),
                ("example", "string.quoted.double.hcl"),
            ],
        ),
        (
            "  enabled = true # comment\n",
            &[
                ("enabled", "variable.other.member.hcl"),
                ("true", "constant.language.hcl"),
                ("comment", "comment.line.hcl"),
            ],
        ),
        (
            "  値-name = -1.25e+3 // note\n",
            &[
                ("値-name", "variable.other.member.hcl"),
                ("1.25e+3", "constant.numeric.hcl"),
                ("note", "comment.line.hcl"),
            ],
        ),
        (
            "  value = length([for item in var.items : item if item != null])\n",
            &[
                ("length", "support.function.hcl"),
                ("for", "keyword.control.hcl"),
                ("!=", "keyword.operator.hcl"),
                ("null", "constant.language.hcl"),
            ],
        ),
        (
            "  text = \"${jsonencode({ok = true, nested = {x = false}})} tail\"\n",
            &[
                ("jsonencode", "support.function.hcl"),
                ("true", "constant.language.hcl"),
                ("false", "constant.language.hcl"),
                ("tail", "string.quoted.double.hcl"),
            ],
        ),
        (
            "  text = \"${\"nested ${true}\"} tail\"\n",
            &[
                ("true", "constant.language.hcl"),
                ("tail", "string.quoted.double.hcl"),
            ],
        ),
        (
            "  text = \"$${literal} %%{literal} %{ if true ~}yes%{ else }no%{ endif }\"\n",
            &[
                ("$${", "constant.character.escape.hcl"),
                ("%%{", "constant.character.escape.hcl"),
                ("literal", "string.quoted.double.hcl"),
                ("true", "constant.language.hcl"),
                ("endif", "keyword.control.hcl"),
            ],
        ),
        ("  /* block\n", &[("block", "comment.block.hcl")]),
        (
            "  still comment */ enabled = false\n",
            &[
                ("still", "comment.block.hcl"),
                ("false", "constant.language.hcl"),
            ],
        ),
        (
            "  broken = \"unfinished\n",
            &[("unfinished", "string.quoted.double.hcl")],
        ),
        (
            "  next = true\n",
            &[
                ("next", "variable.other.member.hcl"),
                ("true", "constant.language.hcl"),
            ],
        ),
    ]);
    assert_hcl_lines(&[
        (
            "value = var.true-value + var.for-name\n",
            &[
                ("true-value", "variable.other.hcl"),
                ("for-name", "variable.other.hcl"),
            ],
        ),
        (
            "true = false\n",
            &[
                ("true", "variable.other.member.hcl"),
                ("false", "constant.language.hcl"),
            ],
        ),
    ]);
    assert_eq!(matching_language_modes("hcl"), [LanguageMode::Hcl]);
    assert_eq!(
        language_mode_from_command_name("hcl"),
        Some(LanguageMode::Hcl)
    );
}

#[test]
fn hcl_heredocs_require_the_complete_matching_marker() {
    for newline in ["\n", "\r\n"] {
        for (opening, closing) in [("<<END", "END"), ("<<-END", "  END")] {
            let lines = [
                format!("text = {opening}{newline}"),
                format!("END_suffix{newline}"),
                format!("  END_suffix{newline}"),
                format!("${{true}} %{{ for x in [1] }}body%{{ endfor }}{newline}"),
                format!("{closing}{newline}"),
                format!("enabled = false{newline}"),
            ];
            assert_hcl_lines(&[
                (&lines[0], &[]),
                (&lines[1], &[("END_suffix", "string.unquoted.heredoc.hcl")]),
                (&lines[2], &[("END_suffix", "string.unquoted.heredoc.hcl")]),
                (
                    &lines[3],
                    &[
                        ("true", "constant.language.hcl"),
                        ("body", "string.unquoted.heredoc.hcl"),
                        ("endfor", "keyword.control.hcl"),
                    ],
                ),
                (
                    &lines[4],
                    &[("END", "punctuation.definition.string.end.hcl")],
                ),
                (
                    &lines[5],
                    &[
                        ("enabled", "variable.other.member.hcl"),
                        ("false", "constant.language.hcl"),
                    ],
                ),
            ]);
        }
    }
    assert_hcl_lines(&[
        ("text = <<END\n", &[]),
        ("  END\n", &[("END", "string.unquoted.heredoc.hcl")]),
        (
            "\\n $${literal}\n",
            &[
                ("\\n", "string.unquoted.heredoc.hcl"),
                ("literal", "string.unquoted.heredoc.hcl"),
            ],
        ),
        ("END\n", &[("END", "punctuation.definition.string.end.hcl")]),
        ("enabled = true\n", &[("true", "constant.language.hcl")]),
    ]);
}

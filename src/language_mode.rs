//! Language mode detection and bundled syntax definitions.
use std::{
    path::Path,
    sync::{Arc, OnceLock},
};
use syntect::parsing::SyntaxSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LanguageMode {
    Text,
    Rust,
    Python,
    Go,
    TypeScript,
    TypeScriptReact,
    Swift,
    Zig,
    Makefile,
    SshConfig,
    Html,
    Css,
    Xml,
    Toml,
    Hcl,
    Dockerfile,
    PowerShell,
    Wat,
    GitIgnore,
    CMake,
    Scss,
    MultiMarkdown,
    BatchFile,
    CSharp,
    Cpp,
    C,
    JavaScript,
    Java,
    Lisp,
    Lua,
    Ruby,
    ObjectiveCpp,
    ObjectiveC,
    Php,
    Sql,
    Json,
    Yaml,
    Diff,
    Bash,
}

impl LanguageMode {
    pub(crate) fn block_comment_delimiters(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Css => Some(("/*", "*/")),
            Self::Html | Self::Xml | Self::MultiMarkdown => Some(("<!--", "-->")),
            _ => None,
        }
    }

    /// Mode-wide line comment syntax; embedded languages are not inferred here.
    pub(crate) fn line_comment_prefix(self) -> Option<&'static str> {
        match self {
            Self::Rust
            | Self::Go
            | Self::TypeScript
            | Self::TypeScriptReact
            | Self::Swift
            | Self::Zig
            | Self::Scss
            | Self::CSharp
            | Self::Cpp
            | Self::C
            | Self::JavaScript
            | Self::Java
            | Self::ObjectiveCpp
            | Self::ObjectiveC
            | Self::Php => Some("//"),
            Self::Python
            | Self::Makefile
            | Self::SshConfig
            | Self::Toml
            | Self::Hcl
            | Self::Dockerfile
            | Self::PowerShell
            | Self::GitIgnore
            | Self::CMake
            | Self::Ruby
            | Self::Yaml
            | Self::Bash => Some("#"),
            Self::Lua | Self::Sql => Some("--"),
            Self::Lisp => Some(";"),
            Self::Wat => Some(";;"),
            Self::BatchFile => Some("REM"),
            Self::Text
            | Self::Html
            | Self::Css
            | Self::Xml
            | Self::MultiMarkdown
            | Self::Json
            | Self::Diff => None,
        }
    }

    pub(crate) fn from_path(path: &Path, header_sample: &str) -> Self {
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(
            file_name.as_str(),
            "makefile" | "gnumakefile" | "ocamlmakefile"
        ) {
            return Self::Makefile;
        }
        if matches!(file_name.as_str(), "gemfile" | "rakefile") {
            return Self::Ruby;
        }
        if file_name == ".gitignore" {
            return Self::GitIgnore;
        }
        if file_name == "cmakelists.txt" {
            return Self::CMake;
        }
        if matches!(file_name.as_str(), "dockerfile" | "containerfile")
            || file_name.starts_with("dockerfile.")
            || file_name.starts_with("containerfile.")
        {
            return Self::Dockerfile;
        }
        if matches!(
            file_name.as_str(),
            "cargo.lock" | "gopkg.lock" | "pipfile" | "pdm.lock" | "poetry.lock" | "uv.lock"
        ) {
            return Self::Toml;
        }
        if matches!(
            file_name.as_str(),
            ".bash_aliases"
                | ".bash_completions"
                | ".bash_functions"
                | ".bash_login"
                | ".bash_logout"
                | ".bash_profile"
                | ".bash_variables"
                | ".bashrc"
                | ".profile"
                | ".textmate_init"
                | ".zlogin"
                | ".zlogout"
                | ".zprofile"
                | ".zshenv"
                | ".zshrc"
                | "pkgbuild"
        ) {
            return Self::Bash;
        }
        if file_name.ends_with(".css.erb") || file_name.ends_with(".css.liquid") {
            return Self::Css;
        }
        if matches!(file_name.as_str(), "ssh_config" | "sshd_config")
            || path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("ssh") || ext.eq_ignore_ascii_case("sshconfig")
                })
        {
            return Self::SshConfig;
        }
        if file_name.eq_ignore_ascii_case("config")
            && path
                .parent()
                .and_then(Path::file_name)
                .and_then(|s| s.to_str())
                .is_some_and(|parent| parent.eq_ignore_ascii_case(".ssh"))
        {
            return Self::SshConfig;
        }
        if path
            .components()
            .collect::<Vec<_>>()
            .windows(2)
            .any(|parts| {
                parts[0]
                    .as_os_str()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(".ssh")
                    && parts[1]
                        .as_os_str()
                        .to_string_lossy()
                        .eq_ignore_ascii_case("config.d")
            })
        {
            return Self::SshConfig;
        }
        let extension = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        if extension == "M" {
            return Self::ObjectiveCpp;
        }
        if extension == "C" {
            return Self::Cpp;
        }
        if extension.eq_ignore_ascii_case("h") {
            return Self::from_header(header_sample);
        }
        match extension.to_ascii_lowercase().as_str() {
            "rs" => Self::Rust,
            "py" => Self::Python,
            "go" => Self::Go,
            "tsx" => Self::TypeScriptReact,
            "swift" => Self::Swift,
            "zig" => Self::Zig,
            "java" => Self::Java,
            "rb" | "rake" | "gemspec" => Self::Ruby,
            "wat" | "wast" => Self::Wat,
            "cmake" => Self::CMake,
            "scss" => Self::Scss,
            "ts" | "mts" | "cts" => Self::TypeScript,
            "mk" | "mak" => Self::Makefile,
            "ssh" | "sshconfig" => Self::SshConfig,
            "html" | "htm" | "shtml" | "xhtml" | "inc" | "tmpl" | "tpl" => Self::Html,
            "css" => Self::Css,
            "xml" | "xsd" | "xslt" | "tld" | "dtml" | "rss" | "opml" | "svg" => Self::Xml,
            "toml" | "tml" => Self::Toml,
            "hcl" | "tf" | "tfvars" => Self::Hcl,
            "dockerfile" => Self::Dockerfile,
            "ps1" | "psm1" | "psd1" => Self::PowerShell,
            "md" | "mdown" | "markdown" | "markdn" => Self::MultiMarkdown,
            "bat" | "cmd" => Self::BatchFile,
            "cs" | "csx" => Self::CSharp,
            "cpp" | "cc" | "cp" | "cxx" | "c++" | "hh" | "hpp" | "hxx" | "h++" | "inl" | "ipp" => {
                Self::Cpp
            }
            "c" => Self::C,
            "js" | "htc" => Self::JavaScript,
            "lisp" | "cl" | "clisp" | "l" | "mud" | "el" | "scm" | "ss" | "lsp" | "fasl" => {
                Self::Lisp
            }
            "lua" => Self::Lua,
            "mm" => Self::ObjectiveCpp,
            "m" => Self::ObjectiveC,
            "php" | "php3" | "php4" | "php5" | "php7" | "phps" | "phpt" | "phtml" => Self::Php,
            "sql" | "ddl" | "dml" => Self::Sql,
            "json"
            | "jsonc"
            | "sublime-settings"
            | "sublime-menu"
            | "sublime-keymap"
            | "sublime-mousemap"
            | "sublime-theme"
            | "sublime-build"
            | "sublime-project"
            | "sublime-completions"
            | "sublime-commands"
            | "sublime-macro"
            | "sublime-color-scheme" => Self::Json,
            "yaml" | "yml" => Self::Yaml,
            "diff" | "patch" => Self::Diff,
            "sh" | "bash" | "zsh" | "fish" | "ebuild" | "eclass" => Self::Bash,
            _ => Self::Text,
        }
    }

    fn from_header(sample: &str) -> Self {
        let objective_c = ["@interface", "@implementation", "@protocol", "@property"]
            .iter()
            .any(|marker| sample.contains(marker));
        let cpp = [
            "namespace ",
            "template<",
            "template <",
            "class ",
            "using namespace ",
            "std::",
            "constexpr ",
            "nullptr",
            "public:",
        ]
        .iter()
        .any(|marker| sample.contains(marker));
        match (objective_c, cpp) {
            (true, true) => Self::ObjectiveCpp,
            (true, false) => Self::ObjectiveC,
            (false, true) => Self::Cpp,
            (false, false) => Self::C,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Rust => "Rust",
            Self::Python => "Python",
            Self::Go => "Go",
            Self::TypeScript => "TypeScript",
            Self::TypeScriptReact => "TypeScript",
            Self::Swift => "Swift",
            Self::Zig => "Zig",
            Self::Makefile => "Makefile",
            Self::SshConfig => "SSH Config",
            Self::Html => "HTML",
            Self::Css => "CSS",
            Self::Xml => "XML",
            Self::Toml => "TOML",
            Self::Hcl => "HCL",
            Self::Dockerfile => "Dockerfile",
            Self::PowerShell => "PowerShell",
            Self::Wat => "WebAssembly Text",
            Self::GitIgnore => "Gitignore",
            Self::CMake => "CMake",
            Self::Scss => "SCSS",
            Self::MultiMarkdown => "Markdown",
            Self::BatchFile => "Batch File",
            Self::CSharp => "C#",
            Self::Cpp => "C++",
            Self::C => "C",
            Self::JavaScript => "JavaScript",
            Self::Java => "Java",
            Self::Lisp => "Lisp",
            Self::Lua => "Lua",
            Self::Ruby => "Ruby",
            Self::ObjectiveCpp => "Objective-C++",
            Self::ObjectiveC => "Objective-C",
            Self::Php => "PHP",
            Self::Sql => "SQL",
            Self::Json => "JSON",
            Self::Yaml => "YAML",
            Self::Diff => "Diff",
            Self::Bash => "Shell",
        }
    }

    pub(crate) fn command_name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Rust => "rust",
            Self::Python => "python",
            Self::Go => "go",
            Self::TypeScript | Self::TypeScriptReact => "typescript",
            Self::Swift => "swift",
            Self::Zig => "zig",
            Self::Makefile => "makefile",
            Self::SshConfig => "sshconfig",
            Self::Html => "html",
            Self::Css => "css",
            Self::Xml => "xml",
            Self::Toml => "toml",
            Self::Hcl => "hcl",
            Self::Dockerfile => "dockerfile",
            Self::PowerShell => "powershell",
            Self::Wat => "wat",
            Self::GitIgnore => "gitignore",
            Self::CMake => "cmake",
            Self::Scss => "scss",
            Self::MultiMarkdown => "markdown",
            Self::BatchFile => "batch",
            Self::CSharp => "csharp",
            Self::Cpp => "cpp",
            Self::C => "c",
            Self::JavaScript => "javascript",
            Self::Java => "java",
            Self::Lisp => "lisp",
            Self::Lua => "lua",
            Self::Ruby => "ruby",
            Self::ObjectiveCpp => "objective-cpp",
            Self::ObjectiveC => "objective-c",
            Self::Php => "php",
            Self::Sql => "sql",
            Self::Json => "json",
            Self::Yaml => "yaml",
            Self::Diff => "diff",
            Self::Bash => "shell",
        }
    }

    pub(crate) fn syntax_name(self) -> Option<&'static str> {
        match self {
            Self::Text => None,
            Self::Rust => Some("Rust"),
            Self::Python => Some("Python"),
            Self::Go => Some("Go"),
            Self::TypeScript => Some("TypeScript"),
            Self::TypeScriptReact => Some("TypeScriptReact"),
            Self::Swift => Some("Swift"),
            Self::Zig => Some("Zig"),
            Self::Makefile => Some("Makefile"),
            Self::SshConfig => Some("SSH Config"),
            Self::Html => Some("HTML"),
            Self::Css => Some("CSS"),
            Self::Xml => Some("XML"),
            Self::Toml => Some("TOML"),
            Self::Hcl => Some("HCL"),
            Self::Dockerfile => Some("Dockerfile"),
            Self::PowerShell => Some("PowerShell"),
            Self::Wat => Some("WAST (WebAssembly Text)"),
            Self::GitIgnore => Some("Git Ignore"),
            Self::CMake => Some("CMake"),
            Self::Scss => Some("SCSS"),
            Self::MultiMarkdown => Some("MultiMarkdown"),
            Self::BatchFile => Some("Batch File"),
            Self::CSharp => Some("C#"),
            Self::Cpp => Some("C++"),
            Self::C => Some("C"),
            Self::JavaScript => Some("JavaScript"),
            Self::Java => Some("Java"),
            Self::Lisp => Some("Lisp"),
            Self::Lua => Some("Lua"),
            Self::Ruby => Some("Ruby"),
            Self::ObjectiveCpp => Some("Objective-C++"),
            Self::ObjectiveC => Some("Objective-C"),
            Self::Php => Some("PHP"),
            Self::Sql => Some("SQL"),
            Self::Json => Some("JSON"),
            Self::Yaml => Some("YAML"),
            Self::Diff => Some("Diff"),
            Self::Bash => Some("Bourne Again Shell (bash)"),
        }
    }
}

pub(crate) fn matching_language_modes(query: &str) -> Vec<LanguageMode> {
    let query = query.to_ascii_lowercase();
    LANGUAGE_MODES
        .iter()
        .copied()
        .filter(|mode| {
            mode.name().to_ascii_lowercase().contains(&query)
                || mode.command_name().contains(&query)
        })
        .collect()
}

// TSX is detected from the file path and shares the TypeScript command and settings name.
const LANGUAGE_MODES: &[LanguageMode] = &[
    LanguageMode::Text,
    LanguageMode::Rust,
    LanguageMode::Python,
    LanguageMode::Go,
    LanguageMode::TypeScript,
    LanguageMode::Swift,
    LanguageMode::Zig,
    LanguageMode::Makefile,
    LanguageMode::SshConfig,
    LanguageMode::Html,
    LanguageMode::Css,
    LanguageMode::Xml,
    LanguageMode::Toml,
    LanguageMode::Hcl,
    LanguageMode::Dockerfile,
    LanguageMode::PowerShell,
    LanguageMode::Wat,
    LanguageMode::GitIgnore,
    LanguageMode::CMake,
    LanguageMode::Scss,
    LanguageMode::MultiMarkdown,
    LanguageMode::BatchFile,
    LanguageMode::CSharp,
    LanguageMode::Cpp,
    LanguageMode::C,
    LanguageMode::JavaScript,
    LanguageMode::Java,
    LanguageMode::Lisp,
    LanguageMode::Lua,
    LanguageMode::Ruby,
    LanguageMode::ObjectiveCpp,
    LanguageMode::ObjectiveC,
    LanguageMode::Php,
    LanguageMode::Sql,
    LanguageMode::Json,
    LanguageMode::Yaml,
    LanguageMode::Diff,
    LanguageMode::Bash,
];

pub(crate) fn load_syntax_set() -> Arc<SyntaxSet> {
    static SYNTAX_SET: OnceLock<Arc<SyntaxSet>> = OnceLock::new();
    SYNTAX_SET
        .get_or_init(|| {
            Arc::new(syntect::dumps::from_binary(include_bytes!(concat!(
                env!("OUT_DIR"),
                "/syntax.packdump"
            ))))
        })
        .clone()
}

pub(crate) fn language_mode_from_command_name(name: &str) -> Option<LanguageMode> {
    LANGUAGE_MODES
        .iter()
        .copied()
        .find(|mode| mode.command_name() == name)
}

#[cfg(test)]
mod tests;

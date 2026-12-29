# Bundled syntax definitions

- `TypeScript.sublime-syntax`, `TypeScriptReact.sublime-syntax`, `Dockerfile.sublime-syntax`, and `TOML.sublime-syntax` are bundled from `sublime-syntaxes` 0.2.0, sourced from bat's syntax collection. See `Apache-2.0.txt` and `MIT-bat.txt`.
- `PowerShell.sublime-syntax` is from the [SublimeText PowerShell package](https://github.com/sublimetext/powershell). Its MIT license is in `PowerShell-LICENSE.txt`.
- `Swift.sublime-syntax` is from the same `sublime-syntaxes` 0.2.0 syntax collection; its upstream syntax collection license notices are in `Apache-2.0.txt` and `MIT-bat.txt`.
- `WAST.sublime-syntax` is from [bathos/wast-sublime-syntax](https://github.com/bathos/wast-sublime-syntax), revision `6eb7302`. Its MIT license is in `WAST-LICENSE.txt`.
- `GitIgnore.sublime-syntax` and `GitCommon.sublime-syntax` are from [sublimehq/Packages](https://github.com/sublimehq/Packages), revision `f3ab97b`. The upstream license notice is in `Sublime-Packages-LICENSE.txt`.
- `CMake.sublime-syntax` and `CMakeCommands.sublime-syntax` are from [zyxar/Sublime-CMakeLists](https://github.com/zyxar/Sublime-CMakeLists), revision `2560a08`. Its MIT license is in `CMake-LICENSE.txt`. A name and scope header was added to the generated commands file so Syntect can register its builtin-command scope.
- `SSHConfig.sublime-syntax` is Nana's SSH config definition.
- `SCSS.sublime-syntax` is Nana's compact SCSS definition. It adds common Sass variables, interpolation, and at-rules, then reuses Syntect's default CSS grammar for stylesheet tokens.

- `HCL.sublime-syntax` is Nana's HCL2 adaptation of [tmichel/sublime-terraform](https://github.com/tmichel/sublime-terraform), revision `5a04d0420ac315ac2707fac99e7f2a9c6e289211`. See `HCL-LICENSE.txt` (MIT). It replaces Terraform-specific rules with generic HCL expressions and blocks, adds nested template expressions/directives and escaped template openers, and requires complete heredoc closing markers (including CRLF support). Lexical rules follow the [HCL native syntax specification](https://github.com/hashicorp/hcl/blob/main/hclsyntax/spec.md).
- `Zig.sublime-syntax` references the [Zig language documentation](https://ziglang.org/documentation/master/) for lexical highlighting.

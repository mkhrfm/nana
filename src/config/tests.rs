use super::*;

#[test]
fn config_path_uses_appdata_only_as_a_windows_fallback() {
    let resolve = |vars: &[(&str, &str)], windows| {
        default_config_path(
            |key| {
                vars.iter()
                    .find(|(name, _)| *name == key)
                    .map(|(_, value)| (*value).into())
            },
            windows,
        )
    };
    let roaming = r"C:\Users\テスト 名\AppData\Roaming";
    let appdata = ("APPDATA", roaming);
    let home = ("HOME", "home");
    let config = Path::new("nana").join("config.toml");
    for windows in [false, true] {
        assert_eq!(
            resolve(&[("XDG_CONFIG_HOME", "xdg"), home, appdata], windows),
            Some(Path::new("xdg").join(&config))
        );
        assert_eq!(
            resolve(&[("XDG_CONFIG_HOME", ""), home, appdata], windows),
            Some(Path::new("home").join(".config").join(&config))
        );
        assert_eq!(resolve(&[("APPDATA", "")], windows), None);
        assert_eq!(resolve(&[], windows), None);
    }
    let expected = Some(Path::new(roaming).join(&config));
    assert_eq!(resolve(&[appdata], true), expected);
    assert_eq!(
        resolve(&[("XDG_CONFIG_HOME", ""), ("HOME", ""), appdata], true),
        expected
    );
    assert_eq!(resolve(&[appdata], false), None);
}

#[test]
fn settings_parse_common_and_language_mode_overrides_and_reject_invalid_values() {
    let settings = Settings::parse(
        "[settings.common]\nline-numbers = false\nwrap = true\nindent-width = 3\nsearch-mode = 'regex'\nlast-key = true\n[settings.rust]\nline-numbers = true\nindent-style = 'tab'\nindent-width = 2\n",
        "test.toml",
    )
    .unwrap();
    assert_eq!(settings.common.line_numbers, Some(false));
    assert_eq!(settings.common.wrap, Some(true));
    assert_eq!(settings.common.search_mode, Some(SearchMode::Regex));
    let rust = settings.language_modes.get("rust").unwrap();
    assert_eq!(rust.line_numbers, Some(true));
    assert_eq!(rust.indent_width, Some(2));
    assert!(Settings::parse("[settings.rust]\nsearch-mode = 'regex'\n", "test.toml").is_err());
    assert!(Settings::parse("[settings.common]\nline_numbers = true\n", "test.toml").is_err());
    assert!(Settings::parse("[settings.common]\nindent-width = 0\n", "test.toml").is_err());
    assert!(Settings::parse("[settings.unknown]\nwrap = true\n", "test.toml").is_err());
    let obsolete_name =
        Settings::parse("[settings.file-format]\nwrap = true\n", "test.toml").unwrap_err();
    assert!(obsolete_name.contains("unknown language mode 'file-format'"));
}

#[test]
fn settings_accept_only_canonical_language_mode_names() {
    let settings = Settings::parse("[settings.typescript]\nwrap = true\n", "test.toml").unwrap();
    assert_eq!(settings.language_modes["typescript"].wrap, Some(true));

    for name in ["tsx", "js", "objc", "objc++"] {
        assert_eq!(
            Settings::parse(&format!("[settings.'{name}']\nwrap = true\n"), "test.toml")
                .unwrap_err(),
            format!("test.toml: unknown language mode '{name}' in [settings]")
        );
    }
}

#[test]
fn settings_parse_surround_flags_pairs_and_trigger_forms() {
    let settings = Settings::parse(
        "[settings.common]\nsurround-selection = false\n[[settings.common.surround-pairs]]\ntriggers = ['(', ')']\nstart = 'BEGIN'\nend = 'END'\nescape = \"\\\\\"\n[[settings.common.surround-pairs]]\ntriggers = 'x'\nstart = '<<'\nend = '>>'\n[settings.rust]\nsurround-selection = true\n[[settings.rust.surround-pairs]]\ntriggers = '|'\nstart = '||'\nend = '||'\n",
        "test.toml",
    )
    .unwrap();
    assert_eq!(settings.common.surround_selection, Some(false));
    let common_pairs = settings.common.surround_pairs.as_ref().unwrap();
    assert_eq!(common_pairs[0].triggers, ['(', ')']);
    assert_eq!(common_pairs[0].start, "BEGIN");
    assert_eq!(common_pairs[0].end, "END");
    assert_eq!(common_pairs[0].escape.as_deref(), Some("\\"));
    assert_eq!(common_pairs[1].triggers, ['x']);
    let rust = settings.language_modes.get("rust").unwrap();
    assert_eq!(rust.surround_selection, Some(true));
    assert_eq!(rust.surround_pairs.as_ref().unwrap()[0].triggers, ['|']);

    for invalid in [
        "[[settings.common.surround-pairs]]\nstart='(' \nend=')'",
        "[[settings.common.surround-pairs]]\ntriggers='ab'\nstart='['\nend=']'",
        "[[settings.common.surround-pairs]]\ntriggers=[]\nstart='['\nend=']'",
        "[[settings.common.surround-pairs]]\ntriggers='['\nstart=''\nend=']'",
        "[[settings.common.surround-pairs]]\ntriggers='['\nstart='['\nend=']'\nescape=''",
        "[[settings.common.surround-pairs]]\ntriggers='x'\nstart='(' \nend=')'\n[[settings.common.surround-pairs]]\ntriggers='x'\nstart='['\nend=']'",
    ] {
        assert!(Settings::parse(invalid, "test.toml").is_err(), "{invalid}");
    }
}

#[test]
fn settings_parse_ui_theme_name_and_reject_invalid_ui_values() {
    let settings = Settings::parse("[theme]\nui = 'nana-light'\n", "test.toml").unwrap();
    assert_eq!(settings.ui_theme_name, "nana-light");
    assert!(Settings::parse("[theme]\nui = 3\n", "test.toml").is_err());
    assert!(Settings::parse("[theme]\nui = '../dark'\n", "test.toml").is_err());
    assert!(Settings::parse("[theme]\nunknown = true\n", "test.toml").is_err());
    assert!(Settings::parse("[ui]\ntheme = 'nana-light'\n", "test.toml").is_err());
}

#[test]
fn openai_completion_settings_require_valid_url_and_model() {
    let settings = Settings::parse(
        "[completion]\nmode = 'openai-compatible'\nbase-url = 'http://127.0.0.1:8888/v1'\nmodel = 'local-coder'\n",
        "test.toml",
    )
    .unwrap();
    assert_eq!(settings.completion_mode, completion::Mode::OpenAiCompatible);
    let api = settings.completion_api.unwrap();
    assert_eq!(api.base_url, "http://127.0.0.1:8888/v1");
    assert_eq!(api.model, "local-coder");
    assert_eq!(api.max_candidates, 3);
    assert_eq!(api.temperature, 0.2);
    let configured = Settings::parse(
        "[completion]\nmode = 'openai-compatible'\nbase-url = 'http://127.0.0.1/v1'\nmodel = 'm'\nmax-candidates = 5\ntemperature = 0.7\n",
        "test.toml",
    )
    .unwrap()
    .completion_api
    .unwrap();
    assert_eq!(configured.max_candidates, 5);
    assert_eq!(configured.temperature, 0.7);
    assert_eq!(
        Settings::parse("", "test.toml").unwrap().completion_mode,
        completion::Mode::File
    );
    for invalid in [
        "[completion]\nmode = 'openai-compatible'\nmodel = 'm'\n",
        "[completion]\nmode = 'openai-compatible'\nbase-url = 'http://localhost/v1'\n",
        "[completion]\nmode = 'unknown'\n",
        "[completion]\nmode = 'openai-compatible'\nbase-url = 'https://localhost/v1'\nmodel = 'm'\n",
        "[completion]\nmode = 'openai-compatible'\nbase-url = 'http://localhost/v1'\nmodel = 'm'\nmax-candidates = 0\n",
        "[completion]\nmode = 'openai-compatible'\nbase-url = 'http://localhost/v1'\nmodel = 'm'\nmax-candidates = 11\n",
        "[completion]\nmode = 'openai-compatible'\nbase-url = 'http://localhost/v1'\nmodel = 'm'\ntemperature = -0.1\n",
        "[completion]\nmode = 'openai-compatible'\nbase-url = 'http://localhost/v1'\nmodel = 'm'\ntemperature = 2.1\n",
    ] {
        assert!(Settings::parse(invalid, "test.toml").is_err(), "{invalid}");
    }
}

#[test]
fn settings_parse_independent_theme_names() {
    let settings = Settings::parse(
        "[theme]\nui = 'nana-light'\nsyntax = 'nana-light'\n",
        "test.toml",
    )
    .unwrap();
    assert_eq!(settings.ui_theme_name, "nana-light");
    assert_eq!(settings.syntax_theme_name, "nana-light");
    assert!(Settings::parse("[theme]\nui = 3\n", "test.toml").is_err());
    assert!(Settings::parse("[theme]\nsyntax = '../dark'\n", "test.toml").is_err());
    assert!(Settings::parse("[theme]\nunknown = 'value'\n", "test.toml").is_err());
}

#[test]
fn hcl_settings_are_registered() {
    let settings = Settings::parse(
        "[settings.hcl]\nindent-width = 2\nwrap = true\n",
        "test.toml",
    )
    .unwrap();
    let hcl = settings.language_modes.get("hcl").unwrap();
    assert_eq!(hcl.indent_width, Some(2));
    assert_eq!(hcl.wrap, Some(true));
}

#[test]
fn selection_style_defaults_and_validation() {
    assert_eq!(
        Settings::parse("", "test")
            .unwrap()
            .common
            .selection_style
            .unwrap_or_default(),
        SelectionStyle::Reverse
    );
    for (value, expected) in [
        ("reverse", SelectionStyle::Reverse),
        ("theme", SelectionStyle::Theme),
    ] {
        let settings = Settings::parse(
            &format!("[settings.common]\nselection-style = '{value}'"),
            "test",
        )
        .unwrap();
        assert_eq!(settings.common.selection_style, Some(expected));
    }
    for text in [
        "[settings.common]\nselection-style = 'invalid'",
        "[settings.common]\nselection-style = true",
        "[settings.rust]\nselection-style = 'theme'",
    ] {
        assert!(Settings::parse(text, "test").is_err());
    }
}

#[test]
fn osc52_requires_explicit_common_boolean() {
    assert!(!Settings::parse("", "test").unwrap().common.osc52);
    assert!(
        Settings::parse("[settings.common]\nosc52 = true", "test")
            .unwrap()
            .common
            .osc52
    );
    for text in [
        "[settings.common]\nosc52 = 1",
        "[settings.rust]\nosc52 = true",
    ] {
        assert!(Settings::parse(text, "test").is_err());
    }
}

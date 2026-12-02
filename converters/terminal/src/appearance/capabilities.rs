/// Terminal capability detection
#[derive(Debug, Clone)]
pub struct Capabilities {
    /// Terminal supports Unicode box drawing characters
    pub unicode: bool,
    /// Terminal supports OSC 8 hyperlinks
    pub osc8_links: bool,
    /// Terminal displays kitty graphics protocol images through Unicode
    /// placeholders. Images are shown only with the `images` feature.
    ///
    /// [`Capabilities::detect`] leaves this off: images are commands for a
    /// terminal, and only the caller knows whether the output goes to one.
    /// When it does, set it from [`Capabilities::detect_kitty_graphics`].
    pub kitty_graphics: bool,
}

impl Capabilities {
    /// Detect terminal capabilities from environment
    #[must_use]
    pub fn detect() -> Self {
        Self {
            unicode: Self::detect_unicode(),
            osc8_links: Self::detect_osc8(),
            kitty_graphics: false,
        }
    }

    /// Whether the terminal draws kitty graphics images, judged from
    /// environment variables alone.
    ///
    /// kitty, Ghostty and Rex do. `TERM` names them as `xterm-kitty`,
    /// `xterm-ghostty` or `xterm-rex`; with a generic `TERM`, Ghostty and Rex
    /// set `TERM_PROGRAM` to `ghostty` or `rex`, and kitty sets
    /// `KITTY_WINDOW_ID`. Inside tmux, GNU screen or Zellij, in terminals that
    /// answer kitty's graphics query but don't draw the images' placeholders,
    /// and on Windows, it's `false`.
    ///
    /// The terminal isn't asked, so keys typed meanwhile stay for whatever
    /// reads them next, such as a pager. Check that the output is a terminal
    /// before relying on it.
    #[must_use]
    pub fn detect_kitty_graphics() -> bool {
        cfg!(unix) && kitty_graphics(&env_var)
    }

    /// Detect Unicode support from locale environment variables
    fn detect_unicode() -> bool {
        // Check LANG and LC_* environment variables for UTF-8
        for var in ["LANG", "LC_ALL", "LC_CTYPE"] {
            if let Ok(value) = std::env::var(var) {
                let value_upper = value.to_uppercase();
                if value_upper.contains("UTF-8") || value_upper.contains("UTF8") {
                    return true;
                }
            }
        }

        // Default to assuming Unicode support (most modern terminals)
        true
    }

    /// Detect OSC 8 hyperlink support from `TERM` and `TERM_PROGRAM`
    #[must_use]
    fn detect_osc8() -> bool {
        osc8_links(&env_var)
    }
}

/// The value of the environment variable `name`.
fn env_var(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// Whether the terminal named by `TERM` and `TERM_PROGRAM` is known to support
/// OSC 8 hyperlinks. Terminals cannot be asked, so unknown ones get none.
fn osc8_links(env: &impl Fn(&str) -> Option<String>) -> bool {
    let term = env("TERM").unwrap_or_default().to_lowercase();
    placeholder_terminal(env)
        || term.contains("kitty")
        || term.contains("wezterm")
        || term.contains("ghostty")
        || term.contains("iterm")
        || term.contains("gnome")
        || term.contains("konsole")
        || term.contains("alacritty")
        || term.contains("foot")
}

/// Whether the environment names kitty, Ghostty or Rex. They draw kitty
/// graphics images through Unicode placeholders and support OSC 8 links.
///
/// `TERM` names them unless the user picked a generic one, as Ghostty's
/// `ssh-env` does for remote hosts. Ghostty and Rex then still set
/// `TERM_PROGRAM`. kitty sets only `KITTY_WINDOW_ID`, which programs it starts
/// inherit: one that sets its own `TERM_PROGRAM`, such as VS Code, isn't kitty.
fn placeholder_terminal(env: &impl Fn(&str) -> Option<String>) -> bool {
    let set = |name| env(name).is_some_and(|value| !value.is_empty());
    matches!(
        env("TERM").as_deref(),
        Some("xterm-kitty" | "xterm-ghostty" | "xterm-rex")
    ) || matches!(env("TERM_PROGRAM").as_deref(), Some("ghostty" | "rex"))
        || (set("KITTY_WINDOW_ID") && !set("TERM_PROGRAM"))
}

/// Whether kitty graphics images written to the output reach a terminal that
/// draws them.
fn kitty_graphics(env: &impl Fn(&str) -> Option<String>) -> bool {
    let set = |name| env(name).is_some_and(|value| !value.is_empty());
    let term = env("TERM").unwrap_or_default();
    // tmux, GNU screen and Zellij don't pass the images on. Past SSH, only
    // `TERM` tells.
    let multiplexer = set("TMUX")
        || set("STY")
        || set("ZELLIJ")
        || term.starts_with("tmux")
        || term.starts_with("screen");
    // These answer kitty's graphics query but don't draw Unicode placeholders,
    // as ratatui-image also found.
    let no_placeholders = set("WEZTERM_EXECUTABLE")
        || set("KONSOLE_VERSION")
        || env("TERM_PROGRAM").as_deref() == Some("WarpTerminal");
    placeholder_terminal(env) && !multiplexer && !no_placeholders
}

impl Default for Capabilities {
    fn default() -> Self {
        Self::detect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_capabilities_detection() {
        // Just verify detection completes without panicking
        let _caps = Capabilities::detect();
    }

    #[test]
    fn test_unicode_detection() {
        // Just test that detection runs without panicking
        // Actual value depends on environment
        let _has_unicode = Capabilities::detect_unicode();
    }

    #[test]
    fn test_osc8_detection() {
        // Just test that detection runs without panicking
        // Actual value depends on environment
        let _has_osc8 = Capabilities::detect_osc8();
    }

    /// An environment holding only `vars`.
    fn env<'a>(vars: &'a [(&str, &str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            vars.iter()
                .find(|(key, _value)| *key == name)
                .map(|(_key, value)| (*value).to_string())
        }
    }

    #[test]
    fn rex_supports_osc8_links() {
        assert!(osc8_links(&env(&[("TERM", "xterm-rex")])));
        assert!(osc8_links(&env(&[
            ("TERM", "xterm-256color"),
            ("TERM_PROGRAM", "rex")
        ])));
    }

    #[test]
    fn ghostty_and_kitty_support_osc8_links_with_a_generic_term() {
        assert!(osc8_links(&env(&[
            ("TERM", "xterm-256color"),
            ("TERM_PROGRAM", "ghostty")
        ])));
        assert!(osc8_links(&env(&[
            ("TERM", "xterm-256color"),
            ("KITTY_WINDOW_ID", "1")
        ])));
    }

    #[test]
    fn osc8_links_need_a_known_terminal() {
        assert!(osc8_links(&env(&[("TERM", "xterm-kitty")])));
        assert!(!osc8_links(&env(&[("TERM", "xterm-256color")])));
        assert!(!osc8_links(&env(&[
            ("TERM", "xterm-256color"),
            ("TERM_PROGRAM", "rexx")
        ])));
    }

    #[test]
    fn kitty_ghostty_and_rex_show_images() {
        for term in ["xterm-kitty", "xterm-ghostty", "xterm-rex"] {
            assert!(kitty_graphics(&env(&[("TERM", term)])), "{term}");
        }
    }

    #[test]
    fn ghostty_and_rex_show_images_with_a_generic_term() {
        // Ghostty's `ssh-env` sends this pair to the remote host.
        for program in ["ghostty", "rex"] {
            assert!(
                kitty_graphics(&env(&[
                    ("TERM", "xterm-256color"),
                    ("TERM_PROGRAM", program)
                ])),
                "{program}"
            );
        }
    }

    #[test]
    fn kitty_shows_images_with_a_generic_term() {
        assert!(kitty_graphics(&env(&[
            ("TERM", "xterm-256color"),
            ("KITTY_WINDOW_ID", "1")
        ])));
    }

    #[test]
    fn a_terminal_started_from_kitty_shows_no_images() {
        // VS Code inherits KITTY_WINDOW_ID but names itself.
        assert!(!kitty_graphics(&env(&[
            ("TERM", "xterm-256color"),
            ("TERM_PROGRAM", "vscode"),
            ("KITTY_WINDOW_ID", "1")
        ])));
    }

    #[test]
    fn unknown_terminals_show_no_images() {
        for vars in [
            &[][..],
            &[("TERM", "xterm-256color")],
            &[("TERM", "xterm-kitty-custom")],
            &[("TERM", "xterm-256color"), ("TERM_PROGRAM", "rexx")],
            &[("TERM", "xterm-256color"), ("KITTY_WINDOW_ID", "")],
        ] {
            assert!(!kitty_graphics(&env(vars)), "{vars:?}");
        }
    }

    #[test]
    fn multiplexers_show_no_images() {
        for multiplexer in [
            ("TMUX", "/tmp/tmux-1000/default,1,0"),
            ("STY", "1.pts-0.host"),
            ("ZELLIJ", "0"),
        ] {
            assert!(
                !kitty_graphics(&env(&[("TERM", "xterm-kitty"), multiplexer])),
                "{multiplexer:?}"
            );
        }
        // Over SSH only TERM tells, and TERM_PROGRAM if it was sent along.
        for term in ["tmux-256color", "screen-256color", "screen.xterm-256color"] {
            assert!(
                !kitty_graphics(&env(&[("TERM", term), ("TERM_PROGRAM", "ghostty")])),
                "{term}"
            );
        }
    }

    #[test]
    fn empty_variables_count_as_unset() {
        assert!(kitty_graphics(&env(&[
            ("TERM", "xterm-kitty"),
            ("TMUX", ""),
            ("WEZTERM_EXECUTABLE", "")
        ])));
    }

    #[test]
    fn terminals_that_cannot_draw_placeholders_show_no_images() {
        // They answer kitty's graphics query, but don't draw Unicode placeholders.
        for other in [
            ("WEZTERM_EXECUTABLE", "/usr/bin/wezterm-gui"),
            ("KONSOLE_VERSION", "230804"),
            ("TERM_PROGRAM", "WarpTerminal"),
        ] {
            assert!(
                !kitty_graphics(&env(&[("TERM", "xterm-kitty"), other])),
                "{other:?}"
            );
        }
    }
}

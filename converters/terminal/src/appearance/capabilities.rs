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
    /// [`Capabilities::detect`] leaves this off because only the terminal can
    /// answer it. Set it from `query_kitty_graphics()`.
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
        let var = |name| std::env::var(name).unwrap_or_default();
        osc8_links(&var("TERM"), &var("TERM_PROGRAM"))
    }
}

/// Whether the terminal named by `TERM` and `TERM_PROGRAM` is known to support
/// OSC 8 hyperlinks. Terminals cannot be asked, so unknown ones get none.
fn osc8_links(term: &str, program: &str) -> bool {
    let term = term.to_lowercase();
    term.contains("kitty")
        || term.contains("wezterm")
        || term.contains("ghostty")
        || term.contains("iterm")
        || term.contains("gnome")
        || term.contains("konsole")
        || term.contains("alacritty")
        || term.contains("foot")
        || term == "xterm-rex"
        || program == "rex"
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

    #[test]
    fn rex_supports_osc8_links() {
        assert!(osc8_links("xterm-rex", ""));
        assert!(osc8_links("xterm-256color", "rex"));
    }

    #[test]
    fn osc8_links_need_a_known_terminal() {
        assert!(osc8_links("xterm-kitty", ""));
        assert!(!osc8_links("xterm-256color", ""));
        assert!(!osc8_links("xterm-256color", "rexx"));
    }
}

//! Asks the terminal whether it displays kitty graphics images.
//!
//! The graphics query is followed by a primary device attributes request.
//! Every terminal answers that request, and in order, so its reply ends the
//! wait: a graphics `OK` before it means the protocol is supported. tmux and
//! screen answer the request themselves and drop the graphics query.

/// Image id of the query. A query stores nothing, so any id works.
#[cfg(any(unix, test))]
const QUERY_ID: &str = "i=31";

/// A 1×1 RGB graphics query, then the device attributes request.
#[cfg(unix)]
const QUERY: &[u8] = b"\x1b_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\x1b\\\x1b[c";

/// What the terminal's reply to the query says so far.
#[cfg(any(unix, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reply {
    /// The device attributes reply hasn't arrived yet.
    Pending,
    /// The terminal answered.
    Complete { kitty_graphics: bool },
}

/// Ask the controlling terminal whether it displays kitty graphics images
/// through Unicode placeholders.
///
/// The question and its answer go through `/dev/tty`, so it works while stdin
/// holds a document. Without a reply it gives up after a second. Background
/// jobs, Windows, and terminals known to answer the query without drawing
/// placeholders get `false` without asking.
///
/// Call it before anything else reads terminal input, such as a pager. Keys
/// typed while it waits are consumed.
#[must_use]
pub fn query_kitty_graphics() -> bool {
    if !draws_placeholders(|name| std::env::var(name).ok()) {
        return false;
    }
    #[cfg(unix)]
    {
        tty::query().unwrap_or_else(|error| {
            tracing::debug!(%error, "Could not ask the terminal about kitty graphics");
            false
        })
    }
    #[cfg(not(unix))]
    {
        false
    }
}

/// Read the terminal's reply to [`QUERY`] from the bytes received so far.
#[cfg(any(unix, test))]
fn read_reply(bytes: &[u8]) -> Reply {
    match device_attributes_end(bytes) {
        None => Reply::Pending,
        Some(end) => Reply::Complete {
            kitty_graphics: graphics_ok(bytes.get(..end).unwrap_or_default()),
        },
    }
}

/// The index just past the first device attributes reply,
/// `ESC [ ? <digits and semicolons> c`.
#[cfg(any(unix, test))]
fn device_attributes_end(bytes: &[u8]) -> Option<usize> {
    let mut start = 0;
    while let Some(offset) = find(bytes.get(start..)?, b"\x1b[?") {
        let parameters = start + offset + 3;
        let rest = bytes.get(parameters..)?;
        let length = rest
            .iter()
            .take_while(|byte| byte.is_ascii_digit() || **byte == b';')
            .count();
        match rest.get(length) {
            Some(b'c') => return Some(parameters + length + 1),
            Some(_other) => start = parameters,
            None => return None,
        }
    }
    None
}

/// Whether `bytes` hold `ESC _ G <keys> ; OK ESC \` for the query's image id.
#[cfg(any(unix, test))]
fn graphics_ok(bytes: &[u8]) -> bool {
    let mut rest = bytes;
    while let Some(start) = find(rest, b"\x1b_G") {
        let body = rest.get(start + 3..).unwrap_or_default();
        let Some(end) = find(body, b"\x1b\\") else {
            return false;
        };
        let answer = std::str::from_utf8(body.get(..end).unwrap_or_default())
            .ok()
            .and_then(|answer| answer.split_once(';'));
        if let Some((keys, message)) = answer
            && message == "OK"
            && keys.split(',').any(|key| key == QUERY_ID)
        {
            return true;
        }
        rest = body.get(end + 2..).unwrap_or_default();
    }
    false
}

#[cfg(any(unix, test))]
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// Whether the terminal may draw Unicode placeholders, judged by the
/// environment variables of terminals that answer the query without drawing
/// them (as ratatui-image also found).
fn draws_placeholders(env: impl Fn(&str) -> Option<String>) -> bool {
    let set = |name| env(name).is_some_and(|value| !value.is_empty());
    !(set("WEZTERM_EXECUTABLE")
        || set("KONSOLE_VERSION")
        || env("TERM_PROGRAM").as_deref() == Some("WarpTerminal"))
}

#[cfg(unix)]
mod tty {
    use std::{
        fs::{File, OpenOptions},
        io::{self, Read as _, Write as _},
        time::{Duration, Instant},
    };

    use rustix::termios::{self, OptionalActions, SpecialCodeIndex, Termios};

    use super::{QUERY, Reply, read_reply};

    /// How long to wait for a terminal that doesn't answer.
    const TIMEOUT: Duration = Duration::from_secs(1);

    /// More than any reply to the query; the rest is other input.
    const MAX_REPLY: usize = 4096;

    /// Restores the terminal's settings when dropped.
    struct RawMode<'tty> {
        tty: &'tty File,
        saved: Termios,
    }

    impl Drop for RawMode<'_> {
        fn drop(&mut self) {
            if let Err(error) = termios::tcsetattr(self.tty, OptionalActions::Now, &self.saved) {
                tracing::warn!(%error, "Could not restore the terminal settings");
            }
        }
    }

    pub(super) fn query() -> io::Result<bool> {
        let tty = OpenOptions::new().read(true).write(true).open("/dev/tty")?;
        // The kernel stops a background job that reads or reconfigures the
        // terminal, so only the foreground job asks.
        if termios::tcgetpgrp(&tty)? != rustix::process::getpgrp() {
            return Ok(false);
        }
        let saved = termios::tcgetattr(&tty)?;
        let mut raw = saved.clone();
        raw.make_raw();
        // Each read returns after 100 ms without input.
        raw.special_codes[SpecialCodeIndex::VMIN] = 0;
        raw.special_codes[SpecialCodeIndex::VTIME] = 1;
        termios::tcsetattr(&tty, OptionalActions::Now, &raw)?;
        let _raw_mode = RawMode { tty: &tty, saved };

        (&tty).write_all(QUERY)?;
        let deadline = Instant::now() + TIMEOUT;
        let mut reply = Vec::new();
        let mut buffer = [0; 256];
        while Instant::now() < deadline && reply.len() < MAX_REPLY {
            let read = (&tty).read(&mut buffer)?;
            reply.extend_from_slice(buffer.get(..read).unwrap_or_default());
            if let Reply::Complete { kitty_graphics } = read_reply(&reply) {
                return Ok(kitty_graphics);
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::{Reply, draws_placeholders, read_reply};

    const SUPPORTED: Reply = Reply::Complete {
        kitty_graphics: true,
    };
    const UNSUPPORTED: Reply = Reply::Complete {
        kitty_graphics: false,
    };

    #[test]
    fn graphics_ok_before_device_attributes_means_supported() {
        // Rex's reply, recorded from a Rex terminal.
        assert_eq!(read_reply(b"\x1b_Gi=31;OK\x1b\\\x1b[?62;22c"), SUPPORTED);
    }

    #[test]
    fn device_attributes_alone_means_unsupported() {
        // tmux answers device attributes itself and drops the graphics query.
        assert_eq!(read_reply(b"\x1b[?1;2c"), UNSUPPORTED);
    }

    #[test]
    fn graphics_error_means_unsupported() {
        assert_eq!(
            read_reply(b"\x1b_Gi=31;ENOTSUPPORTED:no\x1b\\\x1b[?62c"),
            UNSUPPORTED
        );
    }

    #[test]
    fn graphics_ok_for_another_image_is_ignored() {
        assert_eq!(read_reply(b"\x1b_Gi=7;OK\x1b\\\x1b[?62c"), UNSUPPORTED);
    }

    #[test]
    fn reply_is_pending_until_device_attributes_end() {
        assert_eq!(read_reply(b""), Reply::Pending);
        assert_eq!(read_reply(b"\x1b_Gi=31;OK\x1b\\"), Reply::Pending);
        assert_eq!(read_reply(b"\x1b_Gi=31;OK\x1b\\\x1b[?62;2"), Reply::Pending);
    }

    #[test]
    fn other_input_around_the_reply_is_skipped() {
        // Typed keys and a kitty keyboard reply, `CSI ? flags u`, are not the
        // device attributes reply.
        assert_eq!(
            read_reply(b"ab\x1b[A\x1b[?1u\x1b_Gi=31;OK\x1b\\\x1b[?62;22c"),
            SUPPORTED
        );
        assert_eq!(read_reply(b"\x1b[?1u\x1b[?62c"), UNSUPPORTED);
    }

    fn env<'a>(vars: &'a [(&str, &str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            vars.iter()
                .find(|(key, _value)| *key == name)
                .map(|(_key, value)| (*value).to_string())
        }
    }

    #[test]
    fn terminals_that_answer_without_placeholders_are_refused() {
        assert!(!draws_placeholders(env(&[(
            "WEZTERM_EXECUTABLE",
            "/usr/bin/wezterm-gui"
        )])));
        assert!(!draws_placeholders(env(&[("KONSOLE_VERSION", "230804")])));
        assert!(!draws_placeholders(env(&[(
            "TERM_PROGRAM",
            "WarpTerminal"
        )])));
    }

    #[test]
    fn other_terminals_are_asked() {
        assert!(draws_placeholders(env(&[])));
        assert!(draws_placeholders(env(&[("TERM_PROGRAM", "rex")])));
        assert!(draws_placeholders(env(&[("WEZTERM_EXECUTABLE", "")])));
    }
}

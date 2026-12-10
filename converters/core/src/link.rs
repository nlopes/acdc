//! Link destinations and fallback labels.

use std::fmt::Write as _;

use acdc_parser::ast::MailtoRef;
pub use acdc_parser::link::{autolink_fallback, link_fallback, mailto_fallback};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

const MAILTO_COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// Build a mailto destination from its address and positional subject/body.
///
/// Accepts typed email links and existing references to email-link owners.
///
/// Keep the original target for the visible fallback. Encode query values here,
/// after the parser has restored passthroughs, and leave output escaping to the
/// converter. Unlike Asciidoctor, this preserves literal ampersands and extends
/// an existing query without introducing a second question mark.
#[must_use]
pub fn mailto_target<'doc>(mailto: impl Into<MailtoRef<'doc>>) -> String {
    let mailto = mailto.into();
    let mut target = mailto.target().to_string();
    if !target.starts_with("mailto:") {
        target.insert_str(0, "mailto:");
    }
    if let Some(subject) = mailto.subject() {
        // Positional arguments override matching headers in an existing query;
        // other headers retain their original spelling and encoding.
        if let Some((address, query)) = target.split_once('?') {
            let query = query
                .split('&')
                .filter(|field| {
                    let name = field.split_once('=').map_or(*field, |(name, _)| name);
                    let name = percent_decode_str(name).decode_utf8_lossy();
                    !(field.is_empty()
                        || name.eq_ignore_ascii_case("subject")
                        || mailto.body().is_some() && name.eq_ignore_ascii_case("body"))
                })
                .collect::<Vec<_>>()
                .join("&");
            target = if query.is_empty() {
                address.to_string()
            } else {
                format!("{address}?{query}")
            };
        }
        let separator = if target.contains('?') { "&" } else { "?" };
        let _ = write!(
            target,
            "{separator}subject={}",
            utf8_percent_encode(subject, MAILTO_COMPONENT)
        );
        if let Some(body) = mailto.body() {
            // RFC 6068 requires CRLF for message-body line breaks.
            let body = body.replace("\r\n", "\n").replace(['\r', '\n'], "\r\n");
            let _ = write!(
                target,
                "&body={}",
                utf8_percent_encode(&body, MAILTO_COMPONENT)
            );
        }
    }
    target
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mailto_queries_preserve_other_headers_and_replace_matching_headers()
    -> Result<(), Box<dyn std::error::Error>> {
        for (source, expected) in [
            (
                "mailto:a@example.org?cc=b@example.org&[Mail,New]",
                "mailto:a@example.org?cc=b@example.org&subject=New",
            ),
            (
                "mailto:a@example.org?SUBJECT=Old&%62ody=Old&cc=b@example.org[Mail,New,New body]",
                "mailto:a@example.org?cc=b@example.org&subject=New&body=New%20body",
            ),
            (
                "mailto:a@example.org?body=Keep[Mail,New]",
                "mailto:a@example.org?body=Keep&subject=New",
            ),
            (
                "mailto:a@example.org?subject=Keep[Mail]",
                "mailto:a@example.org?subject=Keep",
            ),
            (
                "mailto:a@example.org?[Mail,New]",
                "mailto:a@example.org?subject=New",
            ),
            (
                "mailto:a@example.org[Mail,Subject,\"First\nsecond\"]",
                "mailto:a@example.org?subject=Subject&body=First%0D%0Asecond",
            ),
        ] {
            let parsed = acdc_parser::parse_inline(source, &acdc_parser::Options::default())?;
            let mut inlines = parsed
                .content()
                .inlines()
                .map(acdc_parser::ast::InlineRef::kind);
            let (Some(acdc_parser::ast::InlineKind::Mailto(mailto)), None) =
                (inlines.next(), inlines.next())
            else {
                return Err(format!("expected mailto: {source}").into());
            };
            assert_eq!(mailto_target(mailto), expected, "{source}");
        }
        Ok(())
    }
}

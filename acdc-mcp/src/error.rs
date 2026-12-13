pub(super) type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error("{0}")]
    Input(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Parse(#[from] acdc_parser::Error),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("request cancelled")]
    Cancelled,
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn messages_include_parser_causes_once() {
        let error = Error::from(acdc_parser::Error::from(std::io::Error::other(
            "disk unplugged",
        )));
        assert_eq!(
            acdc_parser::error_message(&error),
            "I/O error: disk unplugged"
        );
    }
}

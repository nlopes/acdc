use std::{
    io::{self, BufRead, BufReader},
    net::TcpStream,
    time::Duration,
};

pub(super) fn read_request_headers(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    // Accepted sockets can inherit the listener's nonblocking mode. Closing
    // with unread request bytes can reset the connection on Windows.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    let mut reader = BufReader::new(stream);
    let mut headers = Vec::new();
    while reader.read_until(b'\n', &mut headers)? != 0 {
        if headers.ends_with(b"\r\n\r\n") {
            return Ok(headers);
        }
    }
    Err(io::Error::new(
        io::ErrorKind::UnexpectedEof,
        "request ended before its headers",
    ))
}

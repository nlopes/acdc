//! Keys typed while acdc renders reach the pager.
//!
//! Deciding whether the terminal shows images must not read the terminal: a
//! `q` typed before `less` starts belongs to `less`.

#![cfg(all(unix, feature = "terminal-images"))]

use std::{
    error::Error,
    fs::{self, File},
    io::{self, Read as _, Write as _},
    os::fd::OwnedFd,
    process::{Child, Command, ExitStatus},
    thread,
    time::{Duration, Instant},
};

/// How long `less` gets to quit. It takes this long only when the key it
/// waits for never arrives.
const TIMEOUT: Duration = Duration::from_secs(10);

const PIXEL: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="red"/></svg>"#;

#[test]
fn pager_receives_a_key_typed_before_it_starts() -> Result<(), Box<dyn Error>> {
    if !on_path("less") {
        eprintln!("skipping: less is not on PATH");
        return Ok(());
    }
    let directory = tempfile::tempdir()?;
    fs::write(directory.path().join("pixel.svg"), PIXEL)?;
    let document = directory.path().join("long.adoc");
    // Taller than the terminal, so `less -F` waits for a key.
    fs::write(
        &document,
        format!(
            "image::pixel.svg[Pixel]\n\n{}",
            "A paragraph.\n\n".repeat(100)
        ),
    )?;

    let (pty, pts) = pty_process::blocking::open()?;
    pty.resize(pty_process::Size::new(24, 80))?;
    let mut command = pty_process::blocking::Command::new(env!("CARGO_BIN_EXE_acdc"))
        .args(["convert", "--backend", "terminal", "--out-file", "-"])
        .arg(&document)
        // Rex shows images in `auto`, and every `less` knows `xterm`.
        .env("TERM", "xterm")
        .env("TERM_PROGRAM", "rex")
        .env("LESSSECURE", "1")
        .env("LESSHISTFILE", "-");
    // The default pager, `less -FRX`, without the user's settings.
    for name in [
        "ACDC_LOG",
        "PAGER",
        "LESS",
        "LESSOPEN",
        "LESSCLOSE",
        "LESSKEY",
        "LESSKEYIN",
        "TMUX",
        "STY",
        "ZELLIJ",
        "WEZTERM_EXECUTABLE",
        "KONSOLE_VERSION",
    ] {
        command = command.env_remove(name);
    }
    let mut child = command.spawn(pts)?;
    // Typed while acdc starts and renders, long before the pager runs.
    (&pty).write_all(b"q")?;

    let master = File::from(OwnedFd::from(pty));
    let output = thread::spawn(move || drain(master));
    let status = wait(&mut child)?;
    let output = output.join().unwrap_or_default();
    assert!(
        status.is_some_and(|status| status.success()),
        "less did not quit on the q typed before it started ({status:?}):\n{}",
        String::from_utf8_lossy(&output)
    );
    // The image went to the terminal, so `auto` took the image path.
    assert!(
        output.windows(3).any(|window| window == b"\x1b_G"),
        "no kitty graphics command in the output:\n{}",
        String::from_utf8_lossy(&output)
    );
    Ok(())
}

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|directory| directory.join(program).is_file())
    })
}

/// Everything written to the terminal, until every process has closed it.
fn drain(mut master: File) -> Vec<u8> {
    let mut output = Vec::new();
    let mut buffer = [0; 4096];
    // Linux reports EIO once the terminal is closed; macOS reports end of file.
    while let Ok(read @ 1..) = master.read(&mut buffer) {
        output.extend_from_slice(buffer.get(..read).unwrap_or_default());
    }
    output
}

/// The cli's exit status, or `None` if it was still running at [`TIMEOUT`].
fn wait(child: &mut Child) -> io::Result<Option<ExitStatus>> {
    let deadline = Instant::now() + TIMEOUT;
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        thread::sleep(Duration::from_millis(20));
    }
    // The cli leads its own session and the pager is in its process group.
    let group = format!("-{}", child.id());
    Command::new("kill")
        .args(["-KILL", "--", &group])
        .status()?;
    child.wait()?;
    Ok(None)
}

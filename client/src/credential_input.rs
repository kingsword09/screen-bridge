//! Bounded, non-echoing input for credentials provided by a local launcher.
use anyhow::{bail, Context, Result};
use std::io::BufRead;

pub fn read_stdin_password() -> Result<String> {
    use std::io::IsTerminal;

    let stdin = std::io::stdin();
    read_password_from(stdin.lock(), stdin.is_terminal())
}

fn read_password_from(reader: impl BufRead, is_terminal: bool) -> Result<String> {
    if is_terminal {
        bail!("password stdin must be redirected; interactive terminal input may echo the secret");
    }
    read_password(reader)
}

pub fn read_password(reader: impl BufRead) -> Result<String> {
    let mut value = String::new();
    reader.take(4097).read_line(&mut value).context("could not read viewer credential from stdin")?;
    if value.len() > 4096 {
        bail!("viewer credential from stdin exceeds the length limit");
    }
    if value.ends_with('\n') {
        value.pop();
        if value.ends_with('\r') { value.pop(); }
    }
    if value.is_empty() || value.contains(['\0', '\r']) {
        bail!("viewer credential from stdin is empty or invalid");
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn accepts_one_line_without_stripping_significant_spaces() {
        assert_eq!(read_password(Cursor::new(b" a b \r\nignored")).unwrap(), " a b ");
        assert_eq!(read_password(Cursor::new(b"no-newline")).unwrap(), "no-newline");
    }

    #[test]
    fn rejects_empty_control_characters_and_oversized_input_without_echoing_it() {
        for bytes in [b"".as_slice(), b"\n", b"private\0value\n", b"private\rvalue\n"] {
            let error = read_password(Cursor::new(bytes)).unwrap_err().to_string();
            assert!(!error.contains("private"));
        }
        assert!(read_password(Cursor::new(vec![b'x'; 4097])).is_err());
    }

    #[test]
    fn terminal_input_is_rejected_before_reading_or_echoing_a_password() {
        let error = read_password_from(Cursor::new(b"private-marker\n"), true)
            .unwrap_err()
            .to_string();
        assert!(error.contains("terminal"));
        assert!(!error.contains("private-marker"));
    }
}

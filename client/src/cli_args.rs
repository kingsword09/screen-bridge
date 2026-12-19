//! Viewer argument boundaries shared by the configuration pre-scan and the main parser.
//! Values are consumed even when they look like options: a password or dump filename may be
//! the literal `--config-dir`, and must never redirect the configuration directory.

use std::{path::PathBuf, slice};

pub struct Argument<'a> {
    pub name: &'a str,
    pub value: Option<&'a str>,
}

pub struct ViewerArgs<'a> {
    args: slice::Iter<'a, String>,
}

impl<'a> ViewerArgs<'a> {
    pub fn new(args: &'a [String]) -> Self {
        Self { args: args.iter() }
    }
}

impl<'a> Iterator for ViewerArgs<'a> {
    type Item = Argument<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let name = self.args.next()?.as_str();
        let value = if takes_value(name) {
            self.args.next().map(String::as_str)
        } else {
            None
        };
        Some(Argument { name, value })
    }
}

/// Refuse a secret-bearing argv option before any config selection or connection setup.
/// `ViewerArgs` still consumes its value so an option-shaped password cannot redirect parsing.
pub fn reject_argv_password(args: &[String]) -> Result<(), &'static str> {
    if ViewerArgs::new(args).any(|argument| argument.name == "--password") {
        Err("--password is not accepted from argv; use --password-stdin")
    } else {
        Ok(())
    }
}

fn takes_value(name: &str) -> bool {
    matches!(
        name,
        "--port"
            | "--password"
            | "--config-dir"
            | "--res"
            | "--width"
            | "--height"
            | "--fps"
            | "--bitrate"
            | "--codec"
            | "--display"
            | "--screen"
            | "--signal-url"
            | "--invite"
            | "--network-path"
            | "--dump"
            | "--seconds"
    )
}

fn is_switch(name: &str) -> bool {
    matches!(
        name,
        "--password-stdin"
            | "--no-audio"
            | "--no-clipboard"
            | "--cursor-in-video"
            | "--no-swap-ctrl-cmd"
            | "--fullscreen"
            | "--vsync"
            | "--headless"
    )
}

/// Find the last configuration directory that the viewer parser can actually reach.
/// Compute the selection before applying it, so a missing later path cannot leave a partial
/// process configuration override behind.
pub fn config_dir(args: &[String]) -> Result<Option<PathBuf>, &'static str> {
    let mut directory = None;
    for arg in ViewerArgs::new(args) {
        match arg.name {
            "--config-dir" => {
                let value = arg
                    .value
                    .filter(|value| !value.is_empty())
                    .ok_or("--config-dir needs a path")?;
                directory = Some(PathBuf::from(value));
            }
            // The main parser returns at these options; later arguments have no effect.
            "-h" | "--help" | "--discover" => break,
            name if name.starts_with('-') && !takes_value(name) && !is_switch(name) => break,
            _ => {}
        }
    }
    Ok(directory)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn option_values_cannot_become_configuration_flags() {
        for option in [
            "--password",
            "--port",
            "--res",
            "--width",
            "--height",
            "--fps",
            "--bitrate",
            "--codec",
            "--display",
            "--screen",
            "--signal-url",
            "--invite",
            "--network-path",
            "--dump",
            "--seconds",
        ] {
            assert_eq!(
                config_dir(&args(&[option, "--config-dir"])),
                Ok(None),
                "{option}"
            );
            assert_eq!(
                config_dir(&args(&[option, "--config-dir", "host"])),
                Ok(None),
                "{option}",
            );
        }
    }

    #[test]
    fn argv_password_is_rejected_without_echoing_its_value() {
        let error = reject_argv_password(&args(&[
            "host",
            "--password",
            "private-marker",
        ]))
        .unwrap_err();
        assert!(error.contains("--password-stdin"));
        assert!(!error.contains("private-marker"));
        assert!(reject_argv_password(&args(&[
            "host",
            "--password-stdin"
        ]))
        .is_ok());
        // A literal option-shaped value remains a value, not an argv password flag.
        assert!(reject_argv_password(&args(&["--dump", "--password"]))
            .is_ok());
    }

    #[test]
    fn real_config_flag_is_found_after_an_option_shaped_value() {
        assert_eq!(
            config_dir(&args(&[
                "--password",
                "--config-dir",
                "--config-dir",
                "isolated",
                "host"
            ])),
            Ok(Some(PathBuf::from("isolated"))),
        );
    }

    #[test]
    fn stdin_password_does_not_consume_configuration_flag() {
        assert_eq!(
            config_dir(&args(&[
                "host",
                "--password-stdin",
                "--config-dir",
                "temporary config",
                "--headless"
            ])),
            Ok(Some(PathBuf::from("temporary config"))),
        );
    }

    #[test]
    fn config_paths_are_consumed_once_and_last_explicit_directory_wins() {
        assert_eq!(
            config_dir(&args(&["--config-dir", "--config-dir", "host"])),
            Ok(Some(PathBuf::from("--config-dir"))),
        );
        assert_eq!(
            config_dir(&args(&[
                "--config-dir",
                "first",
                "host",
                "--config-dir",
                "last"
            ])),
            Ok(Some(PathBuf::from("last"))),
        );
    }

    #[test]
    fn missing_or_empty_config_path_is_rejected_without_echoing_values() {
        for values in [
            vec!["host", "--config-dir"],
            vec!["--config-dir", ""],
            vec!["--config-dir", "first", "--config-dir"],
        ] {
            assert_eq!(config_dir(&args(&values)), Err("--config-dir needs a path"));
        }
    }

    #[test]
    fn flags_after_parser_exit_or_unknown_option_cannot_redirect_config() {
        for early_exit in ["--help", "-h", "--discover", "--unknown"] {
            assert_eq!(
                config_dir(&args(&[early_exit, "--config-dir", "unreachable"])),
                Ok(None),
            );
        }
    }
}

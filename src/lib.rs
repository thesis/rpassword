//! This library makes it easy to read passwords in a console application on all platforms, Unix,
//! Windows, WASM, etc.
//!
//! Here's how you can read a password:
//! ```no_run
//! use rpassword::Expose;
//! let password = rpassword::read_password().unwrap();
//! println!("Your password is {}", password.expose());
//! ```
//!
//! You can also prompt for a password:
//! ```no_run
//! use rpassword::Expose;
//! let password = rpassword::prompt_password("Your password: ").unwrap();
//! println!("Your password is {}", password.expose());
//! ```
//!
//! For testing or custom use-cases, you can use `read_password_with_config` and `prompt_password_with_config`:
//! ```
//! use rpassword::Expose;
//!
//! let config = rpassword::ConfigBuilder::new()
//!     // Default input is the console, but we can pass any file path or raw data
//!     .input_data("my-password\n")
//!     // Default output is the console, but we can also discard it
//!     .output_discard()
//!     // Default behavior is to hide the password as it's being typed, but we can change that
//!     .password_feedback_mask('*')
//!     .build();
//!
//! let password = rpassword::read_password_with_config(config).unwrap();
//! println!("Your password is {}", password.expose());
//! ```

use std::io;

mod config;
mod feedback;
mod locked;

#[cfg(all(target_family = "unix", not(target_family = "wasm")))]
mod unix;
#[cfg(all(target_family = "unix", not(target_family = "wasm")))]
use unix::*;

#[cfg(target_family = "windows")]
mod windows;
#[cfg(target_family = "windows")]
use windows::*;

mod utf8;
#[cfg(target_family = "wasm")]
mod wasm;

#[cfg(target_family = "wasm")]
use wasm::*;

use crate::config::PasswordFeedback;
use crate::feedback::FeedbackState;
pub use config::{Config, ConfigBuilder};
pub use shrouded::{Expose, ShroudedString};

const BACKSPACE: char = '\x08';
const DEL: char = '\x7F';
const CTRL_C: char = '\x03';
const CTRL_D: char = '\x04';
const CTRL_U: char = '\x15';
const CTRL_W: char = '\x17';
const ESC: char = '\x1B';

trait RawPasswordInput {
    fn needs_terminal_configuration(&self) -> bool;
    fn apply_terminal_configuration(&mut self) -> io::Result<()>;
    fn read_char(&mut self) -> std::io::Result<char>;
    fn write_output(&mut self, output: &str) -> std::io::Result<()>;
    fn send_signal_sigint(&mut self) -> std::io::Result<()>;

    /// Reads a password from the console using the given config
    fn read_password(
        &mut self,
        password_feedback: PasswordFeedback,
    ) -> std::io::Result<ShroudedString> {
        if self.needs_terminal_configuration() {
            self.apply_terminal_configuration()?;
        }

        let mut state = FeedbackState::new(password_feedback, self.needs_terminal_configuration())?;

        loop {
            let c = match self.read_char() {
                Ok(c) => c,
                Err(e) => {
                    if e.kind() == std::io::ErrorKind::UnexpectedEof {
                        break;
                    }
                    return Err(e);
                }
            };
            match c {
                // LF / CR (Enter)
                '\n' | '\r' => {
                    let output = state.finish();
                    if !output.is_empty() {
                        self.write_output(output.as_str())?;
                    }
                    break;
                }
                // Backspace / DEL
                DEL | BACKSPACE => {
                    let output = state.pop_char();
                    if !output.is_empty() {
                        self.write_output(output.as_str())?;
                    }
                }
                // Ctrl-U: clear line
                CTRL_U => {
                    let output = state.clear();
                    if !output.is_empty() {
                        self.write_output(output.as_str())?;
                    }
                }
                // Ctrl-W: clear to last space
                CTRL_W => {
                    let output = state.clear_til_last_space();
                    if !output.is_empty() {
                        self.write_output(output.as_str())?;
                    }
                }
                // Ctrl-C: interrupt
                CTRL_C => {
                    let output = state.abort();
                    if !output.is_empty() {
                        self.write_output(output.as_str())?;
                    }
                    self.send_signal_sigint()?;
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::Interrupted,
                        "interrupted",
                    ));
                }
                // Ctrl-D: EOF when empty
                CTRL_D => {
                    if state.is_empty() {
                        let output = state.abort();
                        self.write_output(output.as_str())?;
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::UnexpectedEof,
                            "unexpected end of file",
                        ));
                    }
                }
                // ESC: consume and discard escape sequence like arrow keys
                ESC => {
                    let c = match self.read_char() {
                        Ok(c) => c,
                        Err(e) => {
                            if e.kind() == std::io::ErrorKind::UnexpectedEof {
                                break;
                            }
                            return Err(e);
                        }
                    };

                    if c == '[' || c == 'O' {
                        // CSI (ESC [) or SS3 (ESC O): read until final byte (0x40-0x7E)
                        loop {
                            let c = match self.read_char() {
                                Ok(c) => c,
                                Err(e) => {
                                    if e.kind() == std::io::ErrorKind::UnexpectedEof {
                                        break;
                                    }
                                    return Err(e);
                                }
                            };
                            if ('\x40'..='\x7E').contains(&c) {
                                break;
                            }
                        }
                    }
                }
                c if !c.is_control() => {
                    let output = state.push_char(c);
                    if !output.is_empty() {
                        self.write_output(output.as_str())?;
                    }
                }
                // Discard unrecognized control characters and invalid input
                _ => {}
            }
        }

        state.into_password()
    }
}

/// Reads a password from TTY using the given config
pub fn read_password_with_config(config: Config<'_>) -> std::io::Result<ShroudedString> {
    let password_feedback = config.password_feedback;
    let mut raw_mode_input = RawModeInput::new(config)?;
    raw_mode_input.read_password(password_feedback)
}

/// Reads a password from the TTY
pub fn read_password() -> std::io::Result<ShroudedString> {
    read_password_with_config(ConfigBuilder::default().build())
}

/// Prompts on the TTY and then reads a password from TTY
pub fn prompt_password(prompt: impl ToString) -> std::io::Result<ShroudedString> {
    prompt_password_with_config(prompt, ConfigBuilder::new().build())
}

/// Prompts and then reads a password using the given config
pub fn prompt_password_with_config(
    prompt: impl ToString,
    config: Config<'_>,
) -> std::io::Result<ShroudedString> {
    let password_feedback = config.password_feedback;
    let mut raw_mode_input = RawModeInput::new(config)?;
    // Before the prompt is shown, so nothing typed at it is echoed.
    if raw_mode_input.needs_terminal_configuration() {
        raw_mode_input.apply_terminal_configuration()?;
    }
    raw_mode_input.write_output(&prompt.to_string())?;
    raw_mode_input.read_password(password_feedback)
}

#[cfg(test)]
mod tests {
    use super::*;
    use shrouded::Expose;
    use std::fs;
    use std::io::{self, Cursor, Write};

    #[test]
    fn test_read_password_with_config_with_input_file() {
        let mut temp_file = tempfile::NamedTempFile::new().unwrap();
        temp_file.write_all(b"password\n").unwrap();
        let path = temp_file.path().to_str().unwrap().to_string();

        let config = ConfigBuilder::new()
            .input_file_path(path.as_str())
            .output_discard()
            .build();

        let result = read_password_with_config(config);
        assert_eq!("password", result.unwrap().expose());
    }

    #[test]
    fn test_read_password_with_config_with_input_cursor() {
        let config = ConfigBuilder::new()
            .input_data("hello world\x7F\x7F\x7F\n")
            .output_discard()
            .build();

        let result = read_password_with_config(config);
        assert_eq!("hello wo", result.unwrap().expose());
    }

    #[test]
    fn test_read_password_with_config_with_input_data_crlf() {
        let config = ConfigBuilder::new()
            .input_data("password\r\n")
            .output_discard()
            .build();

        assert_eq!(
            read_password_with_config(config).unwrap().expose(),
            "password"
        );
    }

    #[test]
    fn test_read_password_with_config_with_input_reader() {
        let mut input = Cursor::new("password\n");
        let config = ConfigBuilder::new()
            .input_reader(&mut input)
            .output_discard()
            .build();

        assert_eq!(
            read_password_with_config(config).unwrap().expose(),
            "password"
        );
    }

    #[test]
    fn test_read_password_with_config_errors_with_missing_input_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing-password.txt");
        let config = ConfigBuilder::new()
            .input_file_path(path.to_str().unwrap())
            .output_discard()
            .build();

        let error = read_password_with_config(config).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn test_prompt_password_with_config_with_input_reader_and_output_writer() {
        let mut input = Cursor::new("password\n");
        let mut output = Cursor::new(Vec::<u8>::new());
        let config = ConfigBuilder::new()
            .input_reader(&mut input)
            .output_writer(&mut output)
            .build();

        let password = prompt_password_with_config("Password: ", config).unwrap();
        assert_eq!(password.expose(), "password");
        assert_eq!(
            String::from_utf8(output.into_inner()).unwrap(),
            "Password: "
        );
    }

    #[test]
    fn test_prompt_password_with_config_with_output_discard() {
        let config = ConfigBuilder::new()
            .input_data("password\n")
            .output_discard()
            .build();

        let password = prompt_password_with_config("Password: ", config).unwrap();
        assert_eq!(password.expose(), "password");
    }

    #[test]
    fn test_prompt_password_with_config_with_output_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prompt-output.txt");
        fs::write(&path, "").unwrap();
        let config = ConfigBuilder::new()
            .input_data("password\n")
            .output_file_path(path.to_str().unwrap())
            .build();

        let password = prompt_password_with_config("Password: ", config).unwrap();
        assert_eq!(password.expose(), "password");
        assert_eq!(fs::read_to_string(&path).unwrap(), "Password: ");
    }

    #[test]
    fn test_prompt_password_with_config_errors_with_missing_output_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing-output.txt");
        let config = ConfigBuilder::new()
            .input_data("password\n")
            .output_file_path(path.to_str().unwrap())
            .build();

        let error = prompt_password_with_config("Password: ", config).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn test_read_password_with_config_feedback_options_preserve_password() {
        let config = ConfigBuilder::new()
            .input_data("password\n")
            .output_discard()
            .password_feedback_hide()
            .build();
        assert_eq!(
            read_password_with_config(config).unwrap().expose(),
            "password"
        );

        let config = ConfigBuilder::new()
            .input_data("password\n")
            .output_discard()
            .password_feedback_mask('*')
            .build();
        assert_eq!(
            read_password_with_config(config).unwrap().expose(),
            "password"
        );

        let config = ConfigBuilder::new()
            .input_data("password\n")
            .output_discard()
            .password_feedback_partial_mask('*', 3)
            .build();
        assert_eq!(
            read_password_with_config(config).unwrap().expose(),
            "password"
        );
    }

    #[test]
    fn test_config_builder_feedback_last_setter_wins() {
        use crate::config::PasswordFeedback;

        let config = ConfigBuilder::new()
            .password_feedback_mask('*')
            .password_feedback_partial_mask('#', 2)
            .build();
        assert_eq!(
            config.password_feedback,
            PasswordFeedback::PartialMask('#', 2)
        );

        let config = ConfigBuilder::new()
            .password_feedback_partial_mask('#', 2)
            .password_feedback_hide()
            .build();
        assert_eq!(config.password_feedback, PasswordFeedback::Hide);
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn test_read_password_with_config_supports_backspace_editing() {
        let config = ConfigBuilder::new()
            .input_data("abc\x08\x08x\n")
            .output_discard()
            .build();
        assert_eq!(read_password_with_config(config).unwrap().expose(), "ax");
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn test_read_password_with_config_supports_ctrl_u_editing() {
        let config = ConfigBuilder::new()
            .input_data("discarded\x15kept\n")
            .output_discard()
            .build();
        assert_eq!(read_password_with_config(config).unwrap().expose(), "kept");
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn test_read_password_with_config_supports_ctrl_w_editing() {
        let config = ConfigBuilder::new()
            .input_data("one two three\x17X\n")
            .output_discard()
            .build();
        assert_eq!(
            read_password_with_config(config).unwrap().expose(),
            "one two X"
        );

        let config = ConfigBuilder::new()
            .input_data("single\x17\n")
            .output_discard()
            .build();
        assert_eq!(read_password_with_config(config).unwrap().expose(), "");
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn test_read_password_with_config_ignores_escape_sequences() {
        let config = ConfigBuilder::new()
            .input_data("abc\x1b[Dd\n")
            .output_discard()
            .build();
        assert_eq!(read_password_with_config(config).unwrap().expose(), "abcd");
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn test_read_password_with_config_handles_ctrl_d() {
        let config = ConfigBuilder::new()
            .input_data("abc\x04def\n")
            .output_discard()
            .build();
        assert_eq!(
            read_password_with_config(config).unwrap().expose(),
            "abcdef"
        );

        let config = ConfigBuilder::new()
            .input_data("\x04")
            .output_discard()
            .build();
        let error = read_password_with_config(config).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn test_read_password_with_config_discards_control_chars_and_keeps_unicode() {
        let config = ConfigBuilder::new()
            .input_data("a\x01b\n")
            .output_discard()
            .build();
        assert_eq!(read_password_with_config(config).unwrap().expose(), "ab");

        let config = ConfigBuilder::new()
            .input_data("pässwörd\n")
            .output_discard()
            .build();
        assert_eq!(
            read_password_with_config(config).unwrap().expose(),
            "pässwörd"
        );
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn test_read_password_with_config_eof_returns_typed_password() {
        let config = ConfigBuilder::new().input_data("").output_discard().build();
        assert_eq!(read_password_with_config(config).unwrap().expose(), "");

        let config = ConfigBuilder::new()
            .input_data("partial")
            .output_discard()
            .build();
        assert_eq!(
            read_password_with_config(config).unwrap().expose(),
            "partial"
        );
    }

    #[cfg(target_family = "wasm")]
    #[test]
    fn test_read_password_with_config_eof_without_newline_errors() {
        for data in ["", "partial"] {
            let config = ConfigBuilder::new()
                .input_data(data)
                .output_discard()
                .build();
            let error = read_password_with_config(config).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
        }
    }

    #[test]
    fn test_config_builder_input_last_setter_wins() {
        let config = ConfigBuilder::new()
            .input_data("first\n")
            .input_data("second\n")
            .output_discard()
            .build();
        assert_eq!(
            read_password_with_config(config).unwrap().expose(),
            "second"
        );

        let mut input = Cursor::new("reader\n");
        let config = ConfigBuilder::new()
            .input_data("data\n")
            .input_reader(&mut input)
            .output_discard()
            .build();
        assert_eq!(
            read_password_with_config(config).unwrap().expose(),
            "reader"
        );

        let mut input = Cursor::new("reader\n");
        let config = ConfigBuilder::new()
            .input_reader(&mut input)
            .input_data("data\n")
            .output_discard()
            .build();
        assert_eq!(read_password_with_config(config).unwrap().expose(), "data");

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("password.txt");
        fs::write(&path, "file\n").unwrap();
        let path = path.to_str().unwrap().to_string();

        let config = ConfigBuilder::new()
            .input_data("data\n")
            .input_file_path(path.as_str())
            .output_discard()
            .build();
        assert_eq!(read_password_with_config(config).unwrap().expose(), "file");

        let config = ConfigBuilder::new()
            .input_file_path(path.as_str())
            .input_data("data\n")
            .output_discard()
            .build();
        assert_eq!(read_password_with_config(config).unwrap().expose(), "data");

        let mut input = Cursor::new("reader\n");
        let config = ConfigBuilder::new()
            .input_file_path(path.as_str())
            .input_reader(&mut input)
            .output_discard()
            .build();
        assert_eq!(
            read_password_with_config(config).unwrap().expose(),
            "reader"
        );

        let mut input = Cursor::new("reader\n");
        let config = ConfigBuilder::new()
            .input_reader(&mut input)
            .input_file_path(path.as_str())
            .output_discard()
            .build();
        assert_eq!(read_password_with_config(config).unwrap().expose(), "file");
    }

    #[test]
    fn test_config_builder_output_last_setter_wins() {
        let mut first = Cursor::new(Vec::<u8>::new());
        let mut second = Cursor::new(Vec::<u8>::new());
        let config = ConfigBuilder::new()
            .input_data("password\n")
            .output_writer(&mut first)
            .output_writer(&mut second)
            .build();
        assert_eq!(
            prompt_password_with_config("Prompt: ", config)
                .unwrap()
                .expose(),
            "password"
        );
        assert!(first.into_inner().is_empty());
        assert_eq!(String::from_utf8(second.into_inner()).unwrap(), "Prompt: ");

        let mut writer = Cursor::new(Vec::<u8>::new());
        let config = ConfigBuilder::new()
            .input_data("password\n")
            .output_writer(&mut writer)
            .output_discard()
            .build();
        assert_eq!(
            prompt_password_with_config("Prompt: ", config)
                .unwrap()
                .expose(),
            "password"
        );
        assert!(writer.into_inner().is_empty());

        let mut writer = Cursor::new(Vec::<u8>::new());
        let config = ConfigBuilder::new()
            .input_data("password\n")
            .output_discard()
            .output_writer(&mut writer)
            .build();
        assert_eq!(
            prompt_password_with_config("Prompt: ", config)
                .unwrap()
                .expose(),
            "password"
        );
        assert_eq!(String::from_utf8(writer.into_inner()).unwrap(), "Prompt: ");

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("prompt-output.txt");
        fs::write(&path, "").unwrap();
        let path = path.to_str().unwrap().to_string();

        let mut writer = Cursor::new(Vec::<u8>::new());
        let config = ConfigBuilder::new()
            .input_data("password\n")
            .output_writer(&mut writer)
            .output_file_path(path.as_str())
            .build();
        assert_eq!(
            prompt_password_with_config("Prompt: ", config)
                .unwrap()
                .expose(),
            "password"
        );
        assert!(writer.into_inner().is_empty());
        assert_eq!(fs::read_to_string(&path).unwrap(), "Prompt: ");

        fs::write(&path, "").unwrap();
        let mut writer = Cursor::new(Vec::<u8>::new());
        let config = ConfigBuilder::new()
            .input_data("password\n")
            .output_file_path(path.as_str())
            .output_writer(&mut writer)
            .build();
        assert_eq!(
            prompt_password_with_config("Prompt: ", config)
                .unwrap()
                .expose(),
            "password"
        );
        assert_eq!(String::from_utf8(writer.into_inner()).unwrap(), "Prompt: ");
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
    }

    #[test]
    fn a_password_that_does_not_fit_is_an_error() {
        let read = |len: usize| {
            let input = format!("{}\n", "é".repeat(len));
            read_password_with_config(
                ConfigBuilder::new()
                    .input_data(input)
                    .output_discard()
                    .build(),
            )
        };
        assert_eq!(read(512).unwrap().expose(), "é".repeat(512));
        assert_eq!(read(513).unwrap_err().kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn clearing_a_password_that_does_not_fit_starts_over() {
        let read = |typed: String| {
            let config = ConfigBuilder::new()
                .input_data(typed)
                .output_discard()
                .build();
            read_password_with_config(config)
        };
        let long = "x".repeat(1025);
        assert_eq!(read(format!("{long}\x15ok\n")).unwrap().expose(), "ok");
        // The characters that did not fit are lost, so this stays an error.
        assert!(read(format!("{long}\x7F\x7F\n")).is_err());
    }
}

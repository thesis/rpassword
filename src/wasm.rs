use crate::RawPasswordInput;
use crate::config::{Config, InputTarget, OutputTarget};
use rtoolbox::fix_line_issues::fix_line_issues;
use std::fs::OpenOptions;
use std::io::{self, BufRead, BufReader, Read, Write};

pub(crate) const DEFAULT_INPUT_PATH: &str = "/dev/stdin";
pub(crate) const DEFAULT_OUTPUT_PATH: &str = "/dev/stdout";

pub(crate) struct RawModeInput<'a> {
    config: Config<'a>,
}

impl<'a> RawModeInput<'a> {
    pub(crate) fn new(config: Config<'a>) -> io::Result<RawModeInput<'a>> {
        Ok(RawModeInput { config })
    }
}

impl RawPasswordInput for RawModeInput<'_> {
    fn needs_terminal_configuration(&self) -> bool {
        false
    }

    fn apply_terminal_configuration(&mut self) -> io::Result<()> {
        Ok(())
    }

    #[allow(unused)]
    fn read_char(&mut self) -> std::io::Result<char> {
        unimplemented!()
    }

    fn read_password(
        &mut self,
        _password_feedback: crate::PasswordFeedback,
    ) -> std::io::Result<crate::ShroudedString> {
        let input: Box<dyn Read + '_> = match &mut self.config.input {
            InputTarget::FilePath(path) => Box::new(OpenOptions::new().read(true).open(path)?),
            InputTarget::Data(data) => Box::new(data),
            InputTarget::Reader(reader) => Box::new(reader),
        };
        let mut reader = BufReader::new(input);
        let mut line = String::new();
        reader.read_line(&mut line)?;
        crate::ShroudedString::new(fix_line_issues(line)?).map_err(io::Error::other)
    }

    fn write_output(&mut self, output: &str) -> std::io::Result<()> {
        match &mut self.config.output {
            OutputTarget::FilePath(path) => {
                let mut file = OpenOptions::new().write(true).open(path)?;
                file.write_all(output.as_bytes())?;
                file.flush()
            }
            OutputTarget::Writer(writer) => {
                writer.write_all(output.as_bytes())?;
                writer.flush()
            }
            OutputTarget::Void => Ok(()),
        }
    }

    fn send_signal_sigint(&mut self) -> io::Result<()> {
        // Not sure what to do with signals on WASM, so just ignore it for now
        Ok(())
    }
}

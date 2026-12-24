//! The command line. Not clap: its own texts cannot be translated.

use crate::Result;
use crate::messages::Msg;

pub(crate) struct Args(Vec<String>);

impl Args {
    pub fn from_env() -> Self {
        let args = std::env::args_os().skip(1);
        Self(args.map(|a| a.to_string_lossy().into_owned()).collect())
    }

    /// Takes `--name value` or `--name=value` from anywhere on the line.
    pub fn option(&mut self, name: &str) -> Result<Option<String>> {
        let with_equals = format!("{name}=");
        for i in 0..self.0.len() {
            if let Some(value) = self.0[i].strip_prefix(&with_equals) {
                let value = value.to_string();
                self.0.remove(i);
                return Ok(Some(value));
            }
            if self.0[i] == name {
                self.0.remove(i);
                if i == self.0.len() {
                    return Err(Msg::MissingValue(name.into()));
                }
                return Ok(Some(self.0.remove(i)));
            }
        }
        Ok(None)
    }

    /// Like [`Args::option`], for an option that has to be there.
    pub fn required_option(&mut self, name: &str) -> Result<String> {
        self.option(name)?
            .ok_or_else(|| Msg::MissingValue(name.into()))
    }

    pub fn next(&mut self) -> Option<String> {
        if self.0.is_empty() {
            None
        } else {
            Some(self.0.remove(0))
        }
    }

    /// The next argument; `what` names it when it is missing.
    pub fn required(&mut self, what: &str) -> Result<String> {
        self.next().ok_or_else(|| Msg::MissingValue(what.into()))
    }

    /// Anything left was not understood, and guessing is not safe as root.
    pub fn done(mut self) -> Result<()> {
        match self.next() {
            Some(unknown) => Err(Msg::UnknownCommand(unknown)),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Args {
        Args(line.split(' ').map(String::from).collect())
    }

    #[test]
    fn options_are_taken_from_anywhere() {
        let mut a = args("--lang tr update --from=/media/usb");
        assert_eq!(a.option("--from"), Ok(Some("/media/usb".into())));
        assert_eq!(a.option("--lang"), Ok(Some("tr".into())));
        assert_eq!(a.option("--key"), Ok(None));
        assert_eq!(a.next().as_deref(), Some("update"));
        assert_eq!(a.done(), Ok(()));
    }

    #[test]
    fn mistakes_are_reported() {
        assert_eq!(
            args("update --from").option("--from"),
            Err(Msg::MissingValue("--from".into()))
        );
        assert_eq!(
            args("--form /media").done(),
            Err(Msg::UnknownCommand("--form".into()))
        );
    }
}

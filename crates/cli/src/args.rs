//! A small std-only argument parser.

/// Parsed command line: positionals, `--name value` options, and flags.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Args {
    /// Non-option arguments, in order. The first is the command.
    pub positionals: Vec<String>,
    /// `(name, value)` in order; repeated options keep every value.
    pub options: Vec<(String, String)>,
    /// Boolean flags that were present, without `--`.
    pub flags: Vec<String>,
}

const VALUE_OPTIONS: &[&str] = &[
    "vault",
    "days",
    "exercise",
    "limit",
    "title",
    "note",
    "scheduled",
    "name",
    "type",
    "primary",
    "secondary",
    "equipment",
    "instructions",
    "base-exercise",
    "target",
    "id",
    "status",
    "target-date",
    "current",
    "from",
    "to",
    "date",
    "routine",
    "goal",
];
const FLAGS: &[&str] = &["json", "strict", "help", "version", "update", "force"];

impl Args {
    /// Splits `argv` (without the program name) into positionals, options,
    /// and flags. `--name=value` and `--name value` are both accepted.
    ///
    /// # Errors
    ///
    /// Returns a message for an unknown option or a missing value.
    pub fn parse<I, S>(argv: I) -> Result<Self, String>
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut args = Args::default();
        let mut iter = argv.into_iter().map(Into::into);
        let mut rest_positional = false;
        while let Some(arg) = iter.next() {
            if rest_positional {
                args.positionals.push(arg);
                continue;
            }
            if arg == "--" {
                rest_positional = true;
                continue;
            }
            if arg == "-h" {
                args.flags.push("help".into());
                continue;
            }
            if arg == "-V" {
                args.flags.push("version".into());
                continue;
            }
            let Some(long) = arg.strip_prefix("--") else {
                if arg.starts_with('-') && arg.len() > 1 {
                    return Err(format!("unknown option `{arg}`"));
                }
                args.positionals.push(arg);
                continue;
            };
            let (name, inline) = match long.split_once('=') {
                Some((name, value)) => (name.to_string(), Some(value.to_string())),
                None => (long.to_string(), None),
            };
            if VALUE_OPTIONS.contains(&name.as_str()) {
                let value = match inline {
                    Some(value) => value,
                    None => iter
                        .next()
                        .ok_or_else(|| format!("--{name} requires a value"))?,
                };
                args.options.push((name, value));
            } else if FLAGS.contains(&name.as_str()) {
                if inline.is_some() {
                    return Err(format!("--{name} does not take a value"));
                }
                args.flags.push(name);
            } else {
                return Err(format!("unknown option `--{name}`"));
            }
        }
        Ok(args)
    }

    /// Whether `--name` was passed.
    pub fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|flag| flag == name)
    }

    /// The last value of `--name`.
    pub fn value(&self, name: &str) -> Option<&str> {
        self.options
            .iter()
            .rev()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    /// Every value of `--name`, in order.
    pub fn values(&self, name: &str) -> Vec<String> {
        self.options
            .iter()
            .filter(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
            .collect()
    }

    /// The last value of `--name`, parsed.
    ///
    /// # Errors
    ///
    /// Returns a message when the value does not parse as `T`.
    pub fn number<T: std::str::FromStr>(&self, name: &str) -> Result<Option<T>, String> {
        match self.value(name) {
            Some(value) => value
                .parse()
                .map(Some)
                .map_err(|_| format!("--{name} must be a non-negative integer, got `{value}`")),
            None => Ok(None),
        }
    }

    /// Rejects options and flags that `command` does not take.
    pub fn allow(&self, command: &str, options: &[&str], flags: &[&str]) -> Result<(), String> {
        for (name, _) in &self.options {
            if name != "vault" && !options.contains(&name.as_str()) {
                return Err(format!("`{command}` does not take --{name}"));
            }
        }
        for name in &self.flags {
            if !matches!(name.as_str(), "json" | "help" | "version")
                && !flags.contains(&name.as_str())
            {
                return Err(format!("`{command}` does not take --{name}"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mixed_forms() {
        let args = Args::parse([
            "next",
            "set",
            "--title",
            "Legs",
            "--exercise=Squat | 5x5",
            "--json",
            "--exercise",
            "Lunge",
            "--vault",
            "/tmp/v",
        ])
        .unwrap();
        assert_eq!(args.positionals, ["next", "set"]);
        assert_eq!(args.value("title"), Some("Legs"));
        assert_eq!(args.values("exercise"), ["Squat | 5x5", "Lunge"]);
        assert_eq!(args.value("vault"), Some("/tmp/v"));
        assert!(args.flag("json"));
    }

    #[test]
    fn errors() {
        assert!(Args::parse(["--days"]).is_err());
        assert!(Args::parse(["--bogus"]).is_err());
        assert!(Args::parse(["-x"]).is_err());
        assert!(Args::parse(["--json=1"]).is_err());
        let args = Args::parse(["summary", "--days", "x"]).unwrap();
        assert!(args.number::<u32>("days").is_err());
        let args = Args::parse(["summary", "--limit", "3"]).unwrap();
        assert!(args.allow("summary", &["days"], &[]).is_err());
    }

    #[test]
    fn double_dash_ends_options() {
        let args = Args::parse(["validate", "--", "--weird.workout.md"]).unwrap();
        assert_eq!(args.positionals, ["validate", "--weird.workout.md"]);
    }
}

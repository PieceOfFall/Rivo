//! Prefer the linear matcher. Use a bounded backtracking engine for patterns
//! such as Java lookarounds and backreferences. Execution failures and memory
//! limits must never look like an empty result.
use anyhow::{Result, ensure};
use fancy_regex::{CompileError, Error, ParseError};
use std::ops::Range;

const MAX_COMPILED: usize = 8 << 20;

#[derive(Debug)]
pub struct InvalidPattern(String);
impl std::fmt::Display for InvalidPattern {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for InvalidPattern {}

pub(super) enum Pattern {
    Linear(regex::Regex),
    Extended(Box<fancy_regex::Regex>),
}

impl Pattern {
    pub(super) fn compile(expr: &str) -> Result<Self> {
        ensure!(expr.len() <= 64 * 1024, "Regular expression exceeds 64 KiB");
        let linear = regex::RegexBuilder::new(expr)
            .multi_line(true)
            .size_limit(MAX_COMPILED)
            .build();
        match linear {
            Ok(re) => return Ok(Self::Linear(re)),
            Err(regex::Error::Syntax(msg)) if !requires_extended(expr) => {
                return Err(InvalidPattern(msg).into());
            }
            Err(regex::Error::Syntax(_)) => {}
            Err(other) => return Err(other.into()),
        }
        let extended = fancy_regex::RegexBuilder::new(expr)
            .multi_line(true)
            .backtrack_limit(500_000)
            .max_prog_size(100_000)
            .delegate_size_limit(MAX_COMPILED)
            .delegate_dfa_size_limit(2 << 20)
            .build();
        match extended {
            Ok(re) => Ok(Self::Extended(Box::new(re))),
            Err(e) if malformed(&e) => Err(InvalidPattern(e.to_string()).into()),
            Err(e) => Err(e.into()),
        }
    }

    pub(super) fn ranges<'a>(
        &'a self,
        text: &'a str,
    ) -> Box<dyn Iterator<Item = Result<Range<usize>>> + 'a> {
        match self {
            Self::Linear(re) => Box::new(re.find_iter(text).map(|m| Ok(m.range()))),
            Self::Extended(re) => Box::new(re.find_iter(text).map(|res| Ok(res?.range()))),
        }
    }
}

fn malformed(error: &Error) -> bool {
    match error {
        Error::ParseError(
            _,
            ParseError::RecursionExceeded | ParseError::ChangingUnicodeModeUnsupported,
        ) => false,
        Error::ParseError(..) => true,
        Error::CompileError(err) => matches!(
            **err,
            CompileError::InvalidBackref(_)
                | CompileError::InvalidGroupName
                | CompileError::InvalidGroupNameBackref(_)
        ),
        _ => false,
    }
}

fn requires_extended(s: &str) -> bool {
    [
        "(?=", "(?!", "(?<=", "(?<!", "(?>", r"\k<", r"\G", r"\Z", r"\R", r"\h", r"\H",
    ]
    .iter()
    .any(|token| s.contains(token))
        || s.as_bytes()
            .windows(2)
            .any(|pair| pair[0] == b'\\' && pair[1].is_ascii_digit())
}

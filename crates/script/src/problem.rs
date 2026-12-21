use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub text: String,
    pub fatal: bool,
}

pub type Result<T, E = Problem> = std::result::Result<T, E>;

pub fn problem(text: impl Into<String>) -> Problem {
    Problem {
        text: text.into(),
        fatal: false,
    }
}

pub fn unknown(name: &str, known: &[&str]) -> Problem {
    problem(format!(
        "there is no {name} here, only {}",
        known.join(", ")
    ))
}

impl fmt::Display for Problem {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        out.write_str(&self.text)
    }
}

impl std::error::Error for Problem {}

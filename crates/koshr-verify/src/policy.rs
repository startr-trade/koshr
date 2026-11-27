//! `.koshr/signers.toml`: which identities may sign which refs.
//!
//! ```toml
//! version = 1
//!
//! [[rule]]
//! refs = ["refs/heads/main", "refs/tags/*"]
//! signers = ["alice", "bob"]
//! ```
//!
//! Rules are tried in order and the first one with a matching pattern decides. A pattern is
//! matched against the whole ref name: `*` matches any run of characters without `/`, `**` any
//! run, everything else literally. No matching rule, or no file: any live identity may sign.

use serde::Deserialize;

/// The parsed policy file.
#[derive(Debug, Clone)]
pub struct Policy {
    rules: Vec<Rule>,
}

#[derive(Debug, Clone)]
struct Rule {
    refs: Vec<String>,
    signers: Vec<String>,
}

/// A malformed policy file; names the line and the problem. Callers refuse every commit on it.
#[derive(Debug)]
pub struct PolicyError(pub String);

impl std::fmt::Display for PolicyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", Policy::PATH, self.0)
    }
}

impl std::error::Error for PolicyError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: toml::Spanned<i64>,
    #[serde(default)]
    rule: Vec<RuleFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RuleFile {
    refs: Vec<String>,
    signers: toml::Spanned<Vec<String>>,
}

fn line_of(text: &str, offset: usize) -> usize {
    text[..offset.min(text.len())].matches('\n').count() + 1
}

impl Policy {
    pub const PATH: &'static str = ".koshr/signers.toml";

    pub fn parse(text: &str) -> Result<Policy, PolicyError> {
        let file: File = toml::from_str(text).map_err(|e| {
            let line = e
                .span()
                .map(|s| format!("line {}: ", line_of(text, s.start)))
                .unwrap_or_default();
            PolicyError(format!("{line}{}", e.message()))
        })?;
        if *file.version.get_ref() != 1 {
            return Err(PolicyError(format!(
                "line {}: version must be 1",
                line_of(text, file.version.span().start)
            )));
        }
        let mut rules = Vec::with_capacity(file.rule.len());
        for r in file.rule {
            if r.signers.get_ref().is_empty() {
                return Err(PolicyError(format!(
                    "line {}: signers must name at least one identity",
                    line_of(text, r.signers.span().start)
                )));
            }
            rules.push(Rule {
                refs: r.refs,
                signers: r.signers.into_inner(),
            });
        }
        Ok(Policy { rules })
    }

    /// None: no rule matches this ref, any live identity may sign. Some(list): only these user_ids.
    pub fn signers_for(&self, refname: &str) -> Option<&[String]> {
        self.rules
            .iter()
            .find(|r| {
                r.refs
                    .iter()
                    .any(|p| matches(p.as_bytes(), refname.as_bytes()))
            })
            .map(|r| r.signers.as_slice())
    }
}

/// Whole-string match: `**` any run, `*` any run without `/`, everything else literally.
fn matches(pat: &[u8], name: &[u8]) -> bool {
    match pat {
        [] => name.is_empty(),
        [b'*', b'*', rest @ ..] => (0..=name.len()).any(|i| matches(rest, &name[i..])),
        [b'*', rest @ ..] => {
            let run = name.iter().position(|&b| b == b'/').unwrap_or(name.len());
            (0..=run).any(|i| matches(rest, &name[i..]))
        }
        [c, rest @ ..] => name.first() == Some(c) && matches(rest, &name[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn glob_rules() {
        assert!(matches(b"refs/tags/*", b"refs/tags/v1"));
        assert!(!matches(b"refs/tags/*", b"refs/tags/a/b"));
        assert!(matches(b"refs/**", b"refs/tags/a/b"));
        assert!(matches(b"refs/heads/main", b"refs/heads/main"));
        assert!(!matches(b"refs/heads/main", b"refs/heads/main2"));
        assert!(matches(b"refs/heads/*-x", b"refs/heads/a-x"));
        assert!(matches(b"**", b""));
    }
}

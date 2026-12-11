//! Where the Sigillr instance comes from, and building the resolver that answers from it.

use std::sync::Arc;

use crate::git::Git;

/// The Sigillr instance flags shared by the commands that verify.
#[derive(clap::Args, Debug, Default, Clone)]
pub struct SigillrFlags {
    /// The Sigillr instance's address (else KOSHR_SIGILLR_URL, else git config koshr.sigillr).
    #[arg(long = "sigillr", value_name = "url")]
    pub sigillr: Option<String>,
    /// A Sigillr mirror to read from (else KOSHR_SIGILLR_MIRROR, else git config koshr.sigillrMirror).
    #[arg(long = "mirror", value_name = "url")]
    pub mirror: Option<String>,
    /// A pin of the server's TLS key, `sha256//<base64>`; repeatable (else KOSHR_SIGILLR_PINS,
    /// comma-separated, else git config koshr.sigillrPin).
    #[arg(long = "pin", value_name = "sha256//…")]
    pub pin: Vec<String>,
}

/// The Sigillr instance a command verifies against.
#[derive(Debug, Clone, PartialEq)]
pub struct Instance {
    pub url: String,
    pub mirror: Option<String>,
    pub pins: Vec<String>,
}

fn env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// Flag, else the environment (KOSHR_SIGILLR_URL, KOSHR_SIGILLR_MIRROR, KOSHR_SIGILLR_PINS
/// comma-separated), else git config (koshr.sigillr, koshr.sigillrMirror, koshr.sigillrPin, which
/// may have several values). Pins are `sha256//<base64>` (what `curl --pinnedpubkey` takes) and go
/// to the client untouched; a value in another form is an error.
pub fn instance(flags: &SigillrFlags, git: &Git) -> Result<Instance, String> {
    let url = flags
        .sigillr
        .clone()
        .or_else(|| env("KOSHR_SIGILLR_URL"))
        .or_else(|| git.config("koshr.sigillr"))
        .filter(|u| !u.is_empty())
        .ok_or_else(|| {
            "no Sigillr instance is configured: pass --sigillr, set KOSHR_SIGILLR_URL or git config koshr.sigillr"
                .to_owned()
        })?;
    let mirror = flags
        .mirror
        .clone()
        .or_else(|| env("KOSHR_SIGILLR_MIRROR"))
        .or_else(|| git.config("koshr.sigillrMirror"))
        .filter(|m| !m.is_empty());
    let pins = if !flags.pin.is_empty() {
        flags.pin.clone()
    } else if let Some(list) = env("KOSHR_SIGILLR_PINS") {
        list.split(',')
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty())
            .collect()
    } else {
        git.config_all("koshr.sigillrPin")
    };
    for pin in &pins {
        check_pin(pin)?;
    }
    Ok(Instance { url, mirror, pins })
}

/// A pin is `sha256//` and the base64 of a 32-byte SHA-256 digest.
fn check_pin(pin: &str) -> Result<(), String> {
    let bad = || format!("the pin {pin:?} is not of the form sha256//<base64 of 32 bytes>");
    let b64 = pin.strip_prefix("sha256//").ok_or_else(bad)?;
    if !b64.is_ascii() {
        return Err(bad());
    }
    let (data, pad) = b64.split_at(b64.len().min(43));
    let alphabet = |c: char| c.is_ascii_alphanumeric() || c == '+' || c == '/';
    if data.len() == 43 && data.chars().all(alphabet) && pad == "=" {
        Ok(())
    } else {
        Err(bad())
    }
}

/// With feature `test-resolver` and KOSHR_TEST_RESOLVER=<file> set: koshr_verify::testing::FileResolver.
/// Otherwise with feature `sigillr` (a default feature): SigillrResolver, online or from the
/// mirror. With neither (a `--no-default-features` build): Err("this build has no Sigillr client").
pub fn resolver(i: &Instance) -> Result<Arc<dyn koshr_verify::Resolver>, String> {
    let _ = i;
    #[cfg(feature = "test-resolver")]
    if let Some(path) = std::env::var_os("KOSHR_TEST_RESOLVER") {
        let path = std::path::PathBuf::from(path);
        let map = koshr_verify::testing::FileResolver::open(&path)
            .map_err(|e| format!("cannot read the test resolver {}: {e}", path.display()))?;
        return Ok(Arc::new(map));
    }
    #[cfg(feature = "sigillr")]
    {
        let r = match &i.mirror {
            Some(m) => koshr_verify::SigillrResolver::mirror(&i.url, m, &i.pins),
            None => koshr_verify::SigillrResolver::online(&i.url, &i.pins),
        }?;
        Ok(Arc::new(r))
    }
    #[cfg(not(feature = "sigillr"))]
    Err("this build has no Sigillr client".to_owned())
}

#[cfg(test)]
mod tests {
    use super::check_pin;

    #[test]
    fn pins_take_curls_form() {
        assert!(check_pin("sha256//YhKJKSzoTt2b5FP18fvpHo7fJYqQCjAa3HWY3tvRMwE=").is_ok());
        assert!(check_pin("sha1//YhKJKSzoTt2b5FP18fvpHo7fJYqQCjAa3HWY3tvRMwE=").is_err());
        assert!(check_pin("sha256//short=").is_err());
        assert!(check_pin("sha256//YhKJKSzoTt2b5FP18fvpHo7fJYqQCjAa3HWY3tvRMwE").is_err());
    }
}

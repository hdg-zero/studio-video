//! The environment variables of the tool: `CHRONOPHONE_<NAME>`, else the former
//! `STUDIO_<NAME>` (the TypeScript studio's, still honoured so that an existing shell setup
//! keeps working; see ADR 0023).

use std::ffi::OsString;

/// `CHRONOPHONE_<name>`, else `STUDIO_<name>`.
pub fn var_os(name: &str) -> Option<OsString> {
    std::env::var_os(format!("CHRONOPHONE_{name}")).or_else(|| std::env::var_os(format!("STUDIO_{name}")))
}

/// [`var_os`], as UTF-8 text (a value that is not is ignored, as `std::env::var` does).
pub fn var(name: &str) -> Option<String> {
    var_os(name).and_then(|v| v.into_string().ok())
}

#[cfg(test)]
mod tests {
    #[test]
    fn unset_is_none() {
        assert_eq!(super::var("NOT_A_VARIABLE_OF_THE_TOOL"), None);
    }
}

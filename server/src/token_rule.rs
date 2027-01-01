//! What can be a token of TMDB: build.rs and `tmdb` hold the same rule.

/// A token of TMDB is some 250 characters.
pub const TOKEN_BYTES: usize = 4096;

/// Of the characters a token is made of, so that quotes pasted around one are refused, and
/// that no header is ever refused with the token in the error.
pub fn is_token(text: &str) -> bool {
    !text.is_empty()
        && text.len() < TOKEN_BYTES
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
}

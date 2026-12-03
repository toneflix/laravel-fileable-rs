use base64::Engine;
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use rand::Rng;

const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const ALPHANUMERIC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// Generate a string from a mask pattern. `A` is a random uppercase letter, `a` a random lowercase
/// letter, `0` a random digit, `X` a random letter or digit, and `-` and `_` are kept. Other
/// characters are dropped.
#[must_use]
pub fn generate_string_from_pattern(pattern: &str) -> String {
    let mut rng = rand::rng();

    pattern
        .chars()
        .filter_map(|char| match char {
            'A' => Some(char::from(LETTERS[rng.random_range(0..26)])),
            'a' => Some(char::from(LETTERS[rng.random_range(26..52)])),
            '0' => Some(char::from(b'0' + rng.random_range(0..10))),
            'X' => Some(char::from(
                ALPHANUMERIC[rng.random_range(0..ALPHANUMERIC.len())],
            )),
            '-' | '_' => Some(char),
            _ => None,
        })
        .collect()
}

/// Encode data as unpadded Base64URL.
#[must_use]
pub fn base64url_encode(data: impl AsRef<[u8]>) -> String {
    URL_SAFE_NO_PAD.encode(data)
}

/// Decode Base64URL data, with or without padding.
#[must_use]
pub fn base64url_decode(data: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD
        .decode(data.trim_end_matches('='))
        .or_else(|_| URL_SAFE.decode(data))
        .ok()
}

/// Whether a string is an absolute URL.
pub(crate) fn is_url(value: &str) -> bool {
    value.split_once("://").is_some_and(|(scheme, rest)| {
        !scheme.is_empty()
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
            && !rest.is_empty()
    })
}

/// The path part of a URL.
pub(crate) fn url_path(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let path = rest.find('/').map_or("/", |index| &rest[index..]);

    path.split(['?', '#']).next().unwrap_or(path).to_owned()
}

/// The mime type for a file name, from its extension.
pub(crate) fn mime_from_name(name: &str) -> Option<String> {
    mime_guess::from_path(url_path(name))
        .first_raw()
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_make_matching_names() {
        let name = generate_string_from_pattern("AAA-aa_000-XX?");
        let chars: Vec<char> = name.chars().collect();

        assert_eq!(chars.len(), 13);
        assert!(chars[..3].iter().all(char::is_ascii_uppercase));
        assert_eq!(chars[3], '-');
        assert!(chars[4..6].iter().all(char::is_ascii_lowercase));
        assert_eq!(chars[6], '_');
        assert!(chars[7..10].iter().all(char::is_ascii_digit));
        assert!(chars[11..].iter().all(char::is_ascii_alphanumeric));
    }

    #[test]
    fn base64url_round_trips() {
        let encoded = base64url_encode("files/images/a?b.png");

        assert!(!encoded.contains(['+', '/', '=']));
        assert_eq!(base64url_decode(&encoded).unwrap(), b"files/images/a?b.png");
        assert_eq!(base64url_decode("Zm9vYg==").unwrap(), b"foob");
    }

    #[test]
    fn urls_are_recognised() {
        assert!(is_url("https://example.com/a.png"));
        assert!(!is_url("avatars/a.png"));
        assert!(!is_url("avatar:a.png"));
        assert_eq!(url_path("https://example.com/a/b.png?x=1"), "/a/b.png");
        assert_eq!(
            mime_from_name("https://x.com/v.mp4").as_deref(),
            Some("video/mp4")
        );
    }
}

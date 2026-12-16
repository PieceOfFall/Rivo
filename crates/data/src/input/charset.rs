//! Delimited inputs use JVM charset names. The WHATWG decoder treats both
//! ASCII and Latin-1 as Windows-1252, which would silently alter imported bytes.
use anyhow::{Context, Result, ensure};
use std::borrow::Cow;

pub(super) fn decode<'a>(bytes: &'a [u8], charset: &str) -> Result<Cow<'a, str>> {
    let invalid = "Invalid text for the selected charset or unsupported binary file";
    let text = match charset.trim().to_ascii_lowercase().as_str() {
        "iso-8859-1" | "iso8859-1" | "iso8859_1" | "iso_8859-1" | "latin1" | "l1" => {
            Cow::Owned(bytes.iter().copied().map(char::from).collect())
        }
        "us-ascii" | "ascii" | "ansi_x3.4-1968" | "iso646-us" => {
            ensure!(bytes.is_ascii(), "{invalid}");
            Cow::Borrowed(std::str::from_utf8(bytes)?)
        }
        _ => {
            let encoding = encoding_rs::Encoding::for_label(charset.as_bytes())
                .with_context(|| format!("Unknown charset: {charset}"))?;
            let (text, _, errors) = encoding.decode(bytes);
            ensure!(!errors, "{invalid}");
            text
        }
    };
    ensure!(!text.contains('\0'), "{invalid}");
    Ok(text)
}

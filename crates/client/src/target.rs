use std::net::Ipv4Addr;

use anyhow::{Result, bail, ensure};
use identity::{Id, is_fingerprint};

/// Where a command goes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Target {
    /// Over HTTPS, with a port.
    Address(String),
    /// Over iroh.
    Id(Id),
}

impl Target {
    /// From a config. `port` is for addresses without one.
    pub(crate) fn parse(text: &str, port: u16) -> Result<Self> {
        if let Some(id) = Self::parse_id(text) {
            return Ok(Self::Id(id));
        }
        check_not_fingerprint(text)?;
        ensure!(
            !looks_like_id(text),
            "\"{text}\" isn't an ID, it should look like K7QM-2XRD. If it's the name of a PC, write it in lowercase"
        );
        let (host, port) = match text.split_once(':') {
            Some((host, port)) => (host, parse_port(text, port)?),
            None => (text, port),
        };
        check_host(text, host)?;
        Ok(Self::Address(format!("{host}:{port}")))
    }

    /// From a terminal, where people type IDs by hand: also `k7qm2xrd`.
    pub(crate) fn parse_typed(text: &str, port: u16) -> Result<Self> {
        check_not_fingerprint(&text.to_ascii_uppercase())?;
        match text.parse() {
            Ok(id) => Ok(Self::Id(id)),
            Err(_) => Self::parse(text, port),
        }
    }

    /// Only the exact form is an ID in configs.
    pub(crate) fn parse_id(text: &str) -> Option<Id> {
        text.parse::<Id>().ok().filter(|id| id.to_string() == text)
    }

    pub(crate) fn url(&self) -> String {
        match self {
            Self::Address(address) => format!("https://{address}"),
            Self::Id(id) => format!("iroh://{id}"),
        }
    }
}

/// For `ips` in configs: an ID, or an address with or without a port.
pub fn check_address(text: &str) -> Result<()> {
    Target::parse(text, 1).map(|_| ())
}

/// For `--pair`.
pub fn check_typed_address(text: &str) -> Result<()> {
    Target::parse_typed(text, 1).map(|_| ())
}

/// What a person has typed, as it should be in `ips`.
pub fn normalize_address(text: &str) -> Result<String> {
    let text = text.trim();
    Ok(match Target::parse_typed(text, 1)? {
        Target::Id(id) => id.to_string(),
        Target::Address(_) => text.to_owned(),
    })
}

pub(crate) fn check_not_fingerprint(text: &str) -> Result<()> {
    ensure!(
        !is_fingerprint(text),
        "{text} is a fingerprint. Use the ID of the PC, it's shorter and is in the window title of http-remote-pc-control"
    );
    Ok(())
}

/// An ID with a missing, extra or wrong letter. Names of PCs can look the same, but they also work in lowercase.
fn looks_like_id(text: &str) -> bool {
    let has_right_letters = text.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'-');
    let short_groups = text.contains('-') && text.split('-').all(|group| (1..=5).contains(&group.len()));
    has_right_letters && (short_groups || text.parse::<Id>().is_ok() && !text.bytes().all(|c| c.is_ascii_digit()))
}

fn parse_port(text: &str, port: &str) -> Result<u16> {
    // parse() also takes +80
    match port.parse::<u16>() {
        Ok(number) if number != 0 && port.bytes().all(|c| c.is_ascii_digit()) => Ok(number),
        _ => bail!("Invalid port \"{port}\" in \"{text}\", it should be a number from 1 to 65535"),
    }
}

fn check_host(text: &str, host: &str) -> Result<()> {
    let labels: Vec<_> = host.strip_suffix('.').unwrap_or(host).split('.').collect();
    // otherwise 192.168.1 would silently become 192.168.0.1
    if labels.last().is_some_and(|label| !label.is_empty() && label.bytes().all(|c| c.is_ascii_digit())) {
        ensure!(
            host.parse::<Ipv4Addr>().is_ok(),
            "Invalid IP address \"{text}\", it should have 4 numbers from 0 to 255, like 192.168.1.20"
        );
        return Ok(());
    }
    let valid = |label: &&str| !label.is_empty() && label.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_');
    ensure!(
        labels.iter().all(valid),
        "Invalid address \"{text}\", it should be an ID like K7QM-2XRD, an IP address or the name of a PC"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ids_and_addresses() {
        assert_eq!(Target::parse("K7QM-2XRD", 5525).unwrap().url(), "iroh://K7QM-2XRD");
        for (text, address) in [
            ("192.168.1.20", "192.168.1.20:5525"),
            ("192.168.1.20:80", "192.168.1.20:80"),
            ("localhost", "localhost:5525"),
            ("main-pc", "main-pc:5525"),
            ("DESKTOP-AB12CD3", "DESKTOP-AB12CD3:5525"),
            ("my_pc.example.com:65535", "my_pc.example.com:65535"),
            // names of PCs can look like IDs, so only the exact form is one
            ("k7qm-2xrd", "k7qm-2xrd:5525"),
        ] {
            assert_eq!(Target::parse(text, 5525).unwrap(), Target::Address(address.to_owned()), "{text}");
        }
    }

    #[test]
    fn explains_mistakes() {
        for (text, error) in [
            ("123.123.12:10s", "Invalid port \"10s\""),
            ("192.168.1.20:", "Invalid port"),
            ("192.168.1.20:0", "Invalid port"),
            ("192.168.1.20:+80", "Invalid port"),
            ("192.168.1.20:65536", "Invalid port"),
            ("https://192.168.1.20", "Invalid port"),
            ("123.123.12", "Invalid IP address"),
            ("192.168.1.256:80", "Invalid IP address"),
            ("192.168.1.2.3", "Invalid IP address"),
            ("12345678", "Invalid IP address"),
            ("", "Invalid address"),
            (":80", "Invalid address"),
            ("a..b", "Invalid address"),
            ("my pc", "Invalid address"),
            ("pc/path", "Invalid address"),
            ("user@pc", "Invalid address"),
            ("K7QM-2XR", "isn't an ID"),
            ("K7QM-2XRDA", "isn't an ID"),
            ("K7QM-2XR0", "isn't an ID"),
            ("K7QM2XRD", "isn't an ID"),
            ("9FTA-M4XC-7KQ", "isn't an ID"),
            ("9FTA-M4XC-7KQD", "is a fingerprint"),
        ] {
            let message = Target::parse(text, 5525).unwrap_err().to_string();
            assert!(message.contains(error), "{text}: {message}");
        }
    }

    #[test]
    fn ids_can_be_typed_in_different_ways() {
        for text in ["K7QM-2XRD", "k7qm-2xrd", "k7qm2xrd", "K7QM2XRD"] {
            assert_eq!(Target::parse_typed(text, 5525).unwrap().url(), "iroh://K7QM-2XRD");
        }
        assert!(Target::parse_typed("9fta-m4xc-7kqd", 5525).unwrap_err().to_string().contains("is a fingerprint"));
        assert!(Target::parse_typed("192.168.1.20", 5525).is_ok());
        assert_eq!(normalize_address(" k7qm2xrd ").unwrap(), "K7QM-2XRD");
        assert_eq!(normalize_address("192.168.1.20:80 ").unwrap(), "192.168.1.20:80");
    }
}

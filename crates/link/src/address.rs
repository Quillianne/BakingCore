//! Addresses typed by the user.

use std::{fmt, net::Ipv6Addr, str::FromStr};

/// Where a PC waits for the others, unless told otherwise.
pub const DEFAULT_PORT: u16 = 47812;

/// A PC's name or IP address, with its port. `studio`, `100.64.0.7:47812`,
/// `fd7a::1` and `[fd7a::1]:47812` are all accepted.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Address {
    pub host: String,
    pub port: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InvalidAddress {
    #[error("the address is empty")]
    Empty,
    #[error("the address must be the name of a PC or an IP address")]
    Host,
    #[error("the port must be a number between 1 and 65535")]
    Port,
}

impl FromStr for Address {
    type Err = InvalidAddress;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim();
        if text.is_empty() {
            return Err(InvalidAddress::Empty);
        }
        let (host, port) = if text.parse::<Ipv6Addr>().is_ok() {
            (text, None)
        } else if let Some(rest) = text.strip_prefix('[') {
            let (host, port) = rest.split_once(']').ok_or(InvalidAddress::Host)?;
            host.parse::<Ipv6Addr>().map_err(|_| InvalidAddress::Host)?;
            let port = match port {
                "" => None,
                port => Some(port.strip_prefix(':').ok_or(InvalidAddress::Port)?),
            };
            (host, port)
        } else {
            match text.split_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (text, None),
            }
        };
        let fits = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ':');
        if host.is_empty() || !host.chars().all(fits) {
            return Err(InvalidAddress::Host);
        }
        let port = match port {
            Some(port) => port.parse().map_err(|_| InvalidAddress::Port)?,
            None => DEFAULT_PORT,
        };
        if port == 0 {
            return Err(InvalidAddress::Port);
        }
        Ok(Self {
            host: host.into(),
            port,
        })
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.host.contains(':') {
            write!(f, "[{}]:{}", self.host, self.port)
        } else {
            write!(f, "{}:{}", self.host, self.port)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_people_type() {
        let read = |text: &str| text.parse::<Address>().map(|a| (a.host, a.port));
        let ok = |host: &str, port| Ok((host.to_owned(), port));
        assert_eq!(read(" studio "), ok("studio", DEFAULT_PORT));
        assert_eq!(read("studio.tail1.ts.net:5"), ok("studio.tail1.ts.net", 5));
        assert_eq!(read("100.64.0.7"), ok("100.64.0.7", DEFAULT_PORT));
        assert_eq!(read("fd7a::1"), ok("fd7a::1", DEFAULT_PORT));
        assert_eq!(read("[fd7a::1]:80"), ok("fd7a::1", 80));
        assert_eq!(read("[fd7a::1]"), ok("fd7a::1", DEFAULT_PORT));
        assert_eq!(read(" "), Err(InvalidAddress::Empty));
        assert_eq!(read("http://studio"), Err(InvalidAddress::Port));
        assert_eq!(read("my pc"), Err(InvalidAddress::Host));
        assert_eq!(read(":80"), Err(InvalidAddress::Host));
        assert_eq!(read("studio:0"), Err(InvalidAddress::Port));
        assert_eq!(read("studio:70000"), Err(InvalidAddress::Port));
    }

    #[test]
    fn writes_what_it_can_read() {
        for text in ["studio:47812", "[fd7a::1]:80"] {
            assert_eq!(text.parse::<Address>().unwrap().to_string(), text);
        }
    }
}

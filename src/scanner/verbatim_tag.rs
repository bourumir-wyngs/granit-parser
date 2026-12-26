//! Structural checks for verbatim tags (YAML 1.2.2, section 6.9.1).
//!
//! The scanner has already restricted the input to URI characters and validated
//! each escape. A '%' here stands for one escaped character, never a delimiter.

/// Local tags need a name after '!'. Global tags follow the URI production in
/// RFC 3986 section 3, including an optional fragment.
pub(super) fn is_valid(tag: &str) -> bool {
    if let Some(local) = tag.strip_prefix('!') {
        return !local.is_empty();
    }

    let Some((scheme, rest)) = tag.split_once(':') else {
        return false;
    };
    let mut bytes = scheme.bytes();
    if !bytes.next().is_some_and(|b| b.is_ascii_alphabetic())
        || !bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
    {
        return false;
    }

    let tail = if let Some(hier) = rest.strip_prefix("//") {
        let end = hier.find(['/', '?', '#']).unwrap_or(hier.len());
        let (authority, tail) = hier.split_at(end);
        if !valid_authority(authority) {
            return false;
        }
        tail
    } else {
        rest
    };

    // Of the characters admitted by the scanner, only brackets and a second
    // fragment delimiter are disallowed in the path, query and fragment.
    !tail.contains(['[', ']']) && tail.matches('#').count() <= 1
}

fn valid_authority(authority: &str) -> bool {
    let host_port = match authority.split_once('@') {
        Some((user, host)) if !user.contains(['[', ']']) && !host.contains('@') => host,
        Some(_) => return false,
        None => authority,
    };

    let port = if let Some(bracketed) = host_port.strip_prefix('[') {
        let Some((address, suffix)) = bracketed.split_once(']') else {
            return false;
        };
        if !valid_ip_literal(address) {
            return false;
        }
        suffix
    } else {
        if host_port.contains(['[', ']']) {
            return false;
        }
        &host_port[host_port.find(':').unwrap_or(host_port.len())..]
    };

    port.is_empty()
        || port
            .strip_prefix(':')
            .is_some_and(|digits| digits.bytes().all(|b| b.is_ascii_digit()))
}

fn valid_ip_literal(address: &str) -> bool {
    let Some(future) = address.strip_prefix(['v', 'V']) else {
        return address.parse::<core::net::Ipv6Addr>().is_ok();
    };
    let Some((version, value)) = future.split_once('.') else {
        return false;
    };
    // The caller already split off ']' and excluded '@' from the host.
    // List them here too to make the IPvFuture exclusions explicit.
    !version.is_empty()
        && version.bytes().all(|b| b.is_ascii_hexdigit())
        && !value.is_empty()
        && !value.contains(['[', ']', '%', '@'])
}

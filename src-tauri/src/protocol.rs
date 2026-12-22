//! A browser `roblox://` link can open experiences or in-app Roblox routes
//! (e.g. Spotlight / Replay, navigation, events, profiles, share links),
//! never an arbitrary executable, argument list, or authentication ticket.

const INVALID: &str = "无法识别或不受支持的 roblox:// 链接。";

const BLOCKED_KEYS: &[&str] = &[
    "token",
    "authticket",
    "auth_ticket",
    "ticket",
    "gameinfo",
    "cookie",
    "roblosecurity",
    "csrftoken",
    "csrf_token",
    "access_token",
    "auth_token",
    "session",
    "password",
    "secret",
];

fn is_valid_uuid(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

fn is_valid_place_id(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|b| b.is_ascii_digit())
        && value.parse::<u64>().is_ok_and(|n| n > 0 && n.to_string() == value)
}

fn is_safe_path_segment(seg: &str) -> bool {
    !seg.is_empty()
        && seg != "."
        && seg != ".."
        && seg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'%'))
}

fn is_safe_query_key(key: &str) -> bool {
    !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn is_safe_query_value(value: &str) -> bool {
    value.bytes().all(|b| {
        b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'-' | b'_' | b'.' | b'~' | b'%' | b':' | b'/' | b',' | b';' | b'+' | b'=' | b'@' | b'!' | b'$' | b'(' | b')' | b'*' | b'?'
            )
    })
}

fn validate_and_rebuild_query(query: &str, require_place_id: bool) -> Result<String, String> {
    if query.is_empty() {
        return if require_place_id {
            Err(INVALID.into())
        } else {
            Ok(String::new())
        };
    }

    let mut seen_place = false;
    let mut seen_job = false;
    let mut rebuilt = Vec::new();

    for pair in query.split('&') {
        if pair.is_empty() {
            return Err(INVALID.into());
        }
        let (key, value) = pair.split_once('=').ok_or(INVALID)?;
        if !is_safe_query_key(key) || !is_safe_query_value(value) {
            return Err(INVALID.into());
        }
        let key_lower = key.to_ascii_lowercase();
        if BLOCKED_KEYS.contains(&key_lower.as_str()) {
            return Err(INVALID.into());
        }
        match key_lower.as_str() {
            "placeid" => {
                if seen_place || !is_valid_place_id(value) {
                    return Err(INVALID.into());
                }
                seen_place = true;
                rebuilt.push(format!("placeId={value}"));
            }
            "gameinstanceid" => {
                if seen_job || !is_valid_uuid(value) {
                    return Err(INVALID.into());
                }
                seen_job = true;
                rebuilt.push(format!("gameInstanceId={value}"));
            }
            _ => {
                rebuilt.push(format!("{key}={value}"));
            }
        }
    }

    if require_place_id && !seen_place {
        return Err(INVALID.into());
    }
    Ok(rebuilt.join("&"))
}

pub(super) fn parse(raw: &str) -> Result<String, String> {
    if raw.len() > 2048
        || !raw.is_ascii()
        || raw.contains(['"', '\'', '\\', '#', '<', '>', '|', '`'])
        || raw.bytes().any(|b| b <= b' ' || b == 0x7f)
    {
        return Err(INVALID.into());
    }

    // Scheme check is case-insensitive; preserve path & query value casing.
    if raw.len() < "roblox://".len() || !raw[..9].eq_ignore_ascii_case("roblox://") {
        return Err(INVALID.into());
    }
    let tail = &raw[9..];

    // Bare `roblox://` or `roblox:///` opens the Roblox desktop app.
    if tail.is_empty() || tail == "/" {
        return Ok("roblox://".into());
    }

    // Legacy shorthand `roblox://placeId=123[&gameInstanceId=...]`
    if tail.len() >= 8 && tail[..8].eq_ignore_ascii_case("placeid=") {
        let query = validate_and_rebuild_query(tail, true)?;
        return Ok(format!("roblox://experiences/start?{query}"));
    }

    let (raw_path, raw_query) = match tail.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (tail, None),
    };

    let trimmed_path = raw_path.trim_end_matches('/');
    if trimmed_path.is_empty() {
        return match raw_query {
            Some(q) => {
                let query = validate_and_rebuild_query(q, false)?;
                if query.is_empty() {
                    Ok("roblox://".into())
                } else {
                    Ok(format!("roblox://?{query}"))
                }
            }
            None => Ok("roblox://".into()),
        };
    }

    let segments: Vec<&str> = trimmed_path.split('/').collect();
    if segments.iter().any(|seg| !is_safe_path_segment(seg)) {
        return Err(INVALID.into());
    }

    let path = segments.join("/");
    let is_experience_start = path.eq_ignore_ascii_case("experiences/start");

    match raw_query {
        Some(q) => {
            let query = validate_and_rebuild_query(q, is_experience_start)?;
            if query.is_empty() {
                Ok(format!("roblox://{path}"))
            } else {
                Ok(format!("roblox://{path}?{query}"))
            }
        }
        None => {
            if is_experience_start {
                return Err(INVALID.into());
            }
            Ok(format!("roblox://{path}"))
        }
    }
}

pub(super) fn from_args<I>(mut args: I) -> Result<Option<String>, String>
where
    I: Iterator<Item = std::ffi::OsString>,
{
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--roblox-url")) {
        return Ok(None);
    }
    let raw = args.next().ok_or(INVALID)?;
    if args.next().is_some() {
        return Err(INVALID.into());
    }
    parse(raw.to_str().ok_or(INVALID)?).map(Some)
}

pub(super) fn startup() -> Result<Option<String>, String> {
    from_args(std::env::args_os().skip(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_links_are_rebuilt_and_support_experience_and_app_routes() {
        let uri = "roblox://experiences/start?placeId=123&gameInstanceId=11111111-1111-1111-1111-111111111111";
        assert_eq!(parse(uri).unwrap(), uri);

        assert_eq!(
            parse("roblox://placeId=123").unwrap(),
            "roblox://experiences/start?placeId=123"
        );

        // Experience links with extra official parameters (private server / launch data)
        assert_eq!(
            parse("roblox://experiences/start?placeId=123&linkCode=AbC_987&launchData=%7B%22k%22%3A1%7D").unwrap(),
            "roblox://experiences/start?placeId=123&linkCode=AbC_987&launchData=%7B%22k%22%3A1%7D"
        );

        // Non-experience Roblox app deep links (Spotlight / Replay, Navigation, Share Links, bare scheme)
        assert_eq!(parse("roblox://").unwrap(), "roblox://");
        assert_eq!(
            parse("roblox://navigation/home").unwrap(),
            "roblox://navigation/home"
        );
        assert_eq!(
            parse("roblox://spotlight/roblox-replay").unwrap(),
            "roblox://spotlight/roblox-replay"
        );
        assert_eq!(
            parse("roblox://navigation/spotlight?slug=roblox-replay").unwrap(),
            "roblox://navigation/spotlight?slug=roblox-replay"
        );
        assert_eq!(
            parse("roblox://navigation/share_links?code=AbCdEf123&type=ExperienceDetails").unwrap(),
            "roblox://navigation/share_links?code=AbCdEf123&type=ExperienceDetails"
        );
        assert_eq!(
            parse("ROBLOX://navigation/web_view?url=https%3A%2F%2Fwww.roblox.com%2Fspotlight%2Froblox-replay").unwrap(),
            "roblox://navigation/web_view?url=https%3A%2F%2Fwww.roblox.com%2Fspotlight%2Froblox-replay"
        );

        for bad in [
            "https://experiences/start?placeId=1",
            "roblox://placeId=0",
            "roblox://placeId=1&placeId=2",
            "roblox://placeId=1&gameInstanceId=x",
            "roblox://placeId=1\" --other",
            "roblox://placeId=2&token=a",
            "roblox://navigation/home?authTicket=secret",
            "roblox://navigation/../etc/passwd",
            "roblox://experiences/start",
            "roblox://navigation/home#frag",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}

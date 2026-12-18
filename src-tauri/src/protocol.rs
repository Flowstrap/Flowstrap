//! A browser link can select a public place / instance, never an arbitrary
//! executable, argument list or authentication ticket.
const INVALID: &str = "无法识别 roblox:// 链接。请使用带有 Place ID 的体验链接。";

fn parse(raw: &str) -> Result<String, String> {
    if raw.len() > 2048
        || !raw.is_ascii()
        || raw.contains(['"', '\\', '#'])
        || raw.bytes().any(|b| b <= b' ')
    {
        return Err(INVALID.into());
    }
    let lower = raw.to_ascii_lowercase();
    let tail = lower.strip_prefix("roblox://").ok_or(INVALID)?;
    let query = tail
        .strip_prefix("experiences/start?")
        .or_else(|| tail.strip_prefix("experiences/start/?"))
        .or_else(|| tail.starts_with("placeid=").then_some(tail))
        .ok_or(INVALID)?;
    let (mut place, mut job) = (None, None);
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').ok_or(INVALID)?;
        match key {
            "placeid" if place.is_none() => place = Some(value),
            "gameinstanceid"
                if job.is_none()
                    && value.len() == 36
                    && value.bytes().enumerate().all(|(i, b)| {
                        if matches!(i, 8 | 13 | 18 | 23) {
                            b == b'-'
                        } else {
                            b.is_ascii_hexdigit()
                        }
                    }) =>
            {
                job = Some(value)
            }
            _ => return Err(INVALID.into()),
        }
    }
    let mut uri = crate::launch_argument("player", place)?.ok_or(INVALID)?;
    if let Some(job) = job {
        uri.push_str("&gameInstanceId=");
        uri.push_str(job);
    }
    Ok(uri)
}

pub(super) fn startup() -> Result<Option<String>, String> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--roblox-url")) {
        return Ok(None);
    }
    let raw = args.next().ok_or(INVALID)?;
    if args.next().is_some() {
        return Err(INVALID.into());
    }
    parse(raw.to_str().ok_or(INVALID)?).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browser_links_are_rebuilt_not_forwarded_as_arguments() {
        let uri="roblox://experiences/start?placeId=123&gameInstanceId=11111111-1111-1111-1111-111111111111";
        assert_eq!(parse(uri).unwrap(), uri);
        assert_eq!(
            parse("roblox://placeId=123").unwrap(),
            "roblox://experiences/start?placeId=123"
        );
        for bad in [
            "https://experiences/start?placeId=1",
            "roblox://placeId=0",
            "roblox://placeId=1&placeId=2",
            "roblox://placeId=1&gameInstanceId=x",
            "roblox://placeId=1\" --other",
            "roblox://placeId=2&token=a",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}

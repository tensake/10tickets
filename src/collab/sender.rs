//! One attempt, one validated destination. Never follow redirects, use ambient
//! proxy settings, or resolve the hostname again during the TLS connection.
use super::hooks::Job;
use hmac::{Hmac, KeyInit, Mac};
use reqwest::{
    Client, Url,
    dns::{Addrs, Name, Resolve, Resolving},
};
use sha2::Sha256;
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            if ip.octets() == [168, 63, 129, 16] {
                return false;
            }
            let [a, b, c, _] = ip.octets();
            !matches!(
                (a, b, c),
                (0 | 10 | 127 | 224..=255, _, _)
                    | (100, 64..=127, _)
                    | (169, 254, _)
                    | (172, 16..=31, _)
                    | (192, 0, 0 | 2)
                    | (192, 31, 196)
                    | (192, 52, 193)
                    | (192, 88, 99)
                    | (192, 168, _)
                    | (192, 175, 48)
                    | (198, 18..=19, _)
                    | (198, 51, 100)
                    | (203, 0, 113)
            )
        }
        IpAddr::V6(ip) => {
            // Permit global unicast only. Exclude IETF special-use, 6to4,
            // documentation and AS112 ranges. Mapped IPv4 is denied as well.
            let [first, second, third, ..] = ip.segments();
            (0x2000..=0x3fff).contains(&first)
                && !matches!(
                    (first, second, third),
                    (0x2001, 0..=0x1ff | 0xdb8, _)
                        | (0x2002, _, _)
                        | (0x2620, 0x4f, 0x8000)
                        | (0x3fff, 0..=0x0fff, _)
                )
        }
    }
}

fn trusted_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_loopback() || v.is_private(),
        IpAddr::V6(v) => v.is_loopback() || v.is_unique_local(),
    }
}

pub(super) struct Destination {
    url: Url,
    host: String,
    literal: Option<IpAddr>,
    port: u16,
}

pub(super) fn parse(input: &str, allowed: &[String]) -> Option<Destination> {
    if input.len() > 1536
        || !input.is_ascii()
        || input.bytes().any(|b| b <= b' ' || b == 127 || b == b'\\')
        || input.split_once("://")?.1.split('/').next()?.contains('@')
    {
        return None;
    }
    let url = Url::parse(input).ok()?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let host = url.host_str()?.trim_matches(['[', ']']).to_owned();
    let literal = host.parse::<IpAddr>().ok();
    let port = url.port_or_known_default()?;
    if let Some(ip) = literal
        && !public(ip)
    {
        // This is an operator-controlled exact URL, not a wildcard or a host
        // suffix; DNS names never qualify for the local exception.
        if !trusted_local(ip)
            || !(url.scheme() == "https" || (ip.is_loopback() && url.scheme() == "http"))
            || port < 1024
            || url.as_str() != input
            || !allowed.iter().any(|u| u == input)
        {
            return None;
        }
    } else {
        if url.scheme() != "https" || port != 443 {
            return None;
        }
        if literal.is_none()
            && (!host.contains('.')
                || host.ends_with('.')
                || host.split('.').any(|part| {
                    part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
                || [
                    ".local",
                    ".internal",
                    ".localhost",
                    ".lan",
                    ".home",
                    ".arpa",
                ]
                .iter()
                .any(|suffix| host.ends_with(suffix)))
        {
            return None;
        }
    }
    Some(Destination {
        url,
        host,
        literal,
        port,
    })
}

struct Pinned(SocketAddr);
impl Resolve for Pinned {
    fn resolve(&self, _name: Name) -> Resolving {
        // This client sends exactly one request, without redirects. No name,
        // including an unexpected one, can trigger a fresh resolver lookup.
        let address = self.0;
        Box::pin(async move { Ok(Box::new(std::iter::once(address)) as Addrs) })
    }
}

fn select_address(
    mut addresses: impl Iterator<Item = SocketAddr>,
) -> Result<SocketAddr, &'static str> {
    let first = addresses.next().ok_or("dns")?;
    if !public(first.ip()) || addresses.any(|a| !public(a.ip())) {
        return Err("blocked_address");
    }
    Ok(first)
}

pub(super) fn signature(secret: &str, body: &[u8]) -> Result<String, &'static str> {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).map_err(|_| "signing")?;
    mac.update(body);
    Ok(format!(
        "sha256={}",
        hex::encode(mac.finalize().into_bytes())
    ))
}

pub(super) async fn post(job: &Job, allowed: &[String]) -> Result<u16, &'static str> {
    let target = parse(&job.url, allowed).ok_or("blocked_address")?;
    let address = if let Some(ip) = target.literal {
        SocketAddr::new(ip, target.port)
    } else {
        select_address(
            tokio::net::lookup_host((target.host.as_str(), target.port))
                .await
                .map_err(|_| "dns")?,
        )?
    };
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .dns_resolver(Arc::new(Pinned(address)))
        .http1_only()
        .pool_max_idle_per_host(0)
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(6))
        .build()
        .map_err(|_| "client")?;
    let body = serde_json::to_vec(&job.payload).map_err(|_| "payload")?;
    let max_body = if job.discord { 8192 } else { 4096 };
    if body.len() > max_body {
        return Err("payload");
    }
    let mut request = client
        .post(target.url)
        .header("Content-Type", "application/json");
    if !job.discord {
        request = request.header("X-10Tickets-Signature", signature(&job.secret, &body)?);
    }
    let response = request
        .body(body)
        .send()
        .await
        .map_err(|_| "network")?;
    // Do not buffer, interpret or persist arbitrary response bodies or headers.
    Ok(response.status().as_u16())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destination_policy_is_closed() {
        let local = "http://127.0.0.1:15321/callback";
        let allow = [local.to_owned()];
        assert!(parse(local, &allow).is_some());
        assert!(parse(local, &[]).is_none());
        let plain = "http://192.168.1.2:9000/hook";
        assert!(parse(plain, &[plain.into()]).is_none());
        let tls = "https://192.168.1.2:9000/hook";
        assert!(parse(tls, &[tls.into()]).is_some());
        assert!(parse("https://hooks.example.com/post", &[]).is_some());
        for input in [
            "http://hooks.example.com/",
            "https://user:pass@example.com/",
            "https://localhost/",
            "https://foo.local/",
            "https://127.0.0.1/",
            "https://2130706433/",
            "https://[::ffff:127.0.0.1]/",
            "https://[64:ff9b::1234:5678]/",
            "https://169.254.169.254/",
            "https://10.2.3.4/",
            "https://[fe80::1]/",
            "https://example.com:8443/path",
            "https://public.example.com/?token=oops",
            "https://public.example.com/#hash",
            "http://127.0.0.1:15321/path",
            "http://127.0.0.1:15321/moved/../callback",
            "http://127.0.0.1:15321/callback?x",
        ] {
            assert!(parse(input, &allow).is_none(), "{input}");
        }
        for forbidden in [
            "127.0.0.1",
            "::1",
            "0.0.0.0",
            "10.0.0.7",
            "192.168.0.13",
            "169.254.169.254",
            "172.31.0.8",
            "100.64.1.1",
            "2002::1",
            "2001:db8::5",
            "::ffff:127.0.0.1",
            "ff02::1",
            "fc00::1",
        ] {
            let ips = ["1.1.1.1", forbidden]
                .into_iter()
                .map(|s| SocketAddr::new(s.parse().unwrap(), 443));
            assert_eq!(select_address(ips), Err("blocked_address"));
        }
    }

    #[tokio::test]
    async fn dns_pin_has_no_fallback() {
        let ip: SocketAddr = "1.1.1.1:443".parse().unwrap();
        let resolver = Pinned(ip);
        let mut result = resolver
            .resolve("does-not-resolve.test".parse().unwrap())
            .await
            .unwrap();
        assert_eq!(result.next(), Some(ip));
        assert!(result.next().is_none());
    }
}

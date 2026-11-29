//! Small fixed-window admission controls for anonymous expensive requests.

use std::collections::HashMap;
use std::net::IpAddr;
use std::net::Ipv4Addr;
use std::net::Ipv6Addr;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;

use axum::extract::ConnectInfo;
use axum::extract::Request;
use axum::http::Method;

const WINDOW: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
enum Bucket {
    Challenge,
    Publish,
    BrowserMutation,
    DeviceStart,
    DevicePoll,
    Oauth,
    Resolve,
    Playground,
    Search,
}

impl Bucket {
    #[allow(
        clippy::single_call_fn,
        reason = "request paths map to independent rate-limit buckets"
    )]
    fn request(request: &Request) -> Option<Self> {
        match (request.method(), request.uri().path()) {
            | (&Method::POST, "/api/v1/publish/challenge" | "/api/v1/yank/challenge") => {
                Some(Self::Challenge)
            },
            | (&Method::POST, "/api/v1/publish" | "/api/v1/yank") => Some(Self::Publish),
            | (&Method::POST, "/activate") => Some(Self::BrowserMutation),
            | (&Method::POST, path) if path.starts_with("/account/") => Some(Self::BrowserMutation),
            | (&Method::POST, path) if path.starts_with("/auth/passkey/") => Some(Self::Oauth),
            | (&Method::POST, "/auth/github/link" | "/auth/orcid/link") => Some(Self::Oauth),
            | (&Method::POST, path) if path.starts_with("/crates/") && path.ends_with("/yank") => {
                Some(Self::BrowserMutation)
            },
            | (&Method::POST, "/api/v1/auth/device") => Some(Self::DeviceStart),
            | (&Method::GET, path) if path.starts_with("/api/v1/auth/device/") => {
                Some(Self::DevicePoll)
            },
            | (&Method::GET, path) if path.starts_with("/auth/") => Some(Self::Oauth),
            | (&Method::POST, "/api/v1/resolve") => Some(Self::Resolve),
            | (_, path) if path.starts_with("/api/v1/playground/") => Some(Self::Playground),
            | (&Method::GET, "/api/v1/search" | "/crates" | "/crates.md") => Some(Self::Search),
            | _ => None,
        }
    }

    const fn allowances(self) -> (u32, u32) {
        match self {
            | Self::Challenge | Self::Search => (60, 1200),
            | Self::Publish => (20, 240),
            | Self::BrowserMutation | Self::Oauth => (30, 600),
            | Self::DeviceStart | Self::Playground => (12, 240),
            | Self::DevicePoll => (180, 3600),
            | Self::Resolve => (60, 600),
        }
    }
}

struct Window {
    start: Instant,
    totals: HashMap<Bucket, u32>,
    clients: HashMap<(Bucket, IpAddr), u32>,
}

impl Window {
    #[allow(
        clippy::single_call_fn,
        reason = "the window accepts an explicit instant for deterministic tests"
    )]
    fn starting_at(start: Instant) -> Self {
        Self {
            start,
            totals: HashMap::new(),
            clients: HashMap::new(),
        }
    }

    fn allow(
        &mut self,
        bucket: Bucket,
        client: IpAddr,
        now: Instant,
    ) -> bool {
        if now.duration_since(self.start) >= WINDOW {
            self.start = now;
            self.totals.clear();
            self.clients.clear();
        }
        let (per_client, total) = bucket.allowances();
        let requests = self.totals.entry(bucket).or_default();
        if *requests >= total {
            return false;
        }
        // A client entry is only inserted before the global limit is reached.
        let client_requests = self.clients.entry((bucket, client)).or_default();
        if *client_requests >= per_client {
            return false;
        }
        *client_requests = client_requests.saturating_add(1);
        *requests = requests.saturating_add(1);
        true
    }
}

pub struct RateLimits(Mutex<Window>);

impl RateLimits {
    #[allow(
        clippy::single_call_fn,
        reason = "configuration constructors centralize their invariants"
    )]
    pub(crate) fn new() -> Self {
        Self(Mutex::new(Window::starting_at(Instant::now())))
    }

    pub(crate) fn allow(
        &self,
        request: &Request,
        trust_proxy: bool,
    ) -> bool {
        let Some(bucket) = Bucket::request(request) else {
            return true;
        };
        let peer = request
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map_or_else(|| Ipv4Addr::LOCALHOST.into(), |peer| peer.0.ip());
        let client = if trust_proxy {
            forwarded_client_ip(request.headers()).unwrap_or(peer)
        } else {
            peer
        };
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .allow(bucket, network(client), Instant::now())
    }
}

#[allow(
    clippy::single_call_fn,
    reason = "forwarded header parsing isolates the proxy trust boundary"
)]
fn forwarded_client_ip(headers: &axum::http::HeaderMap) -> Option<IpAddr> {
    headers
        .get_all("x-forwarded-for")
        .iter()
        .rev()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.rsplit(','))
        .map(str::trim)
        .find_map(|part| part.parse::<IpAddr>().ok())
}

#[allow(
    clippy::single_call_fn,
    reason = "client network normalization has its own IPv4 and IPv6 policy"
)]
fn network(ip: IpAddr) -> IpAddr {
    match ip {
        | IpAddr::V4(ip) => ip.into(),
        | IpAddr::V6(ip) => {
            ip.to_ipv4_mapped().map_or_else(
                || Ipv6Addr::from_bits(ip.to_bits() & (u128::MAX << 64)).into(),
                IpAddr::V4,
            )
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_client_hits_its_limit_without_blocking_another_client() {
        let now = Instant::now();
        let mut window = Window::starting_at(now);
        let client = Ipv4Addr::LOCALHOST.into();
        let another = Ipv4Addr::new(192, 0, 2, 2).into();
        let bucket = Bucket::DeviceStart;
        for _ in 0..bucket.allowances().0 {
            assert!(window.allow(bucket, client, now));
        }
        assert!(!window.allow(bucket, client, now));
        assert!(window.allow(bucket, another, now));
        assert!(window.allow(bucket, client, now + WINDOW));
    }

    #[test]
    fn adjacent_ipv6_client_addresses_share_their_network_limit() {
        let client: IpAddr = "2001:db8::1".parse().unwrap();
        let another: IpAddr = "2001:db8::16".parse().unwrap();
        assert_eq!(network(client), network(another));
    }

    #[test]
    fn a_full_global_bucket_resets_without_blocking_a_different_operation() {
        let now = Instant::now();
        let mut window = Window::starting_at(now);
        let bucket = Bucket::Playground;
        let (per_client, total) = bucket.allowances();
        for index in 0..total {
            // Each client stays within its own allowance until all global slots are used.
            let host = u8::try_from(index / per_client + 1).unwrap();
            let client = Ipv4Addr::new(192, 0, 2, host).into();
            assert!(window.allow(bucket, client, now));
        }
        let fresh = Ipv4Addr::new(192, 0, 2, 254).into();
        assert!(!window.allow(bucket, fresh, now + WINDOW - Duration::from_millis(1)));
        assert!(window.allow(Bucket::DeviceStart, fresh, now));
        assert!(window.allow(bucket, fresh, now + WINDOW));
    }

    #[test]
    fn mapped_ipv6_does_not_create_a_second_limit_for_an_ipv4_client() {
        let ipv4 = Ipv4Addr::new(192, 0, 2, 6);
        assert_eq!(network(ipv4.to_ipv6_mapped().into()), network(ipv4.into()));
        let another: IpAddr = "2001:db8:0:1::1".parse().unwrap();
        let client: IpAddr = "2001:db8::1".parse().unwrap();
        assert_ne!(network(client), network(another));
    }

    #[test]
    fn a_rate_limit_covers_only_its_http_method_and_route() {
        let limits = RateLimits::new();
        let request = |method, uri| {
            Request::builder()
                .method(method)
                .uri(uri)
                .body(axum::body::Body::empty())
                .unwrap()
        };
        let run = request(Method::POST, "/api/v1/playground/run?lang=en");
        for _ in 0..Bucket::Playground.allowances().0 {
            assert!(limits.allow(&run, false));
        }
        assert!(!limits.allow(&run, false));
        let other_method = request(Method::GET, "/crates");
        let other_bucket = request(Method::POST, "/api/v1/auth/device");
        assert!(limits.allow(&other_method, false));
        assert!(limits.allow(&other_bucket, false));
    }

    #[test]
    fn x_forwarded_for_uses_rightmost_valid_ip_when_proxy_is_trusted() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            axum::http::HeaderValue::from_static("198.51.100.1, 203.0.113.5, garbage"),
        );
        assert_eq!(
            forwarded_client_ip(&headers),
            Some(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 5)))
        );

        let limits = RateLimits::new();
        let make_req = |xff: &'static str| {
            Request::builder()
                .method(Method::POST)
                .uri("/account/keys")
                .header("x-forwarded-for", xff)
                .body(axum::body::Body::empty())
                .expect("valid request")
        };
        let client_a = make_req("198.51.100.1, 203.0.113.10");
        let client_b = make_req("198.51.100.1, 203.0.113.20");
        for _ in 0..Bucket::BrowserMutation.allowances().0 {
            assert!(limits.allow(&client_a, true));
        }
        assert!(!limits.allow(&client_a, true));
        assert!(limits.allow(&client_b, true));
    }
}

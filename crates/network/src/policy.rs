//! The single entry point that callers use to find out what to do with an
//! outbound request. Composes the tracker blocker, the HTTPS upgrader, and
//! any per-site overrides into one decision.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use url::Url;
use wis_core::{PerSitePolicy, PrivacyMode, UpstreamProxy};

use crate::blocker::{BlockerVerdict, RequestType, TrackerBlocker};
use crate::cloaking::Cloaking;
use crate::error::NetworkResult;
use crate::upgrader::{is_loopback, HttpsUpgrader, UpgradeAction};
use wis_core::sites::domain::registrable_domain;

/// Everything the policy engine needs to know about a single outbound
/// request. Built by the transport layer just before sending.
#[derive(Debug, Clone)]
pub struct OutboundRequest<'a> {
    pub url: &'a Url,
    pub source_url: &'a Url,
    pub request_type: RequestType,
}

/// The result of running a request through the [`RequestPolicy`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Decision {
    /// Send the request as-is.
    Allow,
    /// Rewrite the request URL to the supplied (upgraded) URL, then send.
    Rewrite { url: Url },
    /// Drop the request. `reason` is the rule text or policy name.
    Block { reason: String },
}

pub struct RequestPolicy {
    privacy_mode: PrivacyMode,
    blocker: Arc<TrackerBlocker>,
    upgrader: HttpsUpgrader,
    per_site: Vec<PerSitePolicy>,
    upstream: Option<UpstreamProxy>,
    global_privacy_control: bool,
    refuse_all: bool,
    cloaking: Option<Arc<Cloaking>>,
    /// Registrable domains whose blocking is off in the site panel.
    unblocked_sites: Arc<HashSet<String>>,
    /// Set once a layer that sees the page holds the same lists.
    page_aware_lists: Option<Arc<AtomicBool>>,
}

impl RequestPolicy {
    pub fn new(privacy_mode: PrivacyMode, blocker: Arc<TrackerBlocker>) -> Self {
        Self {
            upgrader: HttpsUpgrader::new(privacy_mode),
            blocker,
            privacy_mode,
            per_site: Vec::new(),
            upstream: None,
            global_privacy_control: false,
            refuse_all: false,
            cloaking: None,
            unblocked_sites: Arc::default(),
            page_aware_lists: None,
        }
    }

    /// Refuse every request, for a workspace whose route cannot be reached.
    pub fn refusing_all(self) -> Self {
        Self {
            refuse_all: true,
            ..self
        }
    }

    pub fn refuses_all(&self) -> bool {
        self.refuse_all
    }

    /// Send `Sec-GPC: 1` on every request the proxy forwards itself.
    pub fn with_global_privacy_control(self, enabled: bool) -> Self {
        Self {
            global_privacy_control: enabled,
            ..self
        }
    }

    /// Attach per-host overrides. Later entries override earlier ones for
    /// the same host.
    pub fn with_per_site(self, per_site: Vec<PerSitePolicy>) -> Self {
        Self { per_site, ..self }
    }

    /// Route all connections through an upstream proxy (e.g. Tor via SOCKS5).
    pub fn with_upstream(self, upstream: UpstreamProxy) -> Self {
        Self {
            upstream: Some(upstream),
            ..self
        }
    }

    pub fn upstream(&self) -> Option<&UpstreamProxy> {
        self.upstream.as_ref()
    }

    pub fn privacy_mode(&self) -> PrivacyMode {
        self.privacy_mode
    }

    pub fn global_privacy_control(&self) -> bool {
        self.global_privacy_control
    }

    /// Run the request through the full policy. The order is significant:
    /// 1. Apply HTTPS upgrade.
    /// 2. Consult the tracker blocker on the (possibly rewritten) URL.
    /// 3. Honour per-site overrides last so they have the final say.
    pub fn decide(&self, request: &OutboundRequest<'_>) -> NetworkResult<Decision> {
        if self.refuse_all {
            return Ok(Decision::Block {
                reason: "the workspace's route is unavailable".into(),
            });
        }
        if self.upstream.is_some() && is_loopback(request.url) {
            return Ok(Decision::Block {
                reason: "local addresses are unreachable over this workspace's Tor or SOCKS route"
                    .into(),
            });
        }

        // HTTPS upgrade
        let effective_url = match self.upgrader.decide(request.url) {
            UpgradeAction::Keep => request.url.clone(),
            UpgradeAction::UpgradeToHttps(u) => u,
            UpgradeAction::Block => {
                return Ok(Decision::Block {
                    reason: "https-only policy blocked plaintext request".into(),
                });
            }
        };

        // Per-site overrides
        if let Some(host) = effective_url.host_str() {
            if let Some(override_policy) = self.lookup_per_site(host) {
                if !override_policy.allow_third_party
                    && is_third_party(&effective_url, request.source_url)
                {
                    return Ok(Decision::Block {
                        reason: format!("per-site policy for {host} blocks third-party"),
                    });
                }
            }
        }

        // Tracker blocking
        let verdict =
            self.blocker
                .check_request(&effective_url, request.source_url, request.request_type)?;
        match verdict {
            BlockerVerdict::Block { reason }
                if !self.lists_stand_down(&effective_url, request.source_url) =>
            {
                Ok(Decision::Block { reason })
            }
            _ if effective_url == *request.url => Ok(Decision::Allow),
            _ => Ok(Decision::Rewrite { url: effective_url }),
        }
    }

    pub fn with_cloaking(self, cloaking: Arc<Cloaking>) -> Self {
        Self {
            cloaking: Some(cloaking),
            ..self
        }
    }

    pub fn with_unblocked_sites(self, unblocked_sites: Arc<HashSet<String>>) -> Self {
        Self {
            unblocked_sites,
            ..self
        }
    }

    /// Once `ready`, the proxy leaves the layer with the hosts an exception
    /// names, and stand down while a tab shows a site with blocking off.
    pub fn with_page_aware_lists(self, ready: Arc<AtomicBool>) -> Self {
        Self {
            page_aware_lists: Some(ready),
            ..self
        }
    }

    /// The lists leave a request alone in Permissive, from a page of a site
    /// with blocking off, for the page a tab is opening or shows, and for a
    /// site with blocking off while a tab shows it. Judged only once the
    /// lists would block.
    fn lists_stand_down(&self, url: &Url, source: &Url) -> bool {
        if self.privacy_mode == PrivacyMode::Permissive {
            return true;
        }

        let Some(host) = url.host_str() else {
            return false;
        };
        let site_unblocked = |site: &str| self.unblocked_sites.contains(site);
        let any_unblocked = !self.unblocked_sites.is_empty();
        let from_unblocked_page = any_unblocked
            && source != url
            && source
                .host_str()
                .is_some_and(|page| site_unblocked(&registrable_domain(page)));
        let page_aware = self
            .page_aware_lists
            .as_ref()
            .is_some_and(|ready| ready.load(Ordering::Acquire));
        let deferred = page_aware && self.blocker.names_in_exception(host);
        if from_unblocked_page || deferred {
            return true;
        }

        let Some(cloaking) = self.cloaking.as_deref() else {
            return false;
        };
        if cloaking.is_open(host) {
            return true;
        }

        any_unblocked && {
            let site = registrable_domain(host);
            (site_unblocked(&site) && cloaking.shows_site(&site))
                || (page_aware && cloaking.shows_any(&self.unblocked_sites))
        }
    }

    pub fn uncloaks(&self) -> bool {
        self.cloaking.is_some()
            && self.privacy_mode != PrivacyMode::Permissive
            && self.upstream.is_none()
    }

    /// The alias that hides a listed tracker behind `host`. Every alias in the
    /// chain counts. Like uBO, an alias on the host's own site, a page being
    /// opened and a host a list excepts are left alone.
    pub fn cloaking_alias<'a>(&self, host: &str, aliases: &'a [String]) -> Option<&'a str> {
        let cloaking = self.cloaking.as_ref()?;
        let site = wis_core::sites::domain::registrable_domain(host);
        let alias = aliases.iter().map(String::as_str).find(|alias| {
            wis_core::sites::domain::registrable_domain(alias) != site
                && self.blocker.blocks_alias(alias, host)
        })?;
        let spared = cloaking.is_page(host)
            || self.unblocked_sites.contains(&site)
            || self.blocker.excepts_tunnel(host);
        (!spared).then_some(alias)
    }

    pub fn record_uncloaked(&self, host: &str) {
        if let Some(cloaking) = &self.cloaking {
            cloaking.record_uncloaked(host);
        }
    }

    fn lookup_per_site(&self, host: &str) -> Option<&PerSitePolicy> {
        self.per_site.iter().rev().find(|p| p.host == host)
    }
}

/// In future, the public-suffix list will be used to compare
/// effective top-level domains (so `mail.example.com` and `www.example.com`
/// are first-party).
fn is_third_party(url: &Url, source_url: &Url) -> bool {
    match (url.host_str(), source_url.host_str()) {
        (Some(a), Some(b)) => a != b,
        _ => false,
    }
}

use crate::failure;
use std::fmt;
use swallowtail_core::{CredentialMechanism, EndpointAudience};
use swallowtail_runtime::RuntimeFailure;
use url::{Host, Url};

/// Built-in Chat Completions endpoint profiles.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum EndpointPreset {
    /// Unauthenticated Ollama listener with the `/v1` API base.
    Ollama,
    /// Unauthenticated llama.cpp server listener with the `/v1` API base.
    LlamaCpp,
    /// Kimi Open Platform at `https://api.moonshot.ai/v1`.
    KimiPlatform,
    /// Singapore workspace Model Studio at `/compatible-mode/v1`.
    AlibabaModelStudio,
}

/// Credential mechanism selected for one endpoint.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EndpointAuthentication {
    /// Send no authorization header.
    Unauthenticated,
    /// Lease an API key for this endpoint's audience and send it as a bearer token.
    BearerApiKey,
}

impl EndpointAuthentication {
    pub(crate) const fn mechanism(self) -> CredentialMechanism {
        match self {
            Self::Unauthenticated => CredentialMechanism::Unauthenticated,
            Self::BearerApiKey => CredentialMechanism::ApiKey,
        }
    }
}

/// Model listing available through the selected facade.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ModelListing {
    /// Read model IDs from `GET models` under the approved API base.
    Compatible,
    /// Accept a model selected out of band by the caller.
    Unavailable,
}

/// Exact API base, credential audience, and wire behavior for one selected endpoint.
#[derive(Clone, Eq, PartialEq)]
pub struct EndpointDescriptor {
    base: Url,
    #[cfg(test)]
    fixture_base: Option<Url>,
    audience: EndpointAudience,
    authentication: EndpointAuthentication,
    model_listing: ModelListing,
    preset: Option<EndpointPreset>,
}

impl fmt::Debug for EndpointDescriptor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EndpointDescriptor")
            .field("preset", &self.preset)
            .field("authentication", &self.authentication)
            .field("model_listing", &self.model_listing)
            .finish_non_exhaustive()
    }
}

impl EndpointDescriptor {
    /// Binds a built-in profile to the exact base URL the host must authorize.
    ///
    /// Ollama and llama.cpp accept a loopback IP and caller-selected port.
    /// Alibaba binds the credential audience to the exact workspace hostname.
    ///
    /// # Errors
    ///
    /// Rejects malformed URLs or URLs outside the selected profile.
    pub fn new(preset: EndpointPreset, base_url: &str) -> Result<Self, RuntimeFailure> {
        use EndpointAuthentication::{BearerApiKey, Unauthenticated};
        use EndpointPreset::{AlibabaModelStudio, KimiPlatform, LlamaCpp, Ollama};
        let base = parse_base(base_url)?;
        let host = base.host_str().ok_or_else(endpoint_invalid)?;
        let standard_https = base.scheme() == "https" && base.port().is_none();
        let (audience, authentication, listing) = match preset {
            Ollama | LlamaCpp if loopback(&base) && base.path() == "/v1" => {
                let audience = match preset {
                    Ollama => "ollama.loopback",
                    _ => "llama-cpp.loopback",
                };
                (audience, Unauthenticated, ModelListing::Compatible)
            }
            KimiPlatform if standard_https && host == "api.moonshot.ai" && base.path() == "/v1" => {
                (host, BearerApiKey, ModelListing::Compatible)
            }
            AlibabaModelStudio
                if standard_https
                    && workspace_host(host)
                    && base.path() == "/compatible-mode/v1" =>
            {
                (host, BearerApiKey, ModelListing::Unavailable)
            }
            _ => return Err(endpoint_invalid()),
        };
        let audience = EndpointAudience::new(audience).map_err(|_| endpoint_invalid())?;
        Ok(Self {
            base,
            #[cfg(test)]
            fixture_base: None,
            audience,
            authentication,
            model_listing: listing,
            preset: Some(preset),
        })
    }

    /// Describes another explicitly approved Chat Completions facade.
    ///
    /// # Errors
    ///
    /// Rejects malformed bases and cleartext connections outside unauthenticated
    /// loopback. The caller supplies the exact credential audience, if applicable.
    pub fn custom(
        base_url: &str,
        audience: EndpointAudience,
        authentication: EndpointAuthentication,
        model_listing: ModelListing,
    ) -> Result<Self, RuntimeFailure> {
        let base = parse_base(base_url)?;
        if base.scheme() != "https"
            && !(loopback(&base) && authentication == EndpointAuthentication::Unauthenticated)
        {
            return Err(endpoint_invalid());
        }
        Ok(Self {
            base,
            #[cfg(test)]
            fixture_base: None,
            audience,
            authentication,
            model_listing,
            preset: None,
        })
    }

    /// Borrows the API base for host configuration. Treat it as private.
    #[must_use]
    pub fn base_url(&self) -> &str {
        self.base.as_str()
    }

    /// Returns the audience required on the access profile and host grant.
    #[must_use]
    pub const fn audience(&self) -> &EndpointAudience {
        &self.audience
    }

    /// Returns the endpoint's credential mechanism.
    #[must_use]
    pub const fn authentication(&self) -> EndpointAuthentication {
        self.authentication
    }

    /// Returns the model listing supported by this descriptor.
    #[must_use]
    pub const fn model_listing(&self) -> ModelListing {
        self.model_listing
    }

    pub(crate) fn transport_base(&self) -> &str {
        #[cfg(test)]
        if let Some(base) = &self.fixture_base {
            return base.as_str();
        }
        self.base_url()
    }

    #[cfg(test)]
    pub(crate) fn with_fixture_socket(mut self, address: std::net::SocketAddr) -> Self {
        assert!(address.ip().is_loopback());
        let mut base = Url::parse(&format!("http://{address}")).expect("valid loopback socket");
        base.set_path(self.base.path());
        self.fixture_base = Some(base);
        self
    }

    pub(crate) fn verify_grant(&self, base_url: &str) -> Result<(), RuntimeFailure> {
        if parse_base(base_url)? != self.base {
            return Err(endpoint_invalid());
        }
        Ok(())
    }

    pub(crate) const fn output_limit_field(&self) -> &'static str {
        match self.preset {
            Some(EndpointPreset::KimiPlatform) => "max_completion_tokens",
            _ => "max_tokens",
        }
    }

    pub(crate) const fn permits_reasoning_metadata(&self) -> bool {
        matches!(
            self.preset,
            Some(EndpointPreset::KimiPlatform | EndpointPreset::AlibabaModelStudio)
        )
    }
}

fn parse_base(value: &str) -> Result<Url, RuntimeFailure> {
    let mut url = Url::parse(value).map_err(|_| endpoint_invalid())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(endpoint_invalid());
    }
    let path = url.path().trim_end_matches('/').to_owned();
    url.set_path(&path);
    Ok(url)
}

fn loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    }
}

fn workspace_host(host: &str) -> bool {
    host.strip_suffix(".ap-southeast-1.maas.aliyuncs.com")
        .is_some_and(|workspace| {
            !workspace.is_empty()
                && workspace
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

fn endpoint_invalid() -> RuntimeFailure {
    failure(
        "swallowtail.openai_compatible.endpoint_rejected",
        "The endpoint did not match the selected Chat Completions base",
    )
}

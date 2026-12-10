//! Passkeys: the WebAuthn Level 3 JSON shapes the site passes between the server and the browser's
//! `PublicKeyCredential.parseCreationOptionsFromJSON`, `parseRequestOptionsFromJSON` and
//! `toJSON()`, and the bodies of `/v1/account/passkeys`.
//!
//! The four WebAuthn shapes keep the W3C's member names (`pubKeyCredParams`, `rawId`,
//! `clientDataJSON`), the one place the snake-case rule yields to an external format, because the
//! browser reads and writes them as they are. Binary values are base64url strings without
//! padding, as the W3C's `Base64URLString`.

use serde::{Deserialize, Serialize};

use crate::redact::redacted_debug;

/// The relying party: the site's RP ID and a display name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct RelyingParty {
    pub id: String,
    pub name: String,
}

impl RelyingParty {
    #[must_use]
    pub fn new(id: String, name: String) -> Self {
        Self { id, name }
    }
}

/// The account a new passkey is for: an opaque handle and the names the authenticator shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct UserEntity {
    /// The user handle, base64url.
    pub id: String,
    pub name: String,
    pub display_name: String,
}

impl UserEntity {
    #[must_use]
    pub fn new(id: String, name: String, display_name: String) -> Self {
        Self {
            id,
            name,
            display_name,
        }
    }
}

/// One algorithm the server accepts for a new key, by its COSE identifier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct CredentialParameters {
    /// Always `public-key`.
    #[serde(rename = "type")]
    pub credential_type: String,
    pub alg: i64,
}

impl CredentialParameters {
    #[must_use]
    pub fn new(credential_type: String, alg: i64) -> Self {
        Self {
            credential_type,
            alg,
        }
    }
}

/// A credential the authenticator should use (`allowCredentials`) or must not make again
/// (`excludeCredentials`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct CredentialDescriptor {
    /// Always `public-key`.
    #[serde(rename = "type")]
    pub credential_type: String,
    /// The credential id, base64url.
    pub id: String,
    /// The transports the authenticator reported at registration; hints only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub transports: Vec<String>,
}

impl CredentialDescriptor {
    #[must_use]
    pub fn new(credential_type: String, id: String, transports: Vec<String>) -> Self {
        Self {
            credential_type,
            id,
            transports,
        }
    }
}

/// What kind of authenticator a registration asks for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct AuthenticatorSelection {
    pub resident_key: String,
    pub require_resident_key: bool,
    pub user_verification: String,
}

impl AuthenticatorSelection {
    #[must_use]
    pub fn new(
        resident_key: String,
        require_resident_key: bool,
        user_verification: String,
    ) -> Self {
        Self {
            resident_key,
            require_resident_key,
            user_verification,
        }
    }
}

/// `PublicKeyCredentialCreationOptionsJSON`: the options of a registration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct CreationOptionsJson {
    pub rp: RelyingParty,
    pub user: UserEntity,
    /// The ceremony's challenge, base64url.
    pub challenge: String,
    pub pub_key_cred_params: Vec<CredentialParameters>,
    /// In milliseconds.
    pub timeout: u32,
    pub exclude_credentials: Vec<CredentialDescriptor>,
    pub authenticator_selection: AuthenticatorSelection,
    pub attestation: String,
}

/// What a [`CreationOptionsJson`] is made of; a struct, because it has more members than a
/// constructor should take one by one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreationOptionsParts {
    pub rp: RelyingParty,
    pub user: UserEntity,
    pub challenge: String,
    pub pub_key_cred_params: Vec<CredentialParameters>,
    pub timeout: u32,
    pub exclude_credentials: Vec<CredentialDescriptor>,
    pub authenticator_selection: AuthenticatorSelection,
    pub attestation: String,
}

impl CreationOptionsJson {
    #[must_use]
    pub fn new(parts: CreationOptionsParts) -> Self {
        let CreationOptionsParts {
            rp,
            user,
            challenge,
            pub_key_cred_params,
            timeout,
            exclude_credentials,
            authenticator_selection,
            attestation,
        } = parts;
        Self {
            rp,
            user,
            challenge,
            pub_key_cred_params,
            timeout,
            exclude_credentials,
            authenticator_selection,
            attestation,
        }
    }
}

/// `PublicKeyCredentialRequestOptionsJSON`: the options of a sign-in or a proof. An empty
/// `allowCredentials` lets the authenticator offer any passkey of the site.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct RequestOptionsJson {
    /// The ceremony's challenge, base64url.
    pub challenge: String,
    /// In milliseconds.
    pub timeout: u32,
    pub rp_id: String,
    pub allow_credentials: Vec<CredentialDescriptor>,
    pub user_verification: String,
}

impl RequestOptionsJson {
    #[must_use]
    pub fn new(
        challenge: String,
        timeout: u32,
        rp_id: String,
        allow_credentials: Vec<CredentialDescriptor>,
        user_verification: String,
    ) -> Self {
        Self {
            challenge,
            timeout,
            rp_id,
            allow_credentials,
            user_verification,
        }
    }
}

/// `AuthenticationExtensionsClientOutputsJSON`. No extension is requested, so the server reads
/// none of its members; whatever the browser sends decodes and is dropped.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct ClientExtensionOutputs {}

/// `AuthenticatorAttestationResponseJSON`: the members the server reads.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct AttestationResponseJson {
    #[serde(rename = "clientDataJSON")]
    pub client_data_json: String,
    pub attestation_object: String,
    #[serde(default)]
    pub transports: Vec<String>,
}
redacted_debug!(AttestationResponseJson { transports ; client_data_json, attestation_object });

/// `RegistrationResponseJSON`, as `PublicKeyCredential.toJSON()` writes it after a registration.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct RegistrationResponseJson {
    pub id: String,
    pub raw_id: String,
    pub response: AttestationResponseJson,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authenticator_attachment: Option<String>,
    #[serde(default)]
    pub client_extension_results: ClientExtensionOutputs,
    #[serde(rename = "type")]
    pub credential_type: String,
}
redacted_debug!(RegistrationResponseJson { authenticator_attachment, credential_type ; id, raw_id, response });

/// `AuthenticatorAssertionResponseJSON`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct AssertionResponseJson {
    #[serde(rename = "clientDataJSON")]
    pub client_data_json: String,
    pub authenticator_data: String,
    pub signature: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_handle: Option<String>,
}
redacted_debug!(AssertionResponseJson { ; client_data_json, authenticator_data, signature, user_handle });

/// `AuthenticationResponseJSON`, as `PublicKeyCredential.toJSON()` writes it after a sign-in or a
/// proof.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct AuthenticationResponseJson {
    pub id: String,
    pub raw_id: String,
    pub response: AssertionResponseJson,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authenticator_attachment: Option<String>,
    #[serde(default)]
    pub client_extension_results: ClientExtensionOutputs,
    #[serde(rename = "type")]
    pub credential_type: String,
}
redacted_debug!(AuthenticationResponseJson { authenticator_attachment, credential_type ; id, raw_id, response });

/// `POST /v1/account/passkeys`: the new credential and its label (the server names it after the
/// day when the label is absent).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PasskeyRegistration {
    pub credential: RegistrationResponseJson,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}
redacted_debug!(PasskeyRegistration { name ; credential });

/// The added passkey's id, and the backup codes when the passkey turned two-factor sign-in on
/// (shown once).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct PasskeyCreated {
    pub id: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backup_codes: Option<Vec<String>>,
}
redacted_debug!(PasskeyCreated { id ; backup_codes });

impl PasskeyCreated {
    #[must_use]
    pub fn new(id: i64, backup_codes: Option<Vec<String>>) -> Self {
        Self { id, backup_codes }
    }
}

/// One passkey of the account, as `GET /v1/account/passkeys` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[non_exhaustive]
pub struct Passkey {
    pub id: i64,
    pub name: String,
    /// In Unix seconds.
    pub created_at: i64,
    /// In Unix seconds; absent before the first use.
    pub last_used_at: Option<i64>,
    /// Whether the authenticator says the passkey is backed up (synced).
    pub backed_up: bool,
}

impl Passkey {
    #[must_use]
    pub fn new(
        id: i64,
        name: String,
        created_at: i64,
        last_used_at: Option<i64>,
        backed_up: bool,
    ) -> Self {
        Self {
            id,
            name,
            created_at,
            last_used_at,
            backed_up,
        }
    }
}

/// `PATCH /v1/account/passkeys/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct PasskeyRename {
    pub name: String,
}

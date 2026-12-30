use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use ring::signature::{UnparsedPublicKey, ECDSA_P256_SHA256_FIXED};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::net::SocketAddr;
use std::path::PathBuf;
use subtle::ConstantTimeEq;
use crate::web::capabilities::WriteFlags;
use crate::web::host_policy::RemotePolicy;
use super::{identity::HostIdentity, registry::{Access, Approval, Credential, Device, DeviceOrigin, DeviceRegistry}, principal::RemoteAuth, WebAuthToken};
use troupe_protocol::ws::{AuthDevice, AuthHost, DeviceAccess, DeviceApproval, DeviceAuthCapabilities, DeviceAuthenticateReply};

const SPKI_PREFIX: &[u8] = &[48,89,48,19,6,7,42,134,72,206,61,2,1,6,8,42,134,72,206,61,3,1,7,3,66,0];
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Unavailable,
    Replay,
    Expired,
    InvalidSecret,
    InvalidKey,
    InvalidSignature,
    UnknownCredential,
    Revoked,
    NotApproved,
    WrongKey,
    Pairing(super::pairing::Error),
}
impl Error {
    pub fn code(&self) -> &'static str { match self {
        Self::Unavailable => "AUTH_UNAVAILABLE", Self::Replay => "AUTH_REPLAY", Self::Expired => "AUTH_EXPIRED",
        Self::InvalidSecret => "AUTH_INVALID_SECRET",
        Self::InvalidKey => "AUTH_INVALID_KEY", Self::InvalidSignature => "AUTH_INVALID_SIGNATURE",
        Self::UnknownCredential => "AUTH_UNKNOWN_CREDENTIAL", Self::Revoked => "AUTH_REVOKED",
        Self::NotApproved => "AUTH_NOT_APPROVED", Self::WrongKey => "AUTH_WRONG_KEY",
        Self::Pairing(error) => error.code(),
    } }
}
impl From<super::pairing::Error> for Error {
    fn from(error: super::pairing::Error) -> Self { Self::Pairing(error) }
}
pub fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64 }
pub fn transcript(host: &str, carrier: &str, nonce: &str, secret: &str, key: &str) -> String {
    let version = if carrier == "http" { "troupe-http-auth-v1" } else { "troupe-auth-v2" };
    format!("{version}\n{host}\n{carrier}\n{nonce}\n{}\n{}", B64.encode(Sha256::digest(secret.as_bytes())), B64.encode(Sha256::digest(key.as_bytes())))
}
pub struct Challenge {
    host: HostIdentity,
    auth: std::sync::Arc<RemoteAuth>,
    carrier: String,
    rate_peer: String,
    write_peer: SocketAddr,
    write_flags: WriteFlags,
    nonce: String,
    expires: u64,
    consumed: bool,
    policy: RemotePolicy,
}
impl Challenge {
    #[cfg(test)]
    pub fn new(dir: PathBuf, carrier: &str) -> Result<Self, Error> {
        // Fail closed: the default write peer is a non-loopback TEST-NET-1
        // address, so `redeem_pairing` caps FullControl grants to view-only.
        // Tests that need a write-capable redemption opt in explicitly via
        // `new_for_peer` with a loopback peer.
        Self::new_for_peer(
            dir,
            carrier,
            "unknown",
            SocketAddr::from(([192, 0, 2, 1], 0)),
            WriteFlags {
                allow_remote_writes: false,
                shared_live_writes_denied: false,
            },
            crate::web::host_policy::current(),
        )
    }

    pub fn new_for_peer(
        dir: PathBuf,
        carrier: &str,
        rate_peer: impl Into<String>,
        write_peer: SocketAddr,
        write_flags: WriteFlags,
        policy: RemotePolicy,
    ) -> Result<Self, Error> {
        let auth = RemoteAuth::shared(dir.clone()).map_err(|_| Error::Unavailable)?;
        let host = auth.host().clone();
        let mut bytes = [0; 32];
        getrandom::getrandom(&mut bytes).map_err(|_| Error::Unavailable)?;
        Ok(Self {
            host,
            auth,
            carrier: carrier.into(),
            rate_peer: rate_peer.into(),
            write_peer,
            write_flags,
            nonce: B64.encode(bytes),
            expires: now() + 30_000,
            consumed: false,
            policy,
        })
    }
    pub(crate) fn http(
        dir: PathBuf,
        nonce: String,
        expires: u64,
        write_peer: SocketAddr,
        write_flags: WriteFlags,
        policy: RemotePolicy,
    ) -> Result<Self, Error> {
        let mut challenge =
            Self::new_for_peer(dir, "http", "unknown", write_peer, write_flags, policy)?;
        challenge.nonce = nonce;
        challenge.expires = expires;
        Ok(challenge)
    }
    pub fn payload(&self) -> Value { json!({"version":2,"hostId":self.host.id,"publicSpki":self.host.public_spki,"nonce":self.nonce,"expiresAt":self.expires,"carrier":self.carrier}) }
    pub fn remote_auth(&self) -> std::sync::Arc<RemoteAuth> {
        std::sync::Arc::clone(&self.auth)
    }

    #[cfg(test)]
    pub(crate) fn with_policy_for_test(mut self, policy: RemotePolicy) -> Self {
        self.policy = policy;
        self
    }

    pub fn authenticate(&mut self, payload: &Value) -> Result<(Device, DeviceAuthenticateReply), Error> {
        self.authenticate_with_legacy_token(payload, None, Access::ViewOnly)
    }

    /// Authenticate one v2 payload. When its single secret is the legacy
    /// bearer token, `legacy_token` is the host's current token and
    /// `legacy_access` is the ceiling that token grants on this connection.
    pub fn authenticate_with_legacy_token(
        &mut self,
        payload: &Value,
        legacy_token: Option<&WebAuthToken>,
        legacy_access: Access,
    ) -> Result<(Device, DeviceAuthenticateReply), Error> {
        self.auth.refresh().map_err(|_| Error::Unavailable)?;
        if !self.auth.with_registry(|registry| {
            registry.identity_generation == self.host.generation && registry.host_id == self.host.id
        }) {
            return Err(Error::Unavailable);
        }
        if ["credential", "pairingCode", "token", "connectGrant"]
            .iter()
            .filter(|k| payload.get(**k).is_some())
            .count()
            != 1
        {
            return Err(Error::InvalidSecret);
        }
        let (device, credential, approval_code) = if payload.get("pairingCode").is_some() {
            let (device, credential, approval_code, recovered) = self.verify_pairing(payload, now())?;
            if !recovered {
                self.auth.emit_device_paired(&device, approval_code.clone(), false);
            }
            (device, Some(credential), approval_code)
        } else if payload.get("connectGrant").is_some() {
            let enrolled = self.verify_connect_grant(payload, now(), legacy_access)?;
            let device = enrolled.device;
            // A new device, or a new code for this computer to compare. A
            // retry or an open request keeping its code tells nobody again.
            if enrolled.created || enrolled.fresh_code {
                self.auth
                    .emit_device_paired(&device, enrolled.approval_code.clone(), false);
            }
            if enrolled.created {
                self.auth.emit_device_enrolled(&device);
            }
            if enrolled.upgraded {
                self.auth.emit_device_approved(&device);
            }
            (device, Some(enrolled.credential), enrolled.approval_code)
        } else if payload.get("token").is_some() {
            let (device, credential, created) = self.verify_legacy_token(payload, now(), legacy_token, legacy_access)?;
            if created {
                self.auth.emit_device_paired(&device, None, true);
            }
            (device, credential, None)
        } else {
            let auth = std::sync::Arc::clone(&self.auth);
            let device = auth.with_registry(|registry| self.verify(payload, registry, now()))?;
            // The other branches write `last_seen` as they enroll or refresh the row.
            auth.note_seen(&device.id, now());
            // A stored credential never raises access: only a freshly verified
            // owner grant (the `connectGrant` branch) can.
            (device, None, None)
        };
        let reply = DeviceAuthenticateReply {
            routes: if device.approval == Approval::Approved { Some(super::routes::current(self.auth.dir())) } else { None },
            version: 2,
            host: AuthHost {
                id: self.host.id.clone(),
                display_name: self.host.display_name.clone(),
                public_spki: self.host.public_spki.clone(),
                generation: self.host.generation,
            },
            device: AuthDevice {
                id: device.id.clone(),
                approval: wire_approval(&device.approval),
                access: wire_access(&device.access),
            },
            capabilities: DeviceAuthCapabilities { write: false, host_local: false },
            history_mode: None,
            runtime_policy: None,
            protocol_version: None,
            credential,
            approval_code,
            changes_requested: device.changes_requested(),
            can_request_changes: device.can_request_changes(),
        };
        Ok((device, reply))
    }

    fn check_open(&mut self, time: u64) -> Result<(), Error> {
        if self.consumed { return Err(Error::Replay); }
        if time > self.expires { return Err(Error::Expired); }
        Ok(())
    }

    fn verify(&mut self, p: &Value, registry: &DeviceRegistry, time: u64) -> Result<Device, Error> {
        self.check_open(time)?;
        let secret = p["credential"].as_str().filter(|s| !s.is_empty()).ok_or(Error::UnknownCredential)?;
        let device = registry
            .devices
            .iter()
            .find(|d| d.origin != DeviceOrigin::Compat && Credential::verify(secret, &d.credential_hash))
            .ok_or(Error::UnknownCredential)?;
        if device.revoked { return Err(Error::Revoked); }
        if matches!(device.approval, Approval::Rejected) { return Err(Error::NotApproved); }
        let key = p["publicSpki"].as_str().ok_or(Error::InvalidKey)?;
        let public_key = valid_spki(key)?;
        if key != device.public_spki || p["deviceId"].as_str().is_some_and(|id| id != device.id) { return Err(Error::WrongKey); }
        let sig = valid_signature(p)?;
        self.consumed = true;
        verify_signature(&public_key, &transcript(&self.host.id, &self.carrier, &self.nonce, secret, key), &sig)?;
        log::info!("Remote signed device challenge accepted");
        Ok(device.clone())
    }

    fn verify_legacy_token(
        &mut self,
        p: &Value,
        time: u64,
        expected_token: Option<&WebAuthToken>,
        access: Access,
    ) -> Result<(Device, Option<String>, bool), Error> {
        self.check_open(time)?;
        let token = p["token"].as_str().filter(|s| !s.is_empty()).ok_or(Error::InvalidSecret)?;
        let expected = expected_token.ok_or(Error::InvalidSecret)?;
        if !bool::from(expected.as_str().as_bytes().ct_eq(token.as_bytes())) {
            return Err(Error::InvalidSecret);
        }
        let key = p["publicSpki"].as_str().ok_or(Error::InvalidKey)?;
        let public_key = valid_spki(key)?;
        let sig = valid_signature(p)?;
        self.consumed = true;
        verify_signature(&public_key, &transcript(&self.host.id, &self.carrier, &self.nonce, token, key), &sig)?;
        let enrollment = self.auth.enroll_legacy_device(
            key,
            p["name"].as_str(),
            p["platform"].as_str(),
            p["deviceId"].as_str(),
            access,
            time,
            self.policy,
        )?;
        log::info!("Remote legacy token challenge accepted");
        Ok((enrollment.device, enrollment.credential, enrollment.created))
    }

    fn verify_pairing(&mut self, p: &Value, time: u64) -> Result<(Device, String, Option<String>, bool), Error> {
        self.check_open(time)?;
        let code = p["pairingCode"].as_str().filter(|s| !s.is_empty()).ok_or(Error::InvalidSecret)?;
        let key = p["publicSpki"].as_str().ok_or(Error::InvalidKey)?;
        let public_key = valid_spki(key)?;
        let sig = valid_signature(p)?;
        self.consumed = true;
        verify_signature(&public_key, &transcript(&self.host.id, &self.carrier, &self.nonce, code, key), &sig)?;
        let redemption = self.auth.redeem_pairing(
            code,
            key,
            p["name"].as_str(),
            p["platform"].as_str(),
            &self.rate_peer,
            self.write_peer,
            self.write_flags,
            time,
            self.policy,
        )?;
        log::info!("Remote pairing redemption accepted");
        Ok((redemption.device, redemption.credential, redemption.approval_code, redemption.recovered))
    }

    fn verify_connect_grant(
        &mut self,
        p: &Value,
        time: u64,
        access: Access,
    ) -> Result<super::connect_grant::ConnectEnrollment, Error> {
        if self.carrier == "http" {
            return Err(Error::InvalidSecret);
        }
        self.check_open(time)?;
        let grant = p["connectGrant"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(Error::InvalidSecret)?;
        let key = p["publicSpki"].as_str().ok_or(Error::InvalidKey)?;
        let public_key = valid_spki(key)?;
        let sig = valid_signature(p)?;
        let connect_cfg = super::connect_grant::ConnectConfigFile::load_or_default(&self.auth.storage_dir);
        super::connect_grant::verify_connect_grant_claims(&connect_cfg, &self.host.id, key, grant, time)?;
        self.consumed = true;
        verify_signature(
            &public_key,
            &transcript(&self.host.id, &self.carrier, &self.nonce, grant, key),
            &sig,
        )?;
        let enrolled = self.auth.enroll_connect_device(
            key,
            p["name"].as_str(),
            p["platform"].as_str(),
            access,
            time,
            self.policy,
        )?;
        log::info!("Remote Troupe Connect grant accepted");
        Ok(enrolled)
    }
}

pub(crate) fn valid_spki(key: &str) -> Result<Vec<u8>, Error> {
    let der = B64.decode(key).map_err(|_| Error::InvalidKey)?;
    if der.len() != 91 || !der.starts_with(SPKI_PREFIX) || der[26] != 4 { return Err(Error::InvalidKey); }
    Ok(der[26..].to_vec())
}

fn valid_signature(p: &Value) -> Result<Vec<u8>, Error> {
    let sig = B64.decode(p["signature"].as_str().ok_or(Error::InvalidSignature)?).map_err(|_| Error::InvalidSignature)?;
    if sig.len() != 64 { return Err(Error::InvalidSignature); }
    Ok(sig)
}

pub(crate) fn verify_signature(public_key: &[u8], transcript: &str, signature: &[u8]) -> Result<(), Error> {
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, public_key)
        .verify(transcript.as_bytes(), signature)
        .map_err(|_| Error::InvalidSignature)
}

fn wire_access(access: &Access) -> DeviceAccess {
    match access {
        Access::ViewOnly => DeviceAccess::ViewOnly,
        Access::FullControl => DeviceAccess::FullControl,
    }
}

fn wire_approval(approval: &Approval) -> DeviceApproval {
    match approval {
        Approval::Pending => DeviceApproval::Pending,
        Approval::Approved => DeviceApproval::Approved,
        Approval::Rejected => DeviceApproval::Rejected,
    }
}

#[cfg(test)]
#[path = "challenge_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "challenge_test_support.rs"]
mod test_support;
#[cfg(test)]
pub(crate) use test_support::{register_signed_test_device, register_signed_test_device_with_access, signed_test_payload, signed_test_payload_for, TestClientKey};

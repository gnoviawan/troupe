use super::*;

use ring::{
    rand::SystemRandom,
    signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING},
};

use crate::web::auth::registry::Access;


/// A fresh device key for tests that need to choose the authenticate secret
/// (pairing code, legacy token, or enrolled credential) at each call.
pub(crate) struct TestClientKey {
    key: EcdsaKeyPair,
    public: String,
}

impl TestClientKey {
    pub(crate) fn new() -> Self {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng).unwrap();
        let mut der = SPKI_PREFIX.to_vec();
        der.extend_from_slice(key.public_key().as_ref());
        Self { key, public: B64.encode(der) }
    }

    pub(crate) fn payload(
        &self,
        challenge: &Value,
        secret_field: &str,
        secret: &str,
        device_id: Option<&str>,
    ) -> Value {
        let text = transcript(
            challenge["hostId"].as_str().unwrap(),
            challenge["carrier"].as_str().unwrap(),
            challenge["nonce"].as_str().unwrap(),
            secret,
            &self.public,
        );
        let signature = B64.encode(
            self.key
                .sign(&SystemRandom::new(), text.as_bytes())
                .unwrap()
                .as_ref(),
        );
        let mut payload = json!({
            "version": 2,
            "protocolVersion": crate::web::ws::WS_PROTOCOL_VERSION,
            "clientInstanceId": "signed-tab",
            "publicSpki": self.public,
            "signature": signature,
            "name": "Alice phone",
            "platform": "ios",
        });
        payload[secret_field] = json!(secret);
        if let Some(device_id) = device_id {
            payload["deviceId"] = json!(device_id);
        }
        payload
    }
}

/// A registered signed device plus the private key needed to authenticate it
/// again under a fresh challenge nonce.
pub(crate) struct SignedTestDevice {
    key: EcdsaKeyPair,
    device_id: String,
    credential: String,
    public: String,
}

impl SignedTestDevice {
    fn register(dir: &std::path::Path, device_id: &str, credential: &str, approval: Approval) -> Self {
        Self::register_with_access(dir, device_id, credential, approval, Access::FullControl)
    }

    fn register_with_access(dir: &std::path::Path, device_id: &str, credential: &str, approval: Approval, access: Access) -> Self {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let key = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng).unwrap();
        let mut der = SPKI_PREFIX.to_vec();
        der.extend_from_slice(key.public_key().as_ref());
        let public = B64.encode(der);
        let mut registry = DeviceRegistry::load(dir).unwrap();
        registry
            .upsert(
                dir,
                Device {
                    id: device_id.into(),
                    name: "Device".into(),
                    platform: "test".into(),
                    first_seen: 0,
                    last_seen: 0,
                    can_approve: access == Access::FullControl,
                    access,
                    approval,
                    public_spki: public.clone(),
                    credential_hash: B64.encode(Sha256::digest(credential.as_bytes())),
                    revoked: false,
                    approval_code_hash: None,
                    origin: crate::web::auth::registry::DeviceOrigin::Paired,
                    legacy_device_id: None,
                },
            )
            .unwrap();
        Self {
            key,
            device_id: device_id.into(),
            credential: credential.into(),
            public,
        }
    }

    pub(crate) fn payload(&self, challenge: &Value) -> Value {
        let text = transcript(
            challenge["hostId"].as_str().unwrap(),
            challenge["carrier"].as_str().unwrap(),
            challenge["nonce"].as_str().unwrap(),
            &self.credential,
            &self.public,
        );
        let signature = B64.encode(
            self.key
                .sign(&SystemRandom::new(), text.as_bytes())
                .unwrap()
                .as_ref(),
        );
        json!({
            "version":2,
            "protocolVersion":crate::web::ws::WS_PROTOCOL_VERSION,
            "deviceId":self.device_id.as_str(),
            "clientInstanceId":"signed-tab",
            "credential":self.credential.as_str(),
            "publicSpki":self.public.as_str(),
            "signature":signature,
        })
    }

    pub(crate) fn expected(&self, dir: &std::path::Path) -> Value {
        let host = HostIdentity::load_or_create(dir, "Host").unwrap();
        let registry = DeviceRegistry::load(dir).unwrap();
        let device = registry
            .devices
            .iter()
            .find(|device| device.id == self.device_id)
            .unwrap();
        let mut reply = json!({
            "version":2,
            "host":{
                "id":host.id.as_str(),
                "displayName":host.display_name.as_str(),
                "publicSpki":host.public_spki.as_str(),
                "generation":host.generation,
            },
            "device":{
                "id":device.id.as_str(),
                "approval":serde_json::to_value(&device.approval).unwrap(),
                "access":serde_json::to_value(&device.access).unwrap(),
            },
        });
        if device.approval == Approval::Approved {
            reply["routes"] = serde_json::to_value(super::super::routes::current(dir)).unwrap();
        }
        reply
    }
}

pub(crate) fn register_signed_test_device(
    dir: &std::path::Path,
    device_id: &str,
    credential: &str,
    approval: Approval,
) -> SignedTestDevice {
    SignedTestDevice::register(dir, device_id, credential, approval)
}

pub(crate) fn register_signed_test_device_with_access(
    dir: &std::path::Path,
    device_id: &str,
    credential: &str,
    approval: Approval,
    access: Access,
) -> SignedTestDevice {
    SignedTestDevice::register_with_access(dir, device_id, credential, approval, access)
}

pub(crate) fn signed_test_payload(dir: &std::path::Path, challenge: &Value) -> (Value, Value) {
    signed_test_payload_for(dir, challenge, "signed-device", "known-credential", Approval::Approved)
}

pub(crate) fn signed_test_payload_for(
    dir: &std::path::Path,
    challenge: &Value,
    device_id: &str,
    credential: &str,
    approval: Approval,
) -> (Value, Value) {
    let device = register_signed_test_device(dir, device_id, credential, approval);
    (device.payload(challenge), device.expected(dir))
}

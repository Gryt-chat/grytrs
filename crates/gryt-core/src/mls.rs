use ed25519_dalek::{Signer as _, SigningKey};
use openmls::prelude::tls_codec::{Deserialize as _, Serialize as _};
use openmls::prelude::*;
use openmls::treesync::errors::LifetimeError;
use openmls_rust_crypto::OpenMlsRustCrypto;
use openmls_traits::signatures::{Signer, SignerError};
use openmls_traits::storage::StorageProvider as _;
use rand_core::{OsRng, RngCore};

use crate::device_certificate::{self, DeviceCertificate};
use crate::identity::b64url;
use crate::person_key;

pub const CIPHERSUITE: Ciphersuite = Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519;
pub const KEY_PACKAGE_LIFETIME: u64 = 30 * 24 * 60 * 60;
pub const KEY_PACKAGE_BACKDATE: u64 = 60 * 60;
pub const OLD_WELCOME: &str = "That Welcome is for an older epoch of a group this device was in.";
pub const GROUP_HELD: &str = "This device already holds that group.";

pub struct MlsDevice {
    key: SigningKey,
    pub certificate: Vec<u8>,
    pub device_id: String,
}

impl Signer for MlsDevice {
    fn sign(&self, payload: &[u8]) -> Result<Vec<u8>, SignerError> {
        Ok(self.key.sign(payload).to_bytes().to_vec())
    }
    fn signature_scheme(&self) -> SignatureScheme {
        SignatureScheme::ED25519
    }
}

impl MlsDevice {
    pub fn create(seed: &[u8], scope: &str, device_name: &str, now: u64) -> Result<Self, String> {
        let mut id = [0u8; 16];
        OsRng.fill_bytes(&mut id);
        Self::from_parts(seed, scope, device_name, &b64url(&id), SigningKey::generate(&mut OsRng), now)
    }

    pub fn from_parts(seed: &[u8], scope: &str, device_name: &str, device_id: &str, key: SigningKey, now: u64) -> Result<Self, String> {
        let mut person = person_key::derive(seed, scope)?;
        let leaf = key.verifying_key().to_bytes();
        let certificate = device_certificate::sign(&person.private_key, scope, &leaf, device_id, device_name, now);
        person.private_key.fill(0);
        Ok(Self { key, certificate: certificate?, device_id: device_id.into() })
    }

    pub fn restore(key: SigningKey, certificate: Vec<u8>, device_id: String, scope: &str) -> Result<Self, String> {
        let c = device_certificate::read(&certificate, scope)?;
        if c.leaf_signature_key != key.verifying_key().to_bytes() || c.device_id != device_id {
            return Err("That device's certificate is for a different key or device.".into());
        }
        Ok(Self { key, certificate, device_id })
    }

    pub(crate) fn secret_key(&self) -> [u8; 32] {
        self.key.to_bytes()
    }

    pub fn sign_key(&self) -> [u8; 32] {
        self.key.to_bytes()
    }

    pub fn leaf_key(&self) -> [u8; 32] {
        self.key.verifying_key().to_bytes()
    }

    fn credential(&self) -> CredentialWithKey {
        CredentialWithKey {
            credential: BasicCredential::new(self.certificate.clone()).into(),
            signature_key: self.leaf_key().to_vec().into(),
        }
    }
}

pub struct Mls {
    pub provider: OpenMlsRustCrypto,
    pub device: MlsDevice,
    pub scope: String,
    trust: Box<dyn Fn(&DeviceCertificate) -> bool + Send + Sync>,
    predecessors: Vec<SigningKey>,
}

pub enum Processed {
    Application(Vec<u8>, DeviceCertificate),
    Handshake { removed: bool },
    Own,
}

pub struct Commit {
    pub commit: Vec<u8>,
    pub welcome: Option<Vec<u8>>,
}

fn wire(m: &MlsMessageOut) -> Result<Vec<u8>, String> {
    m.tls_serialize_detached().map_err(|e| e.to_string())
}

fn unwire(bytes: &[u8]) -> Result<MlsMessageBodyIn, String> {
    MlsMessageIn::tls_deserialize_exact(bytes)
        .map(|m| m.extract())
        .map_err(|_| "That isn't one whole MLS message.".to_string())
}

fn key_package_of(bytes: &[u8]) -> Result<KeyPackageIn, String> {
    match unwire(bytes)? {
        MlsMessageBodyIn::KeyPackage(kp) => Ok(kp),
        _ => Err("That isn't a KeyPackage.".into()),
    }
}

fn verified_key_package(bytes: &[u8], crypto: &impl OpenMlsCrypto) -> Result<KeyPackage, String> {
    let kp = key_package_of(bytes)?;
    // MLSMessage is version, wire format, then the KeyPackage's own version and suite.
    if bytes.get(6..8) != Some(&u16::from(CIPHERSUITE).to_be_bytes()[..]) {
        return Err("That KeyPackage isn't suite 1.".into());
    }
    kp.validate(crypto, ProtocolVersion::Mls10)
        .map_err(|e| match e {
            KeyPackageVerifyError::LifetimeError(LifetimeError::Expired { .. }) => "That KeyPackage has expired.".to_string(),
            KeyPackageVerifyError::LifetimeError(LifetimeError::NotValidYet { .. }) => {
                "That KeyPackage isn't valid yet, so one of the two clocks is off.".to_string()
            }
            _ => "That KeyPackage's signature does not check out.".to_string(),
        })
}

fn check_lifetime(kp: &KeyPackage, now: u64) -> Result<u64, String> {
    let lifetime = kp.life_time();
    let (not_before, not_after) = (lifetime.not_before(), lifetime.not_after());
    if not_after < not_before || not_after - not_before > KEY_PACKAGE_LIFETIME {
        return Err("That KeyPackage claims a lifetime longer than 30 days.".into());
    }
    if now < not_before {
        return Err("That KeyPackage isn't valid yet, so one of the two clocks is off.".into());
    }
    if now > not_after {
        return Err("That KeyPackage has expired.".into());
    }
    Ok(not_after)
}

const NOT_IN_A_DM: &str = "That commit or proposal isn't allowed in a DM.";

fn dm_proposal(p: &QueuedProposal) -> bool {
    matches!(p.sender(), Sender::Member(_)) && matches!(p.proposal(), Proposal::Add(_) | Proposal::Remove(_) | Proposal::Update(_))
}

fn capabilities() -> Capabilities {
    Capabilities::new(None, Some(&[CIPHERSUITE]), None, None, None)
}

fn last_resort_capabilities() -> Capabilities {
    Capabilities::new(None, Some(&[CIPHERSUITE]), Some(&[ExtensionType::LastResort]), None, None)
}

pub struct NewKeyPackage {
    pub bytes: Vec<u8>,
    pub reference: String,
    pub expires_at: u64,
}

pub struct KeyPackageInfo {
    pub certificate: DeviceCertificate,
    pub reference: String,
    pub expires_at: u64,
}

impl Mls {
    pub fn new(device: MlsDevice, scope: &str, trust: impl Fn(&DeviceCertificate) -> bool + Send + Sync + 'static) -> Self {
        Self { provider: OpenMlsRustCrypto::default(), device, scope: scope.into(), trust: Box::new(trust), predecessors: Vec::new() }
    }

    // The leaf keys of the devices this one replaced, for signing a GroupInfo an older app wrote again.
    pub fn set_predecessors(&mut self, keys: &[[u8; 32]]) {
        self.predecessors = keys.iter().map(SigningKey::from_bytes).collect();
    }

    fn trusted(&self, credential: &Credential, signature_key: &[u8]) -> bool {
        credential.credential_type() == CredentialType::Basic
            && device_certificate::credential_trusted(credential.serialized_content(), signature_key, &self.scope, &self.trust)
    }

    fn check_leaf(&self, leaf: &LeafNode) -> Result<(), String> {
        if self.trusted(leaf.credential(), leaf.signature_key().as_slice()) {
            Ok(())
        } else {
            Err("A device in that group has no certificate we trust.".into())
        }
    }

    fn create_config() -> MlsGroupCreateConfig {
        MlsGroupCreateConfig::builder()
            .ciphersuite(CIPHERSUITE)
            .capabilities(capabilities())
            .use_ratchet_tree_extension(true)
            .wire_format_policy(MIXED_PLAINTEXT_WIRE_FORMAT_POLICY)
            .max_past_epochs(4)
            .sender_ratchet_configuration(SenderRatchetConfiguration::new(10, 200))
            .padding_size(256)
            .build()
    }

    fn join_config() -> MlsGroupJoinConfig {
        MlsGroupJoinConfig::builder()
            .use_ratchet_tree_extension(true)
            .wire_format_policy(MIXED_PLAINTEXT_WIRE_FORMAT_POLICY)
            .max_past_epochs(4)
            .sender_ratchet_configuration(SenderRatchetConfiguration::new(10, 200))
            .padding_size(256)
            .build()
    }

    pub fn key_package(&self, now: u64) -> Result<(Vec<u8>, u64), String> {
        self.new_key_package(now, false).map(|k| (k.bytes, k.expires_at))
    }

    pub fn new_key_package(&self, now: u64, last_resort: bool) -> Result<NewKeyPackage, String> {
        let not_before = now.checked_sub(KEY_PACKAGE_BACKDATE).ok_or("`now` is whole seconds since the epoch.")?;
        let mut builder = KeyPackage::builder()
            .key_package_lifetime(Lifetime::init(not_before, not_before + KEY_PACKAGE_LIFETIME))
            .leaf_node_capabilities(if last_resort { last_resort_capabilities() } else { capabilities() });
        if last_resort {
            builder = builder.mark_as_last_resort();
        }
        let bundle = builder
            .build(CIPHERSUITE, &self.provider, &self.device, self.device.credential())
            .map_err(|e| e.to_string())?;
        let reference = bundle.key_package().hash_ref(self.provider.crypto()).map_err(|e| e.to_string())?;
        let out = MlsMessageOut::from(bundle.key_package().clone());
        Ok(NewKeyPackage { bytes: wire(&out)?, reference: b64url(reference.as_slice()), expires_at: not_before + KEY_PACKAGE_LIFETIME })
    }

    pub fn welcome_refs(&self, welcome: &[u8]) -> Result<Vec<String>, String> {
        match unwire(welcome)? {
            MlsMessageBodyIn::Welcome(w) => Ok(w.secrets().iter().map(|s| b64url(s.new_member().as_slice())).collect()),
            _ => Err("That isn't a Welcome.".into()),
        }
    }

    pub fn forget_key_package(&self, reference: &str) {
        let reference = crate::server_pins::base64url_decode(reference)
            .and_then(|r| tls_codec::VLBytes::new(r).tls_serialize_detached().ok())
            .and_then(|r| KeyPackageRef::tls_deserialize_exact(r).ok());
        if let Some(r) = reference {
            let _ = self.provider.storage().delete_key_package(&r);
        }
    }

    pub fn set_trust(&mut self, trust: impl Fn(&DeviceCertificate) -> bool + Send + Sync + 'static) {
        self.trust = Box::new(trust);
    }

    pub fn read_key_package(&self, bytes: &[u8], now: u64) -> Result<KeyPackageInfo, String> {
        let kp = verified_key_package(bytes, self.provider.crypto())?;
        let expires_at = check_lifetime(&kp, now)?;
        let leaf = kp.leaf_node();
        let certificate = (leaf.credential().credential_type() == CredentialType::Basic)
            .then(|| device_certificate::read(leaf.credential().serialized_content(), &self.scope).ok())
            .flatten()
            .ok_or("That KeyPackage has no device certificate for this server.")?;
        if certificate.leaf_signature_key.as_slice() != leaf.signature_key().as_slice() {
            return Err("That KeyPackage's certificate is for a different leaf key.".into());
        }
        let reference = kp.hash_ref(self.provider.crypto()).map_err(|e| e.to_string())?;
        Ok(KeyPackageInfo { certificate, reference: b64url(reference.as_slice()), expires_at })
    }

    pub fn create_group(&self, group_id: Option<&[u8]>) -> Result<MlsGroup, String> {
        let id = match group_id {
            Some(id) => id.to_vec(),
            None => {
                let mut id = vec![0u8; 16];
                OsRng.fill_bytes(&mut id);
                id
            }
        };
        MlsGroup::new_with_group_id(&self.provider, &self.device, &Self::create_config(), GroupId::from_slice(&id), self.device.credential())
            .map_err(|e| e.to_string())
    }

    pub fn add(&self, group: &mut MlsGroup, key_packages: &[Vec<u8>], now: u64) -> Result<Commit, String> {
        if key_packages.is_empty() {
            return Err("Nobody to add.".into());
        }
        let mut kps = Vec::new();
        for bytes in key_packages {
            let kp = verified_key_package(bytes, self.provider.crypto())?;
            check_lifetime(&kp, now)?;
            self.check_leaf(kp.leaf_node())?;
            kps.push(kp);
        }
        let (commit, welcome, _) = group.add_members(&self.provider, &self.device, &kps).map_err(|e| e.to_string())?;
        Ok(Commit { commit: wire(&commit)?, welcome: Some(wire(&welcome)?) })
    }

    pub fn merge(&self, group: &mut MlsGroup) -> Result<(), String> {
        group.merge_pending_commit(&self.provider).map_err(|e| e.to_string())
    }

    pub fn clear_pending(&self, group: &mut MlsGroup) -> Result<(), String> {
        group.clear_pending_commit(self.provider.storage()).map_err(|e| format!("{e:?}"))
    }

    pub fn group_info_device_ids(&self, group_info: &[u8]) -> Result<Vec<String>, String> {
        let readable = crate::group_info_repair::readable(group_info);
        let MlsMessageBodyIn::GroupInfo(info) = unwire(readable.as_deref().unwrap_or(group_info))? else {
            return Err("That isn't a GroupInfo.".into());
        };
        let tree = info.extensions().ratchet_tree().ok_or("That GroupInfo has no tree.")?;
        Ok(tree
            .ratchet_tree()
            .leaves()
            .filter_map(|l| device_certificate::read(l.credential().serialized_content(), &self.scope).ok().map(|c| c.device_id))
            .collect())
    }

    pub fn join(&self, welcome: &[u8]) -> Result<MlsGroup, String> {
        self.join_newer(welcome, |_| None)
    }

    pub fn join_newer(&self, welcome: &[u8], highest_seen: impl Fn(&[u8]) -> Option<u64>) -> Result<MlsGroup, String> {
        let MlsMessageBodyIn::Welcome(welcome) = unwire(welcome)? else {
            return Err("That isn't a Welcome.".into());
        };
        // A leaf keeps its first 30-day lifetime for good, so checking it here would shut new devices out of any older DM.
        let staged = StagedWelcome::build_from_welcome(&self.provider, &Self::join_config(), welcome).and_then(|b| b.skip_lifetime_validation().build()).map_err(|e| match e {
            WelcomeError::GroupAlreadyExists => GROUP_HELD.to_string(),
            e => e.to_string(),
        })?;
        let context = staged.group_context();
        if context.ciphersuite() != CIPHERSUITE {
            return Err("That group isn't suite 1.".into());
        }
        if highest_seen(context.group_id().as_slice()).is_some_and(|e| context.epoch().as_u64() <= e) {
            return Err(OLD_WELCOME.into());
        }
        for m in staged.members() {
            if !self.trusted(&m.credential, &m.signature_key) {
                return Err("A device in that group has no certificate we trust.".into());
            }
        }
        staged.into_group(&self.provider).map_err(|e| e.to_string())
    }

    pub fn encrypt(&self, group: &mut MlsGroup, plaintext: &[u8]) -> Result<Vec<u8>, String> {
        let m = group.create_message(&self.provider, &self.device, plaintext).map_err(|e| e.to_string())?;
        wire(&m)
    }

    pub fn process(&self, group: &mut MlsGroup, bytes: &[u8]) -> Result<Processed, String> {
        let message: ProtocolMessage = match unwire(bytes)? {
            MlsMessageBodyIn::PrivateMessage(m) => m.into(),
            MlsMessageBodyIn::PublicMessage(m) => m.into(),
            _ => return Err("That isn't a group message.".into()),
        };
        if message.group_id() != group.group_id() {
            return Err("That message is for another group.".into());
        }
        let processed = group.process_message(&self.provider, message).map_err(|e| e.to_string())?;
        let sender = processed.sender().clone();
        let certificate = device_certificate::read(processed.credential().serialized_content(), &self.scope);
        match processed.into_content() {
            ProcessedMessageContent::ApplicationMessage(m) => Ok(Processed::Application(m.into_bytes(), certificate?)),
            ProcessedMessageContent::ProposalMessage(p) => {
                if !dm_proposal(&p) {
                    return Err(NOT_IN_A_DM.into());
                }
                self.check_proposal(p.proposal())?;
                group.store_pending_proposal(self.provider.storage(), *p).map_err(|e| e.to_string())?;
                Ok(Processed::Handshake { removed: false })
            }
            ProcessedMessageContent::StagedCommitMessage(staged) => {
                match sender {
                    Sender::Member(_) if staged.queued_proposals().all(dm_proposal) => {}
                    Sender::NewMemberCommit => self.check_external_join(group, &staged)?,
                    _ => return Err(NOT_IN_A_DM.into()),
                }
                for p in staged.queued_proposals() {
                    self.check_proposal(p.proposal())?;
                }
                if let Some(leaf) = staged.update_path_leaf_node() {
                    self.check_leaf(leaf)?;
                }
                let removed = staged.self_removed();
                group.merge_staged_commit(&self.provider, *staged).map_err(|e| e.to_string())?;
                Ok(Processed::Handshake { removed })
            }
            ProcessedMessageContent::OwnPrivateMessage | ProcessedMessageContent::OwnPendingCommit => Ok(Processed::Own),
            ProcessedMessageContent::ExternalJoinProposalMessage(_) => Err(NOT_IN_A_DM.into()),
        }
    }

    fn check_proposal(&self, p: &Proposal) -> Result<(), String> {
        match p {
            Proposal::Add(a) => self.check_leaf(a.key_package().leaf_node()),
            Proposal::Update(u) => self.check_leaf(u.leaf_node()),
            _ => Ok(()),
        }
    }

    fn person_of(&self, credential: &Credential) -> Result<[u8; 32], String> {
        device_certificate::read(credential.serialized_content(), &self.scope)
            .map(|c| c.person_public_key)
            .map_err(|_| "A leaf in this group has no certificate, which the checks should have refused.".to_string())
    }

    fn check_external_join(&self, group: &MlsGroup, staged: &StagedCommit) -> Result<(), String> {
        let kinds: Vec<_> = staged.queued_proposals().map(|p| p.proposal().proposal_type()).collect();
        let inits = kinds.iter().filter(|k| **k == ProposalType::ExternalInit).count();
        if inits != 1 || !kinds.iter().all(|k| matches!(k, ProposalType::ExternalInit | ProposalType::Remove)) {
            return Err(NOT_IN_A_DM.into());
        }
        let joiner = self.person_of(staged.update_path_leaf_node().ok_or(NOT_IN_A_DM)?.credential())?;
        let before = group.members().map(|m| Ok((m.index, self.person_of(&m.credential)?))).collect::<Result<Vec<_>, String>>()?;
        if !before.iter().any(|(_, p)| *p == joiner) {
            return Err("An external join may only bring in a device of somebody already in this DM.".into());
        }
        for r in staged.remove_proposals() {
            let removed = r.remove_proposal().removed();
            if before.iter().any(|(i, p)| *i == removed && *p != joiner) {
                return Err("An external join may only take out its own person's leaf.".into());
            }
        }
        Ok(())
    }

    pub fn remove(&self, group: &mut MlsGroup, device_ids: &[String]) -> Result<Commit, String> {
        let leaves: Vec<_> = self
            .members(group)?
            .into_iter()
            .filter(|(_, c)| device_ids.contains(&c.device_id))
            .map(|(i, _)| LeafNodeIndex::new(i))
            .collect();
        if leaves.is_empty() {
            return Err("None of those devices are in this group.".into());
        }
        let (commit, _, _) = group.remove_members(&self.provider, &self.device, &leaves).map_err(|e| e.to_string())?;
        Ok(Commit { commit: wire(&commit)?, welcome: None })
    }

    pub fn update(&self, group: &mut MlsGroup) -> Result<Commit, String> {
        let bundle = group.self_update(&self.provider, &self.device, LeafNodeParameters::default()).map_err(|e| e.to_string())?;
        Ok(Commit { commit: wire(bundle.commit())?, welcome: None })
    }

    pub fn group_info_for_joining(&self, group: &MlsGroup) -> Result<Vec<u8>, String> {
        wire(&group.export_group_info(self.provider.crypto(), &self.device, true).map_err(|e| e.to_string())?)
    }

    pub fn join_external(&self, group_info: &[u8]) -> Result<(MlsGroup, Vec<u8>), String> {
        self.join_external_newer(group_info, |_| None)
    }

    pub fn join_external_newer(&self, group_info: &[u8], highest_seen: impl Fn(&[u8]) -> Option<u64>) -> Result<(MlsGroup, Vec<u8>), String> {
        let resigned = if crate::group_info_repair::needs_repair(group_info) { Some(crate::group_info_repair::resign(group_info, &self.predecessors)?) } else { None };
        let MlsMessageBodyIn::GroupInfo(info) = unwire(resigned.as_deref().unwrap_or(group_info))? else {
            return Err("That isn't a GroupInfo.".into());
        };
        if MlsGroup::load(self.provider.storage(), info.group_id()).map_err(|e| format!("{e:?}"))?.is_some() {
            return Err("This device already holds that group.".into());
        }
        if highest_seen(info.group_id().as_slice()).is_some_and(|e| info.epoch().as_u64() <= e) {
            return Err("That GroupInfo is for an older epoch of a group this device was in.".into());
        }
        let me = self.person_of(&self.device.credential().credential)?;
        let tree = info.extensions().ratchet_tree().ok_or("That GroupInfo has no tree.")?;
        if !tree.ratchet_tree().leaves().any(|l| self.person_of(l.credential()).is_ok_and(|p| p == me)) {
            return Err("None of your devices is in this DM any more, so a member has to add this one.".into());
        }
        let (mut group, bundle) = ExternalCommitBuilder::new()
            .with_config(Self::join_config())
            .skip_lifetime_validation()
            .build_group(&self.provider, info, self.device.credential())
            .map_err(|e| e.to_string())?
            .leaf_node_parameters(LeafNodeParameters::builder().with_capabilities(capabilities()).build())
            .load_psks(self.provider.storage())
            .map_err(|e| e.to_string())?
            .build(self.provider.rand(), self.provider.crypto(), &self.device, |_| true)
            .map_err(|e| e.to_string())?
            .finalize(&self.provider)
            .map_err(|e| e.to_string())?;
        if group.members().any(|m| !self.trusted(&m.credential, &m.signature_key)) {
            let _ = group.delete(self.provider.storage());
            return Err("A device in that group has no certificate we trust.".into());
        }
        Ok((group, wire(bundle.commit())?))
    }

    pub fn predecessor_count(&self) -> usize {
        self.predecessors.len()
    }

    pub fn needs_a_predecessor(&self, group_info: &[u8]) -> bool {
        crate::group_info_repair::needs_repair(group_info) && crate::group_info_repair::has_leaf_of(group_info, &self.predecessors)
    }

    pub fn predecessors_in(&self, group: &MlsGroup) -> Vec<String> {
        let keys: Vec<[u8; 32]> = self.predecessors.iter().map(|k| k.verifying_key().to_bytes()).collect();
        self.members(group).unwrap_or_default().into_iter().filter(|(_, c)| keys.contains(&c.leaf_signature_key)).map(|(_, c)| c.device_id).collect()
    }

    pub fn members(&self, group: &MlsGroup) -> Result<Vec<(u32, DeviceCertificate)>, String> {
        group
            .members()
            .map(|m| {
                device_certificate::read(m.credential.serialized_content(), &self.scope)
                    .map(|c| (m.index.u32(), c))
                    .map_err(|_| "A leaf in this group has no certificate, which the checks should have refused.".to_string())
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn now() -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
    }

    const SCOPE: &str = "srv:test";

    fn member(n: u8, trust_all: bool) -> Mls {
        let seed: [u8; 32] = std::array::from_fn(|i| n ^ i as u8);
        let own = person_key::derive(&seed, SCOPE).unwrap().public_key;
        Mls::new(MlsDevice::create(&seed, SCOPE, "Test", now()).unwrap(), SCOPE, move |c| trust_all || c.person_public_key == own)
    }

    #[test]
    fn a_last_resort_key_package_reads_back() {
        let a = member(1, true);
        let kp = a.new_key_package(now(), true).unwrap();
        assert!(a.read_key_package(&kp.bytes, now()).is_ok());
    }

    #[test]
    fn a_forgotten_key_package_opens_no_welcome() {
        let (a, b) = (member(1, true), member(2, true));
        let kp = b.new_key_package(now(), false).unwrap();
        let mut g = a.create_group(None).unwrap();
        let welcome = a.add(&mut g, &[kp.bytes], now()).unwrap().welcome.unwrap();
        b.forget_key_package(&kp.reference);
        assert!(b.join(&welcome).is_err());
    }

    #[test]
    fn two_rust_devices_share_a_group_and_a_stranger_is_refused() {
        let (a, b) = (member(1, true), member(2, true));
        let (kp, _) = b.key_package(now()).unwrap();
        let mut ga = a.create_group(None).unwrap();
        let welcome = a.add(&mut ga, &[kp], now()).unwrap().welcome.unwrap();
        a.merge(&mut ga).unwrap();
        let mut gb = b.join(&welcome).unwrap();
        let m = b.encrypt(&mut gb, b"hei").unwrap();
        assert!(matches!(a.process(&mut ga, &m).unwrap(), Processed::Application(t, _) if t == b"hei"));
        assert!(matches!(b.process(&mut gb, &m), Ok(Processed::Own) | Err(_)));

        let wary = member(3, false);
        let (kp, _) = member(4, true).key_package(now()).unwrap();
        let mut g = wary.create_group(None).unwrap();
        assert!(wary.add(&mut g, &[kp], now()).is_err());
        let lone = member(5, false);
        let (kp, _) = lone.key_package(now()).unwrap();
        let mut g = a.create_group(None).unwrap();
        let welcome = a.add(&mut g, &[kp], now()).unwrap().welcome.unwrap();
        assert_eq!(lone.join(&welcome).err().unwrap(), "A device in that group has no certificate we trust.");
    }

    #[test]
    fn a_new_device_joins_a_group_with_an_expired_leaf() {
        let (a, b, old) = (member(1, true), member(2, true), member(2, true));
        // The third device is added while its lifetime still has a second left, then never commits, so its leaf expires.
        let until = now() + 1;
        let kp = KeyPackage::builder().leaf_node_capabilities(capabilities()).key_package_lifetime(Lifetime::init(until - 60, until)).build(CIPHERSUITE, &old.provider, &old.device, old.device.credential()).unwrap();
        let mut ga = a.create_group(None).unwrap();
        a.add(&mut ga, &[wire(&MlsMessageOut::from(kp.key_package().clone())).unwrap()], now()).unwrap();
        a.merge(&mut ga).unwrap();
        while now() <= until {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let info = a.group_info_for_joining(&ga).unwrap();
        assert!(member(2, true).join_external(&info).is_ok(), "a second device of a member joins by itself");

        let wary = member(3, false);
        let kps = [b.key_package(now()).unwrap().0, wary.key_package(now()).unwrap().0];
        let welcome = a.add(&mut ga, &kps, now()).unwrap().welcome.unwrap();
        a.merge(&mut ga).unwrap();
        let mut gb = b.join(&welcome).expect("joins from a welcome");
        let m = b.encrypt(&mut gb, b"hei").unwrap();
        assert!(matches!(a.process(&mut ga, &m).unwrap(), Processed::Application(t, _) if t == b"hei"));
        assert_eq!(wary.join(&welcome).err().unwrap(), "A device in that group has no certificate we trust.");
    }

    #[test]
    fn a_device_whose_welcome_died_takes_its_own_old_place() {
        let (a, b) = (member(1, true), member(2, true));
        let kp = b.new_key_package(now(), false).unwrap();
        let mut ga = a.create_group(None).unwrap();
        let welcome = a.add(&mut ga, &[kp.bytes], now()).unwrap().welcome.unwrap();
        a.merge(&mut ga).unwrap();
        b.forget_key_package(&kp.reference);
        assert!(b.join(&welcome).is_err());

        let (mut gb, commit) = b.join_external(&a.group_info_for_joining(&ga).unwrap()).unwrap();
        assert!(matches!(a.process(&mut ga, &commit).unwrap(), Processed::Handshake { removed: false }));
        assert_eq!(a.members(&ga).unwrap().iter().filter(|(_, c)| c.device_id == b.device.device_id).count(), 1);
        let m = a.encrypt(&mut ga, b"hei").unwrap();
        assert!(matches!(b.process(&mut gb, &m).unwrap(), Processed::Application(t, _) if t == b"hei"));
    }

    #[test]
    fn a_welcome_for_a_held_group_or_an_old_epoch_is_refused_and_a_newer_one_rejoins() {
        let (a, b) = (member(1, true), member(2, true));
        let kp = b.new_key_package(now(), true).unwrap();
        let mut ga = a.create_group(None).unwrap();
        let first = a.add(&mut ga, &[kp.bytes], now()).unwrap().welcome.unwrap();
        a.merge(&mut ga).unwrap();
        let mut gb = b.join(&first).unwrap();
        assert_eq!(b.join(&first).err().unwrap(), GROUP_HELD);

        let commit = a.remove(&mut ga, &[b.device.device_id.clone()]).unwrap().commit;
        a.merge(&mut ga).unwrap();
        assert!(matches!(b.process(&mut gb, &commit).unwrap(), Processed::Handshake { removed: true }));
        let seen = gb.epoch().as_u64();
        gb.delete(b.provider.storage()).unwrap();
        assert_eq!(b.join_newer(&first, |_| Some(seen)).err().unwrap(), OLD_WELCOME);

        let (kp, _) = b.key_package(now()).unwrap();
        let again = a.add(&mut ga, &[kp], now()).unwrap().welcome.unwrap();
        assert!(b.join_newer(&again, |_| Some(seen)).unwrap().epoch().as_u64() > seen);
    }

    #[test]
    fn a_group_info_at_or_below_an_epoch_already_seen_is_refused() {
        let (a, b) = (member(1, true), member(2, true));
        let mut ga = a.create_group(None).unwrap();
        a.add(&mut ga, &[b.key_package(now()).unwrap().0], now()).unwrap();
        a.merge(&mut ga).unwrap();
        let info = a.group_info_for_joining(&ga).unwrap();
        let epoch = ga.epoch().as_u64();
        let again = member(2, true);
        assert!(again.join_external_newer(&info, |_| Some(epoch)).err().unwrap().contains("older epoch"));
        assert!(again.join_external_newer(&info, |_| Some(epoch + 1)).err().unwrap().contains("older epoch"));
        assert!(again.join_external_newer(&info, |_| Some(epoch - 1)).is_ok());
    }

    #[test]
    fn a_group_info_for_a_group_already_held_leaves_it_alone() {
        let (a, b) = (member(1, true), member(2, true));
        let mut ga = a.create_group(None).unwrap();
        let welcome = a.add(&mut ga, &[b.key_package(now()).unwrap().0], now()).unwrap().welcome.unwrap();
        a.merge(&mut ga).unwrap();
        let gb = b.join(&welcome).unwrap();
        a.update(&mut ga).unwrap();
        a.merge(&mut ga).unwrap();
        let info = a.group_info_for_joining(&ga).unwrap();
        assert_eq!(b.join_external(&info).err().unwrap(), "This device already holds that group.");
        let stored = b.load_group(gb.group_id().as_slice()).unwrap().unwrap();
        assert_eq!(stored.epoch(), gb.epoch());
    }

    #[test]
    fn a_member_refuses_an_external_join_by_somebody_new() {
        let (a, b) = (member(1, true), member(2, true));
        let (kp, _) = b.key_package(now()).unwrap();
        let mut ga = a.create_group(None).unwrap();
        let welcome = a.add(&mut ga, &[kp], now()).unwrap().welcome.unwrap();
        a.merge(&mut ga).unwrap();
        let mut gb = b.join(&welcome).unwrap();

        let stranger = member(9, true);
        let MlsMessageBodyIn::GroupInfo(info) = unwire(&a.group_info_for_joining(&ga).unwrap()).unwrap() else { panic!() };
        let (_, bundle) = ExternalCommitBuilder::new()
            .with_config(Mls::join_config())
            .build_group(&stranger.provider, info, stranger.device.credential())
            .unwrap()
            .load_psks(stranger.provider.storage())
            .unwrap()
            .build(stranger.provider.rand(), stranger.provider.crypto(), &stranger.device, |_| true)
            .unwrap()
            .finalize(&stranger.provider)
            .unwrap();
        let commit = wire(bundle.commit()).unwrap();
        let epoch = gb.epoch();
        assert_eq!(b.process(&mut gb, &commit).err().unwrap(), "An external join may only bring in a device of somebody already in this DM.");
        assert_eq!(gb.epoch(), epoch);
        let m = a.encrypt(&mut ga, b"still here").unwrap();
        assert!(matches!(b.process(&mut gb, &m).unwrap(), Processed::Application(t, _) if t == b"still here"));
    }
}

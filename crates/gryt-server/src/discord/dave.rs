//! A DAVE session as `@snazzah/davey` 0.1.12's `DaveSession` runs it: one MLS group per voice
//! channel on openmls, with Discord's voice server as the external sender that proposes members.

use std::collections::HashMap;

use openmls::prelude::tls_codec::{Deserialize as _, Serialize as _};
use openmls::prelude::*;
use openmls_rust_crypto::OpenMlsRustCrypto;
use openmls_traits::signatures::{Signer, SignerError};

use super::dave_frame::{Decryptor, Encryptor, HashRatchet, SILENCE};

const CIPHERSUITE: Ciphersuite = Ciphersuite::MLS_128_DHKEMP256_AES128GCM_SHA256_P256;
const MEDIA_KEY_LABEL: &str = "Discord Secure Frames v0";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Status {
    Inactive,
    Pending,
    AwaitingResponse,
    Active,
}

struct Key {
    private: Vec<u8>,
    public: Vec<u8>,
}

impl Signer for Key {
    fn sign(&self, payload: &[u8]) -> Result<Vec<u8>, SignerError> {
        OpenMlsRustCrypto::default().crypto().sign(SignatureScheme::ECDSA_SECP256R1_SHA256, payload, &self.private).map_err(SignerError::CryptoError)
    }

    fn signature_scheme(&self) -> SignatureScheme {
        SignatureScheme::ECDSA_SECP256R1_SHA256
    }
}

fn capabilities() -> Capabilities {
    Capabilities::builder().versions(vec![ProtocolVersion::Mls10]).ciphersuites(vec![CIPHERSUITE]).extensions(vec![]).proposals(vec![]).credentials(vec![CredentialType::Basic]).build()
}

fn user_of(c: &Credential) -> Option<u64> {
    c.serialized_content().try_into().ok().map(u64::from_be_bytes)
}

pub(crate) struct Session {
    provider: OpenMlsRustCrypto,
    user_id: u64,
    group_id: GroupId,
    key: Key,
    credential: CredentialWithKey,
    external_sender: Option<ExternalSender>,
    group: Option<MlsGroup>,
    pub(crate) status: Status,
    ready: bool,
    encryptor: Encryptor,
    decryptors: HashMap<u64, Decryptor>,
}

type Res<T> = Result<T, String>;

fn err(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}

impl Session {
    /// Protocol version 1 is the only one, as in davey; 0 is an error there too.
    pub(crate) fn new(protocol_version: u16, user_id: u64, channel_id: u64) -> Res<Self> {
        if protocol_version != 1 {
            return Err(format!("unsupported protocol version {protocol_version}"));
        }
        let provider = OpenMlsRustCrypto::default();
        let (private, public) = provider.crypto().signature_key_gen(SignatureScheme::ECDSA_SECP256R1_SHA256).map_err(err)?;
        let credential = CredentialWithKey { credential: BasicCredential::new(user_id.to_be_bytes().into()).into(), signature_key: public.clone().into() };
        Ok(Session {
            provider,
            user_id,
            group_id: GroupId::from_slice(&channel_id.to_be_bytes()),
            key: Key { private, public },
            credential,
            external_sender: None,
            group: None,
            status: Status::Inactive,
            ready: false,
            encryptor: Encryptor::default(),
            decryptors: HashMap::new(),
        })
    }

    /// A new signing key and an empty pending group, keeping the external sender.
    pub(crate) fn reinit(&mut self, protocol_version: u16, user_id: u64, channel_id: u64) -> Res<()> {
        self.reset()?;
        let fresh = Session::new(protocol_version, user_id, channel_id)?;
        let external_sender = self.external_sender.take();
        *self = Session { external_sender, ..fresh };
        if self.external_sender.is_some() {
            self.create_pending_group()?;
        }
        Ok(())
    }

    /// Leaves the group but keeps the ratchets: davey's `reset` doesn't touch them.
    pub(crate) fn reset(&mut self) -> Res<()> {
        if let Some(mut g) = self.group.take() {
            g.delete(self.provider.storage()).map_err(err)?;
        }
        self.provider.storage().values.write().unwrap().clear();
        self.status = Status::Inactive;
        Ok(())
    }

    pub(crate) fn ready(&self) -> bool {
        self.ready
    }

    pub(crate) fn set_external_sender(&mut self, data: &[u8]) -> Res<()> {
        if matches!(self.status, Status::AwaitingResponse | Status::Active) {
            return Err("already in a group".into());
        }
        if let Some(mut g) = self.group.take() {
            g.delete(self.provider.storage()).map_err(err)?;
        }
        self.external_sender = Some(ExternalSender::tls_deserialize_exact(data).map_err(err)?);
        self.create_pending_group()
    }

    pub(crate) fn key_package(&mut self) -> Res<Vec<u8>> {
        let lifetime = Lifetime::tls_deserialize_exact([0u8; 8].iter().chain(&[0xff; 8]).copied().collect::<Vec<_>>()).map_err(err)?;
        let kp = KeyPackage::builder()
            .key_package_extensions(Extensions::empty())
            .leaf_node_capabilities(capabilities())
            .key_package_lifetime(lifetime)
            .build(CIPHERSUITE, &self.provider, &self.key, self.credential.clone())
            .map_err(err)?;
        kp.key_package().tls_serialize_detached().map_err(err)
    }

    fn create_pending_group(&mut self) -> Res<()> {
        let sender = self.external_sender.clone().ok_or("no external sender")?;
        let config = MlsGroupCreateConfig::builder()
            .with_group_context_extensions(Extensions::single(Extension::ExternalSenders(vec![sender])).map_err(err)?)
            .ciphersuite(CIPHERSUITE)
            .capabilities(capabilities())
            .use_ratchet_tree_extension(true)
            .wire_format_policy(PURE_PLAINTEXT_WIRE_FORMAT_POLICY)
            .build();
        let g = MlsGroup::new_with_group_id(&self.provider, &self.key, &config, self.group_id.clone(), self.credential.clone()).map_err(err)?;
        self.group = Some(g);
        self.status = Status::Pending;
        Ok(())
    }

    /// Op 27. Append (0) stores the voice server's proposals, revoke (1) drops them by reference;
    /// what's left is committed. A commit, and a welcome when it adds someone.
    pub(crate) fn process_proposals(&mut self, op: u8, payload: &[u8], expected: Option<&[u64]>) -> Res<Option<(Vec<u8>, Option<Vec<u8>>)>> {
        let g = self.group.as_mut().ok_or("no group")?;
        let bytes: Vec<u8> = VLBytes::tls_deserialize_exact(payload).map_err(err)?.into();
        let mut adds = false;
        let mut rest = &bytes[..];
        while !rest.is_empty() {
            if op == 0 {
                let (msg, left) = MlsMessageIn::tls_deserialize_bytes(rest).map_err(err)?;
                rest = left;
                let processed = g.process_message(&self.provider, msg.try_into_protocol_message().map_err(err)?).map_err(err)?;
                let ProcessedMessageContent::ProposalMessage(p) = processed.into_content() else { return Err("not a proposal".into()) };
                if let Proposal::Add(add) = p.proposal() {
                    let user = user_of(add.key_package().leaf_node().credential()).ok_or("bad credential")?;
                    if expected.is_some_and(|ids| !ids.contains(&user)) {
                        return Err(format!("unexpected user {user}"));
                    }
                    adds = true;
                }
                g.store_pending_proposal(self.provider.storage(), *p).map_err(err)?;
            } else {
                let (r, left) = hash_ref::ProposalRef::tls_deserialize_bytes(rest).map_err(err)?;
                rest = left;
                g.remove_pending_proposal(self.provider.storage(), &r).map_err(err)?;
            }
        }
        if g.pending_proposals().next().is_none() {
            g.clear_pending_commit(self.provider.storage()).map_err(err)?;
            if self.status == Status::AwaitingResponse {
                self.status = if self.ready { Status::Active } else { Status::Pending };
            }
            return Ok(None);
        }
        if g.pending_commit().is_some() {
            g.clear_pending_commit(self.provider.storage()).map_err(err)?;
        }
        let (commit, welcome, _) = g.commit_to_pending_proposals(&self.provider, &self.key).map_err(err)?;
        self.status = Status::AwaitingResponse;
        let welcome = match (adds, welcome.map(|w| w.body().clone())) {
            (false, _) => None,
            (true, Some(MlsMessageBodyOut::Welcome(w))) => Some(w.tls_serialize_detached().map_err(err)?),
            (true, _) => return Err("no welcome for new members".into()),
        };
        Ok(Some((commit.tls_serialize_detached().map_err(err)?, welcome)))
    }

    pub(crate) fn process_welcome(&mut self, welcome: &[u8]) -> Res<()> {
        if self.group.is_some() && self.status == Status::Active {
            return Err("already in a group".into());
        }
        let sender = self.external_sender.as_ref().ok_or("no external sender")?;
        let config = MlsGroupJoinConfig::builder().use_ratchet_tree_extension(true).wire_format_policy(PURE_PLAINTEXT_WIRE_FORMAT_POLICY).build();
        let w = Welcome::tls_deserialize_exact(welcome).map_err(err)?;
        let staged = StagedWelcome::build_from_welcome(&self.provider, &config, w).map_err(err)?.replace_old_group().build().map_err(err)?;
        match staged.group_context().extensions().external_senders().map(|s| s.as_slice()) {
            Some([one]) if one == sender => {}
            _ => return Err("unexpected external senders".into()),
        }
        let g = staged.into_group(&self.provider).map_err(err)?;
        if let Some(mut pending) = self.group.take() {
            pending.delete(self.provider.storage()).map_err(err)?;
        }
        self.group = Some(g);
        self.status = Status::Active;
        self.update_ratchets()
    }

    /// Op 29: someone's commit, or ours coming back, which merges the one already staged.
    pub(crate) fn process_commit(&mut self, commit: &[u8]) -> Res<()> {
        let g = self.group.as_mut().ok_or("no group")?;
        if self.status == Status::Pending {
            return Err("pending group".into());
        }
        let msg = MlsMessageIn::tls_deserialize_exact(commit).map_err(err)?.try_into_protocol_message().map_err(err)?;
        if msg.group_id().as_slice() != self.group_id.as_slice() {
            return Err("commit for a different group".into());
        }
        match g.process_message(&self.provider, msg).map_err(err)?.into_content() {
            ProcessedMessageContent::StagedCommitMessage(s) => g.merge_staged_commit(&self.provider, *s).map_err(err)?,
            ProcessedMessageContent::OwnPendingCommit => g.merge_pending_commit(&self.provider).map_err(err)?,
            _ => return Err("not a commit".into()),
        }
        self.status = Status::Active;
        self.update_ratchets()
    }

    fn ratchet(&self, user_id: u64) -> Res<HashRatchet> {
        let g = self.group.as_ref().filter(|_| self.status != Status::Pending).ok_or("no established group")?;
        g.export_secret(self.provider.crypto(), MEDIA_KEY_LABEL, &user_id.to_le_bytes(), 16).map(HashRatchet::new).map_err(err)
    }

    fn update_ratchets(&mut self) -> Res<()> {
        let members: Vec<u64> = self.group.as_ref().ok_or("no group")?.members().map(|m| user_of(&m.credential).unwrap_or(0)).collect();
        for &uid in members.iter().filter(|&&u| u != self.user_id) {
            let r = self.ratchet(uid)?;
            self.decryptors.entry(uid).or_insert_with(Decryptor::new).transition_to_key_ratchet(r);
        }
        self.decryptors.retain(|u, _| members.contains(u));
        let own = self.ratchet(self.user_id)?;
        self.encryptor.set_key_ratchet(own);
        self.ready = true;
        Ok(())
    }

    pub(crate) fn encrypt_opus(&mut self, packet: &[u8]) -> Res<Vec<u8>> {
        if !self.ready {
            return Err("not ready".into());
        }
        if packet == SILENCE {
            return Ok(packet.to_vec());
        }
        self.encryptor.encrypt(packet).ok_or_else(|| "encryption failed".into())
    }

    pub(crate) fn decrypt(&mut self, user_id: u64, packet: &[u8]) -> Res<Vec<u8>> {
        self.decryptors.get_mut(&user_id).ok_or("no decryptor for user")?.decrypt(packet).map_err(|()| "decryption failed".into())
    }

    pub(crate) fn can_passthrough(&self, user_id: u64) -> bool {
        self.decryptors.get(&user_id).is_some_and(Decryptor::can_passthrough)
    }

    pub(crate) fn set_passthrough_mode(&mut self, on: bool, expiry_secs: u64) {
        for d in self.decryptors.values_mut() {
            d.transition_to_passthrough_mode(on, expiry_secs);
        }
    }

    #[cfg(test)]
    fn public_key(&self) -> &[u8] {
        &self.key.public
    }
}

const TRANSITION_EXPIRY: u64 = 10;
const TRANSITION_EXPIRY_PENDING_DOWNGRADE: u64 = 24;
const FAILURE_TOLERANCE: u32 = 36;

/// `@discordjs/voice`'s `DAVESession`, the layer between the voice gateway and davey: protocol
/// versions, transitions and recovering from a bad commit. `out` is what it emits, in order,
/// for the gateway to send.
pub(crate) struct Dave {
    protocol_version: u16,
    user_id: u64,
    channel_id: u64,
    last_transition: Option<u16>,
    pending: HashMap<u16, u16>,
    downgraded: bool,
    failures: u32,
    reinitializing: bool,
    session: Option<Session>,
    pub(crate) out: Vec<Out>,
}

pub(crate) enum Out {
    /// Op 26.
    KeyPackage(Vec<u8>),
    /// Op 31, a transition given up on.
    Invalid(u16),
}

impl Dave {
    pub(crate) fn new(protocol_version: u16, user_id: u64, channel_id: u64) -> Self {
        let mut d = Dave { protocol_version, user_id, channel_id, last_transition: None, pending: HashMap::new(), downgraded: false, failures: 0, reinitializing: false, session: None, out: vec![] };
        d.reinit();
        d
    }

    fn reinit(&mut self) {
        let (v, u, c) = (self.protocol_version, self.user_id, self.channel_id);
        if v > 0 {
            match self.session.as_mut() {
                Some(s) => {
                    let _ = s.reinit(v, u, c);
                }
                None => self.session = Session::new(v, u, c).ok(),
            }
            if let Some(kp) = self.session.as_mut().and_then(|s| s.key_package().ok()) {
                self.out.push(Out::KeyPackage(kp));
            }
        } else if let Some(s) = self.session.as_mut() {
            let _ = s.reset();
            s.set_passthrough_mode(true, TRANSITION_EXPIRY);
        }
    }

    pub(crate) fn set_external_sender(&mut self, data: &[u8]) {
        if let Some(s) = self.session.as_mut() {
            let _ = s.set_external_sender(data);
        }
    }

    /// Op 21; true when the gateway should answer with op 23.
    pub(crate) fn prepare_transition(&mut self, transition_id: u16, protocol_version: u16) -> bool {
        self.pending.insert(transition_id, protocol_version);
        if transition_id == 0 {
            self.execute_transition(0);
            return false;
        }
        if protocol_version == 0
            && let Some(s) = self.session.as_mut()
        {
            s.set_passthrough_mode(true, TRANSITION_EXPIRY_PENDING_DOWNGRADE);
        }
        true
    }

    /// Op 22.
    pub(crate) fn execute_transition(&mut self, transition_id: u16) -> bool {
        let Some(v) = self.pending.remove(&transition_id) else { return false };
        let old = std::mem::replace(&mut self.protocol_version, v);
        if old != v && v == 0 {
            self.downgraded = true;
        } else if transition_id > 0 && self.downgraded {
            self.downgraded = false;
            if let Some(s) = self.session.as_mut() {
                s.set_passthrough_mode(true, TRANSITION_EXPIRY);
            }
        }
        self.reinitializing = false;
        self.last_transition = Some(transition_id);
        true
    }

    /// Op 24: epoch 1 is a new group, so a new key package.
    pub(crate) fn prepare_epoch(&mut self, epoch: u64, protocol_version: u16) {
        if epoch == 1 {
            self.protocol_version = protocol_version;
            self.reinit();
        }
    }

    fn recover(&mut self, transition_id: u16) {
        if self.reinitializing {
            return;
        }
        self.reinitializing = true;
        self.failures = 0;
        self.out.push(Out::Invalid(transition_id));
        self.reinit();
    }

    /// Op 27; what to send back as op 28, the commit with the welcome after it.
    pub(crate) fn process_proposals(&mut self, payload: &[u8], connected: &[u64]) -> Option<Vec<u8>> {
        let s = self.session.as_mut()?;
        let (commit, welcome) = s.process_proposals(*payload.first()?, &payload[1..], Some(connected)).ok()??;
        Some([commit, welcome.unwrap_or_default()].concat())
    }

    /// Ops 29 and 30: the transition id, and whether it went in; a failure starts over.
    pub(crate) fn process_commit_or_welcome(&mut self, payload: &[u8], welcome: bool) -> Option<(u16, bool)> {
        let s = self.session.as_mut()?;
        let tid = u16::from_be_bytes([*payload.first()?, *payload.get(1)?]);
        let ok = if welcome { s.process_welcome(&payload[2..]) } else { s.process_commit(&payload[2..]) }.is_ok();
        if !ok {
            self.recover(tid);
        } else if tid == 0 {
            self.reinitializing = false;
            self.last_transition = Some(0);
        } else {
            self.pending.insert(tid, self.protocol_version);
        }
        Some((tid, ok))
    }

    /// Clear while on protocol 0 or before the group is ready; silence always goes as it is.
    pub(crate) fn encrypt(&mut self, packet: Vec<u8>) -> Option<Vec<u8>> {
        match self.session.as_mut() {
            Some(s) if self.protocol_version != 0 && s.ready() && packet != SILENCE => s.encrypt_opus(&packet).ok(),
            _ => Some(packet),
        }
    }

    /// `Ok(None)` is a packet to drop quietly; `Err` is the receive stream failing, which only
    /// happens past the failure tolerance when there's no transition to fall back to.
    pub(crate) fn decrypt(&mut self, packet: Vec<u8>, user_id: &str) -> Result<Option<Vec<u8>>, ()> {
        let uid = user_id.parse::<u64>().unwrap_or(0);
        let Some(s) = self.session.as_mut().filter(|s| s.ready() && (self.protocol_version != 0 || s.can_passthrough(uid))) else { return Ok(Some(packet)) };
        if packet == SILENCE {
            return Ok(Some(packet));
        }
        match s.decrypt(uid, &packet) {
            Ok(p) => {
                self.failures = 0;
                Ok(Some(p))
            }
            Err(_) if !self.reinitializing && self.pending.is_empty() => {
                self.failures += 1;
                if self.failures > FAILURE_TOLERANCE {
                    // `if (this.lastTransitionId)` in TS, so transition 0 counts as none.
                    match self.last_transition.filter(|&t| t != 0) {
                        Some(t) => self.recover(t),
                        None => return Err(()),
                    }
                }
                Ok(None)
            }
            Err(_) => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    /// davey's `session.test.ts` fixtures, recorded from a real Discord call: the external sender,
    /// then proposals adding one user, which commit and come back as our own commit.
    #[test]
    fn joins_with_discords_own_proposals() {
        let fixtures: serde_json::Value = serde_json::from_str(include_str!("../../../../scripts/bridge-voice-parity/dave-fixtures.json")).unwrap();
        let (sender, proposals) = (unhex(fixtures["external_sender"].as_str().unwrap()), unhex(fixtures["appending_proposals"].as_str().unwrap()));
        let mut s = Session::new(1, 158049329150427136, 927310423890473011).unwrap();
        assert!(Session::new(0, 1, 2).is_err());
        assert_eq!(s.public_key().len(), 65);
        s.set_external_sender(&sender).unwrap();
        assert_eq!(s.status, Status::Pending);
        s.key_package().unwrap();
        assert!(s.process_proposals(0, &proposals, Some(&[1])).is_err(), "a user nobody announced");
        let (commit, welcome) = s.process_proposals(0, &proposals, None).unwrap().unwrap();
        assert!(welcome.is_some());
        assert_eq!(s.status, Status::AwaitingResponse);
        assert!(!s.ready());
        s.process_commit(&commit).unwrap();
        assert_eq!((s.status, s.ready()), (Status::Active, true));
        assert_eq!(s.encrypt_opus(&SILENCE).unwrap(), SILENCE);
        assert!(s.encrypt_opus(b"opus").unwrap().ends_with(&[0xfa, 0xfa]));
        assert!(s.decrypt(158533742254751744, &SILENCE).is_ok());
        assert!(s.set_external_sender(&sender).is_err());
        let mut r = Session::new(1, 158049329150427136, 927310423890473011).unwrap();
        r.set_external_sender(&sender).unwrap();
        r.process_proposals(0, &proposals, Some(&[158533742254751744])).unwrap().unwrap();
        assert_eq!(r.process_proposals(1, &unhex(fixtures["revoking_proposals"].as_str().unwrap()), None).unwrap(), None);
        assert_eq!(r.status, Status::Pending);
    }
}

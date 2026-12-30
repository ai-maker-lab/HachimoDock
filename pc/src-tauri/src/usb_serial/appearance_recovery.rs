//! Read-only current-state reconciliation. Never acknowledges/replays an old mutation.
use super::*;
pub(super) const SCHEMA: &str = "p4-appearance-quiescent-v1";
const UPDATE: &str = "appearance_recovery_requires_firmware_update";
const UNPROVEN: &str = "appearance_recovery_not_quiescent_or_unproven";
const WAITING: &str = "appearance_recovery_waiting_quiescence";
const UNKNOWN: &str = "appearance_recovery_device_outcome_unknown";
const BUSY_FIELDS: [&str; 13] = ["snapshotChanged", "assetTransferActive", "rawReceiving", "appearanceOwnerActive",
    "assetFileOpen", "assetSlotPending", "nativeTransferActive", "nativeReceiving",
    "nativeWorkerPending", "protocolWorkerPending", "storageWorkerPending", "firmwareOtaActive", "rebootPending"];

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Observation {
    pub(super) schema: String,
    pub(super) query_nonce: String,
    pub(super) board: String,
    pub(super) generation: u64,
    pub(super) boot: String,
    pub(super) active_slot: u32,
    pub(super) active_pack_id: String,
    pub(super) native_io_epoch: u32,
    pub(super) serialized: bool,
    pub(super) quiescent: bool,
    pub(super) busy_flags: std::collections::BTreeMap<String, bool>,
}
impl Observation {
    pub(super) fn valid(&self) -> bool {
        self.schema == SCHEMA && appearance_safety::valid_transfer_id(&self.query_nonce)
            && !self.board.is_empty() && self.board.len() <= 128 && !self.board.chars().any(char::is_control)
            && self.generation != 0 && !self.boot.is_empty() && self.boot.len() <= 128
            && !self.boot.chars().any(char::is_control) && self.active_slot <= 1
            && !self.active_pack_id.is_empty() && self.active_pack_id.len() <= 64
            && self.active_pack_id.bytes().all(|b| b.is_ascii_graphic())
            && self.native_io_epoch != u32::MAX
            && self.serialized && self.quiescent && self.busy_flags.len() == BUSY_FIELDS.len()
            && BUSY_FIELDS.iter().all(|key| self.busy_flags.get(*key) == Some(&false))
    }
}
fn parse_observation(ack: &serde_json::Value, nonce: &str, board: &str, generation: u64, boot: &str)
    -> Result<Observation, String>
{
    // Capability absence is classified only from the current hello below.
    // A capable device's malformed/untyped NACK is never an upgrade diagnosis.
    if !appearance_safety::valid_transfer_id(nonce) || generation == 0
        || board.is_empty() || board.len() > 128 || board.chars().any(char::is_control)
        || boot.is_empty() || boot.len() > 128 || boot.chars().any(char::is_control)
        || ack["observationSchema"].as_str() != Some(SCHEMA)
    { return Err(UNPROVEN.into()); }
    if ack["transferId"].as_str() != Some(nonce) || ack["queryNonce"].as_str() != Some(nonce)
        || ack["phase"] != "slot-query"
        || ack["boardDeviceId"].as_str() != Some(board) || ack["bootId"].as_str() != Some(boot)
        || ack["serialized"] != true
    { return Err(UNPROVEN.into()); }
    if ack["ok"].as_bool() == Some(false) {
        // Not a physical snapshot: no slots, epoch or fabricated busy flags.
        const KEYS: [&str; 11] = ["transferId", "phase", "ok", "observationSchema", "queryNonce",
            "boardDeviceId", "bootId", "serialized", "proof", "quiescent", "errorCode"];
        let fields = ack.as_object().ok_or(UNPROVEN)?;
        if fields.len() != KEYS.len() || !KEYS.iter().all(|key| fields.contains_key(*key))
            || ack["proof"].as_bool() != Some(false) || ack["quiescent"].as_bool() != Some(false)
        { return Err(UNPROVEN.into()); }
        return Err(match ack["errorCode"].as_str() {
            Some("appearance_query_busy") => WAITING,
            Some("appearance_query_outcome_unknown") => UNKNOWN,
            _ => UNPROVEN,
        }.into());
    }
    if ack["ok"].as_bool() != Some(true) || ack.get("errorCode").is_some() || ack.get("proof").is_some()
    { return Err(UNPROVEN.into()); }
    let quiescent = ack["quiescent"].as_bool().ok_or(UNPROVEN)?;
    let mut busy_flags = std::collections::BTreeMap::new();
    for key in BUSY_FIELDS
    {
        busy_flags.insert(key.to_owned(), ack.get(key).and_then(serde_json::Value::as_bool).ok_or(UNPROVEN)?);
    }
    let active = ack["activeSlot"].as_u64().filter(|n| *n <= 1).ok_or(UNPROVEN)? as u32;
    let slots = ack["slots"].as_array().filter(|rows| rows.len() == 2).ok_or(UNPROVEN)?;
    let mut seen = HashSet::new();
    let mut pack = None;
    for slot in slots {
        let number = slot["slot"].as_u64().filter(|n| *n <= 1).ok_or(UNPROVEN)? as u32;
        if !seen.insert(number) { return Err(UNPROVEN.into()); }
        let valid = slot["valid"].as_bool().ok_or(UNPROVEN)?;
        if number == active {
            if !valid { return Err(UNPROVEN.into()); }
            pack = Some(slot["packId"].as_str().ok_or(UNPROVEN)?.to_owned());
        }
    }
    let observation = Observation { schema: SCHEMA.into(), query_nonce: nonce.into(), board: board.into(),
        generation, boot: boot.into(), active_slot: active, active_pack_id: pack.ok_or(UNPROVEN)?,
        native_io_epoch: ack["nativeIoEpoch"].as_u64().and_then(|n| u32::try_from(n).ok()).ok_or(UNPROVEN)?,
        serialized: true, quiescent,
        busy_flags };
    // Only a fully typed, exact-nonce/board/boot response is retryable busy.
    // Validate the remaining proof structure without accepting its busy state.
    let mut structure = observation.clone();
    structure.quiescent = true;
    for flag in structure.busy_flags.values_mut() { *flag = false; }
    if !structure.valid() { return Err(UNPROVEN.into()); }
    if !quiescent || observation.busy_flags.values().any(|busy| *busy) { return Err(WAITING.into()); }
    if !observation.valid() { return Err(UNPROVEN.into()); }
    Ok(observation)
}
impl UsbSerialManager {
    fn recovery_connection(&self, board: &str, generation: u64, boot: &str) -> Result<(), String> {
        if crate::ble_transport::is_ble_generation(generation) {
            let ble = self.ble_status();
            if !ble.connected
                || ble.board_device_id != board
                || ble.connection_id != generation.to_string()
                || ble.capabilities["debugBootId"].as_str() != Some(boot)
            {
                return Err("appearance_recovery_connection_changed".into());
            }
            return self.ensure_wire_available("BLE", Some(board));
        }
        let (_lease, connection) = self.inbound_owner.connection(&self.connection)?;
        let c = connection.as_ref().ok_or("appearance_recovery_connection_changed")?;
        if !c.connected || c.cancel_reader.load(Ordering::Acquire) || !self.inbound_owner.is_current(generation)
            || c.board_device_id != board || c.connection_id != generation
            || c.capabilities["debugBootId"].as_str() != Some(boot)
        { return Err("appearance_recovery_connection_changed".into()); }
        self.ensure_wire_available(&c.port_name, Some(board))
    }
    pub fn reconcile_appearance_unknown(&self, board: &str, user_intent_id: &str) -> Result<serde_json::Value, String> {
        let intent = uuid::Uuid::parse_str(user_intent_id).map_err(|_| "appearance_recovery_fresh_intent_required")?;
        if intent.get_version_num() != 4 { return Err("appearance_recovery_fresh_intent_required".into()); }
        let intent = intent.to_string();
        let board = validate_expected_board_device_id(board)?;
        let _exclusive = self.asset_transfer_guard.try_lock().map_err(|error| match error {
            std::sync::TryLockError::WouldBlock => "appearance_recovery_busy",
            std::sync::TryLockError::Poisoned(_) => "appearance_recovery_owner_unavailable",
        })?;
        if self.appearance_sync_active.load(Ordering::Acquire) || self.active_appearance_attempt()?.is_some()
        { return Err("appearance_recovery_busy".into()); }
        self.begin_appearance_sync().map_err(|_| "appearance_recovery_busy".to_owned())?;
        struct Busy<'a>(&'a UsbSerialManager);
        impl Drop for Busy<'_> { fn drop(&mut self) { self.0.finish_appearance_sync(); } }
        let _busy = Busy(self);
        let observed = self.observe_pending_appearance_owned(board, &intent, None, &_exclusive)?;
        Ok(serde_json::json!({ "status": "observed_current_state_quiescent", "oldResult": "unknown",
            "mutationSent": false, "requiresFreshUserIntent": true,
            "activeSlot": observed.active_slot, "activePackId": observed.active_pack_id }))
    }
    // All callers own the same asset gate. This never acquires it recursively
    // or resets cancellation/busy state owned by the current follow IPC.
    fn observe_pending_appearance_owned(
        &self, board: &str, intent: &str, expected: Option<(u64, &str)>, exclusive: &std::sync::MutexGuard<'_, ()>,
    ) -> Result<Observation, String> {
        #[cfg(test)] let journal = self.appearance_journal.clone();
        #[cfg(not(test))] let journal = appearance_safety::journal_for_recovery()?;
        // The durable unknown gate runs BEFORE any probe/query, exactly where
        // the per-connection-branch checks used to sit.
        let pending = journal.pending_for_recovery(board, intent)?;
        let (observed, _) = self.observe_quiescent_state_owned(board, expected, exclusive, None, false)?;
        // Linearize the exact connection/boot and durable archive with retirement.
        if crate::ble_transport::is_ble_generation(observed.generation) {
            if self.appearance_sync_cancel_requested.load(Ordering::Acquire) {
                return Err("appearance_recovery_connection_changed".into());
            }
            self.recovery_connection(board, observed.generation, &observed.boot)?;
            journal.archive_observation(&pending, &observed, intent)?;
            return Ok(observed);
        }
        let (_lease, connection) = self.inbound_owner.connection(&self.connection)?;
        let c = connection.as_ref().ok_or("appearance_recovery_connection_changed")?;
        if !c.connected || c.cancel_reader.load(Ordering::Acquire) || !self.inbound_owner.is_current(observed.generation)
            || c.connection_id != observed.generation || c.board_device_id != board
            || c.capabilities["debugBootId"].as_str() != Some(observed.boot.as_str())
            || self.appearance_sync_cancel_requested.load(Ordering::Acquire)
        { return Err("appearance_recovery_connection_changed".into()); }
        self.ensure_wire_available(&c.port_name, Some(&board))?;
        journal.archive_observation(&pending, &observed, &intent)?;
        Ok(observed)
    }
    // Read-only quiescent observation shared by recovery archival and the
    // display-reconciliation query. No journal gating and no archival here;
    // every response is still bound to the exact nonce/board/boot.
    fn observe_quiescent_state_owned(
        &self, board: &str, expected: Option<(u64, &str)>, _exclusive: &std::sync::MutexGuard<'_, ()>,
        read_deadline: Option<Instant>, compact: bool,
    ) -> Result<(Observation, serde_json::Value), String> {
        if self.active_appearance_attempt()?.is_some() { return Err("appearance_recovery_busy".into()); }
        let use_ble = expected.is_some_and(|(gen, _)| crate::ble_transport::is_ble_generation(gen))
            || ((read_deadline.is_none() || expected.is_none()) && !self.status().connected);
        let (generation, boot) = if use_ble {
            let ble = self.ble_status();
            self.ensure_wire_available("BLE", Some(board))?;
            let ble_gen = ble.connection_id.parse::<u64>().ok()
                .filter(|g| crate::ble_transport::is_ble_generation(*g))
                .ok_or("appearance_recovery_connection_changed")?;
            if !ble.connected || ble.board_device_id != board {
                return Err("appearance_recovery_connection_changed".into());
            }
            if ble.capabilities["appearance"]["quiescentQuery"].as_str() != Some(SCHEMA) { return Err(UPDATE.into()); }
            let boot = ble.capabilities["debugBootId"].as_str().filter(|s| !s.is_empty() && s.len() <= 128).ok_or(UPDATE)?.to_owned();
            if expected.is_some_and(|(generation, id)| ble_gen != generation || boot != id) {
                return Err("appearance_recovery_connection_changed".into());
            }
            (ble_gen, boot)
        } else {
            let (_lease, mut connection) = self.inbound_owner.connection(&self.connection)?;
            let c = connection.as_mut().ok_or("appearance_recovery_connection_changed")?;
            self.refresh_pending_hello(c);
            // Do this BEFORE any probe/query, including capability checks.
            self.ensure_wire_available(&c.port_name, Some(&board))?;
            if !c.connected || c.board_device_id != board || c.cancel_reader.load(Ordering::Acquire)
                || !self.inbound_owner.is_current(c.connection_id)
            { return Err("appearance_recovery_connection_changed".into()); }
            // A missing quiescent-query capability is an upgrade diagnosis only
            // for this explicit read, never for starting a fresh normal sync.
            if c.capabilities["appearance"]["quiescentQuery"].as_str() != Some(SCHEMA) { return Err(UPDATE.into()); }
            let boot = c.capabilities["debugBootId"].as_str().filter(|s| !s.is_empty() && s.len() <= 128).ok_or(UPDATE)?.to_owned();
            if expected.is_some_and(|(generation, id)| c.connection_id != generation || boot != id) {
                return Err("appearance_recovery_connection_changed".into());
            }
            (c.connection_id, boot)
        };
        let nonce = format!("observe-{}", uuid::Uuid::new_v4());
        let mut payload = serde_json::json!({ "transferId": nonce, "queryNonce": nonce,
            "observationSchema": SCHEMA, "expectedBoardDeviceId": board, "expectedBootId": boot });
        // R374 omits optional video proofs for global queries. The active
        // slot, pack, boot, nonce and all quiescence checks are unchanged.
        if compact { payload["scope"] = "global".into(); }
        let receiver = self.register_asset_ack_waiter(&nonce, "slot-query", None, None)?;
        let read_result = (|| {
            self.recovery_connection(&board, generation, &boot)?;
            if read_deadline.is_some_and(|end| Instant::now() >= end) {
                return Err("appearance_recovery_key_expired".into());
            }
            self.send_inner_for_boot("asset/slot-query", &payload, true, Some(board), Some(generation),
                Some(ChunkFrame { binary: None, slice_bytes: P4_CH343_SERIAL_WRITE_SLICE_BYTES,
                    gap: P4_CH343_SERIAL_WRITE_GAP }), None, false, read_deadline.filter(|_| !use_ble).map(|_| boot.as_str()))?;
            // Dropping an async task cannot cancel a blocking recv. Expire
            // here so the waiter and both appearance guards are released.
            let deadline = read_deadline.unwrap_or_else(|| Instant::now() + ASSET_ACK_TIMEOUT);
            loop {
                self.recovery_connection(&board, generation, &boot)?;
                if self.appearance_sync_cancel_requested.load(Ordering::Acquire) { return Err("appearance_recovery_cancelled".into()); }
                let remaining = deadline.checked_duration_since(Instant::now()).ok_or("appearance_recovery_query_unknown_no_replay")?;
                match receiver.recv_timeout(remaining.min(Duration::from_millis(100))) {
                    Ok(mut ack) => {
                        let proof = parse_observation(&ack, &nonce, board, generation, &boot)?;
                        // Match against this exact response. Video evidence must
                        // never be persisted to, or trusted by, recovery.
                        let videos = ack.get_mut("videos").map(serde_json::Value::take).unwrap_or_default();
                        return Ok((proof, videos));
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {},
                    Err(mpsc::RecvTimeoutError::Disconnected) => return Err("appearance_recovery_query_unknown_no_replay".into()),
                }
            }
        })();
        self.remove_asset_ack_waiter(&nonce, "slot-query", None, None);
        read_result
    }
    /// Read-only "what is active right now" observation for display
    /// reconciliation. No pending requirement, no archival, and it never
    /// acknowledges or replays any earlier mutation.
    pub fn query_active_appearance(&self, board: &str) -> Result<serde_json::Value, String> {
        self.read_active_appearance(board, None, false)
    }

    pub(crate) fn query_realtime_appearance(
        &self, board: &str, connection: u64, boot: &str, deadline: Instant,
    ) -> Result<serde_json::Value, String> {
        self.read_bound_appearance(board, connection, boot, deadline, true)
    }

    pub(crate) fn read_bound_appearance(
        &self, board: &str, connection: u64, boot: &str, deadline: Instant, compact: bool,
    ) -> Result<serde_json::Value, String> {
        if connection == 0 || crate::ble_transport::is_ble_generation(connection) || boot.is_empty() {
            return Err("appearance_recovery_connection_changed".into());
        }
        if Instant::now() >= deadline { return Err("appearance_recovery_key_expired".into()); }
        self.read_active_appearance(board, Some((connection, boot, deadline)), compact)
    }

    fn read_active_appearance(&self, board: &str, key: Option<(u64, &str, Instant)>, compact: bool) -> Result<serde_json::Value, String> {
        let board = validate_expected_board_device_id(board)?;
        let _exclusive = self.asset_transfer_guard.try_lock().map_err(|error| match error {
            std::sync::TryLockError::WouldBlock => "appearance_recovery_busy",
            std::sync::TryLockError::Poisoned(_) => "appearance_recovery_owner_unavailable",
        })?;
        if self.appearance_sync_active.load(Ordering::Acquire) || self.active_appearance_attempt()?.is_some()
        { return Err("appearance_recovery_busy".into()); }
        self.begin_appearance_sync().map_err(|_| "appearance_recovery_busy".to_owned())?;
        struct Busy<'a>(&'a UsbSerialManager);
        impl Drop for Busy<'_> { fn drop(&mut self) { self.0.finish_appearance_sync(); } }
        let _busy = Busy(self);
        // A gallery read on connection shares this gate with the voice key.
        // Bound its lifetime separately from a 45s write timeout.
        let deadline = key.map_or_else(|| Instant::now() + Duration::from_secs(5), |(_, _, end)| end);
        let (observed, videos) = self.observe_quiescent_state_owned(board, key.map(|(id, boot, _)| (id, boot)),
            &_exclusive, Some(deadline), compact)?;
        // Bind the UI readback to the session that actually answered. Never
        // reconstruct this identity from a later connection snapshot.
        Ok(serde_json::json!({
            "boardDeviceId": observed.board,
            "bootId": observed.boot,
            "connectionId": observed.generation.to_string(),
            "activeSlot": observed.active_slot, "activePackId": observed.active_pack_id, "videos": videos
        }))
    }
    /// Entry only for a NEW explicit appearance-sync invocation, before its
    /// mutation Attempt exists. Never call from a failed-attempt catch/retry.
    pub(super) fn with_appearance_user_intent<T>(
        &self, board: &str, expected: Option<(u64, &str)>, exclusive: &std::sync::MutexGuard<'_, ()>,
        work: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        #[cfg(test)] let journal = self.appearance_journal.clone();
        #[cfg(not(test))] let journal = appearance_safety::journal_for_recovery()?;
        if !journal.needs_observation(board)? {
            return self.with_appearance_attempt_bound(board, expected, work);
        }
        self.ensure_appearance_sync_not_cancelled(None)?;
        // A fresh observation nonce and intent, never the old transfer/attempt.
        let intent = uuid::Uuid::new_v4().to_string();
        let observed = self.observe_pending_appearance_owned(board, &intent, expected, exclusive)?;
        self.ensure_appearance_sync_not_cancelled(None)?;
        transfer_log::record("appearance","current_intent_observed_quiescent",
            serde_json::json!({"oldResult":"unknown","mutationReplayed":false,"newAttempt":true}));
        // Same explicit user invocation may now create its NEW UUID Attempt.
        // Board/generation/boot must still equal the read-only observation.
        self.with_appearance_attempt_bound(board, Some((observed.generation, &observed.boot)), work)
    }
}

#[cfg(test)]
mod appearance_query_contract_tests {
    use super::*;

    #[test]
    fn actual_c_query_envelopes_and_fail_closed_shared_vectors() {
        let data: serde_json::Value = serde_json::from_str(include_str!(
            "../../test-fixtures/appearance-query-envelope-v1.json"
        )).expect("synthetic shared C response vectors");
        assert_eq!(data["syntheticOnly"], true);
        let vectors = data["vectors"].as_array().expect("vectors");
        assert!(vectors.len() >= 80);
        for vector in vectors {
            let name = vector["name"].as_str().expect("name");
            let parsed = parse_observation(&vector["ack"],
                vector["nonce"].as_str().unwrap(), vector["board"].as_str().unwrap(),
                vector["generation"].as_u64().unwrap(), vector["boot"].as_str().unwrap());
            match vector["expect"].as_str().unwrap() {
                "ok" => {
                    let proof = parsed.unwrap_or_else(|error| panic!("{name}: {error}"));
                    assert!(proof.valid(), "{name}");
                    assert_eq!(proof.active_slot, 0, "{name}");
                    assert_eq!(proof.active_pack_id, "a".repeat(64), "{name}");
                }
                expected => {
                    // No NACK, busy or malformed response can return an
                    // Observation that could reach archive_observation.
                    let error = match parsed {
                        Ok(_) => panic!("{name}: non-proof accepted"),
                        Err(error) => error,
                    };
                    let code = match expected {
                        "waiting" => WAITING,
                        "unknown" => UNKNOWN,
                        "unproven" => UNPROVEN,
                        _ => panic!("{name}: invalid vector expectation"),
                    };
                    assert_eq!(error, code, "{name}");
                    assert_ne!(error, UPDATE, "{name}: NACK is not a capability diagnosis");
                    if expected == "unknown" { assert_ne!(error, WAITING, "{name}"); }
                }
            }
        }
    }
}

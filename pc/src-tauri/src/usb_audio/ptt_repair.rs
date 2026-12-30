//! R368 USB push-to-talk protects the *encoded* text, including both '='
//! bytes. A single contiguous deletion of at most 128 bytes leaves at most
//! one unknown per XOR column. Never combine frames or fabricate PCM.
use super::{fnv1a64_update, string_field, FNV1A64_OFFSET};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::Value;

pub(super) const PCM_BYTES: usize = 640;
pub(super) const WIRE_BYTES: usize = PCM_BYTES.div_ceil(3) * 4;
const COLUMNS: usize = 128;
const PARITY_BYTES: usize = COLUMNS.div_ceil(3) * 4;

#[cold]
pub(super) fn recover(payload: &Value, encoded: &str) -> Option<Vec<u8>> {
    let parity = payload.get("pttXor128")?.as_str()?;
    if parity.len() != PARITY_BYTES
        || payload["aec"] != false
        || payload["conversationSessionId"] != ""
        || payload.get("captureOwner").is_some_and(|v| v != "")
        || payload.get("conversation").is_some_and(|v| v != false)
    {
        return None;
    }
    let mut columns = [0u8; COLUMNS];
    if STANDARD.decode_slice(parity, &mut columns).ok()? != COLUMNS {
        return None;
    }
    let checksum = string_field(payload, "checksum");
    if checksum.len() != 16
        || !checksum
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    let expected = u64::from_str_radix(checksum, 16).ok()?;
    reconstruct(encoded.as_bytes(), columns, |pcm| {
        fnv1a64_update(FNV1A64_OFFSET, pcm) == expected
    })
}

fn reconstruct(
    data: &[u8],
    mut residual: [u8; COLUMNS],
    valid: impl Fn(&[u8]) -> bool,
) -> Option<Vec<u8>> {
    let gap = WIRE_BYTES.checked_sub(data.len())?;
    if !(1..=COLUMNS).contains(&gap) || !data.is_ascii() {
        return None;
    }
    // Start with the gap at the front. The remaining columns are parity
    // XOR all known characters in their original (pre-deletion) positions.
    let mut candidate = [0u8; WIRE_BYTES];
    candidate[gap..].copy_from_slice(data);
    for (i, &byte) in data.iter().enumerate() {
        residual[(i + gap) % COLUMNS] ^= byte;
    }
    let mut pcm = [0u8; PCM_BYTES];
    let mut accepted: Option<Vec<u8>> = None;
    for start in 0..=data.len() {
        let next = data.get(start).copied();
        // Every column outside the gap must already balance. If the first
        // recovered byte equals the next received byte, sliding one place
        // yields identical text. Check only the last such position.
        if next != Some(residual[0]) && residual[gap..].iter().all(|&b| b == 0) {
            candidate[start..start + gap].copy_from_slice(&residual[..gap]);
            // STANDARD requires canonical padding and zero unused trailing bits.
            if STANDARD.decode_slice(candidate.as_slice(), &mut pcm) == Ok(PCM_BYTES) && valid(&pcm)
            {
                match &accepted {
                    Some(previous) if previous.as_slice() != pcm.as_slice() => return None,
                    Some(_) => {}
                    None => accepted = Some(pcm.to_vec()),
                }
            }
        }
        let Some(byte) = next else { break };
        // One byte moves from the known suffix to the known prefix.
        // Rotate so column zero is always the first missing character.
        candidate[start] = byte;
        residual[gap % COLUMNS] ^= byte;
        residual[0] ^= byte;
        residual.rotate_left(1);
    }
    accepted
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb_audio::{UsbAudioRelay, DEFAULT_PCM_RELAY_PORT};
    use serde_json::json;

    // Same wire vector as firmware/tests/p4_ptt_parity_test.py.
    const PARITY: &str = concat!(
        "K09lbC9tCnchWVNyHycDdRRPGHgQem1NVVQGD0IhZEI2QGhRNnp3NQFyOlEaMEBYE3taXxdiZF4Q",
        "f3ICFTo7Wh5sdmMSYFZIF2BjLgk7ZRhzbUsCfE8ICBIkVCs1NwstMwF6fHoWE3B/LC4hejwXI2IOVRNuF3kAbT0RXmZ3OUY="
    );

    fn vector() -> (Vec<u8>, String, Value) {
        let pcm: Vec<_> = (0..640).map(|i| (i % 251) as u8).collect();
        let data = STANDARD.encode(&pcm);
        let payload = json!({
            "sessionId":"s", "seq":0, "bytes":640, "checksum":"b157512e983eff38",
            "data":data, "aec":false, "conversationSessionId":"", "pttXor128":PARITY,
        });
        (pcm, data, payload)
    }

    fn parity(text: &[u8]) -> [u8; COLUMNS] {
        let mut out = [0; COLUMNS];
        for (i, &b) in text.iter().enumerate() {
            out[i % COLUMNS] ^= b;
        }
        out
    }

    #[test]
    fn firmware_wire_vector_repairs_every_width_including_padding_and_wraparound() {
        let (pcm, data, payload) = vector();
        assert_eq!(data.len(), 856);
        assert!(data.ends_with("=="));
        assert_eq!(STANDARD.encode(parity(data.as_bytes())), PARITY);
        assert_eq!(fnv1a64_update(FNV1A64_OFFSET, &pcm), 0xb157512e983eff38);
        for width in 1..=128 {
            for start in [0, 127, data.len() - width] {
                let mut short = data.clone();
                short.replace_range(start..start + width, "");
                assert_eq!(
                    recover(&payload, &short).as_ref(),
                    Some(&pcm),
                    "start={start} width={width}"
                );
            }
        }
    }

    #[test]
    fn repeated_positions_may_describe_one_pcm_but_distinct_matches_fail_closed() {
        let full = STANDARD.encode([0; PCM_BYTES]);
        let mut repeated = full.clone();
        repeated.replace_range(333..461, "");
        assert_eq!(
            reconstruct(repeated.as_bytes(), parity(full.as_bytes()), |_| true),
            Some(vec![0; PCM_BYTES])
        );
        // Simulate an ambiguous verifier. The search must not stop after
        // the first satisfying candidate, even for a full 128-byte gap.
        let (_, data, _) = vector();
        let mut short = data.clone();
        short.replace_range(17..145, "");
        assert!(reconstruct(short.as_bytes(), parity(data.as_bytes()), |_| true).is_none());
    }

    #[test]
    fn malformed_parity_checksum_metadata_and_multiple_errors_are_not_repaired() {
        let (_, data, payload) = vector();
        let mut short = data.clone();
        short.replace_range(220..284, "");
        assert_eq!(short.len(), 792);
        assert_eq!(STANDARD.decode(&short).unwrap().len(), 592);
        for (field, wrong) in [
            ("pttXor128", Value::Null),
            ("pttXor128", json!(&PARITY[..171])),
            ("pttXor128", json!(format!("!{}", &PARITY[1..]))),
            ("pttXor128", json!(format!("A{}", &PARITY[1..]))),
            ("pttXor128", json!(format!("{}Z=", &PARITY[..170]))),
            ("checksum", json!("b157512e983eff39")),
            ("checksum", json!("B157512E983EFF38")),
            ("aec", json!(true)),
            ("conversationSessionId", json!("live")),
            ("captureOwner", json!("notes")),
        ] {
            let mut damaged = payload.clone();
            damaged[field] = wrong;
            assert!(recover(&damaged, &short).is_none(), "{field}");
        }
        let mut separate = short.clone();
        separate.replace_range(0..32, "");
        for damaged in [&data, &data[..727], &separate] {
            assert!(recover(&payload, damaged).is_none());
        }
        short.replace_range(0..1, "B");
        assert!(recover(&payload, &short).is_none());
        // Different unused pad bits must not identify the original PCM.
        let mut malformed = data.into_bytes();
        malformed[853] += 1;
        let bad_parity = parity(&malformed);
        assert!(reconstruct(&malformed[64..], bad_parity, |_| true).is_none());
    }

    fn begin() -> Value {
        json!({"sessionId":"s", "boardDeviceId":"p4", "format":"pcm_s16le",
            "sampleRate":16000, "bitsPerSample":16, "channels":1, "conversation":false,
            "conversationSessionId":"", "voiceFeedbackToken":7, "captureOwner":"", "transport":"usb-jsonl-pcm-v1"})
    }

    fn started(begin: &Value) -> UsbAudioRelay {
        let mut relay = UsbAudioRelay::default();
        relay.configure(true, DEFAULT_PCM_RELAY_PORT, false);
        assert_eq!(relay.handle("audio/begin", begin).unwrap()["ok"], true);
        relay
    }

    #[test]
    fn repair_cannot_bypass_the_capture_sequence_frame_or_stream_gates() {
        let (pcm, mut data, mut chunk) = vector();
        data.replace_range(101..165, "");
        chunk["data"] = json!(data);
        for key in [
            "voiceFeedbackToken",
            "conversation",
            "captureOwner",
            "transport",
            "conversationSessionId",
        ] {
            let mut unbound = begin();
            unbound.as_object_mut().unwrap().remove(key);
            let mut relay = started(&unbound);
            assert_eq!(
                relay.handle("audio/chunk", &chunk).unwrap()["ok"],
                false,
                "{key}"
            );
            assert!(relay.take_validated_chunk().is_none());
        }
        let mut live = begin();
        live["conversation"] = json!(true);
        let mut relay = started(&live);
        assert_eq!(relay.handle("audio/chunk", &chunk).unwrap()["ok"], false);
        assert!(relay.take_validated_chunk().is_none());

        let mut relay = UsbAudioRelay::default();
        relay.configure_owned_scoped(
            true,
            DEFAULT_PCM_RELAY_PORT,
            false,
            "p4",
            "1",
            "0123456789abcdef",
            "notes",
        );
        let mut owned = begin();
        owned["captureOwner"] = json!("notes");
        assert_eq!(relay.handle("audio/begin", &owned).unwrap()["ok"], true);
        assert_eq!(relay.handle("audio/chunk", &chunk).unwrap()["ok"], false);
        assert!(relay.take_validated_chunk().is_none());

        for key in ["pttXor128", "seq", "bytes", "checksum"] {
            let mut bad = chunk.clone();
            if key == "pttXor128" {
                bad.as_object_mut().unwrap().remove(key);
            } else {
                bad[key] = match key {
                    "bytes" => json!(592),
                    "seq" => json!(1),
                    _ => json!("0000000000000000"),
                };
            }
            let mut relay = started(&begin());
            let failure = relay.handle("audio/chunk", &bad).unwrap();
            assert_eq!(failure["ok"], false, "{key}");
            if key == "pttXor128" {
                assert_eq!(failure["errorKind"], "audio_byte_count_mismatch");
            }
            assert!(relay.take_validated_chunk().is_none());
            assert_eq!(
                relay.handle("audio/chunk", &chunk).unwrap()["terminalAlreadyReported"],
                true
            );
            assert!(relay.take_completed().is_none());
        }

        let mut relay = started(&begin());
        assert_eq!(relay.handle("audio/chunk", &chunk).unwrap()["ok"], true);
        assert_eq!(relay.take_validated_chunk().unwrap().pcm, pcm);
        let wrong_end =
            json!({"sessionId":"s","chunks":1,"bytes":640,"checksum":"0000000000000000"});
        let error = relay.handle("audio/end", &wrong_end).unwrap();
        assert_eq!(error["error"], "audio stream checksum mismatch");
        assert!(relay.take_completed().is_none());
    }

    #[test]
    fn healthy_and_legacy_chunks_do_not_depend_on_the_redundancy_field() {
        let (pcm, _, mut chunk) = vector();
        chunk["pttXor128"] = json!("invalid");
        for _ in 0..2 {
            let mut relay = started(&begin());
            assert_eq!(relay.handle("audio/chunk", &chunk).unwrap()["ok"], true);
            assert_eq!(relay.take_validated_chunk().unwrap().pcm, pcm);
            chunk.as_object_mut().unwrap().remove("pttXor128");
        }
    }
}

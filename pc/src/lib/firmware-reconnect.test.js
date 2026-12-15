import test from "node:test";
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";

test("OTA validation uses the generation-aware policy and shares a deadline across reconnect and queries", () => {
  const source=readFileSync(new URL("../../src-tauri/src/usb_serial.rs",import.meta.url),"utf8");
  // The policy's timing and generation transitions are exercised in usb_serial/firmware_validation.rs.
  const step = source.slice(source.indexOf("fn firmware_validation_step"), source.indexOf("fn wait_for_firmware_validation"));
  assert.match(step, /policy\.next\(started\.elapsed\(\), link\)/);
  assert.match(step, /if step == Step::Reconnect[\s\S]*inbound_owner\.retire/);
  const body = source.slice(source.indexOf("fn wait_for_firmware_validation"), source.indexOf("fn begin_firmware_transfer("));
  assert.match(body, /self\.firmware_validation_step\(/);
  assert.match(body, /Step::Reconnect =>[\s\S]*?reconnect\(deadline\)/);
  assert.match(body, /Step::Health\(id\)[\s\S]*?self\.query_firmware_status_until\([^;]+Some\(deadline\)/);
  assert.match(body, /self\.send_device_payload_and_wait_until\([^;]+"diagnostics\/query"[^;]+Some\(deadline\)/);
  assert.match(body, /evaluate_firmware_validation\([\s\S]*?inbound_owner\.is_current\(connection_id\)[\s\S]*?return Ok\(\(verified, connection_id\)\)/);
  for (const stage of ["reboot", "recover", "health", "validate"]) {
    assert.ok(body.includes(`on_progress(total_bytes, total_bytes, "${stage}")`));
  }
});

test("serial reader updates hello identity without unbounded acknowledgement echoes", () => {
  const source=readFileSync(new URL("../../src-tauri/src/usb_serial.rs",import.meta.url),"utf8");
  assert.match(source,/let mut last_hello_ack = None;/);
  const ack=source.slice(source.indexOf("if hello_ack_due(last_hello_ack"),source.indexOf("\n                on_message(msg.topic"));
  assert.match(ack,/^if hello_ack_due\(last_hello_ack, now, &desktop_id\)\s*\{\s*if let Ok\(_wire\)=self.wire_guard.try_lock\(\)\s*\{\s*if self.ensure_wire_available\(&c.port_name,Some\(&c.board_device_id\)\).is_ok\(\)\s*&&\s*c.writer.write_all\(ack.as_bytes\(\)\).is_ok\(\)\s*\{\s*last_hello_ack\s*=\s*Some\(now\);/);
  const due=source.split("fn hello_ack_due(")[1].split("fn serial_probe_handshake_messages")[0];
  assert.match(due,/!desktop_device_id.trim\(\).is_empty\(\)\s*&& last_sent.is_none_or\(\|last\| now.saturating_duration_since\(last\) >= Duration::from_secs\(2\)\)/);
  assert.match(source,/filter\(\|c\| c.connection_id == connection_id\)[\s\S]*refresh_pending_hello\(c\)/);
  const refresh=source.split("fn refresh_pending_hello(")[1].split("pub fn set_desktop_device_id")[0];
  assert.match(refresh,/generation != c.connection_id/);
  assert.match(refresh,/inbound_owner.is_current/);
  assert.match(refresh,/apply_hello_payload_to_connection\(c, &payload\)/);
});

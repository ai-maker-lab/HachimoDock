# Component network host (experimental)

Installation requires an exact `widgetWasmNetwork="component-network-v1"` device
handshake. A `credentials` declaration also requires
`widgetComponentCredentials="component-credentials-secure-v1"`. Use the USB handshake or a trusted Wi-Fi capability
snapshot bound to the current device, boot and network association. Each package requires the exact capability for its declared storage mode.

The component owns its UI, remote payloads and parsing. Provision user-configured
long-lived secrets through the trusted host. Firmware owns bounded transport and
component-scoped storage. Never put account values in
package JSON, diagnostics, exports or firmware sources.

Declare `hachiNetwork` in `runtime/widget.json` and import at least one service:

```json
{
  "profile": "component-network-v1",
  "https": [{"origin": "https://api.example.org", "methods": ["GET", "POST"]}],
  "mqtts": [{"host": "events.example.org", "port": 8883,
    "subscribe": ["sensors/+/report"], "publish": ["sensors/one/request"]}],
  "credentials": {"records": 2, "totalBytes": 4096}
}
```

Origins are exact lowercase public DNS names, without paths, ports or wildcards.
At most four HTTPS origins and two MQTT brokers; eight subscribe and eight publish
filters per broker. MQTT topic filters may use valid `+` and terminal `#` wildcards;
a subscription must be contained by its declared filter. Publishing uses a concrete
topic. Policy JSON is less than 2048 UTF-8 bytes. No redirects, private IPv4 routes,
plain HTTP, certificate bypass, arbitrary sockets or foreign credential namespaces.
The candidate resolves IPv4, rejects non-public answers and connects to the validated
numeric address while verifying the original TLS hostname with the certificate bundle.

## USB transport and background notifications

A WASM component declares its remote origins once. With a Wi-Fi association the
device connects directly. Without one, a standard desktop client connected by
physical USB can forward the encrypted stream. TLS verification, credentials
and application messages stay on the device. Issue the same service call on both
routes. An interrupted write can have an unknown outcome. Use a stable message
ID and confirm the result with the service before sending again.

A component that receives events while another screen is visible adds
`"backgroundInbox": true` inside `hachiNetwork`. Check for
`widgetBackgroundInbox="component-inbox-v1"`. Opening that component starts
the receiver. The host keeps one receiver active alongside the foreground
component. Opening another receiver replaces it.

In `hachi_event(HACHI_BACKGROUND_TICK, elapsed_ms, 0)`, poll pending service
events. Draw in the foreground frame callback. To notify the user, submit
`{"op":"inbox.notice","title":"…","text":"…"}` and retain its positive return
value with the application message it represents. The host shows a separate
envelope for ten seconds when the screen can accept it. The latest notice
replaces the previous one. A short SW1 press on that envelope delivers
`hachi_event(HACHI_QUICK_REPLY, ticket, 0)` once. Match the ticket before
acting. The component chooses the recipient, reply content and whether its
notification preferences allow the notice. Delivery confirmation and remote
deduplication belong to its messaging protocol.

## Asynchronous ABI

The SDK exposes `hachi_service_submit`, `hachi_service_poll`, `hachi_service_read`
and `hachi_service_release`. At most eight service calls per WASM entry; existing
instruction, drawing, storage and input budgets remain in force. Browser previews
and install probes return unavailable and do not perform live networking by default.
Tests may explicitly provide a `host.services` mock adapter; this does not enable
fetch, broker access or credentials in the browser.

Submit UTF-8 JSON (up to 8192 bytes); a positive result is the request ID:

```json
{"op":"http","origin":"https://api.example.org","path":"/items","method":"GET"}
{"op":"http","origin":"https://api.example.org","path":"/session","method":"POST","body":"{}","headers":{"Content-Type":"application/json"}}
{"op":"credential.get","key":"api-session"}
{"op":"credential.erase","key":"api-session"}
{"op":"mqtt.connect","host":"events.example.org","clientId":"sensor-dashboard","username":"runtime username","passwordCredential":"broker-session"}
{"op":"mqtt.subscribe","host":"events.example.org","topic":"sensors/one/report","qos":0}
{"op":"mqtt.unsubscribe","host":"events.example.org","topic":"sensors/one/report"}
{"op":"mqtt.publish","host":"events.example.org","topic":"sensors/one/request","payload":"{}","qos":0}
{"op":"mqtt.disconnect"}
```

HTTP bodies and MQTT publish payloads are at most 4096 bytes. GET has no body.
HTTP accepts up to eight headers (name <=48 bytes, value <=512); routing/framing,
proxy and direct Authorization headers are rejected. To authenticate, use
`"authorization":{"credential":"api-session","prefix":"Bearer "}`. The host reads
only this component's credential; invalid header values fail before sending.
No automatic retry of HTTP or failed POST. HTTP has per-operation timeouts and a
12-second response-read deadline, rather than a guaranteed 12-second total deadline.

Poll into a buffer up to 512 bytes. Zero means no event, positive means JSON length:

```json
{"type":"http","handle":12,"request":8,"status":200,"bytes":321,"topic":""}
```

`request` correlates a completion to submit; unsolicited MQTT events use zero.
Read body bytes by handle and offset into a buffer up to 4096 bytes. Release each
handle after consumption, including empty/error responses. MQTT acknowledgement
status carries the broker packet ID, matching the immediate MQTT command result.
`mqtt.connected`, `mqtt.disconnected`, `mqtt.subscribed`, `mqtt.unsubscribed`,
`mqtt.published`, `mqtt.error` and `mqtt.message` are asynchronous event types.

There is one active component owner and one MQTT connection. Switching components
revokes old requests/handles, drops stale completions and closes the old session.
Only eight concrete subscriptions may be active. MQTT reconnect delay is 10 seconds;
keepalive is 45 seconds; the outbox is capped at 16 KiB. Subscribe when the component starts. After the broker reconnects, the host
restores active subscriptions for the same component. A newly activated component
must set up its own subscriptions. Incoming messages are reassembled up to 64 KiB.

Queue: four pending jobs, eight retained responses, 256 KiB retained payload total;
HTTP response maximum 192 KiB. Overflow is explicit (`overflow` event); the component
must release handles and recover its state. Native transport also uses bounded
scratch buffers outside the retained payload quota.

Negative errors: -1 unavailable, -2 denied, -3 invalid, -4 busy, -5 limit, -6 stale,
-7 transport, -8 storage. The ABI also returns -3 for invalid guest ranges or excess
service calls. Transport failures do not imply that a remote POST had no effect.

Credential keys contain 1–32 ASCII letters/digits/`_-.`; values are limited to
4096 bytes, with up to eight records and 8192 total bytes within the declared quotas.
The secure backend binds each record to its owner and a declared target such as
`https://api.example.org` or `mqtts://events.example.org`. Use the scheme and
exact host with no port, slash or path. Omitting `target` is valid only with
exactly one declared destination across both transports. Different destinations
need separate records. Firmware performs HTTPS Authorization or MQTT password
injection only for the bound target.

`credential.get` probes presence (200 or 404, zero payload). Reading a completion
handle never yields the stored value. `credential.set {key,value,target?}` and
`credential.erase {key}` return 204 on success. Updates preserve the owner's
records; removal clears them. Secure storage failure returns a storage error.
Never request that a user enter a long-lived private credential in a WASM screen.

## Host diagnostics and provisioning

The candidate exposes `component/network-status-query` over the trusted wired
control route. Its `component/network-status` reply reports the active owner,
queue/retained counts, HTTP/transport status, MQTT connection and received-message
count; no credential values are returned.

`component/credential-set {widgetId,key,value,target?,requestId}` queues a write only for
the active declared owner. `component/credential-result` confirms queue admission,
not durable completion. The guest receives the normal credential completion event.
User credential provisioning belongs to the trusted host. The dedicated paired
Wi-Fi control is available only on firmware advertising
`widgetComponentNetworkControl="paired-network-control-v1"`. It binds the
authenticated peer, boot and Wi-Fi association. Its status operation returns
diagnostics, and its write operation returns queue admission. A USB connection
blocks wireless writes. Neither transport returns stored values. The guest
cannot invoke either host provisioning channel. The existing private-feed service
retains its own contract.

## Secure WebSocket

Declare one or two exact origins, e.g. `"wss":["wss://events.example.org"]`.
Negotiate `widgetWasmWss=component-wss-v1`. On Wi-Fi hosts a worker resolves the
declared name, pins a public IPv4 address and verifies TLS for the named origin.
The reserved origin `community.hachimodock.invalid` in HTTPS and WSS declarations
selects the official community host from the firmware build configuration.

Submit `{"op":"wss.open","origin":"wss://events.example.org","path":"/events"}`.
An optional `bearerCredential` references a record bound to that WSS origin.
An open completion with status zero confirms the upgrade. Send UTF-8 text with
`wss.send` and a `payload` of at most 4096 bytes. Use `wss.close` to end the
session. Both operations take the same origin. Incoming `wss.text` and
`wss.binary` events use the usual read/release handles. Incoming messages,
including fragments, are limited to 64 KiB. A remote close or loss of the
Wi-Fi association emits `wss.closed`. Opening another component cancels this
session. An explicit new open is required after disconnect. Retrying a send
requires knowing whether the application protocol has already accepted it.

### Choose one credential store

Declare at most one of these fields in `hachiNetwork`. Each takes the same quota
object, for example `{"records": 2, "totalBytes": 4096}`. Both fields are
required integers. Allow 1–8 records and 1–8192 total bytes.

| Field | Required capability | What happens on restart |
|---|---|---|
| `credentials` | `widgetComponentCredentials=component-credentials-secure-v1` | The secure backend retains the credentials. |
| `localCredentials` | `widgetLocalCredentials=component-credentials-local-v1` | The device retains the credentials locally. This mode makes no hardware-backed storage guarantee. |
| `sessionCredentials` | `widgetSessionCredentials=component-credentials-boot-v1` | RAM records expire. |

The host scopes records to the component and destination. A quota declaration
contains only limits. Keep credential values out of packages and community metadata.
If older firmware omits the selected capability, sync requires firmware that
advertises it. Import and offline validation can proceed before connecting a device.

## Sealed peer messages

Declare `"sealedMessages":true`, at least one HTTPS origin and one credential
slot with at least 88 bytes. Require `widgetSealedMessages=component-box-v1`.
A component can bind its identity to one declared HTTPS origin. `box.public`
takes that origin and returns its 32-byte X25519 public key in standard base64.
The host generates an independent random bearer in the same vault record.
Use credential reference `!box` for HTTPS authorization or WSS to the same
host. The guest never receives the private scalar or bearer.

`box.seal` takes `origin`, `peerKey` (base64), `pair` and `id` (each 16 bytes
in lowercase hex), and `text` (1–256 UTF-8 bytes). `box.open` takes the same
fields with `envelope` instead of `text`. Both return status 200 and a response
handle on success. Verify successful decryption before acknowledging delivery.
To interoperate, use X25519 followed by HKDF-SHA256 with the raw pair ID as salt
and ASCII info `hachidock-box-aesgcm-v1`. The envelope is base64 of version 1
(one byte), a random 12-byte nonce, AES-256-GCM ciphertext and a 16-byte tag.
Associated data is the raw pair ID followed by the raw message ID. Erasing the
component erases its identity. A component may also submit
`{"op":"box.erase","origin":"https://events.example.org"}` after unlinking the
peer and closing the socket. Status 204 confirms that the identity is absent. With session credentials it also expires on reboot.

// Install inside a synthetic Playwright page. Production code never uses these
// helpers. Inputs represent already authenticated replies, not raw discovery.
export function installDesktopFixture() {
  let generation = 0;
  window.fixtureDeviceSnapshot = (direct, lan, paired = lan?.status) => {
    const wired = direct.connected && direct.transport !== "ble";
    const target = wired ? direct : paired?.wifiConnected ? paired : direct.connected ? direct : null;
    const route = {
      transport: !target ? "offline" : target === direct ? direct.transport || "usb" : "wifi",
      boardDeviceId: target?.boardDeviceId || "",
      bootId: target?.bootId || "",
      connectionId: target === direct ? direct.connectionId || "" : "",
    };
    return { generation: String(++generation), direct, route, lan };
  };
  // Simulate the native channel at its documented intervals. Frame timing
  // here models UI behavior and does not measure real bridge performance.
  window.fixtureAgentFeed = ({ available = () => true, onFrame = () => {} } = {}) => {
    let owner, cursor = 0, latest = null;
    function emit(kind, data) {
      if (!owner || !available()) return;
      const { agentId, channel } = owner;
      const frame = { agentId, kind, observedAt: Date.now(), data: data ? { agentId, ...data } : null };
      channel.onmessage(frame);
      onFrame(frame);
    }
    function events(page = []) { emit("events", { ok: true, streamId: "probe", events: page, cursor }); }
    function snapshot() {
      emit("scanning", null);
      emit("snapshot", { ok: true, sessions: latest ? [latest.session] : [] });
    }
    const stop = () => {
      clearInterval(owner?.eventTimer);
      clearInterval(owner?.snapshotTimer);
      owner = null;
    };
    return {
      subscribe(args) {
        stop();
        owner = { ...args, eventTimer: setInterval(events, 2000), snapshotTimer: setInterval(snapshot, 5000) };
        events();
        snapshot();
      },
      unsubscribe(args) { if (owner?.subscriptionId === args.subscriptionId) stop(); },
      send(state) {
        latest = { cursor: ++cursor, updatedAt: Date.now(), session: { id: "probe", name: "probe", state, statusUpdatedAt: Date.now() } };
        events([latest]);
      },
    };
  };
}

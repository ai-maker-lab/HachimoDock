// Keep one setup owner for the whole committed follow interval.
export function dshFollowTarget(selected, enabled, options) {
  const id = "deepseek-harness";
  if (selected === id) return id;
  return [...(enabled ?? [])].slice(0, 3).includes(id)
    && options?.some(agent => agent?.id === id && agent.detected === true) ? id : "";
}

// Configure the local DeepSeek plugin once per selection. The shared Agent
// event feed handles session activity independently of this setup operation.
export function createDshConnectionController(invoke) {
  const deepSeekId = "deepseek-harness";
  let selected = "";
  let revision = 0;
  let inFlight = null;

  function configure() {
    if (inFlight) return inFlight;
    const owner = revision;
    inFlight = Promise.resolve().then(async () => {
      if (owner !== revision || selected !== deepSeekId) return;
      const receipt = await invoke("connect_dsh_desktop");
      if (receipt?.ok !== true) throw new Error("unconfirmed");
      return owner === revision && selected === deepSeekId;
    }).catch(() => {
      console.warn("[DeepSeek] Desktop follow plugin setup did not complete.");
      return false;
    }).finally(() => {
      inFlight = null;
      if (owner !== revision && selected === deepSeekId) void configure();
    });
    return inFlight;
  }

  return {
    retry() {
      return selected === deepSeekId ? configure() : Promise.resolve(false);
    },
    select(agentId) {
      if (agentId === selected) return inFlight || Promise.resolve();
      selected = agentId;
      revision++;
      return selected === deepSeekId ? configure() : Promise.resolve();
    },
    retire() {
      selected = "";
      revision++;
    },
  };
}

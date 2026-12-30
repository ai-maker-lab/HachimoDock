import React, { useLayoutEffect } from "react";
import { createRoot } from "react-dom/client";
import AppearanceGallery from "../../src/AppearanceGallery.jsx";
import { ToastProvider } from "../../src/shell/ToastStack.jsx";
import { useAgentSessionFeed } from "../../src/dashboard/useAgentSessionFeed.js";
import { beginGenerationSession, saveGenerationSession } from "../../src/lib/avatar-pipeline/session.js";
import { initializeGenerationRecovery } from "../../src/lib/generation-task.js";
import { markOnboardingSeen } from "../../src/lib/onboarding-state.js";

const root = createRoot(document.getElementById("root"));
const callbacks = new Map(), subscriptions = new Map();
let callbackId = 0, finishA;
window.feedClosed = () => subscriptions.size === 0 && callbacks.size === 0;
const events = {};
window.bStates = [];
const calls = window.calls = [];
const image = Uint8Array.from(atob("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jB5sAAAAASUVORK5CYII="), c => c.charCodeAt(0));
window.__TAURI_INTERNALS__ = {
  transformCallback(callback) {
    callbacks.set(++callbackId, callback);
    return callbackId;
  },
  unregisterCallback(id) { callbacks.delete(id); },
  invoke: async (command, args) => {
    calls.push({command, args});
    if (command === "load_voice_chat_settings") return {};
    if (command === "plugin:fs|read_file") return image;
    if (command === "subscribe_agent_session_feed") {
      const { agentId:id, subscriptionId, channel } = args;
      const receive = callbacks.get(channel.id);
      let index = 0;
      const emit = (kind, data) => receive({index:index++, message:{
        agentId:id, observedAt:Date.now(), kind, data:data && {agentId:id, ...data},
      }});
      subscriptions.set(subscriptionId, {id, finish:() => receive({index, end:true})});
      emit("scanning", null);
      events[id] = data => emit("events", data);
      if (id === "C") {
        events[id]({streamId:id, cursor:1, events:[
          {cursor:1,session:{id:"live-C",name:"C task",state:"working",statusUpdatedAt:Date.now()}},
        ]});
        window.releaseSnapshot = () => emit("snapshot", {sessions:[]});
      } else {
        setTimeout(() => emit("snapshot", {sessions:[
          {id, name:id, state:"working", statusUpdatedAt:Date.now()},
        ]}), 100);
      }
      return;
    }
    if (command === "unsubscribe_agent_session_feed") {
      const {id, finish} = subscriptions.get(args.subscriptionId);
      subscriptions.delete(args.subscriptionId);
      // Simulate an in-flight delivery to the old A channel before its end frame.
      if (id === "A") finishA = finish;
      else finish();
      return;
    }
    throw Error("Unexpected IPC: " + command);
  },
};

function Feed({id}) {
  const feed = useAgentSessionFeed({agentId:id,displayEnabled:true,clearedAt:0});
  useLayoutEffect(() => {
    if (id === "B" && feed.loaded && !window.firstB) window.firstB = performance.now();
    const card = feed.sessions.find(s => s.id === "B");
    if (card && window.bStates.at(-1)?.state !== card.state) {
      window.bStates.push({state:card.state, time:performance.now()});
    }
  }, [id, feed]);
  return <output>{feed.routingSessions.map(s => s.id).join(",")}</output>;
}
window.showFeed = id => {
  window.started = performance.now();
  root.render(<Feed id={id}/>);
};
window.releaseEvents = id => {
  const now = Date.now();
  window.burstStart = performance.now();
  events[id]({streamId:id, cursor:100, events:[
    ...Array.from({length:97}, (_, i) => ({session:{id:"other-"+i,state:"thinking",statusUpdatedAt:now}})),
    {session:{id,state:"done",statusUpdatedAt:now}},
    {session:{id,state:"working",statusUpdatedAt:now+1}},
    {session:{id:id+"-late",name:"late",state:"working",statusUpdatedAt:now+2}},
  ].map((event, i) => ({...event, cursor:i+1}))});
  if (id === "A") finishA();
};

window.showGallery = async () => {
  markOnboardingSeen("appearance-gallery");
  await saveGenerationSession({id:"archived", appearanceName:"历史试片", actions:{welcome:{videoBytes:image}}});
  await beginGenerationSession({id:"saved", appearanceName:"已存试片", actions:{welcome:{videoBytes:image}}});
  const get = IDBObjectStore.prototype.get;
  IDBObjectStore.prototype.get = function(key) {
    const request = get.call(this, key);
    if (this.name === "jobs" && key === "current") {
      this.transaction.abort();
      IDBObjectStore.prototype.get = get;
    }
    return request;
  };
  // Fail the startup recovery read deterministically, not the gallery's separate history scan.
  await initializeGenerationRecovery();
  root.render(<ToastProvider><AppearanceGallery /></ToastProvider>);
};

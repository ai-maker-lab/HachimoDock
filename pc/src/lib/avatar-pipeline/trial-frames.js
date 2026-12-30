import { prepareActionFrameImage } from "./action-start-frame.js";
import { shouldRetryImagePost } from "./image-recovery.js";

// The wizard authorizes up to two original images, never reviews, redraws or
// videos. Start one at a time and stop admitting work as soon as the trial
// leaves the running state. An accepted request still needs its receipt.
export function createTrialFrames({ entries, session, reference, cloudBackground, commit, signal, onStatus, canStart, onThrottle }) {
  const pending = new Map();
  let closed = false;
  const allowed = () => !closed && !signal?.aborted && canStart();

  async function prepare(family) {
    const owner = session.actions[family] = {};
    onStatus(family, "preparing_frame");
    try {
      const ready = await prepareActionFrameImage({
        owner, family, reference, cloudBackground: { ...cloudBackground, retryRejected: false },
        signal, commit, canStart: allowed,
      });
      onStatus(family, ready ? "frame_ready" : "pending");
      return null;
    } catch (error) {
      // Surface the original failure in this family's normal worker. Retain
      // ambiguous submission intents even if the trial fails or is cancelled.
      closed = true;
      if (!owner.startFrameResult && shouldRetryImagePost(error)) {
        // This specific provider rejection proves the request was not
        // accepted. Defer any further attempt to the post-approval worker.
        onThrottle(error);
        delete owner.startFrameIntent;
        try {
          await commit({});
          onStatus(family, "pending");
          return null;
        } catch (writeError) {
          error = writeError;
        }
      }
      onStatus(family, "failed");
      return error;
    }
  }

  function start(index = 1) {
    if (!allowed() || index > 2 || index >= entries.length) return;
    const { family } = entries[index];
    if (session.actions[family] || pending.has(family)) return;
    const task = prepare(family);
    pending.set(family, task);
    task.then(() => start(index + 1));
  }

  return {
    observe(stage, detail) {
      if (stage === "polling" && detail?.providerState === "running" && !detail.pressure) start();
      else if (pending.size || stage === "downloading" || detail?.pressure) closed = true;
    },
    stop() { closed = true; },
    has: family => pending.has(family),
    async join(family) {
      const error = await pending.get(family);
      if (error) throw error;
    },
    drain: () => Promise.all(pending.values()),
  };
}

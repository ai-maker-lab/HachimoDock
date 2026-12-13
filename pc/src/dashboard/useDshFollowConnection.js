import { useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { createDshConnectionController } from '../lib/dsh-connection.js';

// App owns the installer. The diagnostics action joins that same operation.
const owner = createDshConnectionController(invoke);
export const retryDshConnection = () => owner.retry();

export function useDshFollowConnection(agentId) {
  useEffect(() => {
    void owner.select(agentId);
    return () => owner.retire();
  }, [agentId]);
}

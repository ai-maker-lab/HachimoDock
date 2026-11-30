import { useEffect, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { createDshConnectionController } from '../lib/dsh-connection.js';

export function useDshFollowConnection(agentId) {
  const controller = useRef(null);
  if (!controller.current) controller.current = createDshConnectionController(invoke);
  useEffect(() => {
    const owner = controller.current;
    void owner.select(agentId);
    return () => owner.retire();
  }, [agentId]);
}

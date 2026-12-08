/**
 * [Input] Optional `size` (px) like the lucide icons used in the Agent matrix.
 * [Output] The MiCO mark: a warm-to-blue blurred disc with a white infinity loop, drawn after the MiCO Desktop app icon.
 * [Pos] component node in pc/src/dashboard, used by ChannelMatrixCard for the `mico` channel.
 * [Sync] If this file changes, update `pc/src/dashboard/.folder.md`.
 */

import React, { useId } from "react";

export default function MicoIcon({ size = 16, ...props }) {
  const id = useId().replace(/:/g, "");
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true" focusable="false" {...props}>
      <defs>
        <radialGradient id={`${id}-warm`} cx="0.3" cy="0.3" r="0.75">
          <stop offset="0" stopColor="#FF7A45" />
          <stop offset="0.55" stopColor="#F2457E" />
          <stop offset="1" stopColor="#F2457E" stopOpacity="0" />
        </radialGradient>
        <radialGradient id={`${id}-cool`} cx="0.75" cy="0.75" r="0.7">
          <stop offset="0" stopColor="#3F5BF2" />
          <stop offset="0.6" stopColor="#7B4FE0" />
          <stop offset="1" stopColor="#7B4FE0" stopOpacity="0" />
        </radialGradient>
      </defs>
      <circle cx="12" cy="12" r="11" fill={`url(#${id}-cool)`} />
      <circle cx="12" cy="12" r="11" fill={`url(#${id}-warm)`} />
      <path
        d="M12 12c-1.6-2.2-2.9-3.3-4.4-3.3a3.3 3.3 0 0 0 0 6.6c1.5 0 2.8-1.1 4.4-3.3s2.9-3.3 4.4-3.3a3.3 3.3 0 0 1 0 6.6c-1.5 0-2.8-1.1-4.4-3.3z"
        fill="none"
        stroke="#FFFFFF"
        strokeWidth="2.2"
        strokeLinecap="round"
      />
    </svg>
  );
}

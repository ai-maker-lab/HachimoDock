

import React from "react";

export default function DisclosurePanel({ summary, children, className = "", ...props }) {
  const classes = className ? `disclosure-panel ${className}` : "disclosure-panel";
  return (
    <details className={classes} {...props}>
      <summary>{summary}</summary>
      <div className="disclosure-panel__body">{children}</div>
    </details>
  );
}

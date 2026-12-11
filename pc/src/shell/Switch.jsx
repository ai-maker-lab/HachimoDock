

import React from "react";

export default function Switch({
  checked = false,
  disabled = false,
  label,
  ariaLabel,
  className = "",
  onChange,
  onCheckedChange,
  ...inputProps
}) {
  return (
    <label className={["switch", disabled ? "is-disabled" : "", className].filter(Boolean).join(" ")}>
      <input
        {...inputProps}
        type="checkbox"
        role="switch"
        checked={Boolean(checked)}
        disabled={disabled}
        aria-label={ariaLabel || (typeof label === "string" ? label : undefined)}
        onChange={(event) => {
          onChange?.(event);
          onCheckedChange?.(event.target.checked);
        }}
      />
      <span className="switch__track" aria-hidden="true">
        <span className="switch__thumb" />
      </span>
      {label && <span className="switch__label">{label}</span>}
    </label>
  );
}

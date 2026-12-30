import React, { useId } from "react";
import Button from "../shell/Button.jsx";
import { useDialogFocus } from "./use-dialog-focus.js";

export default function WorkflowConfirm({
  title, description, confirmLabel = "确认", cancelLabel = "继续编辑",
  busy = false, busyLabel = "处理中…", error = "", onCancel, onConfirm, extraAction,
}) {
  const ref = useDialogFocus(onCancel, busy);
  const titleId = useId();
  const descriptionId = useId();
  return (
    <div className="modal-backdrop component-workflow-confirm">
      <section ref={ref} tabIndex={-1} className="modal-card" role="alertdialog"
        aria-modal="true" aria-labelledby={titleId} aria-describedby={descriptionId}>
        <div className="modal-header">
          <h3 id={titleId} className="modal-title">{title}</h3>
        </div>
        <div className="modal-body">
          <p id={descriptionId}>{description}</p>
          {error && <p className="community-error" role="alert">{error}</p>}
        </div>
        <div className="modal-footer">
          <Button disabled={busy} onClick={onCancel}>{cancelLabel}</Button>
          <Button variant={extraAction ? "secondary" : "primary"} disabled={busy}
            aria-busy={busy || undefined} onClick={onConfirm}>
            {busy ? busyLabel : confirmLabel}
          </Button>
          {extraAction && <Button variant="primary" disabled={busy} onClick={extraAction.onClick}>
            {extraAction.label}
          </Button>}
        </div>
      </section>
    </div>
  );
}

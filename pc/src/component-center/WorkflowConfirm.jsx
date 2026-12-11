import React from 'react';
import {useDialogFocus} from './use-dialog-focus.js';
export default function WorkflowConfirm({title,description,confirmLabel='确认',cancelLabel='继续编辑',busy=false,busyLabel='处理中…',error='',onCancel,onConfirm,extraAction}){
  const ref=useDialogFocus(onCancel,busy);
  return <div className="modal-backdrop component-workflow-confirm"><section ref={ref} tabIndex={-1} className="modal-card" role="alertdialog" aria-modal="true" aria-label={title}>
    <div className="modal-header"><h3>{title}</h3></div>
    <div className="modal-body"><p>{description}</p>{error&&<p className="community-error" role="alert">{error}</p>}</div>
    <div className="modal-footer"><button type="button" className="btn-secondary" disabled={busy} onClick={onCancel}>{cancelLabel}</button><button type="button" className={extraAction?"btn-secondary":"btn-primary"} disabled={busy} onClick={onConfirm}>{busy?busyLabel:confirmLabel}</button>{extraAction&&<button type="button" className="btn-primary" disabled={busy} onClick={extraAction.onClick}>{extraAction.label}</button>}</div>
  </section></div>;
}

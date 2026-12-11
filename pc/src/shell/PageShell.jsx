

import React from "react";
import { HelpCircle } from "lucide-react";

export default function PageShell({ title, subtitle, actions, help, children }) {
  return (
    <div className="page-shell">
      <header className="page-shell__header">
        <div className="page-shell__title-block">
          <h1 className="page-shell__title">{title}</h1>
          {subtitle && <p className="page-shell__subtitle">{subtitle}</p>}
        </div>
        <div className="page-shell__trailing">
          {actions && <div className="page-shell__actions">{actions}</div>}
          {help && (
            <button
              type="button"
              className="icon-btn page-shell__help"
              onClick={help}
              aria-label="查看页面使用指南"
              title="查看页面使用指南"
            >
              <HelpCircle size={16} />
            </button>
          )}
        </div>
      </header>
      <div className="page-shell__body">{children}</div>
    </div>
  );
}

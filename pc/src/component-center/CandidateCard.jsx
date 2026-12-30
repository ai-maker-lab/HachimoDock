/**
 * [Input] component, explicit kind, local/installed/enabled state, and select/sync/delete actions.
 * [Output] Compact card used in the component library grid: adaptive complete device-screen mini preview,
 *          source + game/tool metadata, full goal blurb plus mapping-aware game instructions,
 *          one repeatable sync/update action plus one consolidated delete entry.
 * [Pos] component node in pc/src/component-center
 * [Sync] If this file changes, update `pc/src/component-center/.folder.md`.
 */

import React, { useId } from "react";
import { ArrowUpCircle, Download, PackageCheck, ShieldAlert, Trash2 } from "lucide-react";
import Button from "../shell/Button";
import { buildComponentPlayGuide } from "./binding-labels";
import ComponentCover from "./ComponentCover.jsx";
import { componentFeatures, requiresDetailPermission } from "./component-features.js";

import { resolveComponentKind } from "./catalog-state.js";
export { resolveComponentKind };

export function componentKindLabel(kind) {
  return kind === "game" ? "小游戏" : "工具组件";
}

export default function CandidateCard({
  component,
  kind,
  isLocal,
  isInstalled,
  isEnabled,
  deviceState,
  featureTarget,
  unavailableReason = "",
  onClick,
  onDeviceAction,
  onUpgrade,
  upgrading,
  onDelete,
}) {
  const resolvedKind = resolveComponentKind(kind, component.gameType);
  const playGuide = resolvedKind === "game"
    ? buildComponentPlayGuide(component.defaultBindings)
    : "";
  const sourceKind = component.isDeviceOnly ? "device" : isLocal ? "custom" : "builtin";
  const sourceLabel = component.isDeviceOnly ? "仅设备" : isLocal ? "本机" : "内置";
  const features = componentFeatures(component,featureTarget);
  const permissionHintId = useId();
  const needsPermission = requiresDetailPermission(component);
  const showDeviceState = !unavailableReason && deviceState;
  const cardClass = [
    "candidate-card",
    `candidate-card--${component.isDeviceOnly ? "device" : isLocal ? "local" : "builtin"}`,
    isInstalled ? "candidate-card--installed" : "",
    isEnabled ? "candidate-card--enabled" : "",
  ].filter(Boolean).join(" ");

  return (
    <article className={cardClass} aria-current={isEnabled ? "true" : undefined}>
      <button data-card-surface="" className="candidate-card__select" onClick={onClick} type="button" aria-label={`查看 ${component.name} 详情`} aria-describedby={needsPermission ? permissionHintId : undefined}>
        <div className="candidate-card__preview">
          <ComponentCover component={component} className="candidate-card__screen" />
          {onUpgrade && <span className="candidate-card__upgrade-badge">
            <ArrowUpCircle size={13} aria-hidden="true" />可升级
          </span>}
        </div>
        <div className="candidate-card__body">
          <header className="candidate-card__head">
            <strong className="candidate-card__name">{component.name}</strong>
            <div className="candidate-card__tags">
              <span className={`candidate-card__badge candidate-card__badge--kind-${resolvedKind}`}>
                {componentKindLabel(resolvedKind)}
              </span>
              <span className="candidate-card__badge">{features.summary}</span>
              <span className={`candidate-card__badge candidate-card__badge--${sourceKind}`}>
                {sourceLabel}
              </span>
            </div>
          </header>
          {component.goal && <p className="candidate-card__goal" title={component.goal}>{component.goal}</p>}
          {component.author && <p className="candidate-card__play-guide">by {component.author}</p>}
          {unavailableReason && <p className="candidate-card__play-guide" role="status">{unavailableReason}</p>}
          {(showDeviceState || needsPermission) && <div className="candidate-card__metadata">
            {showDeviceState && <p className="candidate-card__play-guide" role="status">{deviceState.label}{isEnabled?' · 正在使用':''}{!component.isDeviceOnly&&` · 本机 ${component.version||'版本未知'}`}</p>}
            {needsPermission && <span className="candidate-card__badge candidate-card__badge--permission" id={permissionHintId}>
              <ShieldAlert size="1em" aria-hidden="true" />使用前需在详情页内开启权限
            </span>}
          </div>}
          {component.sourceAlternatives?.length>1&&<p className="candidate-card__play-guide">存在本地与内置两个来源，可在详情选择；不会删除本地创作。</p>}
          {playGuide && <p className="candidate-card__play-guide" title={playGuide}>点击查看玩法与按键</p>}
        </div>
      </button>
      <footer className="candidate-card__actions">
        {onUpgrade && (
          <Button variant="primary" size="small" className="candidate-card__upgrade"
            disabled={upgrading} aria-label={"升级 " + component.name} onClick={onUpgrade}>
            <ArrowUpCircle size={14} aria-hidden="true" />升级
          </Button>
        )}
        {onDeviceAction && !unavailableReason && (
          <Button
            variant={isInstalled || onUpgrade ? "secondary" : "primary"}
            size="small"
            className="candidate-card__install"
            aria-label={
              component.isDeviceOnly ? `查看 ${component.name} 设备组件` : deviceState ? `${component.name} · ${deviceState.action}` : isInstalled
                ? `${component.name} 已同步到设备，点击同步更新`
                : `同步 ${component.name} 到设备`
            }
            onClick={(event) => {
              event.stopPropagation();
              onDeviceAction();
            }}
          >
            {isInstalled ? <PackageCheck size={14} /> : <Download size={14} />}
            {component.isDeviceOnly ? "查看设备组件" : deviceState?.action || (isInstalled ? "配置与同步" : "同步到设备")}
          </Button>
        )}
        {onDelete && (
          <Button
            variant="danger"
            size="small"
            className="candidate-card__delete"
            aria-label={`删除 ${component.name}`}
            title="删除"
            onClick={(event) => {
              event.stopPropagation();
              onDelete();
            }}
          >
            <Trash2 size={14} />
          </Button>
        )}
      </footer>
    </article>
  );
}

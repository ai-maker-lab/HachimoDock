/** Read-only checks and explicit deletion intent; never issues a mutation. */
export async function syncAudioPreflight(request, boardDeviceId) {
  const reply=await request('usb_get_diagnostics',{expectedBoardDeviceId:boardDeviceId,componentSync:true});
  const audio=reply?.syncAudio;
  if(!audio||typeof audio.blocked!=='boolean')throw new Error('无法确认设备音频状态，尚未开始同步；请稍后重新检查。');
  return audio;
}
export function canRepairThumbnail(component, inventory, scope, target, usb, wifi) {
  if (!component?.libraryPath || !component.coverDataUrl || component.isDeviceOnly ||
      !target || inventory?.freshness !== "live" || inventory.scope !== scope) return false;
  const installed = inventory.items?.find(item => item.id === component.id);
  if (!installed || (installed.version && component.version !== installed.version)) return false;
  if (target.transport === "wifi") return wifi?.centerThumb === true;
  return target.transport === "usb" && usb?.capabilities?.widgetCenterThumb === "p4t-64x48-v1" &&
    usb.capabilities.widgetTransfer === "p4-widget-files-v2";
}

export function deviceDeletePolicy({clearSave=false,transport,capabilities={}}) {
  if(!clearSave&&transport!=='wifi'&&(transport!=='usb'||capabilities.widgetDeletePreserveSave!==true))
    throw new Error('当前设备或连接不支持保留存档卸载；未删除。请升级固件，或明确勾选清除设备存档。');
  return {preserveSave:!clearSave,clearDeviceSaveConfirmed:clearSave};
}
export function componentCommitOutcomeUnknown(error) {
  const raw = String(error);
  if (/catalog outcome unknown|catalog readback failed; completion unknown|thumbnail catalog commit unconfirmed|durable catalog media publication failed/i.test(raw)) return true;
  return /SSH 安装结果未确认|无线安装提交结果未确认|安装结果未确认。请查看设备组件列表|无线安装任务未完成，请查看设备组件列表|acknowledg.*timed out|commit.*(?:timeout|timed out)|回执.*超时|组件提交(?:结果尚未确认|回执格式未确认)|未收到板端组件 OTA 确认:.*phase=commit\b/i.test(raw);
}

// These failures occur while staging files, before publishing the new catalog.
const componentFileSteps = {
  widget: '写入组件配置',
  buttons: '写入按键配置',
  thumbnail: '保存组件封面',
  title: '保存组件标题',
  sprites: '保存图像资源',
  media: '保存媒体资源',
  readback: '读回并校验组件文件',
};

export function componentTransferError(error) {
  const raw = String(error);
  if (componentCommitOutcomeUnknown(raw)) return '设备尚未确认安装结果。请先刷新设备组件清单，核对组件版本，确认前请勿重复安装。';
  if (/component commit failed: catalog allocation\/validation$/i.test(raw)) {
    return '设备写入或校验组件文件失败，本次未更新组件清单。请等设备空闲后，在原设备上重新同步。';
  }
  if (/component commit failed: storage full$/i.test(raw)) {
    return '设备存储空间不足，本次未更新组件清单。请先腾出空间再同步。';
  }
  const step = /component commit failed: ([a-z]+) failed$/i.exec(raw)?.[1].toLowerCase();
  if (Object.hasOwn(componentFileSteps, step)) {
    return `设备${componentFileSteps[step]}失败，本次未更新组件清单。请等设备空闲后重新同步，如仍失败请检查组件包。`;
  }
  if (/audio or component storage is busy|audio started; catalog commit deferred/i.test(raw)) {
    return '设备拒绝提交安装，可能是音频占用或组件存储忙。请等待当前操作结束；如正在播放或录音，请先停止，再重新同步。';
  }
  if (/device audio is busy; catalog not committed/i.test(raw)) {
    return '设备正在播放或使用语音，本次未完成安装。请停止播放或结束语音后再同步。';
  }
  if (/storage is busy or recovery blocked/i.test(raw)) {
    return '设备暂时无法写入组件。请先刷新设备组件清单，查看是否有存储异常。';
  }
  if (/component storage is busy; commit has not started/i.test(raw)) {
    return '设备正在处理其他存储操作，本次尚未开始安装。请稍等后重试。';
  }
  if (/component storage interrupted; catalog not committed|physical verification lost storage ownership|component commit failed: storage interrupted$/i.test(raw)) {
    return '组件提交因存储操作中断，安装未完成。请等待当前操作结束后再同步。';
  }
  if (/storage.*busy/i.test(raw)) return '设备正在处理组件存储。请等待当前操作结束并检查设备清单，再决定是否重新同步。';
  return raw;
}

/** Only a new observation on the original connection can confirm a version change. */
export async function verifyDeviceInstall(check, currentScope, readInventory) {
  if (currentScope() !== check.scope) throw Error("设备或连接已变化，请在原设备上核对。");
  const inventory = await readInventory();
  if (currentScope() !== check.scope || inventory?.scope !== check.scope || inventory.freshness !== "live")
    throw Error("尚未取得原设备的最新组件清单，请重新核对。");
  const installed = inventory.items.find(item => item.id === check.id);
  if (!check.version || !installed?.version || installed.version !== check.version ||
      ["resources-incomplete", "invalid", "id-mismatch"].includes(installed.manifestState))
    throw Error("最新清单尚未确认目标版本，请检查设备组件列表。");
  if (check.previousVersion === check.version)
    throw Error("设备已列出该版本；同版本重装的结果无法通过版本号确认。");
  return installed;
}

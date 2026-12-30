; [Input] Tauri NSIS lifecycle and cross-built NSIS file transactions.
; [Output] Retry only a blocked preflight. Neither path terminates a process.
; [Pos] Shared Windows runtime status codes from stop-owned-runtimes.ps1.

!include "LogicLib.nsh"
!ifndef PET_MANAGER_INSTALLER_HOOK_DIR
  !define PET_MANAGER_INSTALLER_HOOK_DIR "${__FILEDIR__}"
!endif

LangString HachiAppOpen 2052 "HachimiDock 仍在运行，关闭窗口后托盘中的程序可能仍在工作。请先完成当前任务，点击任务栏右下角的托盘图标，选择「退出 HachimiDock」，再点击「重试」。"
LangString HachiAppOpen 1033 "HachimiDock is still running. Closing a window can leave the tray app running. Finish any active tasks, choose Quit from its system tray menu, then click Retry."
LangString HachiRuntimeOpen 2052 "Hachimodock 的后台运行时仍在使用中。请稍后点击「重试」。如果主程序已退出，请先保存工作并关闭使用 Hachimodock 联动的工具。"
LangString HachiRuntimeOpen 1033 "The Hachimodock background runtime is still in use. Wait a moment and click Retry. If the app is closed, save your work and close tools using its integrations."
LangString HachiFileBusy 2052 "无法写入 Hachimodock 的程序文件。请关闭占用文件的程序，确认目录可写后点击「重试」。"
LangString HachiFileBusy 1033 "A Hachimodock file is locked or not writable. Close any program using it, check folder permissions, and click Retry."
LangString HachiCheckFailed 2052 "无法检查 Hachimodock 的运行状态。请确认 Windows 的 PowerShell 和 WMI 服务可用，然后点击「重试」。"
LangString HachiCheckFailed 1033 "Could not check Hachimodock processes. Check that Windows PowerShell and WMI are available, then click Retry."

!macro HACHI_RUNTIME_RESULT STATUS RETRY_LABEL
  ${If} ${STATUS} != "0"
    ${If} ${STATUS} == "10"
      StrCpy $R9 "$(HachiAppOpen)"
    ${ElseIf} ${STATUS} == "11"
      StrCpy $R9 "$(HachiRuntimeOpen)"
    ${ElseIf} ${STATUS} == "12"
      StrCpy $R9 "$(HachiFileBusy)"
    ${Else}
      StrCpy $R9 "$(HachiCheckFailed)"
    ${EndIf}
    MessageBox MB_ICONEXCLAMATION|MB_RETRYCANCEL "$R9" /SD IDCANCEL IDRETRY ${RETRY_LABEL}
    SetErrorLevel 1
    Abort
  ${EndIf}
!macroend

!macro HACHI_STAGE_RUNTIME_CHECK
  InitPluginsDir
  File "/oname=$PLUGINSDIR\pet-manager-stop-owned-runtimes.ps1" "${PET_MANAGER_INSTALLER_HOOK_DIR}/stop-owned-runtimes.ps1"
!macroend

; The native Tauri installer replaces the runtime on every install.
!macro PET_MANAGER_STOP_OWNED_RUNTIMES MODE
  !insertmacro HACHI_STAGE_RUNTIME_CHECK
  Push $0
  Push $R9
  hachi_check_again:
  nsExec::Exec /TIMEOUT=30000 '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\pet-manager-stop-owned-runtimes.ps1" -InstallDir "$INSTDIR" ${MODE}'
  Pop $0
  !insertmacro HACHI_RUNTIME_RESULT $0 hachi_check_again
  Pop $R9
  Pop $0
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro PET_MANAGER_STOP_OWNED_RUNTIMES "-Installing"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro PET_MANAGER_STOP_OWNED_RUNTIMES ""
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  InitPluginsDir
  File /oname=$PLUGINSDIR\pet-manager-remove-login.ps1 "${PET_MANAGER_INSTALLER_HOOK_DIR}\remove-login.ps1"
  nsExec::ExecToStack '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\pet-manager-remove-login.ps1" -InstallDir "$INSTDIR"'
  Pop $0
  Pop $1
  ${If} $0 != 0
    DetailPrint "Could not remove the Hachimodock login item."
  ${EndIf}
!macroend

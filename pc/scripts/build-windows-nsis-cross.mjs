/**
 * [Input] A cargo-xwin-built Hachimodock x64 executable and prepared firmware, Node, audited LGPL FFmpeg, notice/source, bridge, and WebView resource sources.
 * [Output] A current-user NSIS installer (explicit DEVELOPMENT filename when requested) with the exact desktop component catalog, validated Windows P4 firmware, install-relative Node and LGPL FFmpeg resources, complete corresponding source/notices, and embedded WebView2 bootstrapper.
 * [Pos] Reproducible macOS-to-Windows installer bundler used after `build:win:portable`.
 * [Sync] If this file changes, update `scripts/.folder.md` and `docs/runtime-dependencies.md`.
 */

import {
  constants,
  copyFileSync as copyFile,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { createHash } from "node:crypto";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { validateBundledP4Firmware } from "./desktop-firmware-batch.mjs";
import { checkDesktopComponents, desktopComponentIds } from "./desktop-component-catalog.mjs";
import { verifyVoiceRuntime, verifyVoiceBundle } from "./voice-runtime-resources.mjs";
import { copyDependencyLicenses, copyNodeRuntimeLicense, dependencyLicenseResources } from "./dependency-license-resources.mjs";
import {desktopBuildPaths,windowsExeIdentity,verifyBuildReceipt,readBuildReceipt,receiptArgument} from './desktop-build-artifact.mjs';

const copyFileSync = (source, destination) => copyFile(source, destination, constants.COPYFILE_FICLONE);

const scriptDir = dirname(fileURLToPath(import.meta.url));
const repositoryRoot = resolve(scriptDir, "../..");
const refRoot = join(repositoryRoot, "pc");
const tauriRoot = join(refRoot, "src-tauri");
const releaseRoot=desktopBuildPaths({repositoryRoot,target:'windows'}).releaseRoot;
const bundleRoot = join(releaseRoot, "bundle", "nsis");
const stageRoot = join(releaseRoot, "bundle", "nsis-cross-stage");
// Historical non-P4 service is opt-in; native P4 ASR has no Node-service dependency.
const includeLegacyVoice=Boolean(process.env.PET_MANAGER_VOICE_SERVICE_SOURCE);
if(includeLegacyVoice)verifyVoiceRuntime(join(tauriRoot,"generated-runtime","voice-service"),{target:"windows",arch:"x64"});
const stopOwnedRuntimesScript = join(
  tauriRoot,
  "installer",
  "windows",
  "stop-owned-runtimes.ps1",
);
const version = JSON.parse(readFileSync(join(refRoot, "package.json"), "utf8")).version;
const appExeSource = resolve(
  process.env.PET_MANAGER_WINDOWS_EXE
    || join(releaseRoot, "pet-manager-tauri.exe"),
);
const appIdentity=windowsExeIdentity(appExeSource,version);
const receiptPath=receiptArgument(process.argv.slice(2));
if(receiptPath)verifyBuildReceipt(appIdentity,readBuildReceipt(receiptPath));
const appExeName = "Hachimodock.exe";
const appIcon = join(tauriRoot, "icons", "icon.ico");
// Explorer can retain an icon keyed by the unchanged executable path on upgrade.
const iconRevision = createHash("sha256").update(readFileSync(appIcon)).digest("hex").slice(0, 16);
const shortcutIconName = `Hachimodock-${iconRevision}.ico`;
const flavor = process.env.PET_MANAGER_WINDOWS_INSTALLER_FLAVOR || "";
if (flavor && flavor !== "DEVELOPMENT") throw new Error("Unsupported Windows installer flavor");
const installerName = `Hachimodock_${version}${flavor ? `_${flavor}` : ""}_x64-setup.exe`;
const installerPath = join(bundleRoot, installerName);
const webviewBootstrapperUrl =
  "https://go.microsoft.com/fwlink/p/?LinkId=2124703";

function assertPeExecutable(path, label) {
  if (!existsSync(path)) throw new Error(`${label} 不存在：${path}`);
  const bytes = readFileSync(path);
  if (bytes.length < 2 || bytes[0] !== 0x4d || bytes[1] !== 0x5a) {
    throw new Error(`${label} 不是 Windows PE 可执行文件：${path}`);
  }
}

function assertExactFileCopy(source, destination, label) {
  if (!existsSync(source)) throw new Error(`${label} 源文件不存在：${source}`);
  if (!existsSync(destination)) throw new Error(`${label} 未写入安装目录：${destination}`);
  const sourceBytes = readFileSync(source);
  const destinationBytes = readFileSync(destination);
  if (!sourceBytes.equals(destinationBytes)) {
    throw new Error(`${label} 安装副本与已验证源文件不一致`);
  }
}

function copyTree(source, destination) {
  if (!existsSync(source)) throw new Error(`安装资源不存在：${source}`);
  mkdirSync(dirname(destination), { recursive: true });
  cpSync(source, destination, {
    recursive: true,
    dereference: true,
    force: true,
    mode: constants.COPYFILE_FICLONE,
  });
}

// Use the product resource map, not a second hand-maintained DSH file list.
// Copy only explicitly mapped files: integration tests/user state stay outside.
function stageDshBridgeResources(configPath, resourceRoot, outputRoot) {
  const resources = JSON.parse(readFileSync(configPath, "utf8")).bundle?.resources;
  if (!resources || Array.isArray(resources) || typeof resources !== "object") {
    throw new Error("DSH bridge requires an explicit Tauri resource map");
  }
  const entries = Object.entries(resources)
    .filter(([, destination]) => typeof destination === "string" && destination.startsWith("dsh-bridge/"));
  if (!entries.length) throw new Error("Tauri resource map contains no DSH bridge resources");
  const destinations = new Set();
  const files = entries.map(([source, destination]) => {
    if (destination.includes("\\") || destination.includes(":")
        || destination.split("/").some(part => !part || part === "." || part === "..")
        || destinations.has(destination.toLowerCase())) {
      throw new Error("Invalid or duplicate DSH bridge destination");
    }
    destinations.add(destination.toLowerCase());
    const input = resolve(resourceRoot, source);
    if (!existsSync(input) || !statSync(input).isFile()) {
      throw new Error(`DSH bridge mapped source is not a file: ${source}`);
    }
    return { source: input, destination: join(outputRoot, destination), label: destination };
  });
  // Preflight every input before writing any of this resource group.
  for (const file of files) {
    mkdirSync(dirname(file.destination), { recursive: true });
    copyFileSync(file.source, file.destination);
    assertExactFileCopy(file.source, file.destination, file.label);
  }
  return files.map(file => file.destination);
}

async function acquireWebviewBootstrapper(tempRoot) {
  const configured = process.env.PET_MANAGER_WEBVIEW2_BOOTSTRAPPER;
  const destination = join(tempRoot, "MicrosoftEdgeWebview2Setup.exe");
  if (configured) {
    copyFileSync(resolve(configured), destination);
  } else {
    const response = await fetch(webviewBootstrapperUrl, { redirect: "follow" });
    if (!response.ok) {
      throw new Error(
        `WebView2 bootstrapper 下载失败：HTTP ${response.status}`,
      );
    }
    writeFileSync(destination, Buffer.from(await response.arrayBuffer()));
  }
  assertPeExecutable(destination, "WebView2 bootstrapper");
  return destination;
}

function directorySize(path) {
  const result = spawnSync("du", ["-sk", path], { encoding: "utf8" });
  if (result.status !== 0) return 0;
  return Number.parseInt(result.stdout.trim().split(/\s+/)[0], 10) || 0;
}


// Bind the private extraction to the build, including the shortcut icon.
// The uninstaller is generated separately by WriteUninstaller at install time.
function payloadDigest() {
  const files = new Map([[shortcutIconName, appIcon]]);
  for (const path of readdirSync(stageRoot, { recursive: true })) {
    const file = join(stageRoot, path);
    if (statSync(file).isFile()) files.set(path.replaceAll("\\", "/"), file);
  }
  const lines = [...files.keys()].sort().map(name => {
    const hash = createHash("sha256").update(readFileSync(files.get(name))).digest("hex");
    return hash.toUpperCase() + "  " + name;
  });
  return createHash("sha256").update(lines.join("\n")).digest("hex");
}

function nsiPath(path) {
  return path.replaceAll("\\", "/").replaceAll("$", "$$").replaceAll('"', '$\\"');
}

assertPeExecutable(appExeSource, "Hachimodock Windows 主程序");
const windowsNode = join(tauriRoot, "generated-runtime", "node.exe");
assertPeExecutable(windowsNode, "Windows Node runtime");
const windowsFfmpeg = join(tauriRoot, "generated-runtime", "ffmpeg.exe");
assertPeExecutable(windowsFfmpeg, "Windows LGPL FFmpeg runtime");
const bundledFirmwareSource = join(
  tauriRoot,
  "firmware",
  "esp32-p4",
  "firmware.bin",
);
const bundledFirmwareDestination = join(
  stageRoot,
  "firmware",
  "esp32-p4",
  "firmware.bin",
);

rmSync(stageRoot, { recursive: true, force: true });
mkdirSync(stageRoot, { recursive: true });
copyFileSync(appExeSource, join(stageRoot, appExeName));
verifyBuildReceipt(windowsExeIdentity(join(stageRoot,appExeName),version),appIdentity,{relocated:true});
mkdirSync(dirname(bundledFirmwareDestination), { recursive: true });
copyFileSync(bundledFirmwareSource, bundledFirmwareDestination);
assertExactFileCopy(
  bundledFirmwareSource,
  bundledFirmwareDestination,
  "Windows 内置 P4 固件",
);
for (const name of ["firmware-v3.bin", "firmware-pico-v1.bin", "firmware-pico-v3.bin"]) {
  const source = join(dirname(bundledFirmwareSource), name);
  const destination = join(dirname(bundledFirmwareDestination), name);
  copyFileSync(source, destination);
  assertExactFileCopy(source, destination, `Windows 内置固件 ${name}`);
}
validateBundledP4Firmware(repositoryRoot, dirname(bundledFirmwareDestination), {
  manifest: process.env.PET_MANAGER_OTA_MANIFEST, development: flavor === "DEVELOPMENT",
});
copyTree(join(refRoot, "dist", "terrier-clips"), join(stageRoot, "terrier-clips"));
copyTree(
  join(refRoot, "builtin-clawpkgs"),
  join(stageRoot, "builtin-clawpkgs"),
);
checkDesktopComponents(join(stageRoot, "builtin-clawpkgs"), desktopComponentIds(repositoryRoot));
copyTree(
  join(tauriRoot, "bridge", "package.json"),
  join(stageRoot, "bridge", "package.json"),
);
copyTree(
  join(tauriRoot, "bridge", "packages", "clawd-backend-service", "package.json"),
  join(stageRoot, "bridge", "packages", "clawd-backend-service", "package.json"),
);
copyTree(
  join(tauriRoot, "bridge", "packages", "clawd-backend-service", "src"),
  join(stageRoot, "bridge", "packages", "clawd-backend-service", "src"),
);
copyTree(
  join(
    tauriRoot,
    "bridge",
    "packages",
    "clawd-backend-service",
    "node_modules",
  ),
  join(
    stageRoot,
    "bridge",
    "packages",
    "clawd-backend-service",
    "node_modules",
  ),
);
copyTree(
  join(tauriRoot, "bridge", "packages", "agent-session-bus", "package.json"),
  join(stageRoot, "bridge", "packages", "agent-session-bus", "package.json"),
);
copyTree(
  join(tauriRoot, "bridge", "packages", "agent-session-bus", "src"),
  join(stageRoot, "bridge", "packages", "agent-session-bus", "src"),
);
copyTree(
  join(tauriRoot, "bridge", "agents"),
  join(stageRoot, "bridge", "agents"),
);
copyTree(
  join(tauriRoot, "bridge", "hooks"),
  join(stageRoot, "bridge", "hooks"),
);
const dshBridgeResources = stageDshBridgeResources(
  join(tauriRoot, "tauri.conf.json"), tauriRoot, stageRoot,
);
mkdirSync(join(stageRoot, "bridge", "runtime"), { recursive: true });
const voiceLibrary = "Hachimodock.VoiceUIA.dll";
const voiceSource = join(tauriRoot, "generated-runtime", voiceLibrary);
const voiceDigest = createHash("sha256").update(readFileSync(voiceSource)).digest("hex");
const voiceReceipt = readFileSync(join(tauriRoot, "generated-runtime", "Hachimodock.VoiceUIA.sha256"), "utf8").trim();
if (voiceReceipt.split(" ")[1] !== voiceDigest || !readFileSync(appExeSource).includes(voiceDigest)) {
  throw new Error("Windows 语音辅助库与已编译主程序不匹配");
}
copyFileSync(voiceSource, join(stageRoot, voiceLibrary));
assertExactFileCopy(voiceSource, join(stageRoot, voiceLibrary), "Windows 语音辅助库");

const windowsAcl = join(tauriRoot, "generated-runtime", "windows-acl.exe");
assertPeExecutable(windowsAcl, "Windows native ACL verifier");
const stagedAcl = join(stageRoot, "dsh-bridge", "windows-acl.exe");
copyFileSync(windowsAcl, stagedAcl);
assertExactFileCopy(windowsAcl, stagedAcl, "Windows native ACL verifier");
copyFileSync(windowsNode, join(stageRoot, "bridge", "runtime", "node.exe"));
copyNodeRuntimeLicense(windowsNode, join(repositoryRoot, "licenses"), join(stageRoot, "bridge", "runtime"));
mkdirSync(join(stageRoot, "tools"), { recursive: true });
mkdirSync(join(stageRoot, "licenses"), { recursive: true });
copyFileSync(join(repositoryRoot, "THIRD_PARTY_NOTICES.md"), join(stageRoot, "THIRD_PARTY_NOTICES.md"));
copyDependencyLicenses(join(repositoryRoot, "licenses"), join(stageRoot, "licenses"));
for (const name of ["WAMR-LICENSE.txt", "WAMR-ATTRIBUTIONS.md"]) {
  copyFileSync(join(repositoryRoot, "licenses", name), join(stageRoot, "licenses", name));
}
copyFileSync(windowsFfmpeg, join(stageRoot, "tools", "ffmpeg.exe"));
for (const notice of ["ffmpeg.LICENSE", "ffmpeg.README", "ffmpeg.SOURCE.txt", "zlib.LICENSE"]) {
  copyFileSync(
    join(tauriRoot, "generated-runtime", notice),
    join(stageRoot, "tools", notice),
  );
}
mkdirSync(join(stageRoot, "tools", "source"), { recursive: true });
copyFileSync(
  join(tauriRoot, "generated-runtime", "ffmpeg-8.1.3.tar.xz"),
  join(stageRoot, "tools", "source", "ffmpeg-8.1.3.tar.xz"),
);
copyTree(
  join(repositoryRoot, "pc", "skills", "petui"),
  join(stageRoot, "skills", "petui"),
);

copyTree(
  join(tauriRoot, "authoring-runtime-bundle"),
  join(stageRoot, "authoring-runtime"),
);

if (existsSync(join(stageRoot, "authoring-runtime", "python"))) {
  throw new Error("Windows PetUI 工具不得包含内置 Python");
}

const requiredResources = [
  bundledFirmwareDestination,
  ...dshBridgeResources,
  join(stageRoot, "authoring-runtime", "manifest.json"),
  join(stageRoot, "authoring-runtime", "bin", "clang.exe"),
  join(stageRoot, "authoring-runtime", "bin", "wasm-ld.exe"),
  join(stageRoot, "authoring-runtime", "bin", "petui-wasm-check.exe"),
  join(stageRoot, "THIRD_PARTY_NOTICES.md"),
  ...dependencyLicenseResources.map(({ name }) => join(stageRoot, "licenses", name)),
  join(stageRoot, "bridge", "runtime", "node.exe"),
  join(stageRoot, "bridge", "runtime", "node.LICENSE"),
  join(stageRoot, "tools", "ffmpeg.exe"),
  join(stageRoot, "tools", "ffmpeg.LICENSE"),
  join(stageRoot, "tools", "ffmpeg.README"),
  join(stageRoot, "tools", "ffmpeg.SOURCE.txt"),
  join(stageRoot, "tools", "zlib.LICENSE"),
  join(stageRoot, "tools", "source", "ffmpeg-8.1.3.tar.xz"),
  ...Object.keys(JSON.parse(readFileSync(join(
    tauriRoot, "bridge", "packages", "clawd-backend-service", "package.json",
  ), "utf8")).dependencies || {}).map((name) => join(
    stageRoot, "bridge", "packages", "clawd-backend-service", "node_modules", name, "package.json",
  )),
  join(stageRoot, "skills", "petui", "SKILL.md"),
];
for (const path of requiredResources) {
  if (!existsSync(path)) throw new Error(`NSIS staging 缺少必要资源：${path}`);
}

if(includeLegacyVoice)copyTree(join(tauriRoot,"generated-runtime","voice-service"),join(stageRoot,"voice-service"));
copyTree(join(scriptDir,"voice-runtime-resources.mjs"),join(stageRoot,"tools","voice-runtime-resources.mjs"));
copyTree(join(scriptDir,"check-voice-runtime-windows.ps1"),join(stageRoot,"tools","check-voice-runtime-windows.ps1"));
mkdirSync(bundleRoot,{recursive:true});
const voiceRuntimeProof=verifyVoiceBundle(stageRoot,{target:"windows",arch:"x64"});
writeFileSync(join(bundleRoot,`voice-runtime-proof-${Date.now()}.json`),JSON.stringify(voiceRuntimeProof,null,2)+"\n",{flag:"wx"});

if (!existsSync(stopOwnedRuntimesScript)) {
  throw new Error(`NSIS runtime cleanup helper is missing: ${stopOwnedRuntimesScript}`);
}

mkdirSync(bundleRoot, { recursive: true });
const tempRoot = mkdtempSync(join(tmpdir(), "pet-manager-nsis-"));
try {
  const webviewBootstrapper = await acquireWebviewBootstrapper(tempRoot);
  const scriptPath = join(tempRoot, "pet-manager-installer.nsi");
  const estimatedSizeKiB = directorySize(stageRoot);
  const iconPath = nsiPath(appIcon);
  const stagePath = nsiPath(stageRoot);
  const bootstrapperPath = nsiPath(webviewBootstrapper);
  const hookDirectory = nsiPath(dirname(stopOwnedRuntimesScript));
  const installFilesPath = nsiPath(join(dirname(stopOwnedRuntimesScript), "install-files.ps1"));
  const removeLoginPath = nsiPath(join(dirname(stopOwnedRuntimesScript), "remove-login.ps1"));
  const outputPath = nsiPath(installerPath);
  const nsi = `Unicode true
SetCompressor /SOLID lzma
SetCompressorDictSize 64
ManifestDPIAware true
RequestExecutionLevel user

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"

!define APPNAME "Hachimodock"
!define APPVERSION "${version}"
!define APPGUID "com.petmanager.desktop"
!define WEBVIEW2APPGUID "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
!define UNINSTALLKEY "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\${"${APPGUID}"}"

!define PET_MANAGER_INSTALLER_HOOK_DIR "${hookDirectory}"
!include /CHARSET=UTF8 "${hookDirectory}/hooks.nsh"
LangString HachiFilesFailed 2052 "文件未能完整安装。请检查磁盘空间、目录写入权限和安装包完整性，再重新运行安装程序。"
LangString HachiFilesFailed 1033 "Could not install all files. Check disk space, write permissions and package integrity, then run setup again."
LangString HachiRegistrationFailed 2052 "无法保存安装记录。请检查当前用户的注册表写入权限，关闭其他安装程序后重试。"
LangString HachiRegistrationFailed 1033 "Could not register the installation. Check registry permissions and close any other setup windows before retrying."
LangString HachiSeparate 2052 "HachimiDock ${version} 已安装到独立目录。旧版文件已保留。请勾选下方的启动选项，或从开始菜单打开新版。旧的任务栏固定图标可能仍指向旧版。"
LangString HachiSeparate 1033 "HachimiDock ${version} was installed separately. Previous files were kept. Select Launch below or open the new version from Start. Old taskbar pins may still open the previous version."
LangString HachiLaunchText 2052 "启动 HachimiDock ${version}"
LangString HachiLaunchText 1033 "Launch HachimiDock ${version}"
LangString HachiLaunchFailed 2052 "安装已完成，但未能启动此版本。请从开始菜单打开 HachimiDock，并核对窗口中显示的版本号。"
LangString HachiLaunchFailed 1033 "Setup finished but could not launch this version. Open HachimiDock from Start and check the displayed version."
LangString HachiLoginWarning 2052 "新版已安装。开机启动项暂时无法切换，请在退出旧版后检查开机启动设置。"
LangString HachiLoginWarning 1033 "Installed. Could not switch the login item. Check login settings after quitting the old version."
LangString HachiWebView 2052 "尚未检测到 WebView2 运行时。请联网后重试，或先安装 WebView2 运行时。"
LangString HachiWebView 1033 "WebView2 was not detected. Connect to the internet and retry, or install the WebView2 Runtime first."

Var FallbackDir
Var PreviousDir
Var Relocated

!macro ApplyPackageFiles ACTION
  !insertmacro HACHI_STAGE_RUNTIME_CHECK
  File "/oname=$PLUGINSDIR\\install-files.ps1" "${installFilesPath}"
  hachi_retry_files:
  !if "${"${ACTION}"}" == "Install"
    nsExec::ExecToStack '"$SYSDIR\\WindowsPowerShell\\v1.0\\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\\install-files.ps1" -InstallDir "$INSTDIR" -Operation Install -Payload "$PLUGINSDIR\\payload" -UseRegistration -FallbackDir "$FallbackDir" -PayloadDigest "${payloadDigest()}" -PackageVersion "${version}" -InstalledKiB ${estimatedSizeKiB}'
  !else
    nsExec::ExecToStack '"$SYSDIR\\WindowsPowerShell\\v1.0\\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\\install-files.ps1" -InstallDir "$INSTDIR" -Operation Uninstall -UseRegistration'
  !endif
  Pop $1
  Pop $2
  ; Only known preflight failures leave the payload intact for a retry.
  ${"${If}"} $1 == "14"
    MessageBox MB_ICONSTOP|MB_OK "$(HachiRegistrationFailed)" /SD IDOK
    SetErrorLevel 1
    Abort
  ${"${EndIf}"}
  ${"${If}"} $1 != "0"
  ${"${AndIf}"} $1 != "10"
  ${"${AndIf}"} $1 != "11"
  ${"${AndIf}"} $1 != "12"
  ${"${AndIf}"} $1 != "13"
    MessageBox MB_ICONSTOP|MB_OK "$(HachiFilesFailed)" /SD IDOK
    SetErrorLevel 1
    Abort
  ${"${EndIf}"}
  !insertmacro HACHI_RUNTIME_RESULT $1 hachi_retry_files
!macroend

Name "${"${APPNAME}"}"
OutFile "${outputPath}"
InstallDir "$LOCALAPPDATA\\Programs\\${"${APPNAME}"}"
InstallDirRegKey HKCU "${"${UNINSTALLKEY}"}" "InstallLocation"
!define MUI_ICON "${iconPath}"
!define MUI_UNICON "${iconPath}"
VIProductVersion "${version}.0"
VIAddVersionKey /LANG=1033 "ProductName" "${"${APPNAME}"}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${version}"
VIAddVersionKey /LANG=1033 "CompanyName" "Hachimodock"
VIAddVersionKey /LANG=1033 "FileDescription" "Hachimodock Setup"

!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\\${appExeName}"
!define MUI_FINISHPAGE_RUN_TEXT "$(HachiLaunchText)"
!define MUI_FINISHPAGE_RUN_FUNCTION HachiLaunch
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_SHOW HachiFinish
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

Function HachiFinish
  ${"${If}"} $Relocated == "1"
    SendMessage $mui.FinishPage.Run ${"${BM_SETCHECK}"} ${"${BST_UNCHECKED}"} 0
    ${"${NSD_SetText}"} $mui.FinishPage.Text "$(HachiSeparate)"
  ${"${EndIf}"}
FunctionEnd

; The user may reopen a pinned old copy while the finish page is visible.
; Cancelling here only skips launch. The file transaction already succeeded.
Function HachiLaunch
  StrCpy $4 "$PreviousDir"
  ${"${If}"} $4 == ""
    StrCpy $4 "$INSTDIR"
  ${"${EndIf}"}
  hachi_launch_retry:
  nsExec::Exec /TIMEOUT=30000 '"$SYSDIR\\WindowsPowerShell\\v1.0\\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\\pet-manager-stop-owned-runtimes.ps1" -InstallDir "$4" -Installing -DesktopOnly'
  Pop $1
  ${"${If}"} $1 == "10"
    MessageBox MB_ICONEXCLAMATION|MB_RETRYCANCEL "$(HachiAppOpen)" /SD IDCANCEL IDRETRY hachi_launch_retry
    Return
  ${"${EndIf}"}
  SetRegView 64
  ReadRegStr $2 HKCU "${"${UNINSTALLKEY}"}" "InstallLocation"
  ReadRegStr $3 HKCU "${"${UNINSTALLKEY}"}" "DisplayVersion"
  ${"${If}"} $1 == "0"
  ${"${AndIf}"} $2 == $INSTDIR
  ${"${AndIf}"} $3 == "${version}"
    ClearErrors
    Exec '"$INSTDIR\\${appExeName}"'
    IfErrors 0 hachi_launch_done
  ${"${EndIf}"}
  MessageBox MB_ICONEXCLAMATION|MB_OK "$(HachiLaunchFailed)" /SD IDOK
  hachi_launch_done:
FunctionEnd

Function CheckWebView
  ReadRegStr $4 HKLM "SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\${"${WEBVIEW2APPGUID}"}" "pv"
  ${"${If}"} $4 == ""
  ${"${OrIf}"} $4 == "0.0.0.0"
    ReadRegStr $4 HKLM "SOFTWARE\\Microsoft\\EdgeUpdate\\Clients\\${"${WEBVIEW2APPGUID}"}" "pv"
  ${"${EndIf}"}
  ${"${If}"} $4 == ""
  ${"${OrIf}"} $4 == "0.0.0.0"
    ReadRegStr $4 HKCU "SOFTWARE\\Microsoft\\EdgeUpdate\\Clients\\${"${WEBVIEW2APPGUID}"}" "pv"
  ${"${EndIf}"}
  ${"${If}"} $4 == "0.0.0.0"
    StrCpy $4 ""
  ${"${EndIf}"}
FunctionEnd

Section "Hachimodock" SEC_APP
  ${"${IfNot}"} ${"${RunningX64}"}
    MessageBox MB_ICONSTOP "Hachimodock requires 64-bit Windows."
    Abort
  ${"${EndIf}"}

  SetRegView 64
  ReadRegStr $PreviousDir HKCU "${"${UNINSTALLKEY}"}" "InstallLocation"
  System::Call 'kernel32::GetCurrentProcessId() i .r0'
  System::Call 'kernel32::GetTickCount() i .r1'
  StrCpy $FallbackDir "$LOCALAPPDATA\\Programs\\Hachimodock-${version}-$0-$1"
  StrCpy $Relocated ""
  Call CheckWebView
  ${"${If}"} $4 == ""
    InitPluginsDir
    File "/oname=$PLUGINSDIR\\MicrosoftEdgeWebview2Setup.exe" "${bootstrapperPath}"
    webview_retry:
    DetailPrint "Installing Microsoft Edge WebView2 Runtime..."
    ExecWait '"$PLUGINSDIR\\MicrosoftEdgeWebview2Setup.exe" /silent /install' $1
    Call CheckWebView
    ${"${If}"} $4 == ""
      MessageBox MB_ICONEXCLAMATION|MB_RETRYCANCEL "$(HachiWebView)" /SD IDCANCEL IDRETRY webview_retry
      SetErrorLevel 1
      Abort
    ${"${EndIf}"}
  ${"${EndIf}"}

  ; WebView2 may already be installed. Always initialize before extracting the payload.
  InitPluginsDir
  ClearErrors
  SetOutPath "$PLUGINSDIR\\payload"
  File /r "${stagePath}/*"
  File "/oname=${shortcutIconName}" "${iconPath}"
  WriteUninstaller "$PLUGINSDIR\\payload\\Uninstall.exe"
  ${"${If}"} ${"${Errors}"}
    SetErrorLevel 1
    Abort
  ${"${EndIf}"}
  SetOutPath "$PLUGINSDIR"
  !insertmacro ApplyPackageFiles Install
  ; PowerShell registers the verified files while rollback is still possible.
  StrCpy $3 $2 2
  ${"${If}"} $3 == "F:"
    StrCpy $INSTDIR "$FallbackDir"
    StrCpy $2 $2 "" 2
    StrCpy $Relocated "1"
  ${"${EndIf}"}
  ReadRegStr $3 HKCU "${"${UNINSTALLKEY}"}" "InstallReceipt"
  ReadRegStr $4 HKCU "${"${UNINSTALLKEY}"}" "InstallLocation"
  StrLen $5 $2
  ${"${If}"} $5 != 64
  ${"${OrIf}"} $2 != $3
  ${"${OrIf}"} $4 != $INSTDIR
    MessageBox MB_ICONSTOP|MB_OK "$(HachiRegistrationFailed)" /SD IDOK
    SetErrorLevel 1
    Abort
  ${"${EndIf}"}
  ${"${If}"} $PreviousDir != ""
  ${"${AndIf}"} $PreviousDir != $INSTDIR
    StrCpy $Relocated "1"
    File "/oname=$PLUGINSDIR\\pet-manager-remove-login.ps1" "${removeLoginPath}"
    nsExec::Exec '"$SYSDIR\\WindowsPowerShell\\v1.0\\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\\pet-manager-remove-login.ps1" -InstallDir "$PreviousDir" -ReplacementDir "$INSTDIR"'
    Pop $1
    ${"${If}"} $1 != "0"
      MessageBox MB_ICONEXCLAMATION|MB_OK "$(HachiLoginWarning)" /SD IDOK
    ${"${EndIf}"}
  ${"${EndIf}"}
  SetOutPath "$INSTDIR"
  Delete "$SMPROGRAMS\\Pet Manager.lnk"
  Delete "$DESKTOP\\Pet Manager.lnk"
  Delete "$SMPROGRAMS\\HachimiDock.lnk"
  Delete "$DESKTOP\\HachimiDock.lnk"
  CreateShortcut "$SMPROGRAMS\\Hachimodock.lnk" "$INSTDIR\\${appExeName}" "" "$INSTDIR\\${shortcutIconName}" 0
  CreateShortcut "$DESKTOP\\Hachimodock.lnk" "$INSTDIR\\${appExeName}" "" "$INSTDIR\\${shortcutIconName}" 0

  ; SHCNE_UPDATEITEM with SHCNF_PATHW only targets files updated by this installer.
  System::Call 'shell32::SHChangeNotify(i 0x2000, i 0x0005, w "$INSTDIR\\${appExeName}", p 0)'
  System::Call 'shell32::SHChangeNotify(i 0x2000, i 0x0005, w "$SMPROGRAMS\\Hachimodock.lnk", p 0)'
  System::Call 'shell32::SHChangeNotify(i 0x2000, i 0x0005, w "$DESKTOP\\Hachimodock.lnk", p 0)'

SectionEnd

Section "Uninstall"
  SetRegView 64
  !insertmacro ApplyPackageFiles Uninstall
  File "/oname=$PLUGINSDIR\\pet-manager-remove-login.ps1" "${removeLoginPath}"
  nsExec::ExecToStack '"$SYSDIR\\WindowsPowerShell\\v1.0\\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\\pet-manager-remove-login.ps1" -InstallDir "$INSTDIR"'
  Pop $1
  Pop $2
  ${"${If}"} $1 != 0
    DetailPrint "Could not remove the Hachimodock login item."
  ${"${EndIf}"}
  Delete "$SMPROGRAMS\\Hachimodock.lnk"
  Delete "$DESKTOP\\Hachimodock.lnk"
  DeleteRegKey HKCU "${"${UNINSTALLKEY}"}"
  RMDir "$INSTDIR"
SectionEnd
`;
  writeFileSync(scriptPath, nsi);
  const makensis = process.env.MAKENSIS_BIN || "makensis";
  const result = spawnSync(makensis, ["-V3", scriptPath], {
    stdio: "inherit",
  });
  if (result.error) throw result.error;
  if (result.status !== 0) {
    throw new Error(`makensis 失败，退出码 ${result.status}`);
  }
} finally {
  rmSync(tempRoot, { recursive: true, force: true });
}

if (!existsSync(installerPath) || statSync(installerPath).size < 1_000_000) {
  throw new Error(`NSIS 安装包未生成或大小异常：${installerPath}`);
}
console.log(`Windows NSIS installer ready: ${installerPath}`);

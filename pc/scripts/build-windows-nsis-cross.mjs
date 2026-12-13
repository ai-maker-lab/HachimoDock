

import {
  constants,
  copyFileSync as copyFile,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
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
  join(stageRoot, "builtin-clawpkgs", "tomato-clock"),
  join(stageRoot, "builtin-clawpkgs", "drink-reminder"),
  join(stageRoot, "builtin-clawpkgs", "token-usage"),
  join(stageRoot, "builtin-clawpkgs", "stock-watchlist", "component.json"),
  join(stageRoot, "builtin-clawpkgs", "stock-watchlist", "runtime", "widget.json"),
  join(stageRoot, "builtin-clawpkgs", "computer-status", "runtime", "widget.json"),
  join(stageRoot, "builtin-clawpkgs", "hachimi-notes", "runtime", "widget.json"),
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
  const stopOwnedRuntimesPath = nsiPath(stopOwnedRuntimesScript);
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

!macro StopPetManagerOwnedRuntimes
  InitPluginsDir
  File "/oname=$PLUGINSDIR\\pet-manager-stop-owned-runtimes.ps1" "${stopOwnedRuntimesPath}"
  nsExec::ExecToStack '"$SYSDIR\\WindowsPowerShell\\v1.0\\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\\pet-manager-stop-owned-runtimes.ps1" -InstallDir "$INSTDIR"'
  Pop $1
  Pop $2
  ${"${If}"} $1 != 0
    MessageBox MB_ICONSTOP "Quit Hachimodock from the tray and retry.$\\r$\\n$2" /SD IDOK
    Abort
  ${"${EndIf}"}
!macroend

!macro ApplyPackageFiles ACTION
  File "/oname=$PLUGINSDIR\\install-files.ps1" "${installFilesPath}"
  nsExec::ExecToStack '"$SYSDIR\\WindowsPowerShell\\v1.0\\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\\install-files.ps1" -InstallDir "$INSTDIR" -Operation ${"${ACTION}"} -Payload "$PLUGINSDIR\\payload" -UseRegistration'
  Pop $1
  Pop $2
  ${"${If}"} $1 != 0
    MessageBox MB_ICONSTOP "Hachimodock could not update the selected folder.$\\r$\\n$2" /SD IDOK
    SetErrorLevel 1
    Abort
  ${"${EndIf}"}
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
!define MUI_FINISHPAGE_RUN_TEXT "Launch Hachimodock"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

Section "Hachimodock" SEC_APP
  ${"${IfNot}"} ${"${RunningX64}"}
    MessageBox MB_ICONSTOP "Hachimodock requires 64-bit Windows."
    Abort
  ${"${EndIf}"}

  SetRegView 64
  StrCpy $4 ""
  ReadRegStr $4 HKLM "SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\${"${WEBVIEW2APPGUID}"}" "pv"
  ${"${If}"} $4 == ""
    ReadRegStr $4 HKLM "SOFTWARE\\Microsoft\\EdgeUpdate\\Clients\\${"${WEBVIEW2APPGUID}"}" "pv"
  ${"${EndIf}"}
  ${"${If}"} $4 == ""
    ReadRegStr $4 HKCU "SOFTWARE\\Microsoft\\EdgeUpdate\\Clients\\${"${WEBVIEW2APPGUID}"}" "pv"
  ${"${EndIf}"}
  ${"${If}"} $4 == ""
    InitPluginsDir
    File "/oname=$PLUGINSDIR\\MicrosoftEdgeWebview2Setup.exe" "${bootstrapperPath}"
    DetailPrint "Installing Microsoft Edge WebView2 Runtime..."
    ExecWait '"$PLUGINSDIR\\MicrosoftEdgeWebview2Setup.exe" /silent /install' $1
    ${"${If}"} $1 != 0
      MessageBox MB_ICONSTOP "WebView2 Runtime installation failed (code $1). Check your internet connection and run setup again."
      Abort
    ${"${EndIf}"}
  ${"${EndIf}"}

  !insertmacro StopPetManagerOwnedRuntimes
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
  WriteRegStr HKCU "${"${UNINSTALLKEY}"}" "InstallReceipt" "$2"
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

  WriteRegStr HKCU "${"${UNINSTALLKEY}"}" "DisplayName" "${"${APPNAME}"}"
  WriteRegStr HKCU "${"${UNINSTALLKEY}"}" "DisplayVersion" "${version}"
  WriteRegStr HKCU "${"${UNINSTALLKEY}"}" "DisplayIcon" "$INSTDIR\\${appExeName}"
  WriteRegStr HKCU "${"${UNINSTALLKEY}"}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${"${UNINSTALLKEY}"}" "Publisher" "Hachimodock"
  WriteRegStr HKCU "${"${UNINSTALLKEY}"}" "UninstallString" '"$INSTDIR\\Uninstall.exe"'
  WriteRegStr HKCU "${"${UNINSTALLKEY}"}" "QuietUninstallString" '"$INSTDIR\\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${"${UNINSTALLKEY}"}" "NoModify" 1
  WriteRegDWORD HKCU "${"${UNINSTALLKEY}"}" "NoRepair" 1
  WriteRegDWORD HKCU "${"${UNINSTALLKEY}"}" "EstimatedSize" ${estimatedSizeKiB}
SectionEnd

Section "Uninstall"
  SetRegView 64
  !insertmacro StopPetManagerOwnedRuntimes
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

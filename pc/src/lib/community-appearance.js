import { invoke } from "@tauri-apps/api/core";
import { BaseDirectory, exists, mkdir, readFile, remove, rename, writeFile, writeTextFile } from "@tauri-apps/plugin-fs";
import { uint8ToBase64 } from "./avatar-pipeline/image.js";
import { FAMILIES } from "./avatar-pipeline/families.js";
import { prepareSavedAppearance, getAppearance, invalidateAppearanceCache } from "./appearance-store.js";
import { importVoice, shareVoice } from "./community-appearance-voice.js";

export const appearanceRequest = (action, fields = {}) => invoke("community_request", { input: { action, ...fields } });
const fs = { baseDir: BaseDirectory.AppLocalData };
const known = new Set(FAMILIES.map(row => row.family));
const hashPattern = /^[a-f0-9]{64}$/;
export function mediaUrl(hash) {
  return hashPattern.test(hash) ? "https://115.191.67.48/api/v1/appearances/media/" + hash : undefined;
}
async function sourceBytes(row, path) {
  if (!path?.startsWith("custom-appearances/" + row.id + "/") || path.includes("..") || path.includes("\\")) {
    throw new Error("素材路径超出当前形象目录");
  }
  return readFile(path, fs);
}

export async function coverBytes(row, video, file) {
  const source = row.source_preview || row.source_image;
  const useVideo = !file && !source;
  const blob = file || new Blob([await sourceBytes(row, useVideo ? video.videoPath : source)],
    { type: useVideo ? "video/mp4" : row.source_preview_mime || row.source_mime });
  const url = URL.createObjectURL(blob);
  const media = document.createElement(useVideo ? "video" : "img");
  try {
    await new Promise((resolve,reject) => {
      const timer = setTimeout(() => reject(new Error("读取封面超时，请选择封面图片")), 12000);
      const done = () => { clearTimeout(timer); resolve(); };
      media[useVideo ? "onloadeddata" : "onload"] = done;
      media.onerror = () => { clearTimeout(timer); reject(new Error("无法生成封面，请选择封面图片")); };
      media.src = url;
    });
    const width = media.videoWidth || media.naturalWidth, height = media.videoHeight || media.naturalHeight;
    const scale = Math.min(1, 640 / Math.max(width,height));
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1,Math.round(width*scale));
    canvas.height = Math.max(1,Math.round(height*scale));
    canvas.getContext("2d").drawImage(media,0,0,canvas.width,canvas.height);
    const cover = await new Promise(resolve => canvas.toBlob(resolve,"image/jpeg",0.88));
    if (!cover) throw new Error("无法生成封面");
    return new Uint8Array(await cover.arrayBuffer());
  } finally { URL.revokeObjectURL(url); }
}

async function upload(kind, bytes) {
  if (bytes.length > 16 * 1024 * 1024) throw new Error("单个动作或音效超过 16 MiB，请压缩素材后再发布");
  const { hash } = await appearanceRequest("appearanceUpload",{ metadata:{kind, bytes:uint8ToBase64(bytes)} });
  if (!hashPattern.test(hash)) throw new Error("服务器未确认素材");
  return hash;
}

export async function publishAppearance(row, author, preparedCover, settings, progress) {
  const actions = row.families.filter(f => f.ok && f.videoPath && known.has(f.family));
  if (!actions.length) throw new Error("请先为形象添加一个可播放的动作");
  progress("正在上传封面");
  const cover = await upload("cover", preparedCover);
  const families = [];
  for (const f of actions) {
    progress("正在上传动作 " + (families.length+1) + " / " + actions.length);
    const entry = {family:f.family, video:await upload("video",await sourceBytes(row,f.videoPath))};
    if (f.audioPath && !f.audioDefault) entry.audio = await upload("audio",await sourceBytes(row,f.audioPath));
    families.push(entry);
  }
  progress("正在提交审核");
  const persona = Object.fromEntries(["display_name","intro","style","address","language","forbidden","greeting"]
    .map(key => [key, row.personaVoice.persona[key] || ""]));
  return appearanceRequest("appearanceSubmit",{ metadata:{ sourceId:row.id, name:row.name, author, description:row.description || "",
    cover, families, persona, voice:shareVoice(row.personaVoice.voice,settings) } });
}

async function download(hash) {
  if (!hashPattern.test(hash)) throw new Error("形象素材摘要无效");
  const data = await appearanceRequest("appearanceMedia",{id:hash});
  return Uint8Array.from(atob(data), char => char.charCodeAt(0));
}

const installs = new Map();
export function installAppearance(item, settings) {
  if (!/^pet-[a-f0-9]{32}$/.test(item.id) || !Number.isSafeInteger(item.version) || item.version < 1) throw new Error("社区形象编号无效");
  const key = item.id + "-v" + item.version;
  if (!installs.has(key)) installs.set(key, installVersion(key,item,settings).finally(() => installs.delete(key)));
  return installs.get(key);
}

async function installVersion(id,listed,settings) {
  const item = await appearanceRequest("appearanceDetail",{id:listed.id});
  if (item.id !== listed.id || item.version !== listed.version) throw new Error("形象版本已更新，请刷新后再使用");
  const dir = "custom-appearances/" + id;
  const manifestFile = dir + "/manifest.json";
  if (await exists(manifestFile,fs)) {
    await prepareSavedAppearance(id);
    return getAppearance(id);
  }
  const stage = "appearance-install-staging/" + crypto.randomUUID();
  await mkdir(stage+"/videos",{...fs,recursive:true});
  try {
    await writeFile(stage+"/preview.jpg",await download(item.cover),fs);
    const families = [];
    for (const entry of item.families) {
      if (!known.has(entry.family) || families.some(f => f.family===entry.family)) throw new Error("无效的形象动作");
      const stem = "/videos/" + entry.family;
      const f = { family:entry.family, ok:true, videoPath:dir+stem+".mp4" };
      await writeFile(stage+stem+".mp4",await download(entry.video),fs);
      if (entry.audio) {
        f.audioPath = dir+stem+".wav";
        await writeFile(stage+stem+".wav",await download(entry.audio),fs);
      }
      families.push(f);
    }
    await writeTextFile(stage+"/persona-voice.json",JSON.stringify({ schema_version:1, persona:item.persona, voice:importVoice(item.voice,settings) }),fs);
    await writeTextFile(stage+"/manifest.json",JSON.stringify({ schema_version:1, id, type:"custom", provider:"community", name:item.name, description:item.description,
      communityId:item.id, communityVersion:item.version, source_preview:dir+"/preview.jpg", source_preview_mime:"image/jpeg", families, created_at:new Date().toISOString() }),fs);
    await mkdir("custom-appearances",{...fs,recursive:true});
    try {
      await rename(stage,dir,{oldPathBaseDir:fs.baseDir,newPathBaseDir:fs.baseDir});
    } catch (error) {
      if (!await exists(manifestFile,fs)) throw error;
    }
  } finally {
    if (await exists(stage,fs)) await remove(stage,{...fs,recursive:true});
  }
  invalidateAppearanceCache();
  try {
    await prepareSavedAppearance(id);
  } catch (error) {
    throw new Error("已下载到「我的形象」，设备素材准备失败：" + (error?.message || error));
  }
  return getAppearance(id);
}

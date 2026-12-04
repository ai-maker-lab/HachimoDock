// Synthetic modal regression: no real settings, credentials, speech, or USB access.
import { chromium } from 'playwright';
import assert from 'node:assert/strict';
const base = process.env.PET_TEST_URL || 'http://127.0.0.1:4189';
assert.equal(new URL(base).hostname, '127.0.0.1');
const browser = await chromium.launch({ headless: true, ...(process.env.PET_TEST_BROWSER ? {executablePath:process.env.PET_TEST_BROWSER} : {}) });
try {
  const page = await browser.newPage({ viewport: { width: 1100, height: 850 } });
  const errors = [];
  page.on('console', message => { if(message.type()==='error') console.error(message.text()); });
  page.on('pageerror', e => errors.push(e.message));
  await page.route('**/__test-global-volume', r => r.fulfill({ contentType:'text/html', body:'<html lang="zh"><body><div id="root"></div></body></html>' }));
  await page.goto(`${base}/__test-global-volume`);
  await page.evaluate(async () => {
    const Refresh = (await import('/@react-refresh')).default;
    Refresh.injectIntoGlobalHook(window); window.$RefreshReg$=()=>{}; window.$RefreshSig$=()=>type=>type;
    window.__vite_plugin_react_preamble_installed__=true;
    window.testVolume=0.3; window.testWrites=[]; window.testSaved=false;
    window.__TAURI_INTERNALS__={ invoke:async (command,args)=>{
      if(command==='load_voice_chat_settings')return {ttsConfigured:true,ttsProvider:'volcengine'};
      if(command==='load_realtime_voice_volume'){
        if(window.failVolume)throw Error('volume read failed');
        return window.testVolume;
      }
      if(command==='save_realtime_voice_volume'){window.testVolume=args.volume;return args.volume;}
      if(command==='realtime_chat_update_persona'){
        if(window.failLive)throw Error('live update failed');
        return false;
      }
      if(command==='set_exit_reasons')return;
      if(command==='plugin:dialog|message')return window.discardDraft ? '放弃修改' : '继续编辑';
      if(command==='plugin:fs|exists')return true;
      if(command==='plugin:fs|mkdir')return;
      if(command==='plugin:fs|write_text_file'){if(window.failWrite)throw Error('write failed');window.testWrites.push(args);return;}
      if(command==='plugin:path|resolve_directory')return '/synthetic-app-data';
      if(command==='load_board_button_config')return null;
      throw new Error(`Unexpected mock command: ${command}`);
    }};
    const React=(await import('/node_modules/.vite/deps/react.js')).default;
    const dom=await import('/node_modules/.vite/deps/react-dom_client.js');
    const {default:Modal}=await import('/src/PersonaVoiceModal.jsx');
    const {normalizePersonaVoice}=await import('/src/lib/persona-voice.js');
    const root=(dom.default||dom).createRoot(document.getElementById('root'));

    window.showVolumePet=(name,oldVolume,required=false)=>root.render(React.createElement(Modal,{
      required,appearance:{id:name,name,type:'custom',personaVoice:normalizePersonaVoice({
        persona:{display_name:name,intro:'测试角色',style:'简短回答'},voice:{volume:oldVolume},
      },{name})},previewAvailable:true,onPreview:async form=>{window.testPreviewVolume=form.voice.volume;},
      onSaved:()=>{window.testSaved=true;if(window.failRefresh)throw Error('refresh failed');},
      onClose:()=>{root.render(null);},
    }));
    const css=document.createElement('link');css.rel='stylesheet';css.href='/src/styles.css';document.head.append(css);
    window.showVolumePet('pet-a',1.5);
  });
  const volume=page.locator('label').filter({hasText:'全局音量'}).locator('input');
  await page.waitForFunction(() => [...document.querySelectorAll('label')].find(label => label.textContent.includes('全局音量'))?.querySelector('input')?.value === '0.3');
  assert.equal(await volume.inputValue(),'0.3');
  await page.getByRole('button',{name:'试听',exact:true}).click();
  await page.waitForFunction(()=>window.testPreviewVolume===0.3);
  await volume.fill('0.65');
  await page.getByRole('button',{name:'恢复默认',exact:true}).click();
  assert.equal(await volume.inputValue(),'0.65');
  await page.getByRole('button',{name:'保存',exact:true}).click();
  await page.waitForFunction(()=>window.testSaved===true);
  assert.equal(await page.evaluate(()=>window.testVolume),0.65);
  await page.evaluate(()=>window.showVolumePet('pet-b',0.2));
  await page.waitForFunction(() => [...document.querySelectorAll('label')].find(label => label.textContent.includes('全局音量'))?.querySelector('input')?.value === '0.65');
  assert.equal(await volume.inputValue(),'0.65');
  const requiredSave = page.getByRole('button',{name:'保存并继续',exact:true});
  const close = page.getByRole('button',{name:'关闭',exact:true});
  const dialog = page.getByRole('dialog');
  await page.evaluate(()=>{window.failWrite=true;window.showVolumePet('new-pet',1,true);});
  await requiredSave.click();
  await page.getByText(/保存失败.*write failed/).waitFor();
  await page.keyboard.press('Escape');
  assert.equal(await close.count(),0);
  assert.equal(await dialog.count(),1);

  await page.evaluate(()=>{window.failWrite=false;window.failLive=true;});
  await requiredSave.click();
  await page.getByText(/人设和音色已保存，当前对话未能应用/).waitFor();
  await close.waitFor();
  const name = page.getByPlaceholder('它怎么称呼自己');
  await name.fill('新的草稿');
  await page.keyboard.press('Escape');
  assert.equal(await name.inputValue(),'新的草稿');
  await page.evaluate(()=>{window.discardDraft=true;});
  await page.getByRole('button',{name:'取消',exact:true}).click();
  await dialog.waitFor({state:'detached'});

  await page.evaluate(()=>{window.failLive=false;window.failRefresh=true;window.failVolume=true;window.showVolumePet('failed-volume',1,true);});
  const retry = page.getByRole('button',{name:'重新读取音量'});
  await retry.waitFor();
  await requiredSave.click();
  await page.getByText(/配置已保存，但界面刷新失败/).waitFor();
  assert.equal(await page.evaluate(()=>window.testVolume),0.65);
  await page.evaluate(()=>{window.failVolume=false;});
  await retry.click();
  await page.waitForFunction(()=>[...document.querySelectorAll('label')].find(el=>el.textContent.includes('全局音量'))?.querySelector('input')?.value==='0.65');
  await page.keyboard.press('Escape');
  await dialog.waitFor({state:'detached'});

  await page.evaluate(()=>{window.failRefresh=false;window.showVolumePet('saved',1,true);});
  await requiredSave.click();
  await close.waitFor();
  await page.evaluate(()=>window.showVolumePet('another',1,true));
  await page.getByRole('dialog',{name:'人设与声音 · another'}).waitFor();
  assert.equal(await close.count(),0);
  await requiredSave.click();
  await close.click();
  await dialog.waitFor({state:'detached'});
  await page.evaluate(()=>window.showVolumePet('backdrop',1,true));
  await requiredSave.click();
  await close.waitFor();
  await page.locator('.modal-backdrop').dispatchEvent('click');
  await dialog.waitFor({state:'detached'});
  await page.evaluate(()=>window.showVolumePet('未命名形象',1));
  await page.getByRole('textbox',{name:'名字',exact:true}).fill('花花');
  await page.getByRole('dialog',{name:'人设与声音 · 花花'}).waitFor();
  await page.getByRole('heading',{name:'人设与声音 · 花花'}).waitFor();
  assert.deepEqual(errors,[]);
  console.log('PASS: shared volume, preview, required save, partial failures, retry and all four dismiss paths.');
} finally { await browser.close(); }

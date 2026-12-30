/*
 * [Input] Desktop window, system tray, and explicit quit requests.
 * [Output] Close-to-background, restore/quit menu, bounded window sizing and
 *          protection for unsaved work, recording, transfers and app updates.
 * [Pos] Desktop window and tray lifecycle shared by the Tauri event loop.
 * [Sync] If this file changes, update `pc/.folder.md` and background usage docs.
 */
use std::sync::{Mutex,atomic::{AtomicBool,Ordering}};
use tauri::{Manager, AppHandle};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
static REASONS:Mutex<Vec<String>>=Mutex::new(Vec::new());
static PROMPT:AtomicBool=AtomicBool::new(false);
static UPDATE_NOTICE:AtomicBool=AtomicBool::new(false);
static APPROVED:AtomicBool=AtomicBool::new(false);
const TRAY_ID:&str="hachimidock-background";

#[cfg(target_os = "macos")]
pub fn guard_macos_system_quit(app: &AppHandle) -> Result<(), &'static str> {
    use objc2::{ffi, runtime::{AnyClass, AnyObject, Sel}, sel, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSApplicationTerminateReply};
    use std::sync::OnceLock;

    static APP: OnceLock<AppHandle> = OnceLock::new();

    extern "C" fn should_terminate(
        _: &AnyObject,
        _: Sel,
        _: &NSApplication,
    ) -> NSApplicationTerminateReply {
        if APP.get().is_some_and(request_exit) {
            NSApplicationTerminateReply::TerminateCancel
        } else {
            NSApplicationTerminateReply::TerminateNow
        }
    }

    let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
    let delegate = NSApplication::sharedApplication(mtm).delegate().ok_or("missing app delegate")?;
    let object: &AnyObject = delegate.as_ref();
    let selector = sel!(applicationShouldTerminate:);
    let class = object.class();
    if class.instance_method(selector).is_some() {
        return Err("the application delegate already handles system Quit");
    }
    APP.set(app.clone()).map_err(|_| "the system Quit guard was already installed")?;
    // Extend Tao's delegate without replacing its existing methods. AppKit calls
    // this on the main thread; NSApplicationTerminateReply is NSUInteger.
    let installed = unsafe {
        ffi::class_addMethod(
            class as *const AnyClass as *mut AnyClass,
            selector,
            std::mem::transmute::<
                extern "C" fn(&AnyObject, Sel, &NSApplication) -> NSApplicationTerminateReply,
                objc2::runtime::Imp,
            >(should_terminate),
            c"Q@:@".as_ptr(),
        )
    };
    installed.as_bool().then_some(()).ok_or("could not install system Quit guard")
}

#[cfg(target_os="macos")]
pub fn route_macos_quit(app:&AppHandle)->tauri::Result<()>{
    // Keep Tauri's default menu and all native Edit/Window/Services items.
    // Its predefined Quit sends terminate: directly, bypassing ExitRequested.
    let menu=app.menu().ok_or_else(||std::io::Error::new(std::io::ErrorKind::NotFound,"default application menu unavailable"))?;
    let quit_text=PredefinedMenuItem::quit(app,None)?.text()?;
    for item in menu.items()?{
        let Some(submenu)=item.as_submenu() else {continue;};
        for (index,old) in submenu.items()?.into_iter().enumerate(){
            if old.id().as_ref()=="guarded-app-quit"{return Ok(());}
            if let Some(predefined)=old.as_predefined_menuitem(){
                if predefined.text()?!=quit_text{continue;}
                let quit=MenuItem::with_id(app,"guarded-app-quit",quit_text.clone(),true,Some("CmdOrCtrl+Q"))?;
                submenu.insert(&quit,index)?;
                if let Err(error)=submenu.remove(&old){
                    let _=submenu.remove(&quit);
                    return Err(error);
                }
                app.on_menu_event(|app,event|{
                    if event.id.as_ref()=="guarded-app-quit"{app.exit(0);}
                });
                return Ok(());
            }
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::NotFound,"default Quit menu item unavailable").into())
}

pub fn init_tray(app:&AppHandle)->tauri::Result<()>{
    let open=MenuItem::with_id(app,"show-main","打开 HachimiDock",true,None::<&str>)?;
    let separator=PredefinedMenuItem::separator(app)?;
    let quit=MenuItem::with_id(app,"quit-app","退出 HachimiDock",true,None::<&str>)?;
    let menu=Menu::with_items(app,&[&open,&separator,&quit])?;
    let tray=TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("HachimiDock · 后台运行")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app,event|match event.id.as_ref(){
            "show-main"=>show_main(app),
            "quit-app"=>app.exit(0),
            _=>{}
        });
    #[cfg(target_os = "macos")]
    let tray = {
        let image = image::load_from_memory_with_format(
            include_bytes!("../icons/tray-macos.png"), image::ImageFormat::Png,
        ).map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?.to_rgba8();
        let (width, height) = image.dimensions();
        tray.icon(tauri::image::Image::new_owned(image.into_raw(), width, height))
            .icon_as_template(true)
    };
    #[cfg(not(target_os = "macos"))]
    let tray = {
        let icon = app.default_window_icon().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "default tray icon unavailable")
        })?;
        tray.icon(icon.clone())
    };
    let tray = tray.build(app)?;
    // Keep an owned handle for the entire application lifetime.
    app.manage(tray);
    Ok(())
}
pub(crate) mod residency;
pub(crate) fn activity(app:&AppHandle)->hachimi_core::lifecycle::Activity {
    let usb=app.state::<crate::usb_serial::UsbSerialManager>();
    hachimi_core::lifecycle::Activity {
        unsaved: !REASONS.lock().is_ok_and(|r|r.is_empty()) || PROMPT.load(Ordering::Acquire),
        transfer: crate::firmware_rollback::update_in_progress() || usb.transfer_in_progress(),
        recording: usb.capture_busy_for_ui() || crate::realtime_chat::status().active
            || !crate::active_device_voice_context().lock().is_ok_and(|ctx|ctx.is_none())
            || !crate::pc_audio_board_binding().lock().is_ok_and(|b|b.active_capture_id.is_none()),
        playback: crate::component_media::is_playing() || crate::component_audio::active_for_exit(),
        updating: crate::desktop_update::busy(),
    }
}
pub fn show_main(app:&AppHandle){ residency::restore(app,true); }
fn focus_main(app:&AppHandle){
    if let Some(window)=app.get_webview_window("main"){
        #[cfg(target_os="macos")]
        let _=app.set_activation_policy(tauri::ActivationPolicy::Regular);
        fit(app,false);
        let _=window.unminimize();
        let _=window.show();
        let _=window.set_focus();
    }
}
pub fn hide_main(app:&AppHandle)->bool{
    // AppIndicator can build successfully without a visible tray host. Until
    // Linux has a reliable restore/quit entry, closing retains the exit guards.
    if cfg!(target_os="linux"){return false;}
    if app.tray_by_id(TRAY_ID).is_none(){return false;}
    if !app.get_webview_window("main").is_some_and(|window|window.hide().is_ok()){return false;}
    #[cfg(target_os="macos")]
    let _=app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    residency::hidden(app);
    true
}

#[tauri::command]
pub fn set_exit_reasons(reasons:Vec<String>){
    if let Ok(mut state)=REASONS.lock(){*state=reasons.into_iter().take(30).map(|s|s.chars().take(120).collect()).collect();}
}
pub fn request_exit(app:&AppHandle)->bool{
    // Windows update handoff and a user choosing Quit both call app.exit(0).
    // Even a previously approved quit must not interrupt an installer.
    if crate::desktop_update::handing_off(){return false;}
    if crate::desktop_update::busy() {
        APPROVED.store(false, Ordering::Release);
        // This notice must not count as an unsaved task at update preflight.
        if !UPDATE_NOTICE.swap(true, Ordering::AcqRel) {
            app.dialog().message("客户端正在更新，请等待更新完成。您可以关闭主窗口，让更新在后台继续。")
                .title("更新尚未完成")
                .show(|_| UPDATE_NOTICE.store(false, Ordering::Release));
        }
        return true;
    }
    if APPROVED.load(Ordering::SeqCst){return false;}
    if PROMPT.load(Ordering::Acquire){return true;}
    let mut reasons=REASONS.lock().map(|s|s.clone()).unwrap_or_default();
    append_exit_reasons(&mut reasons, activity(app));
    if reasons.is_empty(){return false;}
    if !PROMPT.swap(true,Ordering::SeqCst){
        show_main(app);
        let handle=app.clone();
        app.dialog().message(format!("{}\n\n退出会中断以上任务或丢弃未保存修改。是否仍要退出？",reasons.join("\n")))
            .title("退出 Pet Manager？").kind(MessageDialogKind::Warning)
            .buttons(MessageDialogButtons::OkCancelCustom("仍然退出".into(),"继续使用".into()))
            .show(move |yes|{
                if yes{APPROVED.store(true,Ordering::SeqCst);}
                PROMPT.store(false,Ordering::SeqCst);
                if yes{handle.exit(0);}
            });
    }
    true
}
fn append_exit_reasons(reasons: &mut Vec<String>, active: hachimi_core::lifecycle::Activity) {
    if active.transfer { reasons.push("设备仍在传输数据，请勿中断固件或资源写入".into()); }
    if active.recording { reasons.push("录音或实时对话仍在进行".into()); }
    if active.playback { reasons.push("组件音频仍在播放，退出将停止播放".into()); }
}
fn fit_size(width:f64,height:f64,scale:f64,wanted:(f64,f64))->((f64,f64),(f64,f64)){
    let scale=if scale.is_finite()&&scale>0.0{scale}else{1.0};
    let width=(width/scale-32.0).max(320.0);
    let height=(height/scale-64.0).max(240.0);
    let min=(900.0f64.min(width),540.0f64.min(height));
    ((wanted.0.max(min.0).min(width),wanted.1.max(min.1).min(height)),min)
}
pub fn fit(app:&AppHandle,initial:bool){
    if let Some(window)=app.get_webview_window("main"){
        let visible=window.is_visible().unwrap_or(false);
        if let Ok(Some(monitor))=window.current_monitor(){
            let area=monitor.work_area();
            let wanted=if initial{(1200.0,760.0)}else{window.inner_size().map(|s|(s.width as f64/monitor.scale_factor(),s.height as f64/monitor.scale_factor())).unwrap_or((1200.0,760.0))};
            let (size,min)=fit_size(area.size.width as f64,area.size.height as f64,monitor.scale_factor(),wanted);
            let _=window.set_min_size(Some(tauri::LogicalSize::new(min.0,min.1)));
            let _=window.set_size(tauri::LogicalSize::new(size.0,size.1));
            if initial{let _=window.center();}
        }
        if initial||visible{let _=window.show();}
    }
}
#[cfg(test)]mod tests{use super::*;
    #[test]
    fn exit_protects_recording_but_not_idle() {
        use hachimi_core::lifecycle::Activity;
        let mut reasons = Vec::new();
        append_exit_reasons(&mut reasons, Activity::default());
        assert!(reasons.is_empty());
        append_exit_reasons(&mut reasons, Activity { recording: true, ..Default::default() });
        assert_eq!(reasons.len(), 1);
        assert!(reasons[0].contains("录音"));
    }
    #[test]fn high_dpi_windows_fit_work_area(){for scale in [1.0,1.25,1.5,2.0]{let(size,min)=fit_size(1366.0,728.0,scale,(1200.0,760.0));assert!(size.0*scale<1366.0);assert!(size.1*scale<728.0);assert!(min.0<=size.0&&min.1<=size.1);}}
    #[test]fn returning_to_low_dpi_keeps_size_above_minimum(){let(size,min)=fit_size(1920.0,1080.0,1.0,(600.0,350.0));assert_eq!(size,min);}
}

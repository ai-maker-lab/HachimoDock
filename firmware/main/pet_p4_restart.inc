/* A single controlled reboot at a time. Only main advances the capture state
 * with the model serialized. I/O stays on the existing storage/WASM workers.
 * Never use this gate for the watchdog or automatic failed-image rollback. */
enum { RS_IDLE, RS_OTA, RS_DIAGNOSTIC, RS_READY_OTA, RS_READY_DIAGNOSTIC,
       RS_CANCEL, RS_DIAGNOSTIC_FAILED, RS_SLEEP };
static atomic_uint restart_phase;
static atomic_bool restart_error;
static uint64_t restart_started;
static uint32_t restart_serial;
static bool restart_captured;

bool pet_restart_frozen(void) {
  unsigned phase=atomic_load(&restart_phase);
  return phase!=RS_IDLE&&phase!=RS_DIAGNOSTIC_FAILED;
}
bool pet_restart_failed(void){return atomic_load(&restart_error);}

static void restart_release(void) {
  if(restart_captured){
    pet_app_store_drain(false);
    pet_p4_wasm_checkpoint_release(restart_serial);
    restart_captured=false;
  }
  restart_started=0;
}
void pet_restart_cancel_ota(void){
  unsigned phase=atomic_load(&restart_phase);
  while((phase==RS_OTA||phase==RS_READY_OTA)&&
        !atomic_compare_exchange_weak(&restart_phase,&phase,RS_CANCEL)){}
}
bool pet_restart_prepare_ota(void){
  unsigned idle=RS_IDLE;
  if(!atomic_compare_exchange_strong(&restart_phase,&idle,RS_OTA))return false;
  const int64_t until=esp_timer_get_time()+2800000;
  while(esp_timer_get_time()<until){
    unsigned phase=atomic_load(&restart_phase);
    if(phase==RS_READY_OTA)return true;
    if(phase!=RS_OTA)return false;
    vTaskDelay(pdMS_TO_TICKS(10)+1);
  }
  pet_restart_cancel_ota();
  return false;
}
pet_restart_result_t pet_restart_diagnostic_poll(void){
  unsigned phase=atomic_load(&restart_phase);
  if(phase==RS_READY_DIAGNOSTIC)return PET_RESTART_READY;
  if(phase==RS_DIAGNOSTIC_FAILED){
    atomic_store(&restart_phase,RS_IDLE);
    return PET_RESTART_ERROR;
  }
  if(phase==RS_IDLE)atomic_compare_exchange_strong(&restart_phase,&phase,RS_DIAGNOSTIC);
  return PET_RESTART_WAIT;
}
static bool restart_step(uint64_t now){
  unsigned phase=atomic_load(&restart_phase);
  /* Deep sleep resets the CPU too. Use the existing save/WASM barrier,
   * keeping OTA and diagnostics mutually exclusive with a sleep attempt. */
  static uint64_t wake, retry_after;
  if(phase==RS_IDLE){
    if(now<retry_after || !(wake=pet_sleep_schedule_due(now)) || !sleep_hardware_idle(now))return false;
    if(!atomic_compare_exchange_strong(&restart_phase,&phase,RS_SLEEP))return false;
    phase=RS_SLEEP;
  }
  if(phase==RS_DIAGNOSTIC_FAILED)return false;
  if(phase==RS_CANCEL){
    restart_release();
    atomic_store(&restart_error,true);
    atomic_store(&restart_phase,RS_IDLE);
    return false;
  }
  if(phase==RS_READY_OTA||phase==RS_READY_DIAGNOSTIC)return true;
  if(!restart_started){
    restart_started=now;
    if(++restart_serial>=UINT32_C(0x80000000))restart_serial=1;
    atomic_store(&restart_error,false);
  }
  if(!restart_captured&&!pet_p4_miniapp_storage_busy()&&pet_p4_miniapp_checkpoint()){
    pet_p4_wasm_checkpoint_request(restart_serial);
    pet_app_store_drain(true);
    restart_captured=true;
  }
  if(restart_captured&&pet_p4_wasm_checkpoint_ready(restart_serial)&&pet_app_store_seal_if_clean()){
    if(phase==RS_SLEEP){
      if(sleep_hardware_idle(now))pet_sleep_schedule_enter(wake);
      /* A changed clock, a busy peripheral or timer failure returns here. */
      restart_release();
      atomic_store(&restart_phase,RS_IDLE);
      return false;
    }
    unsigned ready=phase==RS_OTA?RS_READY_OTA:RS_READY_DIAGNOSTIC;
    atomic_compare_exchange_strong(&restart_phase,&phase,ready);
    return true;
  }
  if(now-restart_started>=2500){
    restart_release();
    atomic_store(&restart_error,true);
    if(phase==RS_SLEEP)retry_after=now+60000;
    atomic_store(&restart_phase,phase==RS_DIAGNOSTIC?RS_DIAGNOSTIC_FAILED:RS_IDLE);
    return false;
  }
  return true;
}

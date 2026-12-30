/* The paired catalog snapshots are the commit point. One durable intent is
 * enough because STORAGE_WORK serializes all membership changes. Never
 * authorize deletion using just an ID (a later package can reuse it). */
enum { RETIRE_REPLACE=1, RETIRE_PRESERVE, RETIRE_ERASE, RETIRE_BATCH };
typedef struct {
  uint32_t magic,base,next,checksum;
  uint64_t removed_slots;
  uint8_t kind,slot,bank,package;
  char id[48];
} catalog_intent_t;
#define RETIRE_MAGIC UINT32_C(0x50525431)

static bool catalog_intent_write(const catalog_intent_t *record){
  nvs_handle_t nvs;
  if(nvs_open("p4_widgets",NVS_READWRITE,&nvs)!=ESP_OK)return false;
  esp_err_t status=record?nvs_set_blob(nvs,"retire",record,sizeof(*record)):
      nvs_erase_key(nvs,"retire");
  if(!record&&status==ESP_ERR_NVS_NOT_FOUND)status=ESP_OK;
  if(status==ESP_OK)status=nvs_commit(nvs);
  nvs_close(nvs);
  return status==ESP_OK;
}
static bool catalog_intent_clear(void){
  if(catalog_intent_write(NULL))return true;
  g_catalog_recovery_blocked=true;
  return false;
}
static bool catalog_intent_prepare(unsigned kind,const miniapp_catalog_item_t *item,
                                   uint64_t removed_slots){
  if(g_catalog_recovery_blocked||g_catalog_sequence==UINT32_MAX)return false;
  if(!pet_p4_wasm_hold_guests())return false;
  catalog_guests_held=true;
  catalog_intent_t record={.magic=RETIRE_MAGIC,.kind=kind,.base=g_catalog_sequence,
    .next=g_catalog_sequence+1,.bank=g_catalog_file_generation==0?1:0,
    .removed_slots=removed_slots};
  if(item){
    record.slot=item->slot;
    record.package=item->package_generation;
    record.checksum=item->widget_checksum;
    copy_utf8(record.id,sizeof record.id,item->widget_id);
  }
  if(catalog_intent_write(&record))return true;
  /* Even commit failure can follow a durable NVS write. No catalog write
   * has started, so clearing here is safe. */
  (void)catalog_intent_clear();
  return false;
}
static void catalog_intent_abort(void){
  if(!g_catalog_recovery_blocked)(void)catalog_intent_clear();
}

static bool retire_services(unsigned slot,const char *id,const miniapp_catalog_item_t *replacement){
  (void)slot;(void)id;
#if PET_P4_EVENTS
  if(!local_alarm_retire(slot,id,replacement))return false;
#endif
  if(replacement)return true;
#if PET_COMPONENT_NETWORK_ENABLED
  if(!pet_net_device_forget(id))return false;
#endif
#if PET_P4_SCOPED_WRITE
  if(!pet_private_retire_component(id))return false;
#endif
  /* Single and batch deletes, including recovery after a power loss, reach
   * this point only after durable removal. Keep the intent if NVS fails. */
  return pet_boot_target_removed(id);
}

/* A failed loader could mean I/O or allocation failure. Discard a pre-commit
 * intent only on a confirmed missing or torn bank. A valid first JSON object
 * may be followed by stale bytes from an interrupted truncate. */
static bool catalog_intent_torn(const char *path){
  struct stat st;
  if(stat(path,&st)!=0)return errno==ENOENT;
  size_t len=0;
  char *bytes=calloc(1,MINIAPP_CATALOG_JSON_MAX);
  if(!bytes)return false;
  bool read_ok=read_binary_file(path,(uint8_t*)bytes,MINIAPP_CATALOG_JSON_MAX-1,&len);
  bool torn=read_ok;
  if(read_ok){
    unsigned depth=0;
    bool quoted=false;
    for(size_t i=0;i<len;i++){
      char c=bytes[i];
      if(quoted&&c=='\\'){i++;continue;}
      if(c=='"')quoted=!quoted;
      if(quoted)continue;
      if(c=='{')depth++;
      if(c=='}'&&depth&&!--depth){
#if PET_P4_COMMIT_LEAN_IO
        torn=!catalog_check_verify(bytes,i+1);
#else
        torn=false;
#endif
        break;
      }
    }
  }
  free(bytes);
  return torn;
}

static bool catalog_intent_recover(const miniapp_catalog_snapshot_t *latest,
                                    const miniapp_catalog_snapshot_t *prior){
  nvs_handle_t nvs;
  esp_err_t result=nvs_open("p4_widgets",NVS_READONLY,&nvs);
  if(result!=ESP_OK)return result==ESP_ERR_NVS_NOT_FOUND;
  catalog_intent_t log={0};size_t bytes=sizeof log;
  result=nvs_get_blob(nvs,"retire",&log,&bytes);
  nvs_close(nvs);
  if(result==ESP_ERR_NVS_NOT_FOUND)return true;
  if(result!=ESP_OK||bytes!=sizeof log||log.magic!=RETIRE_MAGIC||log.bank>1||
     log.kind<RETIRE_REPLACE||log.kind>RETIRE_BATCH||!log.next||log.base+1!=log.next||
     !memchr(log.id,0,sizeof log.id)||!latest)return false;
  if(latest->sequence==log.base&&latest->file_generation!=log.bank){
    /* The pre-commit generation won boot. Verify the other bank was not
     * temporarily unreadable before retiring the intent for an old catalog. */
    if(!prior||!prior->parsed){
      char path[48];
      catalog_snapshot_path(log.bank,false,path,sizeof path);
      if(!catalog_intent_torn(path))return false;
    }
    return catalog_intent_clear();
  }
  if(latest->sequence!=log.next||latest->file_generation!=log.bank)return false;
  pet_storage_scope_t scope __attribute__((cleanup(storage_scope_finish)))={0};
  if(!storage_scope_begin(&scope,false))return false;
  if(log.kind==RETIRE_BATCH){
    if(!prior||!prior->parsed||prior->sequence!=log.base)return false;
    uint64_t missing=log.removed_slots;
    for(size_t i=0;i<prior->count;i++){
      const miniapp_catalog_item_t *old=&prior->items[i];
      uint64_t bit=UINT64_C(1)<<old->slot;
      if(!(missing&bit))continue;
      if(catalog_find(latest->items,latest->count,old->widget_id)>=0||
         !retire_services(old->slot,old->widget_id,NULL))return false;
      missing&=~bit;
    }
    if(missing)return false;
  }else{
    if(!safe_widget_id(log.id)||log.slot>=PET_P4_MINIAPP_CATALOG_MAX)return false;
    int at=catalog_find(latest->items,latest->count,log.id);
    if(log.kind==RETIRE_REPLACE){
      if(at<0)return false;
      const miniapp_catalog_item_t *target=&latest->items[at];
      if(target->slot!=log.slot||target->package_generation!=log.package||
         target->widget_checksum!=log.checksum)return false;
      if(!retire_services(log.slot,log.id,target))return false;
    }else{
      if(at>=0)return false;
      for(size_t i=0;i<latest->count;i++)if(latest->items[i].slot==log.slot)return false;
      if(!retire_services(log.slot,log.id,NULL))return false;
      if(log.kind==RETIRE_ERASE&&
          (!pet_app_store_forget_with_lease(log.id,g_storage_resource_lease)||
           !pet_p4_wasm_forget_save(log.id)||!pet_component_vault_forget(log.id)))return false;
    }
  }
  return catalog_intent_clear();
}

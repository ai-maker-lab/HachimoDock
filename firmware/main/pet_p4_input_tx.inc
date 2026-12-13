/* Single producer (main) and single consumer (protocol). The producer
 * publishes a complete turn with release semantics after dropping the model
 * lock. Unpublished data stays private even if the worker is already awake.
 * Monotonic byte counters wrap naturally because capacity divides 2^32. */
enum { INPUT_TX_BYTES=128*1024, INPUT_TX_RESERVE=16384, INPUT_TX_LINE=8192 };
static EXT_RAM_BSS_ATTR char input_tx_bytes[INPUT_TX_BYTES],input_tx_line[INPUT_TX_LINE];
static unsigned input_tx_end;
static atomic_uint input_tx_consumed,input_tx_published;
static atomic_bool input_tx_wake;
static TaskHandle_t input_tx_owner;
static bool input_tx_collecting;
static _Atomic unsigned input_tx_dropped,input_tx_stale,input_tx_max_us;
static _Atomic unsigned input_tx_times[10],input_frame_times[10];
static const uint32_t input_time_bounds[9]={1000,2000,4000,8000,16000,33000,50000,66000,100000};
static void record_latency(_Atomic unsigned *histogram,uint32_t us){
  unsigned bin=0;
  while(bin<9&&us>input_time_bounds[bin])bin++;
  atomic_fetch_add(&histogram[bin],1);
}
static int input_p99(_Atomic unsigned *histogram){
  uint64_t count=0,seen=0;
  unsigned values[10];
  for(unsigned i=0;i<10;i++){values[i]=atomic_load(&histogram[i]);count+=values[i];}
  if(!count)return 0;
  for(unsigned i=0;i<9;i++){
    seen+=values[i];
    if(100*seen>=99*count)return (int)input_time_bounds[i];
  }
  return -1; /* overflow bin, >100 ms */
}
void pet_p4_input_tx_observe(cJSON *runtime){
  cJSON_AddNumberToObject(runtime,"inputTxDropped",atomic_load(&input_tx_dropped));
  cJSON_AddNumberToObject(runtime,"inputTxStaleRoutes",atomic_load(&input_tx_stale));
  cJSON_AddNumberToObject(runtime,"inputTxMaxUs",atomic_load(&input_tx_max_us));
  cJSON_AddNumberToObject(runtime,"inputTxP99UpperUs",input_p99(input_tx_times));
  cJSON_AddNumberToObject(runtime,"frameGapP99UpperUs",input_p99(input_frame_times));
}
static void input_frame_start(void){
  static int64_t last;
  int64_t now=esp_timer_get_time();
  if(last&&now>=last)record_latency(input_frame_times,pet_protocol_duration(now-last));
  last=now;
}

typedef struct {
  void *native;
  bool jtag;
#if PET_P4_HAS_BLE
  uint32_t ble;
#endif
#if PET_P4_SERIAL_CONTROL_NEGOTIATED
  unsigned uart_epoch,jtag_epoch;
#endif
} input_routes_t;
typedef struct {input_routes_t routes;unsigned length;} input_record_t;
static void input_tx_copy(unsigned pos,void *data,size_t n,bool write){
  pos%=INPUT_TX_BYTES;
  size_t first=INPUT_TX_BYTES-pos;
  if(first>n)first=n;
  if(write){
    memcpy(input_tx_bytes+pos,data,first);
    if(n>first)memcpy(input_tx_bytes,(char*)data+first,n-first);
  }else{
    memcpy(data,input_tx_bytes+pos,first);
    memset(input_tx_bytes+pos,0,first);
    if(n>first){
      memcpy((char*)data+first,input_tx_bytes,n-first);
      memset(input_tx_bytes,0,n-first);
    }
  }
}
static void input_tx_begin(void){
  input_tx_collecting=true;
  input_tx_end=atomic_load(&input_tx_published);
}
static bool input_tx_append(const char *line,bool decision){
  size_t n=strlen(line)+1;
  bool touch=strstr(line,"\"control\":\"screen.touch\"")!=NULL;
  unsigned used=input_tx_end-atomic_load(&input_tx_consumed);
  /* Keep two complete records for approval and voice decisions. The actual
   * enqueue result, not the reserve, authorizes consuming the pending state. */
  size_t reserve=decision?0:2*(INPUT_TX_LINE+sizeof(input_record_t))+(touch?INPUT_TX_RESERVE:0);
  if(n>INPUT_TX_LINE||used+sizeof(input_record_t)+n>INPUT_TX_BYTES-reserve){
    atomic_fetch_add(&input_tx_dropped,1);return false;
  }
  input_record_t item={.length=n};
  item.routes.native=pet_p4_native_usb_route_snapshot();
  item.routes.jtag=usb_protocol_seen();
#if PET_P4_HAS_BLE
  item.routes.ble=pet_p4_ble_link_ready()?pet_p4_ble_link_epoch():0;
#endif
#if PET_P4_SERIAL_CONTROL_NEGOTIATED
  item.routes.uart_epoch=pet_control_session_epoch(&g_uart_route);
  item.routes.jtag_epoch=pet_control_session_epoch(&g_usb_serial_jtag_route);
#endif
  input_tx_copy(input_tx_end,&item,sizeof item,true);
  input_tx_end+=sizeof item;
  input_tx_copy(input_tx_end,(void*)line,n,true);
  input_tx_end+=n;
  return true;
}
static void input_tx_capture(const char *line,void *ctx){
  if(!line)return;
  if(ctx||xTaskGetCurrentTaskHandle()!=input_tx_owner||!input_tx_collecting){
    transport_send_line(line,ctx);
    return;
  }
  (void)input_tx_append(line,false);
}
bool pet_p4_input_try_decision(pet_p4_send_line_fn send_line,void *ctx,const char *line){
  return line&&line[0]&&send_line==input_tx_capture&&!ctx&&
    xTaskGetCurrentTaskHandle()==input_tx_owner&&input_tx_collecting&&input_tx_append(line,true);
}
static void input_tx_flush(void){
  input_tx_collecting=false;
  if(input_tx_end==atomic_load(&input_tx_published))return;
  atomic_store(&input_tx_published,input_tx_end);
  /* A full request queue is already a wakeup. No event is stored in this token. */
  if(!atomic_exchange(&input_tx_wake,true)){
    pet_p4_protocol_request_t token={.input_wake=true};
    if(xQueueSend(g_protocol_queue,&token,0)!=pdTRUE)atomic_store(&input_tx_wake,false);
  }
}
static bool input_tx_process_one(void){
  unsigned pos=atomic_load(&input_tx_consumed);
  if(pos==atomic_load(&input_tx_published))return false;
  input_record_t item;
  input_tx_copy(pos,&item,sizeof item,false);
  pos+=sizeof item;
  input_tx_copy(pos,input_tx_line,item.length,false);
  atomic_store(&input_tx_consumed,pos+item.length);
  int64_t start=esp_timer_get_time();
  bool uart=true,jtag=item.routes.jtag&&usb_protocol_seen();
#if PET_P4_SERIAL_CONTROL_NEGOTIATED
  uart=item.routes.uart_epoch==pet_control_session_epoch(&g_uart_route);
  jtag=jtag&&item.routes.jtag_epoch==pet_control_session_epoch(&g_usb_serial_jtag_route);
#endif
  bool stale=!uart||(!jtag&&item.routes.jtag);
  if(uart)transport_send_line(input_tx_line,(void*)&g_uart_route);
  if(jtag)transport_send_line(input_tx_line,(void*)&g_usb_serial_jtag_route);
  if(item.routes.native){
    if(pet_p4_native_usb_route_current(item.routes.native))
      pet_p4_native_usb_send_json_line(input_tx_line,item.routes.native);
    else stale=true;
  }
#if PET_P4_HAS_BLE
  if(item.routes.ble){
    if(item.routes.ble==pet_p4_ble_link_epoch())pet_p4_ble_send_line_epoch(input_tx_line,item.routes.ble);
    else stale=true;
  }
#endif
  if(stale)atomic_fetch_add(&input_tx_stale,1);
  memset(input_tx_line,0,item.length);
  unsigned elapsed=pet_protocol_duration(esp_timer_get_time()-start);
  record_latency(input_tx_times,elapsed);
  if(elapsed>atomic_load(&input_tx_max_us))atomic_store(&input_tx_max_us,elapsed);
  return atomic_load(&input_tx_consumed)!=atomic_load(&input_tx_published);
}

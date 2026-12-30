"""Production PTT negotiation, parser and serial TX with only driver IO replaced."""
from pathlib import Path
import subprocess

from p4_control_integrity_test import _c_function, actual_serial_tx_source

ROOT = Path(__file__).resolve().parents[1]


def test_negotiated_button_transport_replay_and_short_writes(tmp_path):
    main = ROOT / 'main'
    protocol = (main / 'pet_p4_protocol.c').read_text()
    source = actual_serial_tx_source().split('int main(void){', 1)[0]
    # Keep the real USB/UART functions, IO mutex and line storage.
    marker = 'static int g_transport_mutex=1;'
    source = source.replace(marker, '''
#include "pet_p4_control_session.h"
#include "pet_p4_ptt_transport.h"
#include "cJSON.h"
#include <stdatomic.h>
#include <math.h>
static const pet_p4_transport_route_t g_uart_route=PET_P4_TRANSPORT_UART;
static const pet_p4_transport_route_t g_usb_serial_jtag_route=PET_P4_TRANSPORT_USB_SERIAL_JTAG;
static bool final_lf_failed;
''' + marker)
    source = source.replace('if(fail_prefix&&length>1)', '''
 if(final_lf_failed && length == 1 && *data=='\\n'){final_lf_failed=false;return 0;}
 if(fail_prefix&&length>1)''')
    source += r'''
#include "pet_p4_ptt_transport.inc"
static unsigned retries;
static bool pet_p4_audio_ptt_retry(pet_p4_send_line_fn send, void *ctx, const char *stream,
                                   uint32_t seq, uint32_t count, bool end) {
 assert(send==transport_send_line && ctx==&g_uart_route && !strcmp(stream,"1234567890abcdef"));
 if(end)assert(!seq&&!count);else assert(seq==18&&count==8);
 retries++; return true;
}
'''
    for name in ['json_string', 'json_bounded_u64', 'ptt_retry', 'ptt_opt_in']:
        source += _c_function(protocol, name) + '\n'
    source += r'''
#define PTT_REQ "{\"pttStream\":\"1234567890abcdef\",\"boardDeviceId\":\"b\",\"seq\":18,\"count\":8,\"end\":false}"
int main(void){
 void *uart=(void*)&g_uart_route, *jtag=(void*)&g_usb_serial_jtag_route;
 const char *nonce1="0123456789abcdef0123456789abcdef", *nonce2="1123456789abcdef0123456789abcdef";
 const char *body="!P2:0123456789abcd";
 cJSON *ack=cJSON_Parse("{\"desktopDeviceId\":\"d\",\"usbPtt\":\"p4-ptt-v2\"}");
 assert(ack && ptt_opt_in(ack));
 cJSON_AddStringToObject(ack,"usbPtt","other");assert(!ptt_opt_in(ack));
 cJSON_Delete(ack);
 assert(pet_control_sessions_init(uart,jtag));
 pet_p4_ptt_bind(transport_send_line,uart,true,false);
 assert(!pet_p4_ptt_epoch(transport_send_line,uart)); /* plain host */
 assert(pet_control_session_negotiate(uart,true,PET_CONTROL_INTEGRITY_ENGINE,nonce1));
 pet_p4_ptt_bind(transport_send_line,uart,true,false);
 uint32_t epoch=pet_p4_ptt_epoch(transport_send_line,uart);
 assert(epoch && !pet_p4_ptt_epoch(transport_send_line,jtag));
 assert(!pet_p4_ptt_epoch(transport_send_line,NULL));
 assert(!pet_p4_ptt_epoch(pet_p4_native_usb_send_json_line,uart));
 assert(!pet_p4_ptt_epoch(transport_send_audio_line,uart));
 assert(!pet_p4_ptt_send(transport_send_line,uart,epoch,"bad"));
 reset();
 assert(pet_p4_ptt_send(transport_send_line,uart,epoch,body));
 assert(!strcmp(wire[0],"!P2:0123456789abcd\n")&&!used[1]&&!native_calls&&!drains[0]);
 reset();
 assert(pet_p4_ptt_send(transport_send_line,uart,epoch,"{}"));
 assert(!strncmp(wire[0],"!P4C1:00002:",12)&&!strcmp(wire[0]+21,"{}\n"));
 reset();fail_prefix=true;
 assert(!pet_p4_ptt_send(transport_send_line,uart,epoch,"{}"));
 assert(used[0]==8 && !memcmp(wire[0],"!P4C1:0\n",8)); /* body suppressed */
 reset();fail_prefix=true;
 assert(!pet_p4_ptt_send(transport_send_line,uart,epoch,body));
 assert(used[0]==8 && !memcmp(wire[0],"!P2:012\n",8));
 reset();final_lf_failed=true;
 assert(!pet_p4_ptt_send(transport_send_line,uart,epoch,body));
 assert(pet_p4_ptt_send(transport_send_line,uart,epoch,body));
 assert(!strcmp(wire[0],"!P2:0123456789abcd\n!P2:0123456789abcd\n"));
 cJSON *stats=cJSON_CreateObject();pet_p4_ptt_tx_diagnostics(stats);
 assert(cJSON_GetNumberValue(cJSON_GetObjectItem(stats,"pttTxLines"))==6);
 assert(cJSON_GetNumberValue(cJSON_GetObjectItem(stats,"pttTxFailures"))==3);
 assert(cJSON_GetNumberValue(cJSON_GetObjectItem(stats,"pttTxShortWrites"))==2);
 cJSON_Delete(stats);
 cJSON *p=cJSON_Parse(PTT_REQ);
 assert(ptt_retry(p,"b",transport_send_line,uart));
 assert(!ptt_retry(p,"wrong",transport_send_line,uart));
 assert(!ptt_retry(p,"b",transport_send_line,jtag));
 cJSON *count=cJSON_GetObjectItem(p,"count"),*seq=cJSON_GetObjectItem(p,"seq");
 cJSON_SetNumberValue(seq,2047);assert(!ptt_retry(p,"b",transport_send_line,uart));
 cJSON_SetNumberValue(seq,-1);assert(!ptt_retry(p,"b",transport_send_line,uart));
 cJSON_SetNumberValue(seq,0);cJSON_SetNumberValue(count,9);
 assert(!ptt_retry(p,"b",transport_send_line,uart));
 cJSON_SetNumberValue(count,0);assert(!ptt_retry(p,"b",transport_send_line,uart));
 cJSON_ReplaceItemInObject(p,"end",cJSON_CreateTrue());
 assert(ptt_retry(p,"b",transport_send_line,uart));
 cJSON_ReplaceItemInObject(p,"pttStream",cJSON_CreateString("0000000000000000"));
 assert(!ptt_retry(p,"b",transport_send_line,uart));
 cJSON_Delete(p);assert(retries==2);
 pet_p4_ptt_bind(transport_send_line,uart,true,false);
 assert(epoch==pet_p4_ptt_epoch(transport_send_line,uart));
 assert(pet_control_session_negotiate(uart,true,PET_CONTROL_INTEGRITY_ENGINE,nonce2));
 pet_p4_ptt_bind(transport_send_line,uart,true,false);
 assert(!pet_p4_ptt_send(transport_send_line,uart,epoch,body));
 assert(pet_control_session_negotiate(jtag,true,PET_CONTROL_INTEGRITY_ENGINE,nonce2));
 pet_p4_ptt_bind(transport_send_line,jtag,true,false);
 assert(!pet_p4_ptt_epoch(transport_send_line,uart));
 epoch=pet_p4_ptt_epoch(transport_send_line,jtag);assert(epoch);
 reset();assert(pet_p4_ptt_send(transport_send_line,jtag,epoch,body));
 assert(!used[0]&&!strcmp(wire[1],"!P2:0123456789abcd\n")&&!drains[1]&&!native_calls);
 pet_p4_ptt_bind(transport_send_line,jtag,false,false);
 assert(!pet_p4_ptt_send(transport_send_line,jtag,epoch,body));
 assert(!locks&&takes==gives); return 0;
}
'''
    c = tmp_path / 'ptt_transport.c'
    c.write_text(source)
    exe = tmp_path / 'ptt_transport'
    # Expose the real strnlen declaration when glibc is in strict C11 mode.
    cc = ['cc', '-std=c11', '-D_POSIX_C_SOURCE=200809L', '-Wall', '-Wextra', '-Werror', '-fsanitize=address,undefined',
          '-I', str(main), '-I', str(ROOT / 'tests/vendor/cjson')]
    vendor = tmp_path / 'cjson.o'
    subprocess.run([*cc, '-Wno-deprecated-declarations', '-c', str(ROOT / 'tests/vendor/cjson/cJSON.c'),
                    '-o', str(vendor)], check=True)
    subprocess.run([*cc, '-DPET_P4_SERIAL_CONTROL_INTEGRITY=1', '-DPET_P4_SERIAL_CONTROL_NEGOTIATED=1',
                    '-DPET_P4_HELLO_ASYNC=1', str(c), str(main / 'pet_p4_control_session.c'),
                    str(main / 'pet_p4_transport_audit.c'), str(vendor), '-lm', '-o', str(exe)], check=True)
    subprocess.run([str(exe)], check=True, timeout=10)

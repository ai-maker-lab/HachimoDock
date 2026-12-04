#include "hachi.h"
#include "wire.h"
#include <stddef.h>
void *memset(void *dst, int value, size_t n) {
  unsigned char *bytes = dst;
  while(n--) *bytes++ = (unsigned char)value;
  return dst;
}
#define SITE "community.hachimodock.invalid"
#define HTTPS "https://" SITE
#define WSS "wss://" SITE
#define API "/api/v1/mailbox/"
static const char *const phrases[18] = {
 "想你了","抱一抱","忙完找你","今天辛苦啦","早点休息","收到啦",
 "吃饭了吗","记得喝水","晚安","早上好","一起加油","等你回来",
 "在做什么","我到家啦","出门啦","好开心","给你点赞","有空聊聊"
};
static const char alphabet[]=" ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
typedef enum {HOME, INVITATION, JOIN, WRITE, HISTORY, SETTINGS, FAVORITES, NAME, UNLINK, RESET} page_t;
typedef enum {NONE, IDENTITY, POLL, INVITE, JOIN_PEER, CANCEL, SEAL, SEND, OPEN, ACK, REMOVE, ERASE} op_t;
static page_t page;
static op_t pending;
static int reset_pending;
static int request, focus, digit, have_pair, online, wss_connected, wss_request;
static unsigned poll_in, reopen_in, invite_left, cooldown, favorites, draft_favorites;
static unsigned history, history_count, last_tag, quiet;
static int phrase, last_received=-1;
static char nickname[7]="PET", edit_name[7], code[11]="0000000000", invitation[11];
static char local_key[45], peer_key[45], pair_id[33], sent_id[33], message_id[33];
static char received_from[7], outgoing[385], incoming[385];
static char reply_pair[33], reply_source[33];
static char pending_reply_pair[33], pending_reply_source[33];
static int reply_ticket, reply_requested;
static void tick(unsigned elapsed);
static const char *notice="正在打开信箱";
static char event[512], response[2048];

static unsigned clamp_dt(unsigned left,unsigned delta){return left>delta?left-delta:0;}
static int selected_count(unsigned mask){int c=0;for(int i=0;i<18;++i)c+=(mask>>i)&1;return c;}
static int selected_phrase(int index) {
  for(int i=0;i<18;++i)if(favorites&(1u<<i)){if(!index--)return i;}
  return 0;
}
static int letter(char c) {
  for(int i=0;alphabet[i];++i)if(alphabet[i]==c)return i;
  return 0;
}
static void store_name(const char *name) {
  for(int half=0;half<2;++half) {
    int value=0;for(int i=0;i<3;++i){unsigned pos=(unsigned)(half*3+i);
      if(pos<length(name))value|=letter(name[pos])<<(6*i);
    }
    hachi_save(1+half,value);
  }
}
static void enter(page_t next){page=next;focus=0;digit=0;}
static void queue(message_t *m,op_t action) {
  int id=submit(m);
  if(id>0){pending=action;request=id;}
  else {notice="网络暂不可用";poll_in=5000;}
}
static void object_string(message_t *m,const char *key,const char *s) {
  if(m->used>1)put(m,',');
  quoted(m,key);put(m,':');quoted(m,s);
}
static void post(const char *endpoint,message_t *body,op_t action) {
  message_t m={0};
  if(body->failed){notice="信件格式有误";return;}
  add(&m,"{\"op\":\"http\",\"origin\":\"" HTTPS "\",\"method\":\"POST\",\"path\":\"" API);
  add(&m,endpoint);
  add(&m,"\",\"headers\":{\"Content-Type\":\"application/json\"},\"authorization\":{\"credential\":\"!box\",\"prefix\":\"Bearer \"},\"body\":");
  quoted(&m,body->value);put(&m,'}');queue(&m,action);
}
static void control(op_t action) {
  message_t body={0};put(&body,'{');
  if(action==INVITE || action==JOIN_PEER)object_string(&body,"publicKey",local_key);
  if(action==JOIN_PEER)object_string(&body,"code",code);
  if(action==REMOVE || action==ACK || action==SEND)object_string(&body,"pair",pair_id);
  if(action==ACK || action==SEND)object_string(&body,"id",message_id);
  if(action==SEND){
    object_string(&body,"envelope",outgoing);add(&body,",\"previousId\":");
    if(sent_id[0])quoted(&body,sent_id);else add(&body,"null");
  }
  put(&body,'}');
  const char *endpoint=action==POLL?"poll":action==INVITE?"invite":action==JOIN_PEER?"join":
    action==ACK?"ack":action==SEND?"send":action==REMOVE?"unlink":"cancel";
  post(endpoint,&body,action);
}
static void box(op_t action) {
  message_t m={0};put(&m,'{');
  object_string(&m,"op", action==IDENTITY?"box.public":action==ERASE?"box.erase":action==SEAL?"box.seal":"box.open");
  object_string(&m,"origin",HTTPS);
  if(action!=IDENTITY && action!=ERASE){
    object_string(&m,"peerKey",peer_key);object_string(&m,"pair",pair_id);object_string(&m,"id",message_id);
    if(action==SEAL){
      char text[12]={(char)('0'+phrase/10),(char)('0'+phrase%10),'/'};
      copy(text+3,sizeof text-3,nickname);object_string(&m,"text",text);
    } else object_string(&m,"envelope",incoming);
  }
  put(&m,'}');queue(&m,action);
}
static void fresh_id(void) {
  const char hex[]="0123456789abcdef";
  for(int i=0;i<4;++i){uint32_t bits=hachi_random_u32();
    for(int j=0;j<8;++j){message_id[8*i+j]=hex[bits&15];bits>>=4;}}
  message_id[32]=0;
}
static unsigned delivery_tag(void) {
  unsigned h=2166136261u;
  for(int i=0;i<32;++i){h=(h^(unsigned char)pair_id[i])*16777619u;h=(h^(unsigned char)message_id[i])*16777619u;}
  return h;
}
static void close_socket(void) {
  if(wss_connected || wss_request){
    const char *cmd="{\"op\":\"wss.close\",\"origin\":\"" WSS "\"}";
    hachi_service_submit(cmd,length(cmd));
  }
  wss_connected=0;
  wss_request=0;
}
static void connected(int paired) {
  if(!paired && have_pair){
    close_socket();
    enter(HOME);
  }
  if(!paired){reply_ticket=reply_requested=0;pair_id[0]=0;peer_key[0]=0;sent_id[0]=0;online=0;}
  if(paired && !have_pair){invite_left=0;invitation[0]=0;enter(HOME);notice="已配对";}
  have_pair=paired;
}
static void finish(op_t op,int status,const char *body) {
  if(op==ERASE && status==204){
    for(int i=0;i<6;++i)hachi_save(i,i==0?63:i==1?-1:0);
    copy(nickname,sizeof nickname,"PET");
    favorites=63; history=history_count=last_tag=quiet=0; last_received=-1;
    local_key[0]=peer_key[0]=received_from[0]=invitation[0]=0;
    incoming[0]=outgoing[0]=message_id[0]=0;
    copy(code,sizeof code,"0000000000");
    invite_left=cooldown=0;
    reset_pending=0; connected(0); enter(HOME);
    notice="信箱数据已清除";poll_in=3000;return;
  }
  if(status!=200) {
    reset_pending=0;
    if(status==429){notice="刚发过一封，稍后再发";cooldown=30000;}
    else if(op==JOIN_PEER && status==404)notice="配对码无效或已过期";
    else if(op==SEND && status<0)notice="发送结果待确认";
    else if(op==OPEN)notice="信件校验失败";
    else notice=status<0?"暂时无法连接":"操作未完成";
    poll_in=5000;return;
  }
  switch(op){
    case IDENTITY:
      if(length(body)==44){copy(local_key,sizeof local_key,body);poll_in=0;notice="正在检查配对";}
      else{notice="身份不可用";poll_in=5000;}break;
    case INVITE:
      if(string_field(body,"code",invitation,sizeof invitation) && length(invitation)==10){
        invite_left=600000;enter(INVITATION);notice="配对码十分钟有效";poll_in=1200;
      }break;
    case JOIN_PEER:case REMOVE:case CANCEL:
      if(op!=JOIN_PEER){invitation[0]=0;invite_left=0;}
      if(reset_pending){
        connected(0);close_socket();box(ERASE);
        if(pending!=ERASE){reset_pending=0;notice="清除未完成，请重试";}
        break;
      }
      if(op==REMOVE)connected(0);
      enter(HOME);notice=op==REMOVE?"已解除配对":op==CANCEL?"已取消邀请":"正在确认配对";
      poll_in=0;break;
    case POLL:{
      if(!is_true(body,"paired")){
        connected(0);poll_in=invite_left?1800:15000;if(!invite_left)notice="选择生成或填写配对码";break;
      }
      char pair[33], peer[45];if(!string_field(body,"pair",pair,sizeof pair)||!hexid(pair)||
        !string_field(body,"peerKey",peer,sizeof peer)||length(peer)!=44){notice="配对信息不完整";break;}
      copy(pair_id,sizeof pair_id,pair);copy(peer_key,sizeof peer_key,peer);connected(1);
      online=is_true(body,"peerOnline");
      if(!string_field(body,"lastSentId",sent_id,sizeof sent_id) || !hexid(sent_id))sent_id[0]=0;
      const char *msg=member(body,"message");
      poll_in=wss_connected?20000:5000;
      if(msg && *msg=='{' && string_field(msg,"id",message_id,sizeof message_id) && hexid(message_id) &&
         string_field(msg,"envelope",incoming,sizeof incoming))box(OPEN);
      break;}
    case SEAL:
      if(length(body)>0 && length(body)<sizeof outgoing){copy(outgoing,sizeof outgoing,body);control(SEND);}
      break;
    case SEND:
      if(is_true(body,"accepted")){notice="信件已交给中转";cooldown=30000;copy(sent_id,sizeof sent_id,message_id);}
      poll_in=0;break;
    case OPEN:{
      unsigned n=length(body);
      if(n<4 || n>9 || body[0]<'0' || body[0]>'1' || body[1]<'0'||body[1]>'9'||body[2]!='/')break;
      int index=(body[0]-'0')*10+body[1]-'0';
      if(index>=18)break;
      for(unsigned i=3;i<n;++i)if(!letter(body[i]) && body[i]!=' ')return;
      unsigned tag=delivery_tag();
      if(tag!=last_tag || !history_count){
        last_received=index;copy(received_from,sizeof received_from,body+3);
        history=((history<<5)|(unsigned)index)&0x1ffffffu;if(history_count<5)++history_count;
        last_tag=tag;hachi_save(4,(int)(history|(history_count<<25)));hachi_save(5,(int)tag);
        if(!quiet) notice="收到一封新信";
        if(!quiet && !reply_requested) {
          message_t card={0};put(&card,'{');
          object_string(&card,"op","inbox.notice");
          object_string(&card,"title",received_from[0]?received_from:"心动信箱");
          object_string(&card,"text",phrases[index]);put(&card,'}');
          int ticket=submit(&card);
          if(ticket>0) {
            reply_ticket=ticket;
            copy(reply_pair,sizeof reply_pair,pair_id);
            copy(reply_source,sizeof reply_source,message_id);
          }
        }
      }
      control(ACK);break;}
    case ACK:break;
    default:break;
  }
}
static void service(void) {
  int n=hachi_service_poll(event,sizeof event-1);
  if(n<=0)return;
  event[n]=0;int h=number_field(event,"handle"), id=number_field(event,"request");
  int status=number_field(event,"status"),len=0;char type[24]={0};
  string_field(event,"type",type,sizeof type);
  if(h>0){len=hachi_service_read(h,0,response,sizeof response-1);hachi_service_release(h);}
  if(len<0 || len>=(int)sizeof response)len=0;
  response[len]=0;
  if(same(type,"wss.closed")){wss_connected=0;reopen_in=3000;poll_in=0;}
  else if(id>0 && id==wss_request){wss_request=0;wss_connected=status==0;reopen_in=5000;}
  else if(same(type,"wss.text"))poll_in=0;
  else if(same(type,"overflow")){pending=NONE;reset_pending=0;wss_request=0;poll_in=0;notice="正在核对信箱";}
  else if(pending!=NONE && id==request){op_t op=pending;pending=NONE;finish(op,status,response);}
}
static void edit_copy(const char *name){
  copy(edit_name,sizeof edit_name,name);
  for(unsigned i=length(edit_name);i<6;++i)edit_name[i]=' ';
  edit_name[6]=0;
}
static void toggle_favorite(int i) {
  if((draft_favorites&(1u<<i)) || selected_count(draft_favorites)<6)draft_favorites^=1u<<i;
  else notice="先取消一条，再选新的";
}
static int rows(void){
  switch(page){
    case HOME:return have_pair?3:2;
    case WRITE:return 6;
    case SETTINGS:return have_pair?5:4;
    case FAVORITES:return 19;
    case HISTORY:return (int)history_count;
    case RESET:case UNLINK:return 2;
    default:return 1;
  }
}
static void go_back(void){
  if(page==FAVORITES||page==NAME||page==UNLINK||page==RESET)enter(SETTINGS);
  else enter(HOME);
}
static void choose(void){
  if(page==HOME){
    if(have_pair){enter(focus==0?WRITE:focus==1?HISTORY:SETTINGS);return;}
    if(!local_key[0] || pending!=NONE){notice="正在连接，请稍候";return;}
    if(focus==0){if(invite_left)enter(INVITATION);else control(INVITE);}
    else enter(JOIN);
  } else if(page==WRITE){
    if(!have_pair){enter(HOME);return;}
    if(cooldown){notice="刚发过一封，稍后再发";return;}
    if(pending!=NONE){notice="正在核对信箱";return;}
    phrase=selected_phrase(focus);fresh_id();notice="正在发送";box(SEAL);
  } else if(page==JOIN){
    if(pending==NONE)control(JOIN_PEER);
  } else if(page==INVITATION){
    if(pending==NONE)control(CANCEL);
  } else if(page==SETTINGS){
    if(focus==0){edit_copy(nickname);enter(NAME);}
    else if(focus==1){draft_favorites=favorites;enter(FAVORITES);}
    else if(focus==2){quiet=!quiet;hachi_save(3,(int)quiet);}
    else enter(have_pair && focus==3?UNLINK:RESET);
  } else if(page==NAME){
    unsigned n=6;while(n && edit_name[n-1]==' ')--n;
    if(!n){notice="请至少选一个字符";return;}
    edit_name[n]=0;copy(nickname,sizeof nickname,edit_name);store_name(nickname);enter(SETTINGS);notice="昵称已保存";
  } else if(page==FAVORITES){
    if(focus<18)toggle_favorite(focus);
    else if(selected_count(draft_favorites)==6){favorites=draft_favorites;hachi_save(0,(int)favorites);enter(SETTINGS);notice="常用语已保存";}
    else notice="请选择六条常用语";
  } else if(page==RESET){
    if(focus==0) enter(SETTINGS);
    else if(pending==NONE && local_key[0]){
      control(have_pair?REMOVE:CANCEL);
      reset_pending=pending==REMOVE || pending==CANCEL;
      if(reset_pending)notice="正在清除信箱";
    } else notice="正在核对信箱，请稍候";
  } else if(page==UNLINK){
    if(focus==0)enter(SETTINGS);
    else if(pending==NONE)control(REMOVE);
  }
}
HACHI_EXPORT(hachi_event) void hachi_event(int type,int key,int b){
  (void)b;
  if(type==HACHI_BACKGROUND_TICK){tick(key>0?(unsigned)key:0);return;}
  if(type==HACHI_QUICK_REPLY) {
    if(key>0 && key==reply_ticket) {
      if(!reply_requested && !quiet && have_pair && !reset_pending && same(pair_id,reply_pair)) {
        copy(pending_reply_pair,sizeof pending_reply_pair,reply_pair);
        copy(pending_reply_source,sizeof pending_reply_source,reply_source);
        reply_requested=1;
      }
      reply_ticket=0;
    }
    return;
  }
  if(type!=HACHI_KEY_DOWN || reset_pending)return;
  if(key==HACHI_B){
    if(page==HOME && !have_pair)enter(SETTINGS);else go_back();
    return;
  }
  if(key==HACHI_A || key==HACHI_SELECT){choose();return;}
  if(page==JOIN||page==NAME){
    int positions=page==JOIN?10:6;
    if(key==HACHI_LEFT||key==HACHI_RIGHT)digit=(digit+(key==HACHI_LEFT?positions-1:1))%positions;
    else if(key==HACHI_UP||key==HACHI_DOWN){
      int delta=key==HACHI_UP?1:-1;
      if(page==JOIN)code[digit]=(char)('0'+(code[digit]-'0'+10+delta)%10);
      else edit_name[digit]=alphabet[(letter(edit_name[digit])+37+delta)%37];
    }
    return;
  }
  int count=rows();if(count && (key==HACHI_DOWN||key==HACHI_UP))focus=(focus+count+(key==HACHI_DOWN?1:-1))%count;
}
static void label(int x,int y,int px,int color,const char *s){hachi_text(x,y,px,color,s,length(s));}
static void draw_row(int i,int y,const char *s,int mark) {
  int active=i==focus;
  if(active){hachi_rect(28,y-4,584,40,0xffe1cb);hachi_rect(28,y-4,5,40,0xc65335);}
  label(48,y,24,0x372b24,s);
  if(mark)label(548,y,20,0x91422c,"已选");
}
static const char *const home_paired[]={"寄一封信","收件记录","信箱设置"};
static const char *const home_unpaired[]={"生成配对码","填写好友配对码"};
static const char *const titles[]={"心动信箱","我的配对码","填写配对码","寄一封信","收件记录","信箱设置","选择六条常用语","我的昵称","解除配对","清除全部信箱数据"};
static void render(void) {
  hachi_rect(0,0,640,480,0xfffaf3);
  hachi_rect(0,0,640,88,0x5e332f);label(32,25,32,0xfff8ef,titles[page]);
  if(have_pair)label(470,32,20,0xffded0,online?"好友在线":"好友离线");
  int top=108;
  if(page==JOIN||page==NAME||page==INVITATION){
    const char *s=page==JOIN?code:page==NAME?edit_name:invitation;
    int count=page==NAME?6:10;
    for(int i=0;i<count;++i){
      int x=32+i*54;char ch[2]={s[i]?s[i]:' ',0};
      hachi_rect(x,146,45,64,(page!=INVITATION && i==digit)?0xffd4b8:0xf3eae1);
      label(x+9,158,28,0x432e2b,ch);
    }
    label(32,246,21,0x65534c,page==INVITATION?"把这十位数字告诉好友": "左右选位置，上下改字符");
  } else {
    int count=rows(),start=focus>=6?focus-5:0;
    if(page==HISTORY && !count)label(38,135,24,0x65534c,"还没有收到信件");
    for(int i=start;i<count && i<start+6;++i){
      const char *s="";int mark=0;
      if(page==HOME)s=have_pair?home_paired[i]:home_unpaired[i];
      if(page==WRITE)s=phrases[selected_phrase(i)];
      if(page==SETTINGS)s=i==0?"我的昵称":i==1?"常用语":i==2?(quiet?"勿扰已开启":"勿扰已关闭"):have_pair && i==3?"解除配对":"清除全部信箱数据";
      if(page==FAVORITES){s=i<18?phrases[i]:"保存六条常用语";mark=i<18 && (draft_favorites&(1u<<i));}
      if(page==HISTORY){unsigned idx=(history>>(i*5))&31u;s=idx<18?phrases[idx]:"";}
      if(page==RESET)s=i==0?"保留数据":"确认清除配对、记录和设置";
      if(page==UNLINK)s=i==0?"保留配对":"确认解除配对";
      draw_row(i,top+46*(i-start),s,mark);
    }
  }
  if(page==HOME && last_received>=0 && !quiet){
    label(38,293,18,0x65534c,received_from);
    label(38,323,26,0x432e2b,phrases[last_received]);
  }
  label(32,397,19,0x934c36,notice);
  const char *hint=page==HOME&&!have_pair?"SW1 确认     SW2 设置":page==INVITATION?"SW1 取消邀请     SW2 返回":
    page==NAME?"SW1 保存     SW2 返回":page==JOIN?"SW1 加入     SW2 返回":"SW1 确认     SW2 返回";
  hachi_rect(0,437,640,43,0xf3eae1);label(32,446,17,0x65534c,hint);
}
HACHI_EXPORT(hachi_init) void hachi_init(void) {
  hachi_canvas640();
  favorites=(unsigned)hachi_load(0,63)&0x3ffffu;if(selected_count(favorites)!=6)favorites=63;
  int first=hachi_load(1,-1);
  if(first>=0){int second=hachi_load(2,0);for(int i=0;i<6;++i){
    unsigned x=((unsigned)(i<3?first:second)>>(6*(i%3)))&63u;nickname[i]=x<37?alphabet[x]:' ';
  } nickname[6]=0;unsigned n=6;while(n && nickname[n-1]==' ')nickname[--n]=0;if(!n)copy(nickname,7,"PET");}
  quiet=hachi_load(3,0)==1;unsigned saved=(unsigned)hachi_load(4,0);
  history=saved&0x1ffffffu;history_count=(saved>>25)&7u;if(history_count>5)history_count=0;
  last_tag=(unsigned)hachi_load(5,0);
}
static void tick(unsigned dt) {
  poll_in=clamp_dt(poll_in,dt);reopen_in=clamp_dt(reopen_in,dt);cooldown=clamp_dt(cooldown,dt);
  if(invite_left){invite_left=clamp_dt(invite_left,dt);if(!invite_left && page==INVITATION){enter(HOME);notice="配对码已过期";}}
  service();
  if(reply_requested && !cooldown && pending==NONE) {
    reply_requested=0;
    if(!quiet && have_pair && !reset_pending && same(pair_id,pending_reply_pair)) {
      /* Stable bijection from this incoming ID. Even an uncertain delivery
       * has one outgoing ID for this peer and can be deduplicated by the relay. */
      copy(message_id,sizeof message_id,pending_reply_source);
      message_id[0]="89abcdef01234567"[message_id[0]<='9'?message_id[0]-'0':message_id[0]-'a'+10];
      phrase=5;
      box(SEAL);
    }
  }
  if(pending==NONE && !poll_in){
    poll_in=5000;if(!local_key[0])box(IDENTITY);else control(POLL);
  }
  if(have_pair && !wss_connected && !wss_request && !reopen_in){
    const char *cmd="{\"op\":\"wss.open\",\"origin\":\"" WSS "\",\"path\":\"" API "events\",\"bearerCredential\":\"!box\"}";
    int id=hachi_service_submit(cmd,length(cmd));if(id>0)wss_request=id;reopen_in=5000;
  }
}

HACHI_EXPORT(hachi_frame) void hachi_frame(int elapsed_ms) {
  tick((unsigned)elapsed_ms & 65535u);
  render();
}

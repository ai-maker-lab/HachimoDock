"""Real caption and shared-glyph renderer, with a deterministic glass panel and font."""
from p4_main_compact_handoff_test import ROOT, PRELUDE, compile_run, function


def test_caption_cache_replays_coverage_on_current_pet_and_paginates(tmp_path):
    renderer = (ROOT / "main/pet_p4_renderer.c").read_text()
    # Use the existing renderer harness and replace its solid one-pixel text
    # stub with a call through the real shared-font rasterizer.
    prelude = PRELUDE[:PRELUDE.index("static int text_y_in_box")] + PRELUDE[PRELUDE.index("static void renderer_bubble_select"):]
    prelude = prelude[:prelude.index("static void draw_text_line(")] + r'''
#include "pet_p4_caption_cache.h"
#define EXT_RAM_BSS_ATTR
static pet_caption_cache_t g_caption, *g_caption_recording;
static bool g_component_font_active, glass = true, clean = true, loaded = true;
static const pet_bubble_text_view_t *g_bubble_glyph_view;
static unsigned g_bubble_glyph_style;
#define pet_shared_font_ready() loaded
static bool bubble_dark_glass_style(void){return glass;}
static bool bubble_translucent_alpha(uint8_t *a){if(clean)*a=177;return clean;}
static void blend_px(int x,int y,uint8_t r,uint8_t g,uint8_t b,uint8_t a){
 assert((unsigned)x<640 && (unsigned)y<480);
 uint16_t *p=&frame[y*640+x];
 *p=(uint16_t)((*p*(255u-a)+rgb565(r,g,b)*a)/255u);
}
static void draw_translucent_card_panel(int x,int y,int w,int h,int radius,int t,
 uint8_t r,uint8_t g,uint8_t b,uint16_t outline,uint8_t alpha){
 (void)radius;(void)t;(void)outline;
 for(int j=y;j<y+h;j++)for(int i=x;i<x+w;i++)blend_px(i,j,r,g,b,alpha);
}
static void draw_realtime_opaque_card(int x,int y,uint16_t selection){
 fill_round_rect(x,y,PET_P4_SESSION_CARD_WIDTH,PET_P4_SESSION_CARD_HEIGHT,PET_P4_SESSION_CARD_RADIUS,selection);
}
static void draw_bubble_accent_bar(int x,int y,int w,int h,uint16_t c){fill_round_rect(x,y,w,h,2,c);}
bool pet_shared_font_lookup(uint32_t cp,pet_shared_glyph_t *out){
 static const uint8_t bits[4]={0x55,0xc0,0x72,0x1b};
 if(cp=='?')return false;
 *out=(pet_shared_glyph_t){bits,4,4,(int8_t)(cp%7),0};return true;
}
''' + function(renderer, "draw_shared_bubble_glyph") + r'''
static void draw_text_line(const char *text,int x,int y,int w,uint16_t color,int scale,bool ellipsis){
 (void)w;(void)ellipsis;font_calls++;
 if (*text && !draw_shared_bubble_glyph(*text,x,y,color,scale==1))g_framebuffer[y*640+x]=color;
}
static void draw_text_line_vcenter(const char *s,int x,int y,int h,int w,uint16_t c,int scale,bool e){
 (void)h;(void)w;(void)scale;(void)e;g_framebuffer[y*640+x]=c+(unsigned char)*s;
}
''' + prelude[prelude.index("static void draw_session_card_panel"):]
    prelude = prelude.replace("return 8;", "font_calls++;return 8;")
    program = prelude + "\n".join(function(renderer, n) for n in
        ("draw_bubble_large_line", "draw_bubble_card_title", "draw_home_white_panel", "draw_bubble"))
    compile_run(tmp_path, program + r'''
static pet_p4_view_model_t v={.show_bubble=true,.realtime_conversation=true,.title="Title",.caption_since_ms=100};
static void draw(unsigned seed,uint64_t now){
 for(unsigned i=0;i<640*480;i++)frame[i]=(uint16_t)(i*31+seed);
 draw_bubble(NULL,&v,now);
 assert(!g_caption_recording);
}
static void compare_uncached(unsigned seed,uint64_t now){
 memcpy(background,frame,sizeof(frame));loaded=false;draw(seed,now);loaded=true;
 assert(!memcmp(frame,background,sizeof(frame)));
}
int main(void){
 (void)g_session_overlay_cache;(void)g_session_overlay_row_run_count;
 (void)g_session_overlay_row_run_start;(void)g_session_overlay_row_run_end;
 char body[180];memset(body,'A',110);memset(body+110,'B',69);body[179]=0;v.body=body;
 draw(1,100);assert(g_caption.valid && g_caption.count>0 && font_calls>170 && released==1);
 font_calls=0;draw(733,2899);assert(font_calls==0 && released==2);
 compare_uncached(733,2899);
 // 55 chars per line. Page two must repaint without measuring the 179 chars again.
 font_calls=0;draw(1,2900);assert(font_calls==2);compare_uncached(1,2900);
 memcpy(overlay,frame,sizeof(frame));v.caption_since_ms=2901;draw(1,2901);
 assert(memcmp(overlay,frame,sizeof(frame)));compare_uncached(1,2901);
 // Opaque cards, history tags and a missing pet use the same glyph alpha,
 // with the colours and backing pixels of this frame only.
 v.conversation_history=true;glass=false;draw(99,2910);compare_uncached(99,2910);
 glass=true;clean=false;draw(7,2920);compare_uncached(7,2920);
 // New host pixels take precedence over a local cache hit; every draw releases.
 pixel_text=true;draw(7,2930);assert(pixel_calls==1);pixel_text=false;
 clean=true;v.body="";draw(7,2940);compare_uncached(7,2940);
 v.body="?";draw(7,2950);assert(!g_caption.valid);compare_uncached(7,2950);
 v.body="Ready";draw(4,2960);assert(g_caption.valid);compare_uncached(4,2960);
 v.show_bubble=false;draw(4,2970);for(unsigned i=0;i<640*480;i++)assert(frame[i]==(uint16_t)(i*31+4));
 assert(!pet_caption_begin(&g_caption,"A","B",10,11,12));
 for(unsigned i=0;i<8192;i++)assert(pet_caption_record(&g_caption,639,479,255,true));
 assert(!pet_caption_record(&g_caption,640,479,100,false)&&!g_caption.valid);
 assert(!pet_caption_record(&g_caption,-1,479,100,false));
 return 0;
}
''')

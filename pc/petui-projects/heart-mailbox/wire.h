/* Fixed-size builders for the freestanding WASM guest. A failed build is
 * never partially submitted. Strings inserted as JSON values are escaped. */
typedef struct { char value[1536]; unsigned used; int failed; } message_t;
static unsigned length(const char *s) { unsigned n=0; while(s[n]) ++n; return n; }
static int same(const char *a,const char *b) { while(*a && *a==*b){++a;++b;} return *a==*b; }
static void copy(char *to,unsigned cap,const char *from) {
  unsigned i=0; while(i+1<cap && from[i]) { to[i]=from[i]; ++i; } to[i]=0;
}
static void put(message_t *m, char c) {
  if(m->used+1>=sizeof m->value) m->failed=1;
  else {m->value[m->used++]=c; m->value[m->used]=0;}
}
static void add(message_t *m,const char *s) { while(*s) put(m,*s++); }
static void quoted(message_t *m,const char *s) {
  put(m,'"'); while(*s) {
    if((unsigned char)*s<32){m->failed=1;return;}
    if(*s=='"' || *s=='\\') put(m,'\\');
    put(m,*s++);
  } put(m,'"');
}
static int submit(message_t *m) {
  return m->failed ? -5 : hachi_service_submit(m->value,m->used);
}
/* Only read unescaped protocol identifiers and ASCII envelope data. */
static const char *member(const char *json,const char *name) {
  unsigned n=length(name);
  for(const char *s=json;*s;++s) {
    if(*s!='"') continue;
    const char *key=++s;
    while(*s && *s!='"'){ if(*s=='\\' && s[1])++s; ++s; }
    if(!*s) return 0;
    const char *p=s+1;
    while(*p==' ' || *p=='\n' || *p=='\t' || *p=='\r')++p;
    if(*p!=':' || (unsigned)(s-key)!=n) continue;
    unsigned i=0;while(i<n && key[i]==name[i])++i;
    if(i==n){++p;while(*p==' ' || *p=='\n' || *p=='\r' || *p=='\t')++p;return p;}
  }
  return 0;
}
static int string_field(const char *json,const char *name,char *out,unsigned cap) {
  const char *s=member(json,name); unsigned used=0;
  if(!s || *s++!='"')return 0;
  while(*s && *s!='"') {
    if(*s=='\\' || (unsigned char)*s<32 || used+1>=cap)return 0;
    out[used++]=*s++;
  }
  out[used]=0;return *s=='"';
}
static int number_field(const char *json,const char *name) {
  const char *s=member(json,name);if(!s)return -1;
  int sign=*s=='-'?-1:1;if(sign<0)++s;
  unsigned n=0;while(*s>='0' && *s<='9'){if(n>200000000)return -1;n=n*10+*s++-'0';}
  return sign*(int)n;
}
static int is_true(const char *json,const char *name) {
  const char *s=member(json,name);return s && s[0]=='t' && s[1]=='r' && s[2]=='u' && s[3]=='e';
}
static int hexid(const char *s) {
  if(length(s)!=32)return 0;
  for(int i=0;i<32;++i)if(!((s[i]>='a'&&s[i]<='f') || (s[i]>='0'&&s[i]<='9')))return 0;
  return 1;
}

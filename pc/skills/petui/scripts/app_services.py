"""Host application contract. Packages select bounded services, never execute code."""
import re
import datetime
from urllib.parse import urlsplit
from location_profile import validate_location_profile

OPERATIONS={
    'desktop-tasks':{'voice','details','previous','next'},
    'journey':{'depart','collection','previous','next'},
    'weather':{'refresh','todo','details','choose_city','previous','next'},
    'notes':{'record','save','todo','delete','previous','next','tasks','open','toggle','filter','up','down','row_a','row_b','row_c'},
    'todos':{'open','toggle','filter','previous','next','up','down','row_a','row_b','row_c','row_d','row_e'},
    'hotkeys':{'profile','key_1','key_2','key_3','key_4','key_5','key_6'},
    'knowledge':{'speak','favorite','previous','next','random','category'},
    'books':{'previous','next','random','category'},
    'news':{'refresh','toggle','previous','next','up','down'},
    'calendar':{'today','details','previous','next'},
    'soundscape':{'toggle','timer','previous','next','up','down','rain','sea','fire','insects'},
}
def bounded_string(value,limit):
    return isinstance(value,str) and bool(value.strip()) and len(value.encode())<=limit and not any((ord(c)<32 and c not in '\n\r\t') or 127<=ord(c)<=159 for c in value)
def single_line(value,limit):
    return bounded_string(value,limit) and not any(c in value for c in '\r\n\t')
HOTKEY_MODIFIERS={'ctrl','shift','alt','cmd'}
HOTKEY_NAMED={'f1','f2','f3','f4','f5','f6','f7','f8','f9','f10','f11','f12','enter','esc','tab','space','backspace','delete','up','down','left','right','home','end','pageup','pagedown','minus','equal','comma','period','slash','semicolon','quote','backquote','lbracket','rbracket','backslash'}
def hotkey_chord_valid(parts):
    if not isinstance(parts,list) or not 1<=len(parts)<=4 or not all(isinstance(p,str) for p in parts):return False
    key=parts[-1].lower();mods=[m.lower() for m in parts[:-1]]
    if not ((len(key)==1 and key in 'abcdefghijklmnopqrstuvwxyz0123456789') or key in HOTKEY_NAMED):return False
    return all(m in HOTKEY_MODIFIERS for m in mods) and len(set(mods))==len(mods)
def hotkeys_profile_errors(content):
    def text(v,n):return isinstance(v,str) and v.strip() and len(v.encode())<=n and not any(ord(c)<32 or ord(c)==127 for c in v)
    try:
        assert isinstance(content,list) and 1<=len(content)<=4
        ids=set()
        for p in content:
            assert isinstance(p,dict) and set(p)=={'id','title','keys'}
            assert re.fullmatch(r'[a-z0-9-]{1,24}',p['id']) and p['id'] not in ids;ids.add(p['id'])
            assert text(p['title'],30) and isinstance(p['keys'],list) and 1<=len(p['keys'])<=6
            for k in p['keys']:
                assert isinstance(k,dict) and set(k)=={'label','chord'} and text(k['label'],30) and hotkey_chord_valid(k['chord'])
        return []
    except (AssertionError,KeyError,TypeError,ValueError,AttributeError):return ['hotkeys 场景声明无效：1-4 个场景，每个 1-6 个白名单组合键']

def _check(cond,msg):
    if not cond:raise ValueError(msg)

SUPPORTED_ENGINES=('pc-app-services-v1','pc-app-services-v2','pc-app-services-v3','pc-app-calendar-v1','pc-app-books-v1','pc-app-news-v1')

def application_errors(value,runtime):
    if isinstance(value,dict) and value.get('engine')=='pc-service-bridge-v1':
        from service_bridge import bridge_errors
        return bridge_errors(value,runtime)
    if isinstance(runtime,dict) and 'services' in runtime.get('surface',{}):return ['服务桥界面需要 pc-service-bridge-v1 声明']
    if isinstance(value,dict) and value.get('engine') in ('pc-app-composition-v1','pc-app-composition-v2','pc-app-composition-v3'):
        from app_composition import composition_errors
        return composition_errors(value,runtime)
    if isinstance(value,dict) and value.get('engine')=='pc-fetch-v1':
        from pc_fetch import fetch_errors
        return fetch_errors(value,runtime)
    try:
        _check(isinstance(runtime,dict),'runtime/widget.json 必须是 JSON 对象')
        _check('collection_view' not in runtime.get('surface',{}),'pc-app-services-* 不支持 surface.collection_view（集合视图请使用 pc-app-composition-v2/v3）')
        _check(isinstance(value,dict),'pc/application.json 必须是 JSON 对象')
        _check(type(value.get('schemaVersion')) is int and value['schemaVersion']==1,'pc/application.json 的 schemaVersion 必须为整数 1')
        engine=value.get('engine')
        _check(engine in SUPPORTED_ENGINES,
               f'pc/application.json 的 engine 不受支持：{engine!r}（内置服务用 pc-app-services-v1/v2/v3、pc-app-calendar-v1、pc-app-books-v1、pc-app-news-v1；自定义拉取/组合/服务桥用 pc-fetch-v1、pc-app-composition-v1..v3、pc-service-bridge-v1）')
        service=value.get('service')
        _check(service in OPERATIONS,f'pc/application.json 的 service 不在受控白名单中：{service!r}')
        books=engine=='pc-app-books-v1'
        _check(books==(service=='books'),'pc-app-books-v1 与 service="books" 必须配对使用')
        library=engine=='pc-app-services-v3' or books
        _check(not library or service in {'knowledge','books'},f'{engine} 仅支持 knowledge 或 books 服务')
        calendar=engine=='pc-app-calendar-v1'
        _check(calendar==(service=='calendar'),'pc-app-calendar-v1 与 service="calendar" 必须配对使用')
        news=engine=='pc-app-news-v1'
        _check(news==(service=='news'),'pc-app-news-v1 与 service="news" 必须配对使用')
        _check(type(value.get('autoRead',False)) is bool,'pc/application.json 的 autoRead 必须为布尔值')
        _check(not value.get('autoRead',False) or news or library and service in {'knowledge','books'},
               '仅 knowledge、books、news 服务支持 autoRead')
        _check((engine=='pc-app-services-v2')==('location' in value),
               'pc-app-services-v2 必须声明 location 字段，其他引擎不允许声明 location')
        if 'location' in value:
            _check(service=='weather','location 仅可用于 weather 服务')
            validate_location_profile(value['location'])
        _check(runtime.get('host') is True and runtime.get('surface',{}).get('engine')=='p4-app-surface-v1',
               'runtime/widget.json 必须声明 host: true 且 surface.engine 为 p4-app-surface-v1')
        vars_ = runtime.get('vars')
        _check(not vars_ or news and vars_ == {'petui.wifi_data': {'type': 'string', 'init': 'news.hn'}},
               'PC 应用的 runtime.vars 必须为空（仅 news 服务允许唯一 petui.wifi_data: news.hn）')
        _check(not runtime.get('tick') and 'persist' not in runtime,
               'PC 应用不允许声明 runtime.tick 或 runtime.persist')
        input_v1=runtime.get('input',{}).get('engine')=='p4-input-v1'
        actions=value.get('actions')
        action_limit=16 if input_v1 else 8
        _check(isinstance(actions,dict) and 1<=len(actions)<=action_limit,
               f'pc/application.json 的 actions 须为 1–{action_limit} 项映射')
        _check(input_v1 or service!='soundscape' or not set(actions.values())&{'rain','sea','fire','insects'},
               'soundscape 的 rain/sea/fire/insects 动作需要 runtime.input.engine = p4-input-v1')
        for k,v in actions.items():
            _check(isinstance(k,str) and re.fullmatch(r'host\.[a-z_]{1,32}',k),
                   f'actions 键名无效：{k!r}（须匹配 host.<小写字母或下划线>，最长 32 字符）')
            _check(v in OPERATIONS[service],
                   f'actions[{k!r}] 映射到不支持的操作 {v!r}（{service} 允许：{", ".join(sorted(OPERATIONS[service]))}）')
        _check(len(set(actions.values()))==len(actions),'pc/application.json 的 actions 存在重复的目标操作')
        if service=='todos' or service=='notes' and 'tasks' in actions.values():
            _check(input_v1,'todos 或含 tasks 的 notes 需要 runtime.input.engine = p4-input-v1')
            _check(all(isinstance(runtime.get('input',{}).get('confirm',{}).get(a),str) and runtime['input']['confirm'][a].strip() for a,op in actions.items() if op=='toggle'),
                   'todos/notes 的 toggle 动作必须在 runtime.input.confirm 中声明非空确认文案')
        if service=='weather' and set(actions.values())&{'choose_city','previous','next'}:
            _check('location' in value,'weather 启用选城/切换动作时必须使用 pc-app-services-v2 并声明 location')
            _check({'choose_city','previous','next','refresh','todo'}<=set(actions.values()),
                   'weather 启用选城/切换动作时需同时映射 choose_city、previous、next、refresh、todo')
        transitions=runtime.get('transitions')
        _check(isinstance(transitions,list),'runtime.transitions 必须是列表')
        _check(all(isinstance(r,dict) and set(r)=={'from','on'} and r['from']=='*' for r in transitions),
               'runtime.transitions 每条规则必须仅含 from="*" 与 on 字段')
        _check({r['on'] for r in transitions}==set(actions) and len(transitions)==len(actions),
               'runtime.transitions 的 on 动作集合必须与 pc/application.json 的 actions 一一对应')
        content=value.get('content',[])
        if service=='hotkeys':
            # Mirror hotkeys::validate_profiles: 1-4 profiles, 1-6 whitelisted chords each.
            hotkey_errors=hotkeys_profile_errors(content)
            if hotkey_errors:return hotkey_errors
            keys=min(len(p['keys']) for p in content)
            _check('profile' in actions.values(),'hotkeys 的 actions 必须包含 profile 切换操作')
            _check(all(1<=int(v[4:])<=keys for v in actions.values() if v.startswith('key_')),
                   f'hotkeys 的 key_N 动作编号超出场景最小按键数（{keys}）')
            return []
        if news:
            _check(input_v1 and set(actions.values())==OPERATIONS['news'],
                   'news 需要 runtime.input.engine = p4-input-v1 并完整映射 refresh/toggle/previous/next/up/down')
            _check(isinstance(content,list) and len(content)==3,'news 的 content 必须包含 3 个主题')
            for idx,topic in enumerate(content):
                _check(isinstance(topic,dict) and set(topic)=={'id','title','query'},f'news content[{idx}] 必须仅含 id、title、query 字段')
                _check(isinstance(topic['id'],str) and re.fullmatch(r'[a-z-]{1,24}',topic['id']),f'news content[{idx}].id 格式无效')
                for k,n in [('title',30),('query',120)]:
                    _check(single_line(topic[k],n) and '://' not in topic[k],f'news content[{idx}].{k} 越界或含 URL')
            _check(len({t['id'] for t in content})==3,'news 的 3 个主题 id 不能重复')
            return []
        if calendar:
            _check(input_v1 and set(actions.values())==OPERATIONS['calendar'],
                   'calendar 需要 runtime.input.engine = p4-input-v1 并完整映射 today/details/previous/next')
            _check(isinstance(content,list) and 1<=len(content)<=8000,'calendar 的 content 须为 1–8000 条日期记录')
            previous=None
            for idx,card in enumerate(content):
                _check(isinstance(card,dict) and set(card)=={'date','lunar','ganzhi','term','festivals','yi','ji'},
                       f'calendar content[{idx}] 必须仅含 date/lunar/ganzhi/term/festivals/yi/ji 字段')
                try:date=datetime.date.fromisoformat(card['date'])
                except (TypeError,ValueError):raise ValueError(f'calendar content[{idx}].date 日期格式无效')
                _check(card['date']==date.isoformat() and 1901<=date.year<=2100,f'calendar content[{idx}].date 须在 1901–2100 年范围内')
                _check(previous is None or date-previous==datetime.timedelta(days=1),f'calendar content[{idx}].date 必须按天严格连续')
                previous=date
                _check(single_line(card['lunar'],60) and single_line(card['ganzhi'],60),f'calendar content[{idx}] 的 lunar/ganzhi 文案越界')
                _check(card['term']=='' or single_line(card['term'],30),f'calendar content[{idx}].term 文案越界')
                for key in ('festivals','yi','ji'):
                    _check(isinstance(card[key],list) and len(card[key])<=32 and all(single_line(s,90) for s in card[key]),
                           f'calendar content[{idx}].{key} 须为最多 32 条单行短文本')
            return []
        max_content=100 if books else 1000 if library else 20
        _check(isinstance(content,list) and len(content)<=max_content,f'content 须为不超过 {max_content} 项的列表')
        if service in {'journey','knowledge','books'}:
            _check(bool(content),f'{service} 服务必须提供非空 content 内容')
        for idx,card in enumerate(content):
            keys={'id','title','text','source','url'} if service in {'knowledge','books'} else {'id','title','text','minutes'}
            if library:keys|={'category','license','revision'}
            _check(isinstance(card,dict) and keys<=set(card),
                   f'content[{idx}] 缺少必需字段（需要：{", ".join(sorted(keys))}）')
            _check(isinstance(card['id'],str) and re.fullmatch(r'[a-z0-9_-]{1,32}',card['id']),
                   f'content[{idx}].id 格式无效')
            for k,limit in [('title',120),('text',6000 if library else 600)]:
                _check(bounded_string(card[k],limit),f'content[{idx}].{k} 须为不超过 {limit} 字节的非空文本')
            if library:
                _check(bounded_string(card['category'],40),f'content[{idx}].category 越界')
                _check(bounded_string(card['revision'],32),f'content[{idx}].revision 越界')
                _check(bounded_string(card['license'],64),f'content[{idx}].license 越界')
            if service in {'knowledge','books'}:
                _check(bounded_string(card['source'],80) and bounded_string(card['url'],512),
                       f'content[{idx}] 的 source 或 url 越界')
                u=urlsplit(card['url'])
                _check(u.scheme=='https' and u.hostname and '.' in u.hostname and not u.username and not u.password and u.port in (None,443),
                       f'content[{idx}].url 须为不带凭据的标准公网 HTTPS(443) 链接')
            else:
                _check(type(card['minutes']) is int and 1<=card['minutes']<=1440,
                       f'content[{idx}].minutes 须为 1–1440 之间的整数')
        _check(len({c['id'] for c in content})==len(content),'content 中存在重复 id')
        if library:
            _check(len({c['category'] for c in content})<=16,'content 分类数不能超过 16 个')
            _check({'random','category','previous','next'}<=set(actions.values()),
                   f'{service} 知识/书籍库需在 actions 中完整映射 random、category、previous、next')
        return []
    except ValueError as e:
        return [str(e)]
    except (AssertionError,KeyError,TypeError,AttributeError):
        return ['PC 应用需要受控服务、完整动作映射与有界内容；v2 位置预报需合法公网 GET 映射；不允许脚本或私有数据']

"""Bounded package-owned location forecast mapping. No expressions or executable code."""
import ipaddress
import math
import re
from urllib.parse import urlsplit

TEXT_KEYS=set('readyEyebrow readyHeadline readyValue sourceNote detailsNote cachedNote cityEyebrow loadingHeadline failedHeadline locatingHeadline chooseHeadline emptyValue autoMode manualMode locatingNote locateFailedNote loadingNote failedNote deprecatedNote todoTitle todoEmpty autoButton selectLabel selectPlaceholder customLabel cityLabel latLabel lonLabel saveButton autoPending unspecified syncHint dataNotice geoNotice forecastNotice'.split())
def _check(cond,msg):
    if not cond:raise ValueError(msg)
def short(s,n):
    return isinstance(s,str) and bool(s.strip()) and len(s.encode())<=n and not any((ord(c)<32 and c not in '\n\r\t') or 127<=ord(c)<=159 for c in s)
def pointer(s):
    return short(s,128) and s.startswith('/') and all(t.startswith(('0','1')) for t in s.split('~')[1:])
def url(s,field='url'):
    _check(short(s,512),f'{field} 须为不超过 512 字节的非空单行字符串')
    u=urlsplit(s);h=u.hostname or ''
    _check(u.scheme=='https' and not u.username and not u.password and u.port in (None,443) and not u.query and not u.fragment and '?' not in s and '#' not in s,
           f'{field} 必须为不带凭据、query 与 fragment 的标准 HTTPS(443) 地址')
    try:ipaddress.ip_address(h)
    except ValueError:pass
    else:raise ValueError(f'{field} 不允许直接使用 IP 地址')
    _check(len(h)<=253 and '.' in h and not h.endswith('.') and not h.endswith(tuple('.'+s for s in ('local','localhost','internal','lan','home','test','invalid','onion'))),
           f'{field} 必须使用合法公网域名，不允许内网或保留后缀')
    _check(all(re.fullmatch(r'[a-zA-Z0-9](?:[a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?',s) for s in h.split('.')),
           f'{field} 域名格式无效')
def exact(v,keys,field):
    expected=set(keys.split())
    _check(isinstance(v,dict),f'{field} 必须是对象')
    missing=sorted(expected-set(v))
    _check(not missing,f'{field} 缺少必需字段：{", ".join(missing)}')
def location(v,idx):
    exact(v,'city lat lon',f'location.cities[{idx}]')
    _check(short(v['city'],60),f'location.cities[{idx}].city 须为不超过 60 字节的非空单行文本')
    for k,b in [('lat',90),('lon',180)]:
        _check(type(v[k]) in (int,float) and math.isfinite(v[k]) and abs(v[k])<=b,
               f'location.cities[{idx}].{k} 须为 [-{b}, {b}] 范围内的有限数值')
def request(v,coordinates,field):
    exact(v,'endpoint params',field);url(v['endpoint'],f'{field}.endpoint');p=v['params']
    _check(isinstance(p,dict) and len(p)<=12,f'{field}.params 须为最多 12 项的对象')
    for k,val in p.items():
        _check(short(k,40) and re.fullmatch(r'[A-Za-z0-9_-]+',k) and short(val,256),
               f'{field}.params[{k!r}] 键名或值格式越界')
        _check('$' not in val or coordinates and val in ('$lat','$lon'),
               f'{field}.params[{k!r}] 仅 forecast 允许使用 $lat/$lon 占位符')
    if coordinates:_check('$lat' in p.values() and '$lon' in p.values(),f'{field}.params 必须包含 $lat 与 $lon 映射')
def validate_location_profile(p):
    exact(p,'schemaVersion cities geo forecast text links','location')
    _check(type(p['schemaVersion']) is int and p['schemaVersion']==1,'location.schemaVersion 必须为整数 1')
    _check(isinstance(p['cities'],list) and 1<=len(p['cities'])<=64,'location.cities 须为 1–64 个城市')
    for idx,c in enumerate(p['cities']):location(c,idx)
    _check(len({c['city'] for c in p['cities']})==len(p['cities']),'location.cities 中存在重复城市名')
    g=p['geo'];exact(g,'request fields require aliases cooldownSec','location.geo');request(g['request'],False,'location.geo.request')
    exact(g['fields'],'city lat lon','location.geo.fields')
    _check(all(pointer(s) for s in g['fields'].values()),'location.geo.fields 的值必须为合法 JSON Pointer（以 / 开头）')
    _check(isinstance(g['require'],dict) and len(g['require'])<=4,'location.geo.require 须为最多 4 项的对象')
    _check(all(pointer(k) and (type(v) is bool or short(v,64)) for k,v in g['require'].items()),'location.geo.require 键须为 JSON Pointer、值须为布尔或短字符串')
    _check(isinstance(g['aliases'],dict) and len(g['aliases'])<=64 and all(short(k,60) and short(v,60) for k,v in g['aliases'].items()),'location.geo.aliases 须为最多 64 项的短字符串映射')
    _check(type(g['cooldownSec']) is int and 86400<=g['cooldownSec']<=604800,'location.geo.cooldownSec 须为 86400–604800 之间的整数')
    f=p['forecast'];exact(f,'request rows time value conditions labels fallbackLabel refreshSec maxAgeSec','location.forecast');request(f['request'],True,'location.forecast.request')
    _check(all(pointer(f[k]) for k in ('rows','time','value')),'location.forecast 的 rows/time/value 必须为合法 JSON Pointer')
    _check(isinstance(f['conditions'],list) and 1<=len(f['conditions'])<=4 and all(pointer(s) for s in f['conditions']),'location.forecast.conditions 须为 1–4 个合法 JSON Pointer')
    _check(isinstance(f['labels'],list) and len(f['labels'])<=32,'location.forecast.labels 须为最多 32 项的列表')
    for idx,item in enumerate(f['labels']):
        exact(item,'contains label',f'location.forecast.labels[{idx}]')
        _check(short(item['contains'],64) and short(item['label'],60),f'location.forecast.labels[{idx}] 文案越界')
    _check(short(f['fallbackLabel'],60),'location.forecast.fallbackLabel 须为不超过 60 字节的非空单行文本')
    _check(type(f['refreshSec']) is int and 1800<=f['refreshSec']<=86400,'location.forecast.refreshSec 须为 1800–86400 之间的整数')
    _check(type(f['maxAgeSec']) is int and 3600<=f['maxAgeSec']<=86400,'location.forecast.maxAgeSec 须为 3600–86400 之间的整数')
    _check(isinstance(p['text'],dict),'location.text 必须是对象')
    for k,text in p['text'].items():
        _check(short(text,600),f'location.text.{k} 须为不超过 600 字节的非空文本')
        tokens=re.findall(r'\{([^{}]*)\}',text)
        _check(all(t in ('city','time','value','condition','mode') for t in tokens),f'location.text.{k} 含不支持的占位符')
        rest=re.sub(r'\{[^{}]*\}','',text);_check('{' not in rest and '}' not in rest,f'location.text.{k} 含未闭合花括号')
    _check(isinstance(p['links'],list) and len(p['links'])<=4,'location.links 须为最多 4 项的列表')
    for idx,link in enumerate(p['links']):
        exact(link,'label url',f'location.links[{idx}]')
        _check(short(link['label'],90),f'location.links[{idx}].label 须为不超过 90 字节的非空单行文本')
        url(link['url'],f'location.links[{idx}].url')

"""Strict bounded composition contract with an isolated Python data source."""
import ipaddress
import json
import re
from pathlib import Path
from urllib.parse import parse_qsl, urlsplit

ENGINE = 'pc-app-composition-v1'
ENGINE_V2 = 'pc-app-composition-v2'
ENGINE_V3 = 'pc-app-composition-v3'
LOCAL_TELEMETRY = json.loads(Path(__file__).with_name('local_telemetry_sources.json').read_text(encoding='utf-8'))
ACTIVITY_METRICS = frozenset(('keys', 'clicks', 'movement', 'heatmap', 'shortcuts'))
OPERATIONS = {'shared-field': set(), 'constant': set(), 'clock': set(), 'counter': {'increment', 'decrement', 'reset'},
              'timer': {'start', 'pause', 'reset'}, 'json-get': {'refresh'}, 'local-telemetry': set(), 'python': {'refresh'},
              'ledger': {'append','remove_latest','previous','next'},'computed':set(),'document':{'set','append','remove'},
              'workflow': {'start', 'resume', 'cancel'},
              'collection': {'page_next','page_previous','up','down','clear_selection'} | {'row_'+str(i) for i in range(8)}}


def _require(condition, message='composition constraint violated'):
    if not condition:
        raise ValueError(message)


def runtime_var_quota(runtime):
    quota = runtime.get('quota') if isinstance(runtime, dict) else None
    if quota == 'p4-quota-v3':
        return 32, 127
    if quota == 'p4-quota-v2':
        return 16, 63
    return 8, 63


def operations(source):
    if source['kind'] == 'local-telemetry':
        return LOCAL_TELEMETRY[source['source']]['actions']
    return OPERATIONS[source['kind']]


def desktop_activity_errors(source):
    # Missing options preserve old declarations. An explicit JSON null is invalid.
    if source.get('lifecycle', 'smart') not in ('smart', 'foreground'):
        return ['desktop.activity 的 lifecycle 只能是 smart 或 foreground']
    if 'metrics' in source:
        metrics = source['metrics']
        if not (isinstance(metrics, list) and 1 <= len(metrics) <= len(ACTIVITY_METRICS)
                and all(isinstance(m, str) and m in ACTIVITY_METRICS for m in metrics)
                and len(set(metrics)) == len(metrics)):
            return ['desktop.activity 的 metrics 须为非空、不重复的指标数组，可选 ' + '、'.join(sorted(ACTIVITY_METRICS))]
    return []


def name(value, limit):
    return isinstance(value, str) and re.fullmatch(r'[A-Za-z0-9_.-]{1,%d}' % limit, value) is not None


def scalar(value, kind, max_string_bytes=63):
    return (kind == 'int' and type(value) is int and -10**9 <= value <= 10**9 or
            kind == 'string' and isinstance(value, str) and len(value.encode()) <= max_string_bytes and
            not any(ord(c) < 32 or 127 <= ord(c) <= 159 for c in value))


def public_get(endpoint, hosts):
    _require(isinstance(endpoint, str) and len(endpoint.encode()) <= 2048, 'invalid endpoint length')
    url = urlsplit(endpoint)
    _require(url.scheme == 'https' and not url.username and not url.password and not url.fragment and url.port in (None, 443), 'endpoint must use clean https:// on port 443')
    _require(isinstance(hosts, list) and 1 <= len(hosts) <= 4, 'hosts list out of bounds')
    for host in hosts:
        _require(isinstance(host, str) and len(host) <= 253 and '.' in host, 'invalid allowed host')
        _require(all(len(part) <= 63 and re.fullmatch(r'[a-z0-9](?:[a-z0-9-]*[a-z0-9])?', part) for part in host.split('.')), 'invalid host label')
        try:
            ipaddress.ip_address(host)
        except ValueError:
            pass
        else:
            raise ValueError('literal IP')
    _require(url.hostname in hosts, 'endpoint hostname not in allowed hosts')
    _require(not any(k.lower() in {'key', 'api_key', 'apikey', 'token', 'access_token', 'password', 'secret', 'authorization'} for k, _ in parse_qsl(url.query)), 'credentials forbidden in query string')


def json_pointer(ptr):
    return isinstance(ptr, str) and len(ptr.encode()) <= 128 and (not ptr or ptr.startswith('/')) and re.search(r'~(?:[^01]|$)', ptr) is None


def validate_async_workflows(workflows, sources, actions):
    from app_expr import validate, project
    _require(isinstance(workflows, dict) and len(workflows) <= 4, 'asyncWorkflows count exceeded')
    for flow, steps in workflows.items():
        aliases = [alias for alias, source in sources.items() if source.get('kind') == 'workflow' and source['workflow'] == flow]
        _require(name(flow, 16) and isinstance(steps, list) and 1 <= len(steps) <= 8 and len(aliases) == 1, 'invalid asyncWorkflow declaration')
        _require(all(aliases[0] + ':' + op in actions.values() for op in ('start', 'resume', 'cancel')), 'asyncWorkflow missing start/resume/cancel actions')
        outputs = set()
        for step in steps:
            _require(isinstance(step, dict), 'workflow step must be object')
            if 'get' in step:
                _require(set(step) == {'get', 'result'} and name(step['result'], 16) and step['result'] not in outputs, 'invalid workflow get step')
                outputs.add(step['result'])
                get = step['get']
                _require(isinstance(get, dict) and set(get) == {'endpoint', 'hosts', 'pointer'}, 'invalid workflow get fields')
                public_get(get['endpoint'], get['hosts'])
                _require(json_pointer(get['pointer']), 'invalid workflow get pointer')
            else:
                _require('target' in step and set(step) <= {'target', 'pointer', 'value', 'when'}, 'invalid workflow mutation step')
                _require(isinstance(step['target'], str) and step['target'].count(':') == 1, 'invalid workflow step target')
                alias, op = step['target'].split(':')
                kind = sources[alias]['kind']
                if kind == 'counter':
                    _require(op in ('increment', 'decrement') and 'pointer' not in step and 'value' not in step, 'invalid counter step')
                else:
                    _require(kind == 'document' and op in ('set', 'append') and 'value' in step, 'invalid document step')
                    ptr = step['pointer']
                    _require(json_pointer(ptr) and ptr, 'invalid document pointer')
                    _require(op != 'set' or not isinstance(project(sources[alias]['initial'], ptr), (list, dict)), 'cannot overwrite container in async workflow')
                for field in ('value', 'when'):
                    if field in step:
                        validate(step[field], set(sources))


def collection_dependencies(expression, sources, depth=0):
    from app_expr import validate
    _require(depth <= 8, 'collection dependency depth exceeded')

    def transient(v):
        if isinstance(v, dict):
            ref = v.get('ref')
            return (isinstance(ref, str) and (ref == '/event' or ref.startswith('/event/'))) or any(transient(child) for child in v.values())
        return isinstance(v, list) and any(transient(child) for child in v)

    _require(not transient(expression), 'collection expression cannot reference transient /event')
    dependencies = validate(expression, set(sources))
    for alias in dependencies:
        source = sources[alias]
        if source['kind'] == 'computed':
            collection_dependencies(source['expression'], sources, depth + 1)
        else:
            _require(source['kind'] in ('document', 'constant'), 'collection must depend only on document/constant/computed')
    return dependencies


def composition_errors(value, runtime):
    try:
        _require(isinstance(value, dict) and not set(value) - {'schemaVersion', 'engine', 'service', 'actions', 'content', 'autoRead'})
        _require(type(value['schemaVersion']) is int and value['schemaVersion'] == 1)
        _require(value['engine'] in (ENGINE, ENGINE_V2, ENGINE_V3) and value['service'] == 'composition')
        v2 = value['engine'] != ENGINE
        v3 = value['engine'] == ENGINE_V3
        _require(value.get('autoRead', False) is False)
        _require(len(json.dumps(value, ensure_ascii=False, separators=(',', ':')).encode()) <= (32768 if v2 else 16384))
        _require(runtime['host'] is True and runtime['surface']['bindings'] == 'p4-variable-bindings-v1')
        from variable_owners import parse as variable_owners
        writers = variable_owners(runtime)
        _require(not writers['mixed'] or v2)
        _require(writers['mixed'] or runtime.get('tick') == [] and 'persist' not in runtime)
        _require(not v2 or runtime.get('host_context') == 'p4-host-context-v1' and runtime.get('input', {}).get('engine') == 'p4-input-v1')
        _require(writers['mixed'] or all(isinstance(v, str) for v in runtime.get('dashboard', {}).values()))
        max_vars, max_string_bytes = runtime_var_quota(runtime)
        variables = runtime['vars']
        _require(isinstance(variables, dict) and 1 <= len(variables) <= max_vars)
        _require(isinstance(value['content'], list) and len(value['content']) == 1)
        plan = value['content'][0]
        _require(isinstance(plan, dict) and {'sources', 'bindings'} <= set(plan) and set(plan) <= {'sources', 'bindings', 'workflows', 'asyncWorkflows', 'exports'} and (v2 or 'workflows' not in plan) and (v3 or 'asyncWorkflows' not in plan))
        sources, bindings = plan['sources'], plan['bindings']
        exports = plan.get('exports', {})
        units = {'count','percent','ms','s','min','steps','centi-celsius','bytes','points'}
        _require(isinstance(exports, dict) and len(exports) <= 8 and (v2 or 'exports' not in plan))
        for key, export in exports.items():
            _require(isinstance(export, dict) and set(export) == {'unit','ttl_sec'} and export['unit'] in units)
            _require(type(export['ttl_sec']) is int and 1 <= export['ttl_sec'] <= 3600)
            _require(variables[key]['type'] == 'int' and sources[bindings[key]['source']]['kind'] in ('counter','timer','ledger','clock'))
        _require(isinstance(sources, dict) and 1 <= len(sources) <= (8 if v2 else 4))
        _require(not v2 or 'flow' not in sources)
        workflows = plan.get('workflows', {})
        async_workflows = plan.get('asyncWorkflows', {})
        _require(isinstance(workflows, dict) and len(workflows) <= 8)
        dependencies = {}
        _require(isinstance(bindings, dict) and set(bindings) == writers['host'])
        if 'collection_view' in runtime.get('surface', {}):
            from host_collection import config
            c = config(runtime['surface']['collection_view'], runtime['surface'], runtime)
            _require(v2 and sources.get(c['source'], {}).get('kind') == 'collection' and sources[c['source']]['view']['page_size'] == c['visible'])
            _require(all(value['actions'].get(action) == f"{c['source']}:row_{slot}" for slot, action in enumerate(c['actions'])))
        activity_declared = False
        for alias, source in sources.items():
            _require(name(alias, 16) and isinstance(source, dict))
            _require(v2 or any(b.get('source') == alias for b in bindings.values()) or any(isinstance(a, str) and a.split(':')[0] == alias for a in value['actions'].values()))
            kind = source['kind']
            if isinstance(kind, str) and kind not in OPERATIONS:
                return [f'pc/application.json 中数据源 {alias} 的类型尚未注册: {kind}']
            _require(kind in OPERATIONS)
            _require(v2 or kind not in ('computed', 'document', 'collection'))
            _require(v3 or kind != 'workflow')
            fields = {'kind'} | {'shared-field': {'component', 'field', 'unit'}, 'constant': {'value'}, 'clock': set(), 'counter': {'initial', 'min', 'max', 'step'},
                                 'timer': {'seconds'}, 'json-get': {'endpoint', 'hosts', 'refresh_sec'}, 'local-telemetry': {'source'},
                                 'python': {'entry', 'input', 'refresh_sec'},
                                 'ledger': {'unit', 'target', 'capacity', 'label'}, 'computed': {'expression'}, 'document': {'initial'}, 'workflow': {'workflow'}, 'collection': {'expression', 'view'}}[kind]
            if kind == 'local-telemetry' and source.get('source') == 'desktop.activity':
                if activity_declared:
                    return ['一个组合应用只能声明一个 desktop.activity 来源，请复用同一来源绑定多个字段']
                activity_declared = True
                errors = desktop_activity_errors(source)
                if errors:
                    return errors
                fields |= source.keys() & {'lifecycle', 'metrics'}
            _require(set(source) == fields)
            if kind == 'shared-field':
                _require(v2 and not exports and not async_workflows and not workflows)
                _require(re.fullmatch(r'[a-z][a-z0-9_-]{0,43}', source['component']) and name(source['field'], 31))
                _require(source['unit'] in units and any(b.get('source') == alias for b in bindings.values()))
                types = {'/value':'int','/age_ms':'int','/unit':'string','/observed_at':'string','/state':'string'}
                for key, binding in bindings.items():
                    if binding.get('source') == alias:
                        _require(types[binding['pointer']] == variables[key]['type'])
            elif kind == 'local-telemetry':
                provider = source['source']
                _require(name(provider, 47))
                if provider not in LOCAL_TELEMETRY:
                    return [f'pc/application.json 中本机数据源尚未注册: {provider}']
            elif kind == 'python':
                from python_plugin import ENTRY
                _require(source['entry'] == ENTRY and type(source['refresh_sec']) is int and 30 <= source['refresh_sec'] <= 86400)
                _require(sum(isinstance(s, dict) and s.get('kind') == 'python' for s in sources.values()) == 1)
                spec = source['input']
                _require(isinstance(spec, dict))
                if spec['kind'] in ('none', 'text-file'):
                    _require(set(spec) == {'kind'})
                else:
                    _require(spec['kind'] == 'https-json' and set(spec) == {'kind', 'endpoint', 'hosts', 'pointer'})
                    public_get(spec['endpoint'], spec['hosts'])
                    _require(json_pointer(spec['pointer']))
            elif kind == 'constant':
                _require(len(json.dumps(source['value'], ensure_ascii=False, separators=(',', ':')).encode()) <= 4096)
            elif kind == 'workflow':
                _require(source['workflow'] in async_workflows)
            elif kind == 'collection':
                view = source['view']
                _require(isinstance(view, dict) and {'key', 'label', 'page_size'} <= set(view) <= {'key', 'label', 'page_size', 'detail'})
                _require(type(view['page_size']) is int and 1 <= view['page_size'] <= 8)
                for field in ('key', 'label', 'detail'):
                    ptr = view.get(field)
                    if field == 'detail' and ptr is None:
                        continue
                    _require(json_pointer(ptr) and ptr and not any(ord(c) < 32 or 127 <= ord(c) <= 159 for c in ptr))
                dependencies[alias] = collection_dependencies(source['expression'], sources)
            elif kind in ('computed', 'document'):
                from app_expr import validate, bounded
                if kind == 'computed':
                    dependencies[alias] = validate(source['expression'], set(sources))
                else:
                    _require(bounded(source['initial']))
            elif kind == 'counter':
                _require(all(type(source[k]) is int for k in ('initial', 'min', 'max', 'step')))
                _require(-10**9 <= source['min'] <= source['initial'] <= source['max'] <= 10**9)
                _require(1 <= source['step'] <= 10**9)
            elif kind == 'timer':
                _require(type(source['seconds']) is int and 1 <= source['seconds'] <= 86400)
            elif kind == 'ledger':
                _require(source['unit'] in ('day', 'event') and type(source['target']) is int and type(source['capacity']) is int)
                _require(1 <= source['target'] <= source['capacity'] <= 128)
                _require(isinstance(source['label'], str) and source['label'].strip() and len(source['label'].encode()) <= 24 and not any(ord(c) < 32 or 127 <= ord(c) <= 159 for c in source['label']))
                _require(all(action in runtime.get('input', {}).get('confirm', {}) for action, target in value['actions'].items() if target == alias + ':remove_latest'))
            elif kind == 'json-get':
                public_get(source['endpoint'], source['hosts'])
                _require(type(source['refresh_sec']) is int and 30 <= source['refresh_sec'] <= 86400)
        remaining = {alias: dependencies.get(alias, set()) for alias in sources}
        done = set()
        while remaining:
            ready = next((alias for alias, deps in remaining.items() if deps <= done), None)
            _require(ready is not None, 'cyclic computed/collection dependency')
            done.add(ready)
            remaining.pop(ready)
        for flow, steps in workflows.items():
            _require(name(flow, 16) and isinstance(steps, list) and 1 <= len(steps) <= 8)
            _require('flow:' + flow in value['actions'].values())
            destructive = False
            for step in steps:
                _require(isinstance(step, dict) and 'target' in step and set(step) <= {'target', 'pointer', 'value', 'when'})
                _require(isinstance(step['target'], str) and step['target'].count(':') == 1)
                alias, op = step['target'].split(':')
                _require(alias in sources and op in operations(sources[alias]) and sources[alias]['kind'] not in ('json-get', 'local-telemetry', 'python', 'workflow', 'collection'))
                if sources[alias]['kind'] == 'document':
                    ptr = step['pointer']
                    _require(isinstance(ptr, str) and len(ptr.encode()) <= 128 and (not ptr or ptr.startswith('/')) and re.search(r'~(?:[^01]|$)', ptr) is None)
                    _require((op == 'remove') == ('value' not in step) and (op != 'remove' or ptr != ''))
                    from app_expr import project
                    destructive |= op == 'remove' or op == 'set' and (ptr == '' or isinstance(project(sources[alias]['initial'], ptr), (list, dict)))
                else:
                    _require('pointer' not in step and 'value' not in step)
                destructive |= op in ('remove_latest', 'reset')
                from app_expr import validate
                for key in ('value', 'when'):
                    if key in step:
                        validate(step[key], set(sources))
            if destructive:
                _require(all(isinstance(runtime.get('input', {}).get('confirm', {}).get(action), str) and runtime['input']['confirm'][action].strip() for action, target in value['actions'].items() if target == 'flow:' + flow))
        validate_async_workflows(async_workflows, sources, value['actions'])
        for key, binding in bindings.items():
            _require(name(key, 31) and isinstance(binding, dict) and set(binding) == {'source', 'pointer', 'fallback'})
            _require(binding['source'] in sources)
            _require(json_pointer(binding['pointer']))
            _require(scalar(binding['fallback'], variables[key]['type'], max_string_bytes))
            if key in runtime.get('limits', {}):
                lo, hi = runtime['limits'][key]
                _require(lo <= binding['fallback'] <= hi)
        actions = value['actions']
        _require(isinstance(actions, dict) and len(actions) <= (16 if runtime.get('input', {}).get('engine') == 'p4-input-v1' else 8))
        for action, target in actions.items():
            _require(isinstance(action, str) and re.fullmatch(r'host\.[a-z_]{1,32}', action))
            _require(isinstance(target, str) and target.count(':') == 1)
            alias, operation = target.split(':')
            _require(alias == 'flow' and operation in workflows or alias in sources and sources[alias]['kind'] != 'document' and operation in operations(sources[alias]))
        rules = [r for r in runtime['transitions'] if not writers['mixed'] or isinstance(r.get('on'), str) and r['on'].startswith('host.')]
        _require(len(rules) == len(actions) and {r['on'] for r in rules} == set(actions))
        _require(all(set(r) == {'from', 'on'} and r['from'] == '*' for r in rules))
        return []
    except (AssertionError, KeyError, TypeError, ValueError, AttributeError):
        return ['组合应用需要有界数据源、精确变量绑定和已声明动作；不允许脚本、凭据或任意 IPC']


def ptr_bad(pointer):
    return re.search(r'~(?:[^01]|$)', pointer) is not None

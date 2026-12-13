"""No serial I/O: identity gates and lost-commit behavior before using OTA."""
import hashlib
import importlib.util
from pathlib import Path
import struct
import sys
from types import SimpleNamespace

import pytest

sys.path.insert(0, str(Path(__file__).parents[1] / 'tools'))
import preserving_ota as ota


def image(elf=b'\x00' * 32):
    data = bytearray(288)
    data[0] = 0xE9
    struct.pack_into('<H', data, 12, 18)
    struct.pack_into('<HH', data, 15, 300, 399)
    data[23] = 1
    struct.pack_into('<I', data, 28, 256)
    data[32:36] = bytes.fromhex('3254cdab')
    struct.pack_into('<32s32s', data, 48, b'0.7.104-p4-wifi6', b'pet_manager_p4_runtime')
    data[176:208] = elf
    return bytes(data) + hashlib.sha256(data).digest()


def test_image_identity_gates():
    raw = image()
    digest = hashlib.sha256(raw).hexdigest()
    assert ota.validate_image(raw, '0.7.104-p4-wifi6', digest, 302, 'wifi6') == (300, 399)
    for version, sha, revision in [('wrong', digest, 302), ('0.7.104-p4-wifi6', 'wrong', 302),
                                   ('0.7.104-p4-wifi6', digest, 103)]:
        with pytest.raises(ValueError):
            ota.validate_image(raw, version, sha, revision, 'wifi6')


def test_physical_board_confirmation_cannot_override_or_infer():
    identity = {'engine': 'p4-evidence-identity-v1', 'boardDeviceId': 'b', 'hardwareBoardModel': 'wifi6'}
    assert ota.board_model(identity, 'b', None) == 'wifi6'
    assert ota.board_model(None, 'b', 'pico') == 'pico'
    for observed,board,manual in ((None, 'b', None), (identity, 'b', 'pico'), (identity, 'other', 'wifi6')):
        with pytest.raises(ValueError):
            ota.board_model(observed, board, manual)
    raw = image()
    with pytest.raises(ValueError):
        ota.validate_image(raw, '0.7.104-p4-wifi6', hashlib.sha256(raw).hexdigest(), 302, 'pico')


def test_headroom_and_inactive_slot_required():
    for size in (0x280000, 0x300000):
        status = {'nextPartition': {'label': 'ota_1', 'size': size}}
        assert ota.inactive_partition(status, 'ota_0', size - 131072) == 'ota_1'
        for bad,running,length in (({}, 'ota_0', 1), (status, 'ota_1', 1), (status, 'ota_0', size - 131071)):
            with pytest.raises(ValueError):
                ota.inactive_partition(bad, running, length)


def test_ack_correlation_matches_actual_firmware():
    ack = {'topic': 'firmware/ack', 'payload': {'transferId': 't', 'phase': 'chunk', 'seq': 2}}
    assert ota.matches_response(ack, 'firmware/chunk', {'transferId': 't', 'seq': 2}, 'firmware/ack', 'rid')
    for p in [{'transferId': 'other', 'seq': 2}, {'transferId': 't', 'seq': 1}]:
        assert not ota.matches_response(ack, 'firmware/chunk', p, 'firmware/ack', 'rid')
    assert not ota.matches_response(ack, 'firmware/commit', {'transferId': 't'}, 'firmware/ack', 'rid')
    assert not ota.matches_response([], 'firmware/query', {}, 'firmware/status', 'rid')


def test_lost_commit_never_repeats_or_aborts(tmp_path):
    raw = image()
    path = tmp_path / 'app.bin'
    path.write_bytes(raw)
    opts = SimpleNamespace(board='b', image=path, version='0.7.104-p4-wifi6',
                           sha256=hashlib.sha256(raw).hexdigest())

    class Fake:
        def __init__(self):
            self.calls = []

        def request(self, topic, payload, reply, timeout=15):
            self.calls.append(topic)
            if topic == 'diagnostics/query':
                return {'ok': True, 'boardDeviceId': 'b', 'bootCount': 8,
                        'runtime': {'firmware': '0.7.103-p4', 'chipRevision': 302, 'runningPartition': 'ota_0'},
                        'memory': {k: 100 for k in ('freeInternalBytes', 'minimumFreeInternalBytes',
                                   'largestInternalBlockBytes', 'freeDmaBytes', 'freePsramBytes')}}
            if topic == 'debug/identity':
                return {'engine':'p4-evidence-identity-v1','boardDeviceId':'b','hardwareBoardModel':'wifi6'}
            if topic == 'firmware/query':
                return {'supported': True, 'active': False, 'pendingVerify': False,
                        'nextPartition': {'label': 'ota_1', 'size': 0x300000}}
            if topic == 'widget/list':
                return {'ok': True, 'complete': True, 'items': []}
            if topic == 'firmware/commit':
                raise TimeoutError('lost commit ack')
            return {'transferId': payload['transferId'], 'ok': True,
                    'phase': topic.split('/')[-1], 'seq': payload.get('seq'),
                    'receivedBytes': len(raw)}

        def send(self, topic, payload):
            self.calls.append(topic)

    link = Fake()
    with pytest.raises(TimeoutError):
        ota.upgrade(link, opts, lambda *args: None)
    assert link.calls.count('firmware/commit') == 1
    assert 'firmware/abort' not in link.calls


@pytest.mark.parametrize('same_version,lost_ack', [(False, False), (True, False), (True, True)])
def test_catalog_migration_failure_keeps_observation_without_reflashing(tmp_path, monkeypatch, same_version, lost_ack):
    target_elf = 'bb' * 32
    raw = image(bytes.fromhex(target_elf))
    path=tmp_path/'app.bin';path.write_bytes(raw)
    opts=SimpleNamespace(board='b',image=path,version='0.7.104-p4-wifi6',sha256=hashlib.sha256(raw).hexdigest())
    if same_version:
        opts.expected_running_elf = 'aa' * 32
    monkeypatch.setattr(ota.time,'sleep',lambda _:None)

    class Fake:
        def __init__(self):self.calls=[];self.diags=0;self.lists=0
        def request(self,topic,payload,reply,timeout=15):
            self.calls.append(topic)
            if topic=='diagnostics/query':
                self.diags+=1
                new_boot = self.diags > (2 if same_version else 1)
                return {'ok':True,'boardDeviceId':'b','bootCount':2 if new_boot else 1,'faultResetCount':0,
                    'runtime':{'firmware':opts.version if new_boot or same_version else '0.7.103-p4',
                               'chipRevision':302,'imageState':'valid','runningPartition':'ota_1' if new_boot else 'ota_0'},
                    'storage':{'activeAppearanceSlot':1},
                    'memory':{k:100 for k in ('freeInternalBytes','minimumFreeInternalBytes','largestInternalBlockBytes','freeDmaBytes','freePsramBytes')}}
            if lost_ack and topic == 'firmware/commit':
                raise TimeoutError(topic)
            if topic == 'debug/identity':
                new_boot = self.diags > 2
                return {'engine':'p4-evidence-identity-v1','boardDeviceId':'b','bootId':'new' if new_boot else 'old',
                        'hardwareBoardModel':'wifi6','appElfSha256':target_elf if new_boot else 'aa' * 32}
            if topic=='firmware/query':
                return {'supported':True,'active':False,'pendingVerify':False,'nextPartition':{'label':'ota_1','size':0x300000}}
            if topic=='widget/list':
                self.lists+=1
                return {'ok':True,'complete':True,'items':[{'id':'original'}]+([{'id':'new-builtin'}] if self.lists>1 else [])}
            return {'transferId':payload['transferId'],'ok':True,'phase':topic.split('/')[-1],
                'seq':payload.get('seq'),'receivedBytes':len(raw),'sha256':opts.sha256,'version':opts.version,
                'targetPartition':'ota_1'}
        def send(self,topic,payload):self.calls.append(topic)

    link=Fake();saved={}
    with pytest.raises(RuntimeError,match='Component catalog changed'):
        ota.upgrade(link,opts,lambda key,value:saved.__setitem__(key,value))
    if lost_ack:
        assert 'commit' not in saved and saved['commit_observed']['appElfSha256'] == target_elf
    assert saved['before']['activeAppearanceSlot']==1
    assert saved['after_observed']['componentIds']==['original','new-builtin']
    assert saved['after_observed']['activeAppearanceSlot']==1
    if same_version:
        assert link.diags == 3
        assert saved['after_observed']['appElfSha256'] == target_elf
    assert 'after' not in saved  # A strict failure is never reported as a passed audit.
    assert link.calls.count('firmware/commit')==1
    assert 'firmware/abort' not in link.calls

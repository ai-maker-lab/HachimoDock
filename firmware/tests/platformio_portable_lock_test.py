"""Execute the real pre-build script with an inert SCons env, no PIO/device."""
import os
from pathlib import Path
import sys
from unittest.mock import patch
import pytest

ROOT=Path(__file__).resolve().parents[1]
SCRIPT=ROOT/'scripts/platformio_add_p4_toolchain.py'

class Env(dict):
    def __init__(self,root,family):
        super().__init__({'ENV': {}, 'PIOENV': f'esp32_p4_pico_{family}'})
        self.root=str(root);self.family=family;self.post=[]
    def subst(self,value):
        paths={'$PROJECT_DIR': self.root, '$PROJECT_BUILD_DIR': str(Path(self.root)/'.pio/build'),
               '$BUILD_DIR': str(Path(self.root)/'.pio/build/test')}
        return paths[value]
    def Replace(self,**values):self.update(values)
    def AppendUnique(self,**values):self.update(values)
    def GetProjectOption(self,key,default):
        return self.family if key=='custom_p4_chip_family' else default
    def AddPostAction(self,target,action):
        self.post.append((target,action))
    def PioPlatform(self):return self
    def get_package_dir(self,name):
        assert name=='toolchain-riscv32-esp';return None

def load(root,family,*,mirui=False):
    env=Env(root,family);callbacks=[]
    namespace={'env':env,'Import':lambda _:None}
    with (
        patch.dict(os.environ),
        patch('atexit.register',side_effect=lambda fn,*args:callbacks.append((fn,args))),
    ):
        for key in ('PET_P4_MIRUI_STACK','PET_P4_MIRUI_STACK_ARCHIVE','PETUI_MIRUI_CACHE'):
            os.environ.pop(key,None)
        os.environ['PET_P4_MIRUI_STACK'] = '1' if mirui else '0'
        os.environ['HACHIMI_BLE_DESKTOP'] = '0'
        exec(compile(SCRIPT.read_text(),str(SCRIPT),'exec'),namespace)
        assert os.environ['PET_P4_MIRUI_STACK_ARCHIVE']==env['ENV']['PET_P4_MIRUI_STACK_ARCHIVE']
    assert len(callbacks)==1 and len(env.post)==1
    return env,callbacks[0]

def test_enabled_mirui_archive_reaches_build_environment(tmp_path):
    archive=tmp_path/'libpet_mirui_stack.a'
    archive.touch()
    with patch('subprocess.check_output',return_value=f'{archive}\n') as build:
        env,_=load(tmp_path,'v3',mirui=True)
    cache=tmp_path/'.pio/build/mirui-stack'
    ar='riscv32-esp-elf-ar.exe' if os.name=='nt' else 'riscv32-esp-elf-ar'
    build.assert_called_once_with(
        [sys.executable,str(tmp_path/'native/sprite-stack/build.py'),
         '--ensure',str(cache),'--archive-tool',ar],text=True,cwd=str(tmp_path),
    )
    assert env['CPPDEFINES']==[('HACHI_STACK_ENABLED',1)]
    assert env['ENV']['PET_P4_MIRUI_STACK_ARCHIVE']==str(archive)
    assert (tmp_path/'.pio/build/test/config/optional-renderer-and-transport').read_text().splitlines()==[str(archive),'0']

@pytest.mark.parametrize('family,name',[('v1','dependencies.lock'),('v3','dependencies.v3.lock')])
def test_incremental_build_exit_restores_local_paths_without_binary_post_action(tmp_path,family,name):
    components=tmp_path/'components';components.mkdir();(components/'driver').mkdir()
    native=str(components/'driver');windows=native.replace('/','\\')
    content=f'''dependencies:
  local_a:
    source:
      path: {native}
    version: '1.2.3'
    component_hash: ffffffffffffffff
  local_b:
    source:
      path: "{windows}"
  unrelated:
    source:
      path: {tmp_path}-other/components/driver
  metadata:
    note: {native}
'''
    path=tmp_path/name;path.write_text(content)
    other=tmp_path/('dependencies.v3.lock' if family=='v1' else 'dependencies.lock');other.write_text('untouched\n')
    env,(callback,args)=load(tmp_path,family)
    # Simulate the successful no-relink build: never invoke env.post callbacks.
    callback(*args)
    expected=content.replace('path: '+native,'path: $PET_P4_PROJECT_DIR/components/driver').replace('path: "'+windows+'"','path: $PET_P4_PROJECT_DIR/components/driver')
    assert path.read_text()==expected and other.read_text()=='untouched\n'
    first=path.read_bytes();callback(*args);assert path.read_bytes()==first
    assert env['ENV']['PET_P4_PROJECT_DIR']==str(tmp_path)

def test_failed_or_interrupted_build_cleanup_does_not_guess_foreign_or_nested_dependency_paths(tmp_path):
    (tmp_path/'components').mkdir();(tmp_path/'components/driver').mkdir()
    lock=tmp_path/'dependencies.lock';original=f'  path: {tmp_path}/components/driver/nested\n  version: 9.8.7\n'
    lock.write_text(original);_,(callback,args)=load(tmp_path,'v1')
    with pytest.raises(RuntimeError,match='Unexpected project-local'):callback(*args)
    assert lock.read_text()==original
    lock.write_text('  path: /another/project/components/driver\n  version: 9.8.7\n');callback(*args)
    assert lock.read_text()=='  path: /another/project/components/driver\n  version: 9.8.7\n'

"""Desktop-only, explicit integer links. Never exercise a user's library."""
import copy
import json
from pathlib import Path

import pytest

SKILL = Path(__file__).resolve().parents[1] / 'skills/petui'
PAIR = json.loads((SKILL / 'contracts/field-links-v1.json').read_text(encoding='utf-8'))


def test_two_complete_packages_pass_authoring_checks(tmp_path, monkeypatch):
    monkeypatch.syspath_prepend(str(SKILL / 'scripts'))
    from validate_generated_widget import validate_widget
    from PIL import Image
    for role, component in [('source', 'lab-counter'), ('target', 'lab-view')]:
        root = tmp_path / component
        for part in ['pc', 'assets', 'runtime']:
            (root / part).mkdir(parents=True)
        for name, value in {
            'component.json': {'id': component, 'name': 'Progress', 'version': '1.0.0', 'kind': 'tool', 'description': 'Integration test'},
            'negative-screen.json': {'dashboard': PAIR['runtime']['dashboard']},
            'buttons.json': [], 'runtime/widget.json': PAIR['runtime'],
            'pc/application.json': PAIR[role], 'share.json': {'title': 'Progress'}
        }.items():
            (root / name).write_text(json.dumps(value), encoding='utf-8')
        img = Image.new('RGB', (640, 480), (24, 40, 80))
        img.paste((24, 180, 80), (0, 0, 60, 60))
        img.save(root / 'pc/cover.png')
        assert validate_widget(root) == []


@pytest.mark.parametrize('role,path,bad', [
    ('source','exports.score.ttl_sec', True), ('source','exports.score.ttl_sec', 3601),
    ('source','exports.score.unit', 'unknown'), ('source','exports.score.token', 'x'),
    ('source','sources.progress', {'kind':'document','initial':{'value':37}}),
    ('target','sources.link.component','../lab'), ('target','sources.link.component',''),
    ('target','bindings.score.pointer','/unit'), ('target','bindings.score.pointer','/token'),
    ('target','sources.link.field',''), ('target','exports', {'score':{'unit':'percent','ttl_sec':9}}),
])
def test_invalid_shared_fields(monkeypatch, role, path, bad):
    monkeypatch.syspath_prepend(str(SKILL / 'scripts'))
    from app_composition import composition_errors
    declaration = copy.deepcopy(PAIR[role])
    value = declaration['content'][0]
    parts = path.split('.')
    for part in parts[:-1]:
        value = value[part]
    value[parts[-1]] = bad
    assert composition_errors(declaration, PAIR['runtime'])

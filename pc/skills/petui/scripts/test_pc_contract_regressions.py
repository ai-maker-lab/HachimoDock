"""Focused pure contract checks; no compiler, credentials, network or device."""
import copy
import json
import unittest
from pathlib import Path
import bounded_app
import data_rows
import validate_generated_widget as validator
from app_services import application_errors

ROOT = Path(__file__).parent.parent
SUITE = json.loads((ROOT / 'contracts/pc-contract-regressions-v1.json').read_text(encoding='utf-8'))
COMPOSITION = json.loads((ROOT / 'contracts/composition-v1.json').read_text(encoding='utf-8'))


class DesktopActivityContract(unittest.TestCase):
    def test_shared_activity_vectors(self):
        for outcome, sources in COMPOSITION['desktopActivity'].items():
            for source in sources:
                with self.subTest(source=source):
                    declaration = copy.deepcopy(COMPOSITION['declaration'])
                    plan = declaration['content'][0]
                    plan['sources']['labels'] = source
                    plan['bindings']['caption']['pointer'] = '/status'
                    errors = application_errors(declaration, COMPOSITION['runtime'])
                    self.assertEqual(not errors, outcome == 'valid', errors)

    def test_documented_plan_and_refresh_only(self):
        guide = (ROOT / 'references/composition.md').read_text(encoding='utf-8')
        section = guide.split('## 本机活动统计\n', 1)[1]
        plan = json.loads(section.split('```json\n', 1)[1].split('```', 1)[0])
        self.assertEqual(plan['sources']['activity']['metrics'], ['keys'])
        for version in (1, 2, 3):
            with self.subTest(version=version):
                runtime = {
                    'host': True, 'tick': [], 'surface': {'bindings': 'p4-variable-bindings-v1'},
                    'vars': {k: {'type': 'string', 'init': ''} for k in ('keys', 'status')},
                    'transitions': [{'from': '*', 'on': 'host.refresh'}],
                }
                if version > 1:
                    runtime.update(host_context='p4-host-context-v1', input={'engine': 'p4-input-v1'})
                declaration = {
                    'schemaVersion': 1, 'engine': f'pc-app-composition-v{version}', 'service': 'composition',
                    'content': [plan], 'actions': {'host.refresh': 'activity:refresh'},
                }
                self.assertEqual(application_errors(declaration, runtime), [])
                for operation in ('start', 'stop', 'always', 'next'):
                    declaration['actions']['host.refresh'] = 'activity:' + operation
                    self.assertTrue(application_errors(declaration, runtime), operation)

    def test_duplicate_activity_aliases_are_rejected_even_when_both_are_bound(self):
        declaration = copy.deepcopy(COMPOSITION['declaration'])
        plan = declaration['content'][0]
        activity = {'kind': 'local-telemetry', 'source': 'desktop.activity'}
        plan['sources']['labels'] = activity
        plan['bindings']['caption']['pointer'] = '/status'
        plan['sources']['second'] = {'kind': 'local-telemetry', 'source': 'agent.usage'}
        plan['bindings']['count'] = {'source': 'second', 'pointer': '/today', 'fallback': 0}
        self.assertEqual(application_errors(declaration, COMPOSITION['runtime']), [])
        for options in ({}, {'lifecycle': 'foreground', 'metrics': ['keys']}):
            plan['sources']['second'] = {**activity, **options}
            self.assertTrue(application_errors(declaration, COMPOSITION['runtime']))


class PcContractRegressions(unittest.TestCase):
    def test_scene_guard_slots_match_complete_runtime_validator(self):
        for case in SUITE['sceneGuards']:
            with self.subTest(case=case['name']):
                errors = []
                # A v3 authoring target must explicitly negotiate v3. The
                # omitted-capability negative below keeps that gate intact.
                capabilities = {**validator.DEFAULT_CAPABILITIES, 'widgetQuota': case['runtime']['quota']}
                validator.validate_runtime(case['runtime'], 'game', Path('.'), capabilities, errors)
                self.assertEqual(not errors, case['expectedOk'], errors)
                if errors:
                    self.assertTrue(any('int' in e for e in errors), errors)

    def test_quota_v3_still_requires_explicit_target_capability(self):
        runtime = next(c['runtime'] for c in SUITE['sceneGuards'] if c['expectedOk'] and c['runtime']['quota']=='p4-quota-v3')
        errors = []
        validator.validate_runtime(runtime, 'game', Path('.'), validator.DEFAULT_CAPABILITIES, errors)
        self.assertTrue(any('widgetQuota=p4-quota-v3' in error for error in errors), errors)

    def test_navigation_actual_branch_and_from_page(self):
        for case in SUITE['navigation']:
            with self.subTest(case=case['name']):
                runtime = case['runtime']
                errors = []
                validator.validate_runtime(runtime, 'tool', Path('.'), validator.DEFAULT_CAPABILITIES, errors)
                self.assertEqual(errors, [])
                state = bounded_app.initial(runtime)
                state['history'] = list(case['initialHistory'])
                before = copy.deepcopy(state)
                result = bounded_app.action(runtime, state, case['action'])
                expected = case['expected']
                self.assertEqual((result['page'], result['vars']['hits'], result.get('history', [])),
                                 (expected['page'], expected['hits'], expected['history']))
                self.assertEqual(state, before)

    def test_data_projection_matches_filtered_pages(self):
        for case in SUITE['dataPaging']:
            with self.subTest(case=case['name']):
                runtime = case['runtime']
                variables = {k: v['init'] for k, v in runtime['vars'].items()}
                view = data_rows.view(case['rows'], {'filters': runtime['data']['filters']}, variables, 'page')
                expected = case['expected']
                self.assertEqual((view['count'], view['pages'], view['page']),
                                 (expected['count'], expected['pages'], expected['page']))

if __name__ == '__main__':
    unittest.main()

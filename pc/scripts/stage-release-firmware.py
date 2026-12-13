"""Stage the four desktop OTA inputs from an authenticated-by-digest public release."""
import argparse
from configparser import ConfigParser
import hashlib
import io
from functools import lru_cache
import json
import re
import os
import sys
import struct
import tempfile
import urllib.error
import urllib.request
import zipfile
from pathlib import Path

from firmware_stage import publish_batch

ROOT = Path(__file__).resolve().parents[2]
DESTINATION = ROOT / 'pc/src-tauri/firmware/esp32-p4'
DOWNLOAD_ROOT = 'https://github.com/ai-maker-lab/HachimoDock/releases/download'
RELEASE_API = 'https://api.github.com/repos/ai-maker-lab/HachimoDock/releases'
PROFILES = {
    'wifi6-v1': ('firmware.bin', 'wifi6', 1, 199),
    'wifi6-v3': ('firmware-v3.bin', 'wifi6', 300, 399),
    'pico-v1': ('firmware-pico-v1.bin', 'pico', 1, 199),
    'pico-v3': ('firmware-pico-v3.bin', 'pico', 300, 399),
}
APPLICATION_OFFSET = 0x10000
MAX_ARCHIVE_BYTES = 32 * 1024 * 1024
FACTORY_BYTES = 0x1780000


def verify(condition, message):
    if not condition:
        raise ValueError(message)


@lru_cache(maxsize=1)
def published_assets(tag):
    with urllib.request.urlopen(f'{RELEASE_API}/tags/{tag}', timeout=15) as response:
        release = json.loads(response.read(512 * 1024 + 1))
    verify(release['tag_name'] == tag and not release['draft'], 'Unexpected public release')
    return {asset['name']: asset['id'] for asset in release['assets']}


def download(name, size, tag):
    try:
        asset_id = published_assets(tag).get(name)
        if isinstance(asset_id, int) and asset_id > 0:
            request = urllib.request.Request(f'{RELEASE_API}/assets/{asset_id}',
                                             headers={'Accept': 'application/octet-stream'})
            with urllib.request.urlopen(request, timeout=25) as response:
                data = response.read(size + 1)
            if data.startswith(b'PK\x03\x04'):
                return data
    except (urllib.error.URLError, TimeoutError):
        pass
    with urllib.request.urlopen(f'{DOWNLOAD_ROOT}/{tag}/{name}', timeout=25) as response:
        return response.read(size + 1)


def extract(profile, release, local_assets, temporary):
    file, board, low, high = PROFILES[profile]
    version = release['desktopVersion']
    stem = f'HachimiDock_{version}_{profile}_FULL-FACTORY'
    archive = stem + '.zip'
    item, = (entry for entry in release['artifacts'] if entry['file'] == archive)
    app, = (entry for entry in release['firmware'] if entry['file'] == file)
    size = item['bytes']
    verify(0 < size <= MAX_ARCHIVE_BYTES, f'{profile}: invalid archive size')
    if local_assets:
        with (local_assets / archive).open('rb') as stream:
            data = stream.read(size + 1)
    else:
        data = download(archive, size, release['releaseTag'])
    verify(len(data) == size and hashlib.sha256(data).hexdigest() == item['sha256'],
           f'{profile}: factory package integrity check failed')
    archive_path = temporary / archive
    archive_path.write_bytes(data)
    with zipfile.ZipFile(archive_path) as package:
        members = package.infolist()
        package_root = f'HachimoDock-P4-{profile.rsplit("-", 1)[1]}_{app["version"]}_Factory-Flasher'
        image_name = f'HachimoDock-P4_{app["version"]}_factory.bin'
        expected_paths = {stem + '.bin', f'{package_root}/firmware/{image_name}'}
        matches = [member for member in members if member.filename in expected_paths]
        verify(len(matches) == 1 and matches[0].file_size == FACTORY_BYTES,
               f'{profile}: invalid factory image')
        length = app['bytes']
        verify(288 <= length <= 0x300000, f'{profile}: invalid application size')
        with package.open(matches[0]) as image:
            image.seek(APPLICATION_OFFSET)
            application = image.read(length)
    return stage_image(profile, release, application, temporary)


def stage_image(profile, release, application, temporary):
    file, board, low, high = PROFILES[profile]
    app, = (entry for entry in release['firmware'] if entry['file'] == file)
    verify(288 <= app['bytes'] <= 0x300000, f'{profile}: invalid application size')
    verify(len(application) == app['bytes'] and hashlib.sha256(application).hexdigest() == app['sha256'],
           f'{profile}: application integrity check failed')
    verify(application[0] == 0xE9 and struct.unpack_from('<H', application, 12) == (18,)
           and struct.unpack_from('<HH', application, 15) == (low, high)
           and application[48:80].split(b'\0')[0].decode('ascii') == release['firmwareVersion'] + '-' + board
           and application[32:36] == bytes.fromhex('3254cdab')
           and application[80:112].split(b'\0')[0] == b'pet_manager_p4_runtime'
           and app['version'] == release['firmwareVersion'] + '-' + board
           and app['boardModel'] == board and app['minChipRevision'] == low and app['maxChipRevision'] == high
           and hashlib.sha256(application[:-32]).digest() == application[-32:],
           f'{profile}: incorrect board, chip revision, version or image checksum')
    (temporary / file).write_bytes(application)
    return file



def extract_ota(release, item, local_assets, temporary):
    name = item['file']
    verify(name == f'HachimiDock_{release["desktopVersion"]}_OTA.zip', 'Unexpected OTA archive name')
    size = item['bytes']
    verify(0 < size <= MAX_ARCHIVE_BYTES, 'Invalid OTA archive size')
    if local_assets:
        with (local_assets / name).open('rb') as stream:
            data = stream.read(size + 1)
    else:
        data = download(name, size, release['releaseTag'])
    verify(len(data) == size and hashlib.sha256(data).hexdigest() == item['sha256'],
           'OTA archive integrity check failed')
    with zipfile.ZipFile(io.BytesIO(data)) as package:
        expected = {entry['file']: entry['bytes'] for entry in release['firmware']}
        members = package.infolist()
        verify(len(members) == 4 and {member.filename: member.file_size for member in members} == expected,
               'Unexpected OTA archive entries')
        return [stage_image(profile, release, package.read(file), temporary)
                for profile, (file, _, _, _) in PROFILES.items()]


def default_manifest(root):
    candidates = [root.parent]
    if root.parent.name == 'worktrees':
        candidates.append(root.parent.parent)
    managed = (any((parent / 'toolchains.local.json').is_file() for parent in candidates)
               or any(key in os.environ for key in ('HACHIMI_WORKSPACE_ROOT', 'HACHIMI_LOCAL_CONFIG')))
    # Public exports can also be checked out inside a managed workspace.
    if managed and (root / "scripts/build/local_config.py").is_file():
        sys.path.insert(0, str(root / 'scripts/build'))
        from local_config import resolve_local_paths
        workspace, _ = resolve_local_paths(root)
        return workspace / 'releases/latest-release.json'
    return root / 'latest-release.json'


def source_versions(root):
    profiles = ConfigParser(interpolation=None)
    profiles.read(root / 'firmware/platformio.ini', encoding='utf-8')
    versions = set()
    for profile, (_, board, _, _) in PROFILES.items():
        family = profile.rsplit('-', 1)[1]
        model = 'wifi6_system_settings' if board == 'wifi6' else 'pico'
        value = profiles[f'env:esp32_p4_{model}_{family}']['custom_p4_project_version']
        verify(value.endswith('-' + board), f'{profile}: unexpected source board label')
        versions.add(value.removesuffix('-' + board))
    verify(len(versions) == 1, 'Four source profiles disagree on firmware version')
    return versions.pop()


def stage_candidate(reports, images, expected, destination):
    identity = None
    records = []
    with tempfile.TemporaryDirectory(prefix='hachimo-candidate-ota-') as directory:
        temporary = Path(directory)
        for profile, (name, board, low, high) in PROFILES.items():
            report = json.loads((reports / profile / 'manifest.json').read_text(encoding='utf-8'))
            family = profile.split('-')[1]
            target = f'esp32_p4_{"wifi6_system_settings" if board == "wifi6" else "pico"}_{family}'
            verify((report['board'], report['family'], report['target']) == (board, family, target),
                   f'{profile}: unexpected candidate profile')
            key = report['sourceFingerprint'], report['commit'], report['dirty']
            verify(re.fullmatch('[a-f0-9]{64}', key[0]) and re.fullmatch('[a-f0-9]{40}', key[1])
                   and type(key[2]) is bool and (identity is None or key == identity),
                   f'{profile}: candidate images must share one source fingerprint and commit')
            identity = key
            record = dict(report['files']['firmware.bin'], file=name, boardModel=board,
                          minChipRevision=low, maxChipRevision=high, version=expected + '-' + board)
            records.append(record)
            data = (images / f'{profile}-firmware.bin').read_bytes()
            build = record['version'] + '+' + key[1][:12] + ('-dirty' if key[2] else '')
            verify((build + '\0').encode() in data, f'{profile}: candidate build identity mismatch')
            stage_image(profile, {'firmware': [record], 'firmwareVersion': expected}, data, temporary)
        publish_batch(destination, {r['file']: temporary / r['file'] for r in records}, records)
    print(f'Staged four candidate OTA images ({expected}), source fingerprint {identity[0]}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--assets-dir', type=Path, help='Read previously downloaded firmware ZIP files.')
    parser.add_argument('--manifest', type=Path, help='Use this release index for the batch.')
    parser.add_argument('--expected-firmware-version', help='Pin the full shared version, including its R number.')
    parser.add_argument('--destination', type=Path, default=DESTINATION, help='OTA resource directory.')
    parser.add_argument('--candidate-reports', type=Path, help='Use the four per-board ./build firmware manifests.')
    parser.add_argument('--candidate-images', type=Path, help='Use the image directory from the same candidate batch.')
    parser.add_argument('--print-manifest', action='store_true', help='Print the selected public index without staging.')
    args = parser.parse_args()
    if args.print_manifest:
        print(args.manifest or default_manifest(ROOT))
        return
    if args.candidate_reports or args.candidate_images:
        if not (args.candidate_reports and args.candidate_images) or args.manifest or args.assets_dir:
            parser.error('Specify both candidate paths or select a published release.')
        current = source_versions(ROOT)
        if args.expected_firmware_version and args.expected_firmware_version != current:
            parser.error('Candidate firmware must match the current source profiles.')
        return stage_candidate(args.candidate_reports, args.candidate_images, current, args.destination)
    manifest = args.manifest or default_manifest(ROOT)
    release = json.loads(manifest.read_text(encoding='utf-8'))
    version = release['desktopVersion']
    verify(re.fullmatch(r'\d+\.\d+\.\d+', version) and release['releaseTag'] == 'v' + version,
           'Invalid public release tag')
    # An explicitly pinned release regression may stage an earlier release.
    # Product packaging independently checks the current profiles and exact batch digests.
    expected = args.expected_firmware_version or source_versions(ROOT)
    if args.destination.resolve() == DESTINATION.resolve() and not args.manifest:
        verify(expected == source_versions(ROOT), 'Specify the exact manifest for a historical firmware regression.')
    verify(release['firmwareVersion'] == expected,
           f'{manifest} specifies {release["firmwareVersion"]}, expected {expected}. '
           'Select the matching manifest or build the candidate with ./build test-package.')
    with tempfile.TemporaryDirectory(prefix='hachimo-release-ota-') as directory:
        temporary = Path(directory)
        ota = [item for item in release['artifacts'] if item['role'] == 'firmware-ota']
        if ota:
            item, = ota
            files = extract_ota(release, item, args.assets_dir, temporary)
        else:
            files = [extract(profile, release, args.assets_dir, temporary) for profile in PROFILES]
        publish_batch(args.destination, {name: temporary / name for name in files}, release['firmware'])
    print(f'Staged four verified OTA images for HachimiDock {version} ({expected}) from {manifest}')


if __name__ == '__main__':
    main()

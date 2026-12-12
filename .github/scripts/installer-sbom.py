"""Generate or verify a CycloneDX inventory for one Admin-Tower Debian package."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
from urllib.parse import quote

ROOT = Path(__file__).resolve().parents[2]
NATIVE = ROOT / 'apps/desktop/tower-desktop/src-tauri'


def components():
    libraries = {}

    def add(ecosystem, name, version):
        purl = f'pkg:{ecosystem}/{quote(name)}@{quote(version)}'
        libraries[purl] = dict(type='library', name=name, version=version, purl=purl)

    tree = subprocess.check_output(
        ['cargo', 'tree', '--frozen', '--edges', 'normal', '--prefix', 'none', '--format', '{p}'],
        cwd=NATIVE, text=True)
    for line in tree.splitlines()[1:]:
        name, version, *_ = line.split()
        add('cargo', name, version.removeprefix('v'))

    seen = set()

    def visit(folder):
        folder = folder.resolve()
        if folder in seen:
            return
        seen.add(folder)
        package = json.loads((folder / 'package.json').read_text())
        if folder != ROOT:
            add('npm', package['name'], package['version'])
        required = package.get('dependencies', {})
        for name in set(required) | set(package.get('optionalDependencies', {})):
            for parent in (folder, *folder.parents):
                candidate = parent / 'node_modules' / name
                if (candidate / 'package.json').is_file():
                    visit(candidate)
                    break
                if parent == ROOT:
                    break
            else:
                if name in required:
                    raise ValueError(f'Unresolved dependency {name}')

    visit(ROOT)
    return [libraries[key] for key in sorted(libraries)]


def subject(package, commit):
    def field(name):
        return subprocess.check_output(['dpkg-deb', '--field', package, name], text=True).strip()

    if not re.fullmatch('[a-f0-9]{40}', commit):
        raise ValueError('Invalid source commit')
    name, version, arch = map(field, ('Package', 'Version', 'Architecture'))
    with package.open('rb') as data:
        digest = hashlib.file_digest(data, 'sha256').hexdigest()
    return {
        'type': 'application', 'name': name, 'version': version,
        'purl': f'pkg:deb/ubuntu/{name}@{version}?arch={arch}',
        'hashes': [{'alg': 'SHA-256', 'content': digest}],
        'properties': [{'name': 'admin-tower:source-commit', 'value': commit},
                       {'name': 'admin-tower:installer', 'value': package.name}],
    }


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('package', type=Path)
    parser.add_argument('commit')
    parser.add_argument('--verify', action='store_true')
    args = parser.parse_args()
    path = args.package.with_suffix('.cdx.json')
    expected = subject(args.package, args.commit)
    if not args.verify:
        document = {'bomFormat': 'CycloneDX', 'specVersion': '1.6', 'version': 1,
                    'metadata': {'component': expected}, 'components': components()}
        path.write_text(json.dumps(document, indent=2) + '\n')
    document = json.loads(path.read_text())
    if (document['bomFormat'] != 'CycloneDX' or document['specVersion'] != '1.6'
            or document['metadata']['component'] != expected):
        raise ValueError('SBOM does not match package or source commit')
    for ecosystem in ('cargo', 'npm'):
        if not any(item['purl'].startswith(f'pkg:{ecosystem}/') for item in document['components']):
            raise ValueError(f'Missing {ecosystem} inventory')
    print(f"Verified {path.name} with {len(document['components'])} components")


if __name__ == '__main__':
    main()

#!/usr/bin/env python3
"""Route trusted Dependabot updates to deps using GitHub metadata only."""

import json
import os
import re
import subprocess
import sys
import tomllib

REPO = os.environ['GITHUB_REPOSITORY']
PR = int(os.environ['PR_NUMBER'])
ROOT = f'repos/{REPO}'
LOCKS = ('Cargo.lock', 'packaging/tools/Cargo.lock')
DEPENDENCY_FILES = {path for lock in LOCKS for path in (lock, lock.replace('.lock', '.toml'))}


def gh(*args):
    return subprocess.check_output(['gh', *args], text=True)


def api(path):
    return json.loads(gh('api', path))


def git(*args):
    return subprocess.check_output(['git', *args], text=True)


def fixed_on_deps(advisories):
    if not advisories:
        return False
    versions = {}
    for path in LOCKS:
        for package in tomllib.loads(git('show', f'origin/deps:{path}'))['package']:
            if package.get('source', '').startswith('registry+'):
                versions.setdefault(package['name'], set()).add(package['version'])
    for ghsa in advisories:
        advisory = api(f'advisories/{ghsa}')
        vulnerabilities = [item for item in advisory['vulnerabilities'] if item['package']['ecosystem'] == 'rust']
        if not vulnerabilities:
            return False
        for item in vulnerabilities:
            constraint = item['vulnerable_version_range']
            for version in versions.get(item['package']['name'], ()):
                if is_vulnerable(version, constraint) is not False:
                    return False
    return True


def is_vulnerable(version, constraint):
    # Ambiguous version syntax keeps the original PR open.
    semver = r'([0-9]+)\.([0-9]+)\.([0-9]+)'
    current = re.fullmatch(semver, version)
    if not current:
        return None
    current_version = tuple(map(int, current.groups()))
    tests = []
    for part in constraint.split(','):
        match = re.fullmatch(r'(<=|>=|=|<|>)?\s*' + semver, part.strip())
        if not match:
            return None
        operator, *numbers = match.groups()
        bound = tuple(map(int, numbers))
        tests.append({None: current_version == bound, '=': current_version == bound,
                      '<': current_version < bound, '<=': current_version <= bound,
                      '>': current_version > bound, '>=': current_version >= bound}[operator])
    return all(tests)


def output(**values):
    with open(os.environ['GITHUB_OUTPUT'], 'a', encoding='utf-8') as stream:
        for key, value in values.items():
            print(f'{key}={value}', file=stream)


def main():
    info = api(f'{ROOT}/pulls/{PR}')
    branch = info['head']['ref']
    if (info['state'] != 'open' or info['user']['login'] != 'dependabot[bot]'
            or info['head']['repo']['full_name'] != REPO or not branch.startswith('dependabot/')):
        return
    sha = info['head']['sha']
    base = info['base']['ref']
    if base == 'deps':
        output(pr=PR, head=sha)
        return
    if base != 'main':
        return
    git('fetch', 'origin', 'deps')
    advisory_ids = set(re.findall(r'GHSA-[a-z0-9]{4}-[a-z0-9]{4}-[a-z0-9]{4}', info['body'] or '', re.I))
    # Advisory lookup needs a read-only token when GitHub omits alert IDs from the PR.
    if os.environ.get('DEPENDABOT_ALERTS_TOKEN'):
        alert_json = subprocess.check_output(
            ['gh', 'api', '--paginate', '--slurp', f'{ROOT}/dependabot/alerts?state=open&per_page=100'],
            text=True, env={**os.environ, 'GH_TOKEN': os.environ['DEPENDABOT_ALERTS_TOKEN']})
        alerts = [alert for page in json.loads(alert_json) for alert in page]
        files = [entry for page in json.loads(gh('api', '--paginate', '--slurp', f'{ROOT}/pulls/{PR}/files')) for entry in page]
        patch = '\n'.join(entry.get('patch', '') for entry in files if entry['filename'] in LOCKS)
        crates = set(re.findall(r'^[- ]name = "([^"]+)"', patch, re.M))
        advisory_ids.update(alert['security_advisory']['ghsa_id'] for alert in alerts
                            if alert['dependency']['package']['name'] in crates)
    if os.environ.get('DEPENDABOT_ALERTS_TOKEN') and fixed_on_deps(advisory_ids):
        gh('pr', 'close', str(PR), '--repo', REPO, '--delete-branch')
        return
    if '--verify-only' in sys.argv:
        print('Original PR remains open until all advisories can be verified on deps')
        return
    files = [entry for page in json.loads(gh('api', '--paginate', '--slurp', f'{ROOT}/pulls/{PR}/files')) for entry in page]
    names = {entry['filename'] for entry in files}
    if names and (names <= DEPENDENCY_FILES or all(re.fullmatch(r'\.github/(workflows/[^/]+\.ya?ml|actions/[^/]+/action\.ya?ml)', name) for name in names)):
        gh('pr', 'edit', str(PR), '--repo', REPO, '--base', 'deps')
        output(pr=PR, head=sha)
        return
    selected = sorted(names & DEPENDENCY_FILES)
    if not advisory_ids or not selected:
        raise SystemExit('Mixed Dependabot changes need advisory and manifest evidence before routing')
    replacement = f'automation/dependabot-{PR}'
    git('fetch', 'origin', f'refs/pull/{PR}/head')
    patch = git('diff', f"{info['base']['sha']}...{sha}", '--', *selected)
    git('switch', '--detach', 'origin/deps')
    subprocess.run(['git', 'apply', '--index', '--3way', '-'], input=patch, text=True, check=True)
    if not git('diff', '--cached', '--name-only').strip():
        raise SystemExit('No missing dependency changes could be applied safely')
    git('-c', 'user.name=github-actions[bot]', '-c', 'user.email=41898282+github-actions[bot]@users.noreply.github.com',
        'commit', '-m', f'Fix dependencies from Dependabot PR #{PR}')
    replacement_sha = git('rev-parse', 'HEAD').strip()
    git('push', 'origin', f'HEAD:refs/heads/{replacement}')
    link = gh('pr', 'create', '--repo', REPO, '--base', 'deps', '--head', replacement,
              '--title', f'Fix security dependencies from #{PR}', '--body', f'Dependency manifests and lockfiles from #{PR}.').strip()
    output(pr=int(link.rsplit('/', 1)[1]), head=replacement_sha, original=PR)


if __name__ == '__main__':
    main()

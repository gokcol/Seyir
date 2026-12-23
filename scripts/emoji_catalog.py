"""Rebuild Seyir's offline emoji catalog with Python 3 and the upstream data in a directory.

twemoji.tgz  https://codeload.github.com/jdecked/twemoji/tar.gz/refs/tags/v17.0.3
cldr.tgz     https://registry.npmjs.org/cldr-annotations-full/-/cldr-annotations-full-48.0.0.tgz
emoji17.txt  https://www.unicode.org/Public/17.0.0/emoji/emoji-test.txt
Unicode-LICENSE.txt  https://www.unicode.org/license.txt
"""
from pathlib import Path
import json
import re
import sys
import tarfile
import zlib

data = Path(sys.argv[1])
root = Path(__file__).resolve().parents[1]
dest = root / "assets" / "emoji"
dest.mkdir(exist_ok=True)
svgs = {}
with tarfile.open(data / 'twemoji.tgz') as tw:
    for member in tw:
        if member.name.endswith('LICENSE-GRAPHICS'):
            license_text = tw.extractfile(member).read().decode()
            (dest / 'LICENSE-GRAPHICS').write_text(''.join(s.rstrip() + '\n' for s in license_text.splitlines()))
        if '/assets/svg/' in member.name and member.name.endswith('.svg'):
            key = ''.join(chr(int(part, 16)) for part in Path(member.name).stem.split('-'))
            svg = tw.extractfile(member).read().decode().strip()
            assert '<script' not in svg and 'href=' not in svg and '\t' not in svg
            svgs[key.replace('\ufe0f', '')] = svg.replace('\n', ' ')

(dest / 'Unicode-LICENSE.txt').write_bytes((data / 'Unicode-LICENSE.txt').read_bytes())
languages = ['en'] + sorted(p.stem for p in (root / 'src/locales').glob('*.tsv'))
with tarfile.open(data / 'cldr.tgz') as cldr:
    dictionaries = {}
    for code in languages:
        name = {'nb': 'no', 'en-GB': 'en-GB'}.get(code, code.split('-')[0])
        annotations = json.load(cldr.extractfile(
            f'package/annotations/{name}/annotations.json'))['annotations']['annotations']
        dictionaries[code] = {k.replace('\ufe0f', ''): v for k, v in annotations.items()}
        if code == 'en-GB':
            dictionaries[code] = {**dictionaries['en'], **dictionaries[code]}

groups = []
items = []
names = []
seen = set()
for line in (data / 'emoji17.txt').read_text().splitlines():
    if line.startswith('# group:'):
        group = line.split(': ')[1]
        if group != 'Component':
            groups.append(group)
    if '; fully-qualified' not in line or group == 'Component':
        continue
    char, version, title = line.split('# ', 1)[1].split(' ', 2)
    key = char.replace('\ufe0f', '')
    if key not in svgs or key in seen:
        continue
    seen.add(key)
    tones = [ord(c) - 0x1f3fa for c in key if 0x1f3fb <= ord(c) <= 0x1f3ff]
    tone = 0 if not tones else tones[0] if len(set(tones)) == 1 else 6
    base = re.sub('[🏻-🏿]', '', key)
    items.append([groups.index(group), tone, char, title, svgs[key]])
    names.append(base)

def write(filename, records):
    text = '\n'.join('\t'.join(str(v) for v in record) for record in records)
    (dest / filename).write_bytes(zlib.compress(text.encode(), 9))

assert len(items) > 3800 and len(groups) == 9
write('catalog.z', items)
for code, annotations in dictionaries.items():
    def search(key):
        annotation = annotations.get(key, {})
        title = annotation.get('tts', [''])[0]
        return title, ' '.join(annotation.get('default', []))
    write(code + '.z', [search(key) for key in names])
print(len(items), 'emoji,', len(set(names)), 'base sequences,', len(languages), 'languages')

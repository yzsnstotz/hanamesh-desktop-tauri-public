import hashlib
import json
from pathlib import Path
import sys


app = Path(sys.argv[1])
macho = {
    bytes.fromhex(magic)
    for magic in ('feedface', 'cefaedfe', 'feedfacf', 'cffaedfe',
                  'cafebabe', 'bebafeca', 'cafebabf', 'bfbafeca')
}
records = {}
for file in sorted(app.rglob('*')):
    relative = file.relative_to(app)
    if '_CodeSignature' in relative.parts or relative.as_posix() == 'Contents/CodeResources':
        continue
    if file.is_symlink():
        records[str(relative)] = {'link': str(file.readlink())}
    elif file.is_file():
        with file.open('rb') as content:
            if content.read(4) in macho:
                records[str(relative)] = {'kind': 'mach-o'}
            else:
                content.seek(0)
                digest = hashlib.sha256()
                for chunk in iter(lambda: content.read(1024 * 1024), b''):
                    digest.update(chunk)
                records[str(relative)] = {'sha256': digest.hexdigest()}
if 'Contents/Info.plist' not in records:
    sys.exit('check 7 C19: no app bundle resources found')
print(json.dumps(records, sort_keys=True))

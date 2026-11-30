"""Makes dist/BotChat-for-Mac.zip: the app's source (no keys, no backups, no personal files) and a
double-click script that builds Bot Chat on a Mac and puts it in Applications. A Mac app can only be
built on a Mac, so this is how a Mac gets it until GitHub builds are set up.
Usage: python -I tools/make_mac_package.py"""
import io, os, re, zipfile
from PIL import Image

here = os.path.dirname(os.path.abspath(__file__))
top = os.path.normpath(os.path.join(here, '..'))
out = os.path.join(top, 'dist', 'BotChat-for-Mac.zip')
ROOT = 'BotChat-for-Mac'

def add(z, path, arc, mode=0o644):
    info = zipfile.ZipInfo(arc, date_time=(2026, 11, 29, 12, 0, 0))
    info.external_attr = (mode | 0o100000) << 16
    info.compress_type = zipfile.ZIP_DEFLATED
    z.writestr(info, open(path, 'rb').read() if isinstance(path, str) else path)

SKIP = re.compile(r'(^|/)(backup-|\.|target)')
with zipfile.ZipFile(out, 'w') as z:
    # Source only: the program, its icon files and the add-on it carries.
    for name in ('Cargo.toml', 'Cargo.lock', 'build.rs'):
        add(z, os.path.join(top, name), f'{ROOT}/source/{name}')
    for folder in ('src', 'assets', 'extension'):
        for root, _, files in os.walk(os.path.join(top, folder)):
            for f in files:
                p = os.path.join(root, f)
                rel = os.path.relpath(p, top).replace('\\', '/')
                if SKIP.search(rel) or f.endswith(('.pem', '.key', '.log')):
                    continue
                add(z, p, f'{ROOT}/source/{rel}')
    # The icon as a PNG (the Mac script turns it into the app icon).
    ico = Image.open(os.path.join(top, 'assets', 'bot-chat.ico'))
    ico.size = max(ico.info.get('sizes', [ico.size]))
    png = io.BytesIO()
    ico.convert('RGBA').resize((256, 256), Image.LANCZOS).save(png, 'PNG')
    add(z, png.getvalue(), f'{ROOT}/source/icon.png')
    script = open(os.path.join(here, 'mac', 'Build Bot Chat for Mac.command'), 'rb').read().replace(b'\r\n', b'\n')
    add(z, script, f'{ROOT}/Build Bot Chat for Mac.command', 0o755)
    readme = '\n'.join([
        'Bot Chat for Mac',
        '',
        '1. Double-click the folder you unzipped, then double-click "Build Bot Chat for Mac.command".',
        '   If your Mac says it can\'t be opened because it\'s from an unidentified developer: right-click the file,',
        '   choose Open, then press Open again.',
        '2. It installs Apple\'s free command line tools and Rust if you don\'t have them (it tells you), then builds',
        '   Bot Chat. The first build takes about 10 to 20 minutes.',
        '3. When it finishes, Bot Chat opens and is in your Applications folder.',
        '',
        'Chatting with your Bots, memory, your own AI key, Ollama on your Mac, Firefly, Gmail and the phone link are',
        'built for Mac. Voice calls and the Bot\'s own computer use Windows features and are Windows-only for now.',
        'This Mac version is new: if something doesn\'t work, tell Max what you saw.',
        '',
    ])
    add(z, readme.encode('utf8'), f'{ROOT}/READ ME FIRST.txt')
print(os.path.getsize(out) // 1024, 'KB ->', out)

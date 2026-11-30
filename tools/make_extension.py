"""Builds the Bot Chat add-on for Chrome: extension/bots.js from src/templates.rs, the icons from
assets/bot-chat.ico, dist/BotChat-for-Chrome.zip (with a double-click installer, also copied into the
website), and dist/chrome-store/ (the package and listing text for the Chrome Web Store).
Usage: python -I tools/make_extension.py"""
import json, os, re, shutil, zipfile
from PIL import Image

here = os.path.dirname(os.path.abspath(__file__))
top = os.path.join(here, '..')
ext = os.path.join(top, 'extension')
NL = '\r\n'

rs = open(os.path.join(top, 'src', 'templates.rs'), encoding='utf8').read()
un = lambda s: s.replace("\\'", "'").replace('\\"', '"')
jobs = re.findall(r'Template \{ category: "([^"]+)", name: "([^"]*)", title: "([^"]+)", task: "([^"]+)", about: "([^"]+)" \}', rs)
bots = [{'category': c, 'name': 'Meeting Bot' if n == 'Penny' else n, 'title': un(t), 'task': un(k), 'about': un(a)} for c, n, t, k, a in jobs]
# The Bots' faces (the same face drawings as the app and the website gallery).
gal = os.path.join(top, 'docs', 'site2', 'bots', 'index.html')
faces = [re.sub(r'\s(width|height|class|style)="[^"]*"', '', f) for f in re.findall(r'<li class="bot-row">(<svg.*?</svg>)', open(gal, encoding='utf8').read(), flags=re.S)] if os.path.exists(gal) else []
open(os.path.join(ext, 'bots.js'), 'w', encoding='utf8').write(
    '// Made by tools/make_extension.py from the app\'s ready-made Bot jobs (src/templates.rs).\nconst BOTS = '
    + json.dumps(bots, ensure_ascii=False, indent=0) + ';\nconst FACES = ' + json.dumps(faces) + ';\n')

os.makedirs(os.path.join(ext, 'icons'), exist_ok=True)
ico = Image.open(os.path.join(top, 'assets', 'bot-chat.ico'))
biggest = max(ico.info.get('sizes', [ico.size]))
ico.size = biggest
big = ico.convert('RGBA')
for s in (16, 32, 48, 128):
    big.resize((s, s), Image.LANCZOS).save(os.path.join(ext, 'icons', f'{s}.png'))

# A double-click installer for Windows: opens Chrome's extensions page and copies the folder's address.
INSTALL_CMD = NL.join([
    '@echo off',
    'title Bot Chat for Chrome',
    'set "FOLDER=%~dp0BotChat-for-Chrome"',
    'if not exist "%FOLDER%\\manifest.json" (',
    '  echo Please unzip the download first: right-click the zip, Extract All, then open this file again.',
    '  pause',
    '  exit /b 1',
    ')',
    '<nul set /p="%FOLDER%" | clip',
    'start "" chrome "chrome://extensions/"',
    'echo.',
    "echo Chrome's extensions page is opening, and the add-on's folder is copied for you.",
    'echo.',
    'echo   1. Switch on Developer mode (top right).',
    'echo   2. Press Load unpacked.',
    'echo   3. Click the address bar at the top of the window, press Ctrl+V and Enter, then Select Folder.',
    'echo   4. Click the puzzle piece in Chrome and pin Bot Chat (or press Alt+B).',
    'echo.',
    'echo Keep this folder: Chrome loads Bot Chat from it.',
    'pause',
    '',
])
README = NL.join([
    'Bot Chat for Chrome',
    '',
    '1. Right-click this zip, Extract All.',
    "2. Double-click 'Install Bot Chat in Chrome.cmd' (it opens Chrome and copies the folder for you).",
    '3. Follow the four steps it shows.',
    '',
    'On a Mac or Linux: open chrome://extensions, switch on Developer mode, press Load unpacked and pick the BotChat-for-Chrome folder.',
    '',
])

out = os.path.join(top, 'dist', 'BotChat-for-Chrome.zip')
os.makedirs(os.path.dirname(out), exist_ok=True)
with zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED) as z:
    for root, _, files in os.walk(ext):
        for f in files:
            p = os.path.join(root, f)
            z.write(p, os.path.join('BotChat-for-Chrome', os.path.relpath(p, ext)))
    z.writestr('Install Bot Chat in Chrome.cmd', INSTALL_CMD)
    z.writestr('READ ME FIRST.txt', README)
site = os.path.join(top, 'docs', 'site2')
if os.path.isdir(site):
    shutil.copy(out, os.path.join(site, 'BotChat-for-Chrome.zip'))

# The Chrome Web Store package: the add-on itself with its files at the top (no key: the store gives its own).
store = os.path.join(top, 'dist', 'chrome-store')
shutil.rmtree(store, ignore_errors=True)
os.makedirs(store)
manifest = json.load(open(os.path.join(ext, 'manifest.json'), encoding='utf8'))
manifest.pop('key', None)
with zipfile.ZipFile(os.path.join(store, 'BotChat-for-Chrome-store.zip'), 'w', zipfile.ZIP_DEFLATED) as z:
    for root, _, files in os.walk(ext):
        for f in files:
            p = os.path.join(root, f)
            rel = os.path.relpath(p, ext)
            if rel == 'manifest.json':
                z.writestr(rel, json.dumps(manifest, indent=2))
            else:
                z.write(p, rel)
print(len(bots), 'Bots,', os.path.getsize(out) // 1024, 'KB ->', out)

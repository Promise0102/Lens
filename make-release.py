"""Build distributable UTF-8 ZIPs, with a bounded allow-list for source files."""
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
import argparse, configparser, hashlib, os, re
base = Path(__file__).resolve().parent
ver = '1.1.7.24'
title = 'Lens'
stage = base / ('export-' + ver)
glass_mods = {
    'zen-explorer-styler': ('zen-explorer.wh.cpp', '1.7.21', 'explorer.exe'),
    'zen-startmenu-acrylic': ('zen-startmenu-acrylic.wh.cpp', '4.1.13', 'StartMenuExperienceHost.exe|SearchHost.exe|SearchApp.exe'),
    'zen-notificationcenter-acrylic': ('zen-notificationcenter-acrylic.wh.cpp', '4.2.4', 'ShellExperienceHost.exe|ShellHost.exe'),
    'windows-11-settings-styler-fork': ('windows-11-settings-styler-fork.wh.cpp', '4.2.7', 'SystemSettings.exe'),
}
def check_glass(root):
    """Check the clean, portable build tree before archiving either deliverable."""
    upstream=base/'third-party/ExplorerGlass'
    runtime=root/'Windhawk'
    mods=runtime/'AppData/Engine/Mods'
    ids={'local@'+key for key in glass_mods}
    expected_ini={name+'.ini' for name in ids}
    if {p.name for p in mods.glob('*.ini')}!=expected_ini:
        raise ValueError('Expected exactly the four bundled style configurations in '+str(mods))
    def config(path):
        ini=configparser.ConfigParser(interpolation=None,delimiters=('=',))
        ini.read_string(path.read_text(encoding='utf-16'))
        return ini
    expected={'README.md','Windhawk-LICENSE.txt','Zen-LICENSE.txt'}
    runtime_files={'command-line.txt','windhawk.exe','windhawk-cli.exe','windhawk-core.dll',
                   'windhawk.ini','Engine/2.0.0/engine.ini','AppData/settings.ini','AppData/Engine/settings.ini'}
    for arch in ('32','64'):
        for part in ('windhawk.dll','msdia140_windhawk.dll','symsrv_windhawk.dll','symsrv.yes'):
            runtime_files.add('Engine/2.0.0/'+arch+'/'+part)
    for part in ('libc++.whl','libunwind.whl','windhawk-mod-shim.dll'):
        runtime_files.add('AppData/Engine/Mods/64/'+part)
    for key,(src,version,targets) in glass_mods.items():
        identifier='local@'+key
        ini=config(mods/(identifier+'.ini'))['Mod']
        library=ini['LibraryFileName']
        if (ini['Version']!=version or ini['Architecture']!='x86-64' or ini['Include']!=targets or
                ini['Disabled']!='0' or not re.fullmatch(re.escape(identifier+'_'+version+'_')+r'[0-9]+\.dll',library)):
            raise ValueError('Wrong bundled module configuration: '+identifier)
        local='AppData/ModsSource/'+identifier+'.wh.cpp'
        if (upstream/src).read_text(encoding='utf-8-sig')!=(runtime/local).read_text(encoding='utf-8-sig'):
            raise ValueError('Module source mismatch: '+identifier)
        if root==upstream:expected.add(src)
        runtime_files.update((local, 'AppData/Engine/Mods/'+identifier+'.ini', 'AppData/Engine/Mods/64/'+library))
    engine=config(runtime/'AppData/Engine/settings.ini')['Settings']
    targets={name for _,_,spec in glass_mods.values() for name in spec.split('|')}
    if set(engine['Include'].split('|'))!=targets or engine['Exclude']!='*':
        raise ValueError('Unexpected system glass scope')
    if len(runtime_files)!=31:raise ValueError('Unexpected system glass runtime manifest')
    expected.update('Windhawk/'+name for name in runtime_files)
    found={p.relative_to(root).as_posix() for p in root.rglob('*') if p.is_file()}
    if found!=expected or any((runtime/p).exists() for p in ('Compiler','ModsRuntime','AppData/Engine/ModsWritable','AppData/Engine/Symbols')):
        raise ValueError('Unexpected or missing glass files. Use a clean staging directory.')
def archive(dest, root, files):
    temp = dest.with_suffix('.writing')
    with ZipFile(temp, 'x', ZIP_DEFLATED, compresslevel=6) as z:
        for p in sorted(files):
            if not p.is_file(): continue
            path = p.relative_to(root).as_posix()
            if not p.resolve().is_relative_to(root) or p.is_symlink(): raise ValueError(path)
            if '/Data/' in path or '/Diagnostics/' in path or '/.git/' in path or '/node_modules/' in path:
                raise ValueError('Personal or development data in release: '+path)
            if p.suffix.lower()=='.plugin' or p.name.lower() in ('lyrics_bridge.h','lyrics_bridge.cpp','windhawk-ui.exe','lumetaskbarcore.exe'):
                raise ValueError('Retired file in release: '+path)
            z.write(p, path)
    with ZipFile(temp) as z:
        assert z.testzip() is None
        print(dest.name, len(z.infolist()), 'entries', temp.stat().st_size, 'bytes', hashlib.sha256(temp.read_bytes()).hexdigest())
    os.replace(temp, dest)
def source():
    check_glass(base/'third-party/ExplorerGlass')
    exclude = ['Lumedesktop-1.1.7/build-artifacts','Lumedesktop-1.1.7/showcase','Lumedesktop-1.1.7/native-rebuild/brim/obj','Lumedesktop-1.1.7/native-rebuild/brim/bin',
               'MiFi-client/vendor/webview','MiFi-client/vendor/webview.zip','MiFi-client/vendor/preview.json.gz',
               'MiFi-client/vendor/preview-assets.zip','MiFi-client/dist','MiFi-client/tests/bin',
               'MiFi-client/upstream/web/node_modules']
    for name in ('Lumedesktop-1.1.7','MiFi-client','installer','LumaDrop','WindSend-Android','third-party/WindSend-1.8.1','third-party/ExplorerGlass'):
        for directory, dirs, files in os.walk(base / name):
            d=Path(directory)
            dirs[:] = [f for f in dirs if f not in ('.git','node_modules','__pycache__') and (d/f).relative_to(base).as_posix() not in exclude]
            if name=='WindSend-Android' and 'tls' in dirs and re.fullmatch(
                    r'core/protocol/src/(main|test|testFixtures)/kotlin/com/doraemon/windsend/protocol',
                    d.relative_to(base/name).as_posix()):
                # This exact source path holds Kotlin TLS clients and protocol tests.
                # Exclude runtime certificate directories everywhere else.
                for p in (d/'tls').glob('*.kt'):
                    if p.is_file() and not p.is_symlink():yield p
            if name in ('LumaDrop','WindSend-Android'):
                dirs[:]=[f for f in dirs if f not in ('.gradle','.kotlin','.vendor','.idea','build','dist','out','test-bin','.cxx','keystore','logs','tls')]
            for filename in files:
                if filename.lower() in ('lyrics_bridge.h','lyrics_bridge.cpp'):continue
                if name in ('LumaDrop','WindSend-Android') and (filename in ('local.properties','key.properties','phones.json','config.yaml','gradle-local.properties') or filename.lower().endswith(('.p12','.jks','.keystore','.dpapi','.pem','.apk','.aab','.log','.exe','.class','.key','.tmp'))):
                    continue
                if (d/filename).relative_to(base).as_posix() not in exclude and not filename.startswith(('.icon-', '.package-', '.copy-')):
                    yield d/filename
    for item in ['package-local.ps1','prepare-explorer-glass.ps1','BUILD-LOCAL.md','使用说明.md','make-release.py','README.md','LICENSE','docs/THIRD-PARTY-NOTICES.txt','docs/images/music.png','docs/images/notifications.png']:
        yield base/item
    for item in ['ui-simulation.cjs','render-card.in','render-card.ps1','test-appearance.ps1','appearance-test.cpp',
                 'check-desktop-still.cpp','measure-card.ps1',
                 'engine-bench/bench.py','engine-bench/probe.js','engine-bench/EdgeHost.cs','engine-bench/results.json','engine-bench/测试说明.md']:
        p=base/'simulation'/item
        if p.is_file():yield p
    # Keep only top-level test source and explicitly synthetic fixtures.
    # Downloaded pages, local captures, generated results and credentials stay out.
    radar=base/'simulation'/'reset-radar'
    for p in radar.glob('*'):
        if not p.is_file() or p.is_symlink() or p.name.startswith(('.', '~')): continue
        if p.suffix.lower() in ('.ps1','.cpp','.h','.py') or (
                p.suffix.lower()=='.json' and re.search(r'(?:^|[._-])fake(?:$|[._-])',p.stem,re.I)):
            yield p
    # Offline lyric tests only. Never walk development captures, caches,
    # private inputs or local playback directories, even through a link.
    lyrics_tests=base/'simulation'/'online-lyrics'
    if not lyrics_tests.is_symlink() and not lyrics_tests.is_junction():
        for p in lyrics_tests.glob('*'):
            if not p.is_file() or p.is_symlink() or p.name.startswith(('.', '~')): continue
            if re.search(r'(?:^|[._-])(?:tmp|temp|scratch|debug|private|real|capture|dump|raw|live|credentials|secrets|token|cookie|bak|local-check)(?:$|[._-])',p.stem,re.I): continue
            if p.suffix.lower() in ('.ps1','.cpp','.h','.py','.cjs') or (
                    p.suffix.lower()=='.json' and re.search(r'(?:^|[._-])fake(?:$|[._-])',p.stem,re.I)):
                yield p
    for folder in ('message-popup','tile-snap','player-icon','lyrics-probe','paste-popup'):
        tests=base/'simulation'/folder
        if tests.is_symlink() or tests.is_junction(): continue
        for p in tests.glob('*'):
            if (p.is_file() and not p.is_symlink() and not p.name.startswith(('.', '~')) and
                    p.suffix.lower() in ('.cpp','.h','.ps1','.cjs')):
                yield p
    for p in (base/'simulation'/'taskbar-middle').glob('*'):
        if (p.is_file() and not p.is_symlink() and not p.name.startswith(('.', '~')) and
                p.suffix.lower() in ('.ps1','.cpp','.h')):
            yield p
    for folder in ('visible-lyrics','lyrics-island','system-glass-ui','backdrop-test','glass-memory','manager-memory',
                   'brightness-actions','brightness-hardware','home-opacity','island-link','link-host','link-ui','drop-interop','android-clip','organizer-multi','organizer-ui','explorer-glass'):
        for p in (base/'simulation'/folder).glob('*'):
            if p.suffix in ('.ps1','.cpp','.mjs','.cjs','.md','.h','.py','.go','.java','.kt'):yield p
if __name__=='__main__':
    options=argparse.ArgumentParser()
    options.add_argument('kind',choices=['app','source'])
    options.add_argument('--out',type=Path,default=base.parent)
    args=options.parse_args()
    args.out.mkdir(exist_ok=True,parents=True)
    prefix=title+'-'+ver+'-'
    if args.kind=='app':
        folder=stage/title
        check_glass(folder/'Glass')
        if (folder/'Plugins').exists() or (folder/'licenses'/'LICENSE-LyricsIslandBNCM.txt').exists():
            raise ValueError('Retired files present in staging folder')
        assert (folder/'ui/organizer.css').is_file() and (folder/'ui-recovery/organizer.css').is_file()
        for path in ('Link/LumaDrop.exe','Link/WindSend-S-Rust.exe','Link/Android/LumaLink-1.8.1-Android.apk','ui/link.js','licenses/WindSend-MIT.txt'):
            if not (folder/path).is_file():raise SystemExit('Missing '+path)
        assert not any((folder/'Link'/p).exists() for p in ('tls','phones.json','config.yaml','logs'))
        for path in ('Lens.exe','Lens.ico','taskbar-runtime/x64/LensTaskbar.exe','taskbar-runtime/arm64/LensTaskbar.exe','ui/lyric-overlay.js','ui-recovery/lyric-overlay.js','ui/system-glass.css','ui/system-glass.js'):
            if not (folder/path).is_file():raise SystemExit('Missing '+path)
        archive(args.out/(prefix+'Windows-x64.zip'),stage,folder.rglob('*'))
    else:
        archive(args.out/(prefix+'源码.zip'),base,source())

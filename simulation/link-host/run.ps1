# Build a temporary copy of only the local process owner, pointing exclusively
# to the fake binaries built here. No production program or user settings.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
elseif(Test-Path -LiteralPath "$root\..\Lume-MiFi\toolchain\env.ps1"){. "$root\..\Lume-MiFi\toolchain\env.ps1"}
$rust=& "$PSScriptRoot\..\rust-model.ps1"
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
$build=Join-Path $PSScriptRoot ("mock-"+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path "$build\Link" | Out-Null
$flags=@('/nologo','/utf-8','/std:c++17','/MT','/W4','/WX','/EHsc','/DNOMINMAX','/DUNICODE','/D_UNICODE','/DWIN32_LEAN_AND_MEAN','/D_WIN32_WINNT=0x0A00','/DWINVER=0x0A00',"/I$native","/I$build")
Push-Location -LiteralPath $build
try {
    [IO.File]::WriteAllText("$build\fixture.marker",'isolated')
    & cl.exe @flags "$PSScriptRoot\mock.cpp" /Fe:mock.exe /link user32.lib
    if($LASTEXITCODE){throw 'mock build failed'}
    Copy-Item -LiteralPath "$build\mock.exe" -Destination "$build\Link\mock.dat"
    $digest=(Get-FileHash -LiteralPath "$build\mock.exe").Hash
    $art=[BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash([Text.Encoding]::UTF8.GetBytes('test icon'))).Replace('-','')
    $src=[IO.File]::ReadAllText("$native\apps\shell\link_session.cpp")
    foreach($port in 'apps/shell/link_receive.h','platform/windows/paste_history.h','platform/windows/paste_popup.h','platform/windows/local_settings_file_store.h'){
        $src=$src.Replace(('#include "'+$port+'"'),'')
    }
    $start=$src.IndexOf('bool StartupConflict()')
    $end=$src.IndexOf('bool LocalAddress(')
    if($start -lt 0 -or $end -le $start){throw 'unexpected host layout'}
    $src=$src.Substring(0,$start)+'bool StartupConflict(){return fixture::startup;} bool OtherInstance(){return fixture::original;} bool PortBusy(){return fixture::busy;}'+$src.Substring($end)
    $start=$src.IndexOf('AddressList Addresses()')
    $end=$src.IndexOf('using PasteLook=')
    if($start -lt 0 -or $end -le $start){throw 'unexpected address function'}
    $fake=@'
AddressList Addresses(){
    AddressList j;
    static const BYTE addresses[][4]={{192,168,0,1},{10,2,3,4},{172,31,5,2},{100,65,1,1},{127,0,0,1},{8,8,8,8},{172,32,0,1},{100,63,0,1},{100,128,0,1}};
    for (const auto& a:addresses) {
        if(!LocalAddress(a,Tailscale(L"Tailscale Tunnel")))continue;
        j.emplace_back("192.168.0.1","mock");
    }
    if(LocalAddress(addresses[3],false))throw 1;
    return j;
}
bool OpenApk(){return fixture::folder;}
'@
    $src=$src.Substring(0,$start)+$fake+[Environment]::NewLine+$src.Substring($end)
    $src=$src.Replace('#include "apps/shell/drop_hash.h"',('#define LUMA_DROP_SHA256 "'+$digest.ToLowerInvariant()+'"'))
    $src=$src -replace '(?<=ExecutableDigest\[\]=")[0-9A-F]{64}', $digest
    $src=$src -replace '(?<=IconDigest\[\]=")[0-9A-F]{64}', $art
    if (!$src.Contains($digest) -or !$src.Contains($art) -or $src -match 'RegGetValue|GetAdaptersAddresses|GetExtendedTcpTable|ShellExecute|Toolhelp32Snapshot|paste_history\.h|paste_popup\.h|local_settings_file_store\.h|link_receive\.h|OpenClipboard|GetClipboardData|RegisterHotKey|SetWindowsHookEx|SendInput|FindWindow'){throw 'Isolation failed'}
    [IO.File]::WriteAllText("$build\isolated.inl",$src,[Text.UTF8Encoding]::new($false))
    $progress=[IO.File]::ReadAllText("$native\apps\shell\link_progress.cpp")
    $start=$progress.IndexOf('struct DesktopSource {')
    $end=$progress.IndexOf('struct Request {')
    if($start -lt 0 -or $end -le $start){throw 'unexpected progress source layout'}
    $progress=$progress.Substring(0,$start)+[IO.File]::ReadAllText("$PSScriptRoot\mock-progress.h")+$progress.Substring($end)
    $progress=$progress.Replace('std::chrono::milliseconds(1500)','std::chrono::milliseconds(12)')
    if ($progress -match 'EnumWindows|GetWindowThreadProcessId|CoCreateInstance|FindAll\(|GetCurrentPatternAs|QueryFullProcessImageName'){throw 'Fixture tried to retain actual Windows automation'}
    [IO.File]::WriteAllText("$build\isolated-progress.inl",$progress,[Text.UTF8Encoding]::new($false))
    & cl.exe @flags "$PSScriptRoot\test.cpp" /Fe:test.exe @rust /link user32.lib bcrypt.lib ole32.lib
    if($LASTEXITCODE){throw 'host build failed'}
    & "$build\test.exe"
    if($LASTEXITCODE){throw 'host integration checks failed'}
}finally{
    Pop-Location
    if((Resolve-Path -LiteralPath $build).Path -ceq $build -and
       [IO.Path]::GetDirectoryName($build) -ceq $PSScriptRoot -and
       [IO.Path]::GetFileName($build) -match '^mock-[0-9a-f]{32}$' -and
       (Test-Path -LiteralPath "$build\fixture.marker") -and
       !((Get-Item -LiteralPath $build).Attributes -band [IO.FileAttributes]::ReparsePoint) -and
       !((Get-Item -LiteralPath "$build\Link").Attributes -band [IO.FileAttributes]::ReparsePoint)){
        foreach($leaf in 'Link\mock.dat','Link\WindSend-S-Rust.exe','Link\LumaDrop.exe','Link\icon-192.png','Link\wind.started','Link\wind.exit','Link\drop.started','Link\drop.exit','Link\accepted','Link\quit.flag','Link\notify.once','Link\notify.twice','Link\choice.once','Link\codex.on','Link\codex.off','mock.exe','mock.obj','test.exe','test.obj','isolated.inl','isolated-progress.inl','fixture.marker','虚构测试.apk','mock-settings.json','Link\config.yaml','Link\hold.waiting','Link\ready.now','Link\drop.waiting','Link\first.empty','Link\create.config','Link\started.again','Link\codex.again','Link\silent','Link\drop.duplicate','Link\drop.pause','Link\drop.resume'){
            $path=Join-Path $build $leaf
            if(Test-Path -LiteralPath $path -PathType Leaf){Remove-Item -LiteralPath $path}
        }
        [IO.Directory]::Delete("$build\Link",$false)
        [IO.Directory]::Delete($build,$false)
    }
}

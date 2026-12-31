# Uses the local release libraries. Does not launch Lens or any network worker.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
$lib=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\build-artifacts\native-rebuild\release").Path
$entry=Select-String -LiteralPath "$lib\build.ninja" -Pattern '^build (?:Lens|LumaDesk)\.exe:' -Context 0,5
$line=$entry.Context.PostContext|Where-Object {$_ -match '^  LINK_LIBRARIES = '}|Select-Object -First 1
if(!$line){throw 'Build the Lens release first.'}
$refs=($line -replace '^  LINK_LIBRARIES = ','').Trim() -split '\s+'
$res=(Resolve-Path -LiteralPath "$lib\CMakeFiles\LumeShell.dir\platform\windows\dynamic_island\island_assets.rc.res").Path
$tmp=Join-Path ([IO.Path]::GetTempPath()) ('Lens-Banner-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -Path $tmp -ItemType Directory)
# The native notification decoder resolves bundled assets beside the test exe.
# Copy only fallback artwork. The renderer never reads any contact avatar.
$assets=Join-Path $tmp 'ui\assets\notifications'
[void][IO.Directory]::CreateDirectory($assets)
$icon=Join-Path $lib 'ui\assets\notifications\chat-green.png'
if(!(Test-Path -LiteralPath $icon -PathType Leaf)){throw 'Missing release notification icon.'}
Copy-Item -LiteralPath $icon,"$lib\ui\assets\notifications\ai-codex.png" -Destination $assets
$flags=@('/nologo','/W4','/WX','/DWIN32','/D_WINDOWS','/EHsc','/O2','/std:c++17','/MT','/utf-8','/DNOMINMAX','/DUNICODE','/DWIN32_LEAN_AND_MEAN','/DWINVER=0x0A00','/D_CRT_SECURE_NO_WARNINGS','/D_UNICODE','/D_WIN32_WINNT=0x0A00',"/I$native")
Push-Location -LiteralPath $lib
try {
    & cl.exe @flags "/Fo:$tmp\banner.obj" "/Fe:$tmp\banner.exe" "$PSScriptRoot\banner.cpp" /link /OPT:REF /SUBSYSTEM:CONSOLE $res @refs
    if($LASTEXITCODE){throw 'Banner harness failed to compile or link.'}
    Push-Location -LiteralPath $tmp
    try{
        & .\banner.exe $PSScriptRoot
        if($LASTEXITCODE){throw "Banner rendering or input test failed ($LASTEXITCODE). Isolated test files retained in $tmp"}
    }finally{Pop-Location}
}finally{Pop-Location}

foreach($item in 'banner.obj','banner.exe','ui\assets\notifications\chat-green.png','ui\assets\notifications\ai-codex.png'){
    $file=Join-Path $tmp $item
    if(Test-Path -LiteralPath $file -PathType Leaf){Remove-Item -LiteralPath $file}
}
foreach($folder in $assets,(Join-Path $tmp 'ui\assets'),(Join-Path $tmp 'ui'),$tmp){
    [IO.Directory]::Delete($folder,$false)
}

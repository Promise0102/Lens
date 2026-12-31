# Offline pixel test. No Lens process, real player, input desktop or icon service.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
$lib=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\build-artifacts\native-rebuild\release").Path
$entry=Select-String -LiteralPath "$lib\build.ninja" -Pattern '^build (?:Lens|LumaDesk)\.exe:' -Context 0,5
$line=$entry.Context.PostContext|Where-Object {$_ -match '^  LINK_LIBRARIES = '}|Select-Object -First 1
if(!$line){throw 'The project release library list is missing.'}
$refs=($line -replace '^  LINK_LIBRARIES = ','').Trim() -split '\s+'
$res=(Resolve-Path -LiteralPath "$lib\CMakeFiles\LumeShell.dir\platform\windows\dynamic_island\island_assets.rc.res").Path
$tmp=Join-Path ([IO.Path]::GetTempPath()) ('Lens-Columns-'+[guid]::NewGuid().ToString('N'))
$inc=Join-Path $tmp 'platform\windows\dynamic_island'
[void](New-Item -Path $inc -ItemType Directory)
# Test-only access to the real drawing functions. Preserve the source tree and
# class layout. The synthetic icon macro excludes registration and Shell queries.
$orig=[IO.File]::ReadAllText("$native\platform\windows\dynamic_island\island_window.h")
$header=[regex]::Replace($orig,'private:(\s*friend void RefreshIslandLink\(\);)','public:$1')
if($orig -eq $header){throw 'Island implementation access block changed.'}
[IO.File]::WriteAllText("$inc\island_window.h",$header,[Text.UTF8Encoding]::new($false))
$flags=@('/nologo','/W4','/WX','/DWIN32','/D_WINDOWS','/EHsc','/O1','/MP3','/std:c++17','/MT','/utf-8','/DNOMINMAX','/DUNICODE','/DWIN32_LEAN_AND_MEAN','/DWINVER=0x0A00','/D_CRT_SECURE_NO_WARNINGS','/D_UNICODE','/D_WIN32_WINNT=0x0A00',"/I$tmp","/I$native")
$icons=Join-Path $tmp 'ui\assets\notifications'
[void][IO.Directory]::CreateDirectory($icons)
Copy-Item -LiteralPath "$native\ui\assets\notifications\chat-blue.png","$native\ui\assets\notifications\chat-green.png" -Destination $icons
Get-ChildItem -LiteralPath "$native\ui\assets\notifications" -Filter 'ai-*.png' | Copy-Item -Destination $icons
Push-Location -LiteralPath $lib
try{
    & cl.exe @flags "/Fo:$tmp\" "/Fe:$tmp\columns.exe" "$PSScriptRoot\columns.cpp" "$native\platform\windows\dynamic_island\notification_icon.cpp" "$native\core\dynamic_island\island_model.cpp" /link /OPT:REF /SUBSYSTEM:CONSOLE $res @refs
    if($LASTEXITCODE){throw 'Native history view fixture build failed'}
    Push-Location -LiteralPath $tmp
    try{
        & .\columns.exe $PSScriptRoot
        if($LASTEXITCODE){throw 'Native history view fixture validation failed'}
    }finally{Pop-Location}
}finally{Pop-Location}

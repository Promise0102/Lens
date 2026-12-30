# Build the real session against a memory store. No plugin or user application.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
$lib=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\build-artifacts\native-rebuild\release").Path
$case=Join-Path $PSScriptRoot ('history-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path "$case\apps\shell" |Out-Null
$session=[IO.File]::ReadAllText("$native\apps\shell\dynamic_island_session.h")
[IO.File]::WriteAllText("$case\apps\shell\dynamic_island_session.h",$session.Replace('private:','public:'),[Text.UTF8Encoding]::new($false))
$entry=Select-String -LiteralPath "$lib\build.ninja" -Pattern '^build Lens\.exe:' -Context 0,5
$line=$entry.Context.PostContext|Where-Object {$_ -match '^  LINK_LIBRARIES = '}|Select-Object -First 1
if(!$line){throw 'Build the Lens release first.'}
$refs=($line -replace '^  LINK_LIBRARIES = ','').Trim() -split '\s+'
$flags=@('/nologo','/W4','/WX','/DWIN32','/D_WINDOWS','/EHsc','/O2','/std:c++17','/MT','/utf-8','/DNOMINMAX','/DUNICODE','/DWIN32_LEAN_AND_MEAN','/DWINVER=0x0A00','/D_CRT_SECURE_NO_WARNINGS','/D_UNICODE','/D_WIN32_WINNT=0x0A00',"/I$case","/I$native")
Push-Location -LiteralPath $lib
try{
    & cl.exe @flags "/Fo:$case\history.obj" "/Fe:$case\history.exe" "$PSScriptRoot\history.cpp" /link /OPT:REF /SUBSYSTEM:CONSOLE @refs
    if($LASTEXITCODE){throw 'History tests need a current Lens build.'}
    Push-Location -LiteralPath $case
    try{& .\history.exe;if($LASTEXITCODE){throw 'History tests failed'}}finally{Pop-Location}
}finally{Pop-Location}

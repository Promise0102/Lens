param([string]$CacheFile)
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
$tmp=Join-Path ([IO.Path]::GetTempPath()) ('Lens-Radar-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -Path $tmp -ItemType Directory)
$flags=@('/nologo','/W4','/WX','/DWIN32','/D_WINDOWS','/EHsc','/O2','/std:c++17','/MT','/utf-8','/DNOMINMAX','/DUNICODE','/DWIN32_LEAN_AND_MEAN','/DWINVER=0x0A00','/D_CRT_SECURE_NO_WARNINGS','/D_UNICODE','/D_WIN32_WINNT=0x0A00',"/I$native")
Push-Location -LiteralPath $lib
try {
    & cl.exe @flags "/Fo:$tmp\island.obj" "/Fe:$tmp\island.exe" "$PSScriptRoot\island.cpp" /link /OPT:REF /SUBSYSTEM:CONSOLE $res @refs
    if($LASTEXITCODE){throw 'Radar harness failed to compile or link.'}
    Push-Location -LiteralPath $tmp
    try{
        if($CacheFile){& .\island.exe $PSScriptRoot $CacheFile}else{& .\island.exe $PSScriptRoot}
        if($LASTEXITCODE){throw "Radar rendering or input test failed. Isolated test files retained in $tmp"}
    }finally{Pop-Location}
}finally{Pop-Location}

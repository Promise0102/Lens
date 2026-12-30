# The real request builders receive an offline, synthetic exchange only.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native=Join-Path $root 'Lumedesktop-1.1.7\native-rebuild'
$lib=Join-Path $root 'Lumedesktop-1.1.7\build-artifacts\native-rebuild\release'
$test=Join-Path $env:TEMP ('Lens-route-check-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $test|Out-Null
Push-Location -LiteralPath $lib
try{
    $line=(Select-String -LiteralPath "$lib\build.ninja" -Pattern '^build (?:Lens|LumaDesk)\.exe:' -Context 0,3).Context.PostContext[2]
    $refs=($line -replace '^  LINK_LIBRARIES = ','').Trim() -split '\s+'
    & cl.exe /nologo /W4 /WX /std:c++17 /EHsc /O2 /MT /utf-8 /DNOMINMAX /DWIN32 /D_WINDOWS /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN /D_WIN32_WINNT=0x0A00 /DWINVER=0x0A00 /D_CRT_SECURE_NO_WARNINGS "/I$native" "/Fo:$test\" "/Fe:$test\route.exe" "$PSScriptRoot\route.cpp" /link /OPT:REF /SUBSYSTEM:CONSOLE @refs
    if($LASTEXITCODE){throw 'Offline route fixture compilation failed'}
    Push-Location -LiteralPath $test
    try{& .\route.exe;if($LASTEXITCODE){throw 'Offline route verification failed'}}finally{Pop-Location}
}finally{Pop-Location}

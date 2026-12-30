$ErrorActionPreference='Stop'
$work=(Resolve-Path "$PSScriptRoot\..").Path
if(Test-Path "$work\toolchain\env.ps1"){. "$work\toolchain\env.ps1"}
$native=(Resolve-Path "$work\Lumedesktop-1.1.7\native-rebuild").Path
$release=(Resolve-Path "$native\..\build-artifacts\native-rebuild\release").Path
$ninja=Get-Content -LiteralPath "$release\build.ninja"
$line=($ninja | Select-String '^build (?:Lens|LumaDesk)\.exe:' | Select-Object -First 1).LineNumber
$libs=($ninja[$line+2] -replace '^  LINK_LIBRARIES = ','') -split '\s+'|Where-Object {$_}
Push-Location $release
try{
    & cl.exe /nologo /O2 /std:c++17 /utf-8 /EHsc /MT /DNOMINMAX /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN "/I$native" "$PSScriptRoot\appearance-test.cpp" "/Fe:$PSScriptRoot\appearance-test.exe" /link /subsystem:console @libs
    if($LASTEXITCODE){throw "Build failed"}
}finally{Pop-Location}
Push-Location $PSScriptRoot
try{ & .\appearance-test.exe; if($LASTEXITCODE){throw "Persistence check failed"} }finally{Pop-Location}


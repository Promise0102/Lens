param([string]$BuildDir,[string]$OutputDir)
# Only synthetic badges and offscreen canvases. No real media sessions or Shell calls.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
if(!$BuildDir){$BuildDir="$root\Lumedesktop-1.1.7\build-artifacts\native-rebuild\release"}
$lib=(Resolve-Path -LiteralPath $BuildDir).Path
$refs=& "$PSScriptRoot\..\host-libs.ps1" -BuildDir $lib
$tmp=Join-Path ([IO.Path]::GetTempPath()) ('Lens-Icon-Fixture-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -Path $tmp -ItemType Directory)
if(!$OutputDir){$OutputDir=$PSScriptRoot}
$images=(Resolve-Path -LiteralPath $OutputDir).Path
Push-Location -LiteralPath $lib
try{
    & cl.exe /nologo /W4 /WX /O2 /MT /EHsc /utf-8 /std:c++17 /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN /DNOMINMAX /D_WIN32_WINNT=0x0A00 /DWINVER=0x0A00 "/I$native" "/Fo:$tmp\" "/Fe:$tmp\fixture.exe" "$PSScriptRoot\fixture.cpp" /link /OPT:REF /SUBSYSTEM:CONSOLE @refs
    if($LASTEXITCODE){throw 'Player icon fixture compile failed'}
}finally{Pop-Location}
Push-Location -LiteralPath $tmp
try{
    & .\fixture.exe $images
    if($LASTEXITCODE){throw 'Player icon fixture failed'}
}finally{Pop-Location}

param([string]$BuildDir)
$ErrorActionPreference='Stop'
$root=(Resolve-Path "$PSScriptRoot\..\..").Path
if(Test-Path "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native="$root\Lumedesktop-1.1.7\native-rebuild"
if(!$BuildDir){$BuildDir="$root\Lumedesktop-1.1.7\build-artifacts\native-rebuild\release"}
$lib=(Resolve-Path -LiteralPath $BuildDir).Path
$refs=& "$PSScriptRoot\..\host-libs.ps1" -BuildDir $lib
$folder=Join-Path ([IO.Path]::GetTempPath()) ("prefs-"+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $folder|Out-Null
Push-Location $lib
try{
 & cl.exe /nologo /DWIN32 /D_WINDOWS /EHsc /O2 /std:c++17 /MT /utf-8 /DNOMINMAX /DUNICODE /DWIN32_LEAN_AND_MEAN /DWINVER=0x0A00 /D_CRT_SECURE_NO_WARNINGS /D_UNICODE /D_WIN32_WINNT=0x0A00 "/I$native" "/Fo:$folder\settings.obj" "/Fe:$folder\settings.exe" "$PSScriptRoot\settings.cpp" /link /OPT:REF /SUBSYSTEM:CONSOLE @refs
 if($LASTEXITCODE){throw 'test build failed'}
 Push-Location $folder
 try {& .\settings.exe .; if($LASTEXITCODE){throw 'state check failed'}}finally{Pop-Location}
}finally{Pop-Location}

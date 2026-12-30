$ErrorActionPreference='Stop'
$root=(Resolve-Path "$PSScriptRoot\..\..").Path
if(Test-Path "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native="$root\Lumedesktop-1.1.7\native-rebuild"
$lib="$root\Lumedesktop-1.1.7\build-artifacts\native-rebuild\release"
$folder=Join-Path ([IO.Path]::GetTempPath()) ("Lens-Schedule-"+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $folder|Out-Null
Push-Location $lib
try{
 $line=(Select-String -Path 'build.ninja' -Pattern '^build (?:Lens|LumaDesk)\.exe:' -Context 0,3).Context.PostContext[2]
 $refs=($line -replace '^  LINK_LIBRARIES = ','').Trim() -split '\s+'
 & cl.exe /nologo /DWIN32 /D_WINDOWS /EHsc /O2 /std:c++17 /MT /utf-8 /DNOMINMAX /DUNICODE /DWIN32_LEAN_AND_MEAN /DWINVER=0x0A00 /D_CRT_SECURE_NO_WARNINGS /D_UNICODE /D_WIN32_WINNT=0x0A00 "/I$native" "/Fo:$folder\schedule.obj" "/Fe:$folder\schedule.exe" "$PSScriptRoot\schedule.cpp" /link /OPT:REF /SUBSYSTEM:CONSOLE @refs
 if($LASTEXITCODE){throw 'test build failed'}
 Push-Location $folder
 try {& .\schedule.exe .; if($LASTEXITCODE){throw 'state check failed'}}finally{Pop-Location}
}finally{Pop-Location}

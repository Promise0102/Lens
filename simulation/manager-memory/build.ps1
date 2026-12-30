param([string]$Stage="next")
$ErrorActionPreference="Stop"
if ($Stage -notmatch '^[a-z0-9-]+$') {throw "stage"}
$root=(Resolve-Path "$PSScriptRoot\..\..").Path
if(Test-Path "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native="$root\Lumedesktop-1.1.7\native-rebuild"
$inc="$root\Lumedesktop-1.1.7\build-artifacts\dependencies\webview2-1.0.2903.40\package\build\native\include"
$lib="$root\Lumedesktop-1.1.7\build-artifacts\native-rebuild\release"
$test="$PSScriptRoot\$Stage"
New-Item -ItemType Directory -Path $test -Force|Out-Null
Push-Location $lib
try {
$line=(Select-String -Path 'build.ninja' -Pattern '^build (?:Lens|LumaDesk)\.exe:' -Context 0,3).Context.PostContext[2]
$refs=($line -replace '^  LINK_LIBRARIES = ','').Trim() -split '\s+'
& cl.exe /nologo /DWIN32 /D_WINDOWS /EHsc /O2 /DNDEBUG /std:c++17 /MT /utf-8 /DNOMINMAX /DUNICODE /DWIN32_LEAN_AND_MEAN /DWINVER=0x0A00 /D_CRT_SECURE_NO_WARNINGS /D_UNICODE /D_WIN32_WINNT=0x0A00 "/I$native" "/I$inc" "/Fo:$test\fixture.obj" "/Fe:$test\Fixture.exe" "$PSScriptRoot\fixture.cpp" /link /OPT:REF /SUBSYSTEM:CONSOLE @refs
if($LASTEXITCODE){throw "Build failed"}
Copy-Item -LiteralPath "$lib\WebView2Loader.dll" -Destination $test -Force
New-Item -ItemType Directory -Path "$test\ui" -Force|Out-Null
Get-ChildItem -LiteralPath "$lib\ui" |Copy-Item -Destination "$test\ui" -Recurse -Force
}finally{Pop-Location}

$ErrorActionPreference = 'Stop'
$native = (Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$work = (Resolve-Path -LiteralPath "$native\..\..").Path
$source = Join-Path $PSScriptRoot 'check-cache.cpp'
if(Test-Path -LiteralPath "$work\toolchain\env.ps1"){. "$work\toolchain\env.ps1"} elseif(!(Get-Command cl.exe -ErrorAction SilentlyContinue)){throw "Use a Visual Studio x64 Developer PowerShell."}
$out = New-Item -ItemType Directory -Path "$work\battery-dev\cache-simulation" -Force
Push-Location -LiteralPath $out.FullName
try {
    # Single test TU: the only implementation of device I/O is the mock.
    & cl.exe /nologo /std:c++17 /utf-8 /O2 /MT /EHsc /DUNICODE /D_UNICODE /DNOMINMAX /D_WIN32_WINNT=0x0A00 /D_CRT_SECURE_NO_WARNINGS "/I$native" "$source" /Fe:check-cache.exe /link /NODEFAULTLIB:hid.lib /NODEFAULTLIB:setupapi.lib
    if ($LASTEXITCODE -ne 0) { throw 'Cache simulation build failed' }
    & (Join-Path $out.FullName 'check-cache.exe')
    if ($LASTEXITCODE -ne 0) { throw 'Cache simulation failed' }
} finally {
    Pop-Location
}

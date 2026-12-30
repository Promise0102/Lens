$ErrorActionPreference = 'Stop'
$native = (Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$workspace = (Resolve-Path -LiteralPath "$native\..\..").Path
$output = Join-Path $workspace 'simulation'
$main = Join-Path $PSScriptRoot 'feed_simulator.cpp'
$feed = Join-Path $native 'apps\shell\mifi_feed.cpp'
. "$workspace\toolchain\env.ps1"
$objects = New-Item -Path "$output\receiver-obj" -ItemType Directory -Force
Push-Location -LiteralPath $objects.FullName
try {
    & cl.exe /nologo /std:c++20 /EHsc /O2 /MT /utf-8 /DUNICODE /D_UNICODE /DNOMINMAX /DWIN32_LEAN_AND_MEAN /D_WIN32_WINNT=0x0A00 /DLUMADESK_SIMULATION "/I$native" "$main" "$feed" "/Fe:$output\Lens.exe" /link /SUBSYSTEM:CONSOLE advapi32.lib
    if ($LASTEXITCODE -ne 0) { throw 'Simulation receiver build failed' }
} finally {
    Pop-Location
}

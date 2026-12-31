$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native=Join-Path $root 'Lumedesktop-1.1.7\native-rebuild'
$tmp=Join-Path $PSScriptRoot ('codex-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory -Path $tmp)
Push-Location -LiteralPath $tmp
try {
    & cl.exe /nologo /W4 /WX /EHsc /utf-8 /std:c++17 /MT /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN /DNOMINMAX /D_WIN32_WINNT=0x0A00 /DWINVER=0x0A00 "/I$native" "$native\apps\shell\codex_notices.cpp" "$PSScriptRoot\codex.cpp" /Fe:codex.exe
    if($LASTEXITCODE){throw 'Codex fixture compilation failed'}
    & .\codex.exe
    if($LASTEXITCODE){throw 'Codex fixture failed'}
} finally {
    Pop-Location
    $resolved=(Resolve-Path -LiteralPath $tmp).Path
    if((Split-Path -Parent $resolved) -eq $PSScriptRoot -and (Split-Path -Leaf $resolved) -match '^codex-[0-9a-f]{32}$'){
        Remove-Item -LiteralPath $resolved -Recurse -Force
    }
}

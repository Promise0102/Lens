$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native="$root\Lumedesktop-1.1.7\native-rebuild"
$rust=& "$PSScriptRoot\..\rust-model.ps1"
$dir=Join-Path ([IO.Path]::GetTempPath()) ('clock-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory -Path $dir)
Push-Location -LiteralPath $dir
try {
    & cl.exe /nologo /W4 /WX /utf-8 /O2 /EHsc /std:c++17 /MT /DNOMINMAX "/I$native" "$PSScriptRoot\clock.cpp" /Fe:clock.exe /link @rust
    if($LASTEXITCODE){throw 'Clock fixture compilation failed'}
    & .\clock.exe
    if($LASTEXITCODE){throw 'Clock fixture failed'}
} finally {Pop-Location}

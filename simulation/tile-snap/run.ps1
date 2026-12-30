$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native=Join-Path $root 'Lumedesktop-1.1.7\native-rebuild'
$test=Join-Path $env:TEMP ('Lens-snap-check-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $test|Out-Null
Push-Location -LiteralPath $test
try{
    & cl.exe /nologo /W4 /WX /std:c++17 /EHsc /O2 /MT /utf-8 /DNOMINMAX "/I$native" "$PSScriptRoot\check.cpp" /Fe:check.exe
    if($LASTEXITCODE){throw 'Snap test compilation failed'}
    & .\check.exe
    if($LASTEXITCODE){throw 'Snap geometry regression failed'}
}finally{Pop-Location}

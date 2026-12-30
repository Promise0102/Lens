$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native="$root\Lumedesktop-1.1.7\native-rebuild"
$folder=Join-Path $PSScriptRoot ('style-check-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path "$folder\Glass" |Out-Null
Copy-Item -LiteralPath "$root\third-party\ExplorerGlass\Windhawk" -Destination "$folder\Glass" -Recurse
Push-Location -LiteralPath $folder
try{
    & cl.exe /nologo /EHsc /utf-8 /std:c++17 /MT /O2 /DNOMINMAX /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN /D_WIN32_WINNT=0x0A00 "/I$native" "$PSScriptRoot\styles.cpp" /Fe:styles.exe bcrypt.lib
    if($LASTEXITCODE){throw 'Style test compilation failed'}
    & .\styles.exe
    if($LASTEXITCODE){throw "Style CLI verification failed $LASTEXITCODE"}
}finally{Pop-Location}

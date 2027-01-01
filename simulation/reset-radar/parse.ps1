param([switch]$LocalCheck)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native="$root\Lumedesktop-1.1.7\native-rebuild"
$rust=& "$PSScriptRoot\..\rust-model.ps1"
$build=Join-Path $PSScriptRoot ('parser-'+[guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $build|Out-Null
Push-Location $build
try{
    & cl.exe /nologo /W4 /WX /utf-8 /O1 /EHsc /std:c++17 /MT /DNOMINMAX "/I$native" "$PSScriptRoot\parse.cpp" "$native\platform\windows\dynamic_island\reset_radar_parse.cpp" /Fe:parse.exe /link /OPT:REF @rust dwmapi.lib gdiplus.lib gdi32.lib user32.lib ole32.lib advapi32.lib oleaut32.lib shell32.lib shlwapi.lib bcrypt.lib
    if($LASTEXITCODE){throw 'Parser build failed'}
    if($LocalCheck){& .\parse.exe '..\local-check\codex.json' '..\local-check\antigravity.json'}
    else{& .\parse.exe}
    if($LASTEXITCODE){throw 'Parser test failed'}
}finally{
    Pop-Location
    foreach($leaf in 'parse.obj','reset_radar_parse.obj','parse.exe'){
        $item=Join-Path $build $leaf
        if(Test-Path -LiteralPath $item){Remove-Item -LiteralPath $item}
    }
    [IO.Directory]::Delete($build,$false)
}

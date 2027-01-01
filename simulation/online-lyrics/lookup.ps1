# Offline test. Compile only the pure model/parsers and fixture-provided transports.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if(Test-Path -LiteralPath "$root\toolchain\env.ps1"){. "$root\toolchain\env.ps1"}
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
$rust=& "$PSScriptRoot\..\rust-model.ps1"
$tmp=Join-Path ([IO.Path]::GetTempPath()) ('Lens-Text-Lookup-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -Path $tmp -ItemType Directory)
$flags=@('/nologo','/W4','/WX','/DWIN32','/D_WINDOWS','/EHsc','/O2','/MP4','/std:c++17','/MT','/utf-8','/DNOMINMAX','/DUNICODE','/DWIN32_LEAN_AND_MEAN','/DWINVER=0x0A00','/D_CRT_SECURE_NO_WARNINGS','/D_UNICODE','/D_WIN32_WINNT=0x0A00',"/I$native")
Push-Location -LiteralPath $tmp
try{
    & cl.exe @flags /c "$native\core\dynamic_island\island_model.cpp" "$native\core\music\music_lyrics.cpp" "$native\core\music\music_online_lyrics.cpp" "$PSScriptRoot\lookup.cpp" "$native\tests\unit\external_lyrics_test.cpp"
    if($LASTEXITCODE){throw 'Adapter fixture compile failed.'}
    foreach($name in 'lookup','external_lyrics_test') {
        & link.exe /NOLOGO /SUBSYSTEM:CONSOLE /OPT:REF "/OUT:$name.exe" "$name.obj" island_model.obj music_lyrics.obj music_online_lyrics.obj @rust
        if($LASTEXITCODE){throw "Could not link $name"}
        & (Join-Path $tmp "$name.exe")
        if($LASTEXITCODE){throw "Offline test failed: $name"}
    }
    $brim=Join-Path $native '..\build-artifacts\native-rebuild\release\Brim'
    if(Test-Path -LiteralPath "$brim\lens_brim.dll"){
        [void](New-Item -Path "$tmp\Brim" -ItemType Directory)
        Copy-Item -LiteralPath "$brim\lens_brim.dll" -Destination "$tmp\Brim"
        & .\lookup.exe --brim-native
        if($LASTEXITCODE){throw "BrimDeck native bridge test failed ($LASTEXITCODE)"}
    }
}finally{Pop-Location}

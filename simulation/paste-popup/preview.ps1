param([string]$BuildDir)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$envFile="$root\..\Lume-MiFi\toolchain\env.ps1"
if(Test-Path -LiteralPath $envFile){. $envFile}
if(!$BuildDir){$BuildDir="$root\Lumedesktop-1.1.7\build-artifacts\native-rebuild\release"}
$lib=(Resolve-Path -LiteralPath $BuildDir).Path
$refs=& "$PSScriptRoot\..\host-libs.ps1" -BuildDir $lib
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
$out=Join-Path ([IO.Path]::GetTempPath()) ('LensPasteTest-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory -Path $out)
$flags=@('/nologo','/W4','/WX','/permissive-','/EHsc','/utf-8','/DWIN32','/D_WINDOWS','/DUNICODE','/D_UNICODE','/DWIN32_LEAN_AND_MEAN','/DNOMINMAX','/D_WIN32_WINNT=0x0A00','/DWINVER=0x0A00','/std:c++17','/O1','/MT',"/I$native")
Push-Location -LiteralPath $out
try {
    Push-Location -LiteralPath $lib
    try {
        & cl.exe @flags "/Fo:$out\preview.obj" "/Fe:$out\preview.exe" "$PSScriptRoot\preview.cpp" /link /OPT:REF /SUBSYSTEM:CONSOLE @refs
    } finally {Pop-Location}
    if($LASTEXITCODE){throw 'Paste popup test compile failed'}
    & "$out\preview.exe" $PSScriptRoot
    if($LASTEXITCODE){throw 'Paste popup fixture failed'}
}finally{
    Pop-Location
    if((Resolve-Path -LiteralPath $out).Path -ceq $out -and
       [IO.Path]::GetFileName($out) -match '^LensPasteTest-[0-9a-f]{32}$' -and
       !((Get-Item -LiteralPath $out).Attributes -band [IO.FileAttributes]::ReparsePoint)){
        foreach($name in 'preview.obj','preview.exe'){
            $file=Join-Path $out $name
            if(Test-Path -LiteralPath $file -PathType Leaf){Remove-Item -LiteralPath $file}
        }
        [IO.Directory]::Delete($out,$false)
    }
}

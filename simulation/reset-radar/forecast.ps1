param([string]$PublicData)
# Strictly memory-only fixture. Optionally read the two supplied public samples.
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
foreach($file in @("$root\toolchain\env.ps1","$root\..\Lume-MiFi\toolchain\env.ps1")){
    if(Test-Path -LiteralPath $file){. $file;break}
}
$native=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\native-rebuild").Path
$lib=(Resolve-Path -LiteralPath "$root\Lumedesktop-1.1.7\build-artifacts\native-rebuild\release").Path
$tmp=Join-Path ([IO.Path]::GetTempPath()) ('LensForecast-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -Path $tmp -ItemType Directory)
if($PublicData){$PublicData=(Resolve-Path -LiteralPath $PublicData).Path}
Push-Location -LiteralPath $tmp
try{
    & cl.exe /nologo /W4 /WX /EHsc /O1 /MP2 /utf-8 /std:c++17 /MT /DWIN32 /D_WINDOWS /DUNICODE /D_UNICODE /DWIN32_LEAN_AND_MEAN /DNOMINMAX /DWINVER=0x0A00 /D_WIN32_WINNT=0x0A00 "/I$native" "$PSScriptRoot\forecast.cpp" "$native\platform\windows\dynamic_island\reset_radar_parse.cpp" /Fe:forecast.exe /link /OPT:REF "$lib\lume-widget-ui.lib" ole32.lib windowscodecs.lib gdiplus.lib d2d1.lib dwrite.lib user32.lib gdi32.lib
    if($LASTEXITCODE){throw 'Forecast test compilation failed'}
    if($PublicData){& .\forecast.exe $PSScriptRoot $PublicData}else{& .\forecast.exe $PSScriptRoot}
    if($LASTEXITCODE){throw 'Forecast frame tests failed'}
}finally{
    Pop-Location
    if((Resolve-Path -LiteralPath $tmp).Path -ceq $tmp -and [IO.Path]::GetFileName($tmp) -match '^LensForecast-[0-9a-f]{32}$' -and
       !((Get-Item -LiteralPath $tmp).Attributes -band [IO.FileAttributes]::ReparsePoint)){
        foreach($leaf in 'forecast.exe','forecast.obj','reset_radar_parse.obj'){
            $file=Join-Path $tmp $leaf
            if(Test-Path -LiteralPath $file -PathType Leaf){Remove-Item -LiteralPath $file}
        }
        [IO.Directory]::Delete($tmp,$false)
    }
}

param([switch]$Battery,[string]$OutputRoot='')
$ErrorActionPreference='Stop'
$native=(Resolve-Path "$PSScriptRoot\..\..").Path
$work=(Resolve-Path "$native\..\..").Path
if(Test-Path -LiteralPath "$work\toolchain\env.ps1"){. "$work\toolchain\env.ps1"} elseif(!(Get-Command cl.exe -ErrorAction SilentlyContinue)){throw "Use a Visual Studio x64 Developer PowerShell."}
if(!$OutputRoot){$OutputRoot=Join-Path $work 'simulation\power'}
$output=New-Item -Path $OutputRoot -ItemType Directory -Force
$lib=(Resolve-Path "$native\..\build-artifacts\native-rebuild\release").Path
$code=Get-Content -LiteralPath "$native\platform\windows\control_center\control_center_window.cpp" -Raw -Encoding utf8
function SourcePart([string]$body,[string]$start,[string]$end) {
    $a=$body.IndexOf($start,[StringComparison]::Ordinal)
    if($a -lt 0){throw "Fragment missing: $start"}
    $b=$body.IndexOf($end,$a,[StringComparison]::Ordinal)
    if($a -lt 0 -or $b -le $a){throw "Fragment missing: $start"}
    return $body.Substring($a,$b-$a)
}
$writer=SourcePart (Get-Content "$work\simulation\render-card.in" -Raw -Encoding utf8) 'void Check(' 'struct Sample {'
$constants=SourcePart $code 'constexpr int kWidth=' 'constexpr float kCornerRadius='
$state=SourcePart $code '    const Json& Group(' '    std::uint32_t AppearanceScope('
$draw=SourcePart $code '    void Hit(' '    void Details('
if(!$draw.Contains('auto display=text;')){throw 'Text capture marker missing'}
$draw=$draw.Replace('auto display=text;', 'labels.push_back(text);auto display=text;')
$template=Get-Content -LiteralPath "$PSScriptRoot\render-control.in" -Raw -Encoding utf8
$deviceOptions=@()
if($Battery){$deviceOptions=@('/DTEST_LIVE_BATTERY',"$lib\lumadesk-device-battery.lib",'hid.lib','setupapi.lib')}
Push-Location $output.FullName
try {
    $template.Replace('__IMAGE_WRITER__',$writer).Replace('__CONSTANTS__',$constants).Replace('__STATE__',$state).Replace('__DRAW__',$draw)|Set-Content -LiteralPath 'render-control.cpp' -Encoding utf8
    & cl.exe /nologo /std:c++17 /utf-8 /O2 /MT /EHsc /DUNICODE /D_UNICODE /DNOMINMAX /D_WIN32_WINNT=0x0A00 /D_CRT_SECURE_NO_WARNINGS "/I$native" render-control.cpp "$lib\lume-widget-ui.lib" @deviceOptions /link ole32.lib d2d1.lib dwrite.lib windowscodecs.lib gdi32.lib user32.lib gdiplus.lib
    if($LASTEXITCODE){throw "Control renderer build failed"}
    if($Battery){& .\render-control.exe --battery}else{& .\render-control.exe}
    if($LASTEXITCODE){throw "Offscreen rendering failed"}
}finally{Pop-Location}


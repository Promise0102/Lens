$ErrorActionPreference='Stop'
$native=(Resolve-Path "$PSScriptRoot\..\..").Path
$work=(Resolve-Path "$native\..\..").Path
if(Test-Path -LiteralPath "$work\toolchain\env.ps1"){. "$work\toolchain\env.ps1"} elseif(!(Get-Command cl.exe -ErrorAction SilentlyContinue)){throw "Use a Visual Studio x64 Developer PowerShell."}
$out=New-Item -Path "$work\battery-dev\reader" -ItemType Directory -Force
$src="$native\vendor\wireless-battery\src"
Push-Location -LiteralPath $out.FullName
try {
  & cl.exe /nologo /std:c++17 /utf-8 /O2 /MT /EHsc /DUNICODE /D_UNICODE /DNOMINMAX /D_WIN32_WINNT=0x0A00 /D_CRT_SECURE_NO_WARNINGS "/I$native" "$PSScriptRoot\read-receivers.cpp" "$src\hid.cpp" "$src\drivers\aula.cpp" "$src\drivers\mchose.cpp" "$src\drivers\vgn_client.cpp" /Fe:read-receivers.exe /link hid.lib setupapi.lib ole32.lib
  if($LASTEXITCODE){throw "Build failed"}
} finally {Pop-Location}

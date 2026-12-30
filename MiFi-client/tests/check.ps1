$ErrorActionPreference='Stop'
Set-Location -LiteralPath (Split-Path -Parent $PSScriptRoot)
New-Item -ItemType Directory -Path 'tests\bin' -Force | Out-Null
& "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /codepage:65001 /r:System.Web.Extensions.dll /out:tests\bin\SettingsTest.exe src\Settings.cs tests\SettingsTest.cs
if ($LASTEXITCODE -ne 0) { throw 'Cannot compile test' }
& '.\tests\bin\SettingsTest.exe'
if ($LASTEXITCODE -ne 0) { throw 'Settings checks failed' }
& node.exe --check src\navigation.js
if ($LASTEXITCODE -ne 0) { throw 'Navigation syntax error' }
& node.exe tools\pack-preview.mjs
if ($LASTEXITCODE -ne 0) { throw 'Preview check failed' }

